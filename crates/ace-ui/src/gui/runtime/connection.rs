//! Runtime fragment.

use crate::gui::console::ConsoleLog;
use crate::i18n::{t_str, tf, Msg};
use ace_core::{
    AceResult, ConnectionInfo, ConnectionMethod, EngineKind,
    Value,
};
use ace_driver::connection::BatchWriter;
use ace_driver::dialect::Dialect;
use ace_driver::meta::{
    DatabaseObject, ForeignKeyMeta, IndexMeta, ProcessInfo, ServerInfo,
    TableMeta, TriggerMeta, UserPrivilege,
};
use ace_driver::query::{CancelToken, QueryOptions};
use ace_driver::result::{QueryResult, StreamingQueryResult};
use ace_driver::{Connection, DriverRegistry};
use ace_net::SshTunnel;
use ace_sql::{initial_catalog, DdlCatalog};
use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use tokio::runtime::Runtime;
use tokio::sync::Mutex as TokioMutex;
use uuid::Uuid;

use super::catalog::load_ddl_catalog;

static TOKIO: OnceLock<Runtime> = OnceLock::new();

pub fn tokio_rt() -> &'static Runtime {
    TOKIO.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("ace-tokio")
            .build()
            .expect("tokio runtime")
    })
}

pub fn registry() -> DriverRegistry {
    let mut reg = DriverRegistry::new();
    reg.register(ace_mysql::driver());
    reg.register(ace_oracle::driver());
    reg.register(ace_postgres::driver());
    reg.register(ace_sqlite::driver());
    reg
}

/// Connection wrapper that records executed queries into the session's SQL Console
/// and owns any SSH tunnel so it is torn down cleanly on disconnect.
pub struct LoggedConnection {
    inner: Arc<dyn Connection>,
    console: ConsoleLog,
    current_db: RwLock<String>,
    tunnel: TokioMutex<Option<SshTunnel>>,
}

impl LoggedConnection {
    pub fn new(
        inner: Arc<dyn Connection>,
        console: ConsoleLog,
        initial_db: String,
        tunnel: Option<SshTunnel>,
    ) -> Self {
        Self {
            inner,
            console,
            current_db: RwLock::new(initial_db),
            tunnel: TokioMutex::new(tunnel),
        }
    }

    pub fn set_current_db_label(&self, db: &str) {
        *self.current_db.write() = db.to_string();
    }

    fn db_label(&self) -> String {
        self.current_db.read().clone()
    }
}

#[async_trait::async_trait]
impl Connection for LoggedConnection {
    fn id(&self) -> Uuid {
        self.inner.id()
    }

    fn info(&self) -> &ConnectionInfo {
        self.inner.info()
    }

    fn dialect(&self) -> Arc<dyn Dialect> {
        self.inner.dialect()
    }

    async fn ping(&self) -> AceResult<()> {
        self.inner.ping().await
    }

    async fn close(&self) -> AceResult<()> {
        let res = self.inner.close().await;
        if let Some(tunnel) = self.tunnel.lock().await.take() {
            let _ = tunnel.close().await;
        }
        res
    }

    async fn server_info(&self) -> AceResult<ServerInfo> {
        self.inner.server_info().await
    }

    async fn list_databases(&self) -> AceResult<Vec<String>> {
        let sql = self.inner.dialect().show_databases_sql();
        let started = Instant::now();
        let res = self.inner.list_databases().await;
        self.console.push(
            self.db_label(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn use_database(&self, name: &str) -> AceResult<()> {
        let sql = self.inner.dialect().use_database_sql(name);
        let started = Instant::now();
        let res = self.inner.use_database(name).await;
        if res.is_ok() {
            self.set_current_db_label(name);
        }
        self.console.push(
            name.to_string(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn current_database(&self) -> AceResult<Option<String>> {
        self.inner.current_database().await
    }

    async fn list_schemas(&self) -> AceResult<Vec<String>> {
        self.inner.list_schemas().await
    }

    async fn list_objects(&self, database: &str) -> AceResult<Vec<DatabaseObject>> {
        let sql = self.inner.dialect().show_tables_sql(database);
        let started = Instant::now();
        let res = self.inner.list_objects(database).await;
        self.console.push(
            database.to_string(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn search_objects(&self, query: &str) -> AceResult<Vec<(String, DatabaseObject)>> {
        self.inner.search_objects(query).await
    }

    async fn table_meta(&self, database: &str, table: &str) -> AceResult<TableMeta> {
        let sql = self.inner.dialect().describe_table_sql(database, table);
        let started = Instant::now();
        let res = self.inner.table_meta(database, table).await;
        self.console.push(
            database.to_string(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn list_indexes(&self, database: &str, table: &str) -> AceResult<Vec<IndexMeta>> {
        self.inner.list_indexes(database, table).await
    }

    async fn list_foreign_keys(
        &self,
        database: &str,
        table: &str,
    ) -> AceResult<Vec<ForeignKeyMeta>> {
        self.inner.list_foreign_keys(database, table).await
    }

    async fn list_triggers(&self, database: &str, table: &str) -> AceResult<Vec<TriggerMeta>> {
        self.inner.list_triggers(database, table).await
    }

    async fn execute(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        let started = Instant::now();
        let res = self.inner.execute(sql, options, cancel).await;
        let ms = res
            .as_ref()
            .map(|r| r.duration_ms)
            .unwrap_or_else(|_| started.elapsed().as_millis() as u64);
        self.console.push(
            self.db_label(),
            sql.trim().to_string(),
            ms,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn execute_single(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        let started = Instant::now();
        let result = self.inner.execute_single(sql, options, cancel).await;
        self.console.push(
            self.db_label(),
            sql.trim().to_owned(),
            started.elapsed().as_millis() as u64,
            result.as_ref().err().map(|e| e.to_string()),
        );
        result
    }

    async fn execute_bound(
        &self,
        sql: &str,
        params: &[Value],
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        self.inner.execute_bound(sql, params, options, cancel).await
    }

    async fn begin_batch_writer(&self) -> AceResult<Box<dyn BatchWriter + '_>> {
        self.inner.begin_batch_writer().await
    }

    async fn execute_ddl_transaction(&self, statements: &[String]) -> AceResult<()> {
        let started = Instant::now();
        let result = self.inner.execute_ddl_transaction(statements).await;
        self.console.push(
            self.db_label(),
            statements.join(";\n"),
            started.elapsed().as_millis() as u64,
            result.as_ref().err().map(|error| error.to_string()),
        );
        result
    }

    async fn stream_query(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<StreamingQueryResult> {
        self.inner.stream_query(sql, options, cancel).await
    }

    async fn process_list(&self) -> AceResult<Vec<ProcessInfo>> {
        let sql = self.inner.dialect().process_list_sql();
        let started = Instant::now();
        let res = self.inner.process_list().await;
        self.console.push(
            self.db_label(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn kill_query(&self, process_id: u64) -> AceResult<()> {
        let sql = self.inner.dialect().kill_query_sql(process_id);
        let started = Instant::now();
        let res = self.inner.kill_query(process_id).await;
        self.console.push(
            self.db_label(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn kill_connection(&self, process_id: u64) -> AceResult<()> {
        let sql = format!("KILL CONNECTION {process_id}");
        let started = Instant::now();
        let res = self.inner.kill_connection(process_id).await;
        self.console.push(
            self.db_label(),
            sql,
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn server_variables(&self) -> AceResult<HashMap<String, String>> {
        let started = Instant::now();
        let res = self.inner.server_variables().await;
        self.console.push(
            self.db_label(),
            "SHOW VARIABLES",
            started.elapsed().as_millis() as u64,
            res.as_ref().err().map(|e| e.to_string()),
        );
        res
    }

    async fn list_users(&self) -> AceResult<Vec<UserPrivilege>> {
        self.inner.list_users().await
    }

    async fn thread_id(&self) -> AceResult<Option<u64>> {
        self.inner.thread_id().await
    }
}

pub struct ConnectedBundle {
    pub conn: Arc<dyn Connection>,
    pub raw_conn: Arc<dyn Connection>,
    pub server_info: Option<ServerInfo>,
    pub databases: Vec<String>,
    pub current_db: String,
    pub current_schema: String,
    pub query_schema: String,
    pub schemas: Vec<String>,
    pub schema_objects: HashMap<String, Vec<DatabaseObject>>,
    pub expanded_schemas: HashSet<String>,
    pub objects: Vec<DatabaseObject>,
    pub ddl_catalog: DdlCatalog,
    pub status: String,
}


pub(crate) async fn open_raw_connection(
    info: &ConnectionInfo,
) -> AceResult<(Arc<dyn Connection>, Option<SshTunnel>)> {
    let mut info = info.clone();
    if info.method == ConnectionMethod::AwsIam {
        info.aws.enabled = true;
        info.ssl.enabled = true;
    }
    if info.method == ConnectionMethod::Vault {
        info.vault.enabled = true;
    }
    if info.aws.enabled {
        let token =
            ace_net::resolve_aws_token(&info.aws, &info.host, info.port, &info.user).await?;
        info.password = Some(token);
    }
    let mut tunnel = None;
    if info.method == ConnectionMethod::SshTunnel {
        if let Some(ssh) = info.ssh.clone() {
            let t = SshTunnel::open(&ssh, &info.host, info.port, "ssh").await?;
            info.host = "127.0.0.1".into();
            info.port = t.local_port;
            tunnel = Some(t);
        }
    }
    match registry().open(&info).await {
        Ok(conn) => Ok((conn, tunnel)),
        Err(e) => {
            if let Some(t) = tunnel {
                let _ = t.close().await;
            }
            Err(e)
        }
    }
}

pub async fn connect_session(
    info: &ConnectionInfo,
    console: ConsoleLog,
    oracle_schema: Option<&str>,
) -> AceResult<ConnectedBundle> {
    let (raw_conn, tunnel) = open_raw_connection(info).await?;
    let initial_db = info.database.clone().unwrap_or_default();
    let logged = Arc::new(LoggedConnection::new(
        raw_conn.clone(),
        console,
        initial_db,
        tunnel,
    ));
    let conn: Arc<dyn Connection> = logged.clone();

    if let Some(schema) = oracle_schema {
        if let Err(error) = conn.use_database(schema).await {
            let _ = conn.close().await;
            return Err(error);
        }
    }

    let server_info = conn.server_info().await.ok();
    let databases = conn.list_databases().await.unwrap_or_default();
    let catalog = initial_catalog(
        info.engine,
        info.database.as_deref(),
        server_info
            .as_ref()
            .and_then(|s| s.current_database.as_deref()),
        &databases,
    );
    let current_db = catalog.database;
    let current_schema = catalog.schema;

    if !current_db.is_empty()
        && !matches!(info.engine, EngineKind::Sqlite | EngineKind::Oracle)
        && !info.engine.is_postgres_family()
    {
        let _ = conn.use_database(&current_db).await;
    } else {
        logged.set_current_db_label(&current_db);
    }

    let query_schema = if info.engine.is_postgres_family() {
        raw_conn
            .execute(
                "SELECT current_schema()::text",
                QueryOptions::default(),
                CancelToken::new(),
            )
            .await
            .ok()
            .and_then(|r| r.rows.first().and_then(|row| row.first()).cloned())
            .and_then(|v| match v {
                ace_core::Value::String(s) if !s.is_empty() => Some(s),
                _ => None,
            })
            .unwrap_or_else(|| current_schema.clone())
    } else {
        current_schema.clone()
    };

    let mut objects_error: Option<String> = None;
    let schemas = if info.engine.is_postgres_family() {
        match conn.list_schemas().await {
            Ok(list) => list,
            Err(e) => {
                tracing::warn!(error = %e, "failed to list schemas after connect");
                objects_error = Some(e.user_message().to_string());
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    let mut schema_objects: HashMap<String, Vec<DatabaseObject>> = HashMap::new();
    let mut expanded_schemas: HashSet<String> = HashSet::new();
    let objects = if current_schema.is_empty() {
        Vec::new()
    } else {
        match conn.list_objects(&current_schema).await {
            Ok(objects) => {
                if info.engine.is_postgres_family() {
                    schema_objects.insert(current_schema.clone(), objects.clone());
                    expanded_schemas.insert(current_schema.clone());
                }
                objects
            }
            Err(e) => {
                tracing::warn!(
                    schema = %current_schema,
                    error = %e,
                    "failed to list objects after connect"
                );
                if objects_error.is_none() {
                    objects_error = Some(e.user_message().to_string());
                }
                Vec::new()
            }
        }
    };

    let base_status = match &server_info {
        Some(s) => format!("{} {}", s.engine_name, s.version),
        None => tf(Msg::ConnectedTo, &[("target", info.display_host())]),
    };
    let status = match objects_error {
        Some(err) => format!("{base_status} — {err}"),
        None => base_status,
    };

    let ddl_catalog = load_ddl_catalog(&raw_conn, info.engine).await;

    Ok(ConnectedBundle {
        conn,
        raw_conn,
        server_info,
        databases,
        current_db,
        current_schema,
        query_schema,
        schemas,
        schema_objects,
        expanded_schemas,
        objects,
        ddl_catalog,
        status,
    })
}

/// Silently fetch all `(table -> columns)` for autocomplete without cluttering the SQL Console.
///
/// `namespace` is the object schema: a MySQL database, a PostgreSQL schema, or
/// SQLite `main`.

pub async fn test_connection(info: &ConnectionInfo) -> AceResult<String> {
    let (conn, tunnel) = open_raw_connection(info).await?;
    let ping_res = conn.ping().await;
    let ver = conn
        .server_info()
        .await
        .ok()
        .map(|s| format!("{} {}", s.engine_name, s.version));
    let _ = conn.close().await;
    if let Some(t) = tunnel {
        let _ = t.close().await;
    }
    ping_res?;
    Ok(ver.unwrap_or_else(|| t_str(Msg::ConnectionSucceeded).to_string()))
}

