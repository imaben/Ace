//! Session connection that reopens a dropped server link on the next operation.

use super::connection::open_raw_connection;
use ace_core::{AceError, AceResult, ConnectionInfo, EngineKind, Value};
use ace_driver::connection::BatchWriter;
use ace_driver::dialect::Dialect;
use ace_driver::meta::{
    DatabaseObject, ForeignKeyMeta, IndexMeta, ProcessInfo, ServerInfo, TableMeta, TriggerMeta,
    UserPrivilege,
};
use ace_driver::query::{CancelToken, QueryOptions};
use ace_driver::result::{QueryResult, StreamingQueryResult};
use ace_driver::Connection;
use ace_net::SshTunnel;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex as TokioMutex;
use uuid::Uuid;

/// Live database session used by both the logged UI connection and unlogged catalog lookups.
///
/// Idle timeouts and network drops surface as a failed call. If `ping` also fails, this
/// wrapper opens a new driver connection (including SSH / AWS token setup), restores the
/// current database or Oracle schema, and retries the failed call once.
pub struct LiveSession {
    id: Uuid,
    info: ConnectionInfo,
    inner: RwLock<Arc<dyn Connection>>,
    tunnel: TokioMutex<Option<SshTunnel>>,
    namespace: RwLock<String>,
    reconnect: TokioMutex<()>,
    closed: AtomicBool,
    /// Keeps driver connections alive while a batch writer still borrows them.
    keepalive: TokioMutex<Vec<Arc<dyn Connection>>>,
}

impl LiveSession {
    pub fn new(
        info: ConnectionInfo,
        inner: Arc<dyn Connection>,
        tunnel: Option<SshTunnel>,
        namespace: String,
    ) -> Self {
        Self {
            id: inner.id(),
            info,
            inner: RwLock::new(inner),
            tunnel: TokioMutex::new(tunnel),
            namespace: RwLock::new(namespace),
            reconnect: TokioMutex::new(()),
            closed: AtomicBool::new(false),
            keepalive: TokioMutex::new(Vec::new()),
        }
    }

    pub fn set_namespace(&self, name: &str) {
        *self.namespace.write() = name.to_string();
    }

    fn snapshot(&self) -> Arc<dyn Connection> {
        self.inner.read().clone()
    }

    async fn run<T, F, Fut>(&self, op: F) -> AceResult<T>
    where
        F: Fn(Arc<dyn Connection>) -> Fut,
        Fut: std::future::Future<Output = AceResult<T>>,
    {
        if self.closed.load(Ordering::SeqCst) {
            return Err(AceError::Connection("connection is closed".into()));
        }
        let inner = self.snapshot();
        match op(inner.clone()).await {
            Ok(value) => Ok(value),
            Err(AceError::Cancelled) => Err(AceError::Cancelled),
            Err(err) => {
                if inner.ping().await.is_ok() {
                    return Err(err);
                }
                self.reconnect_from(inner.id()).await?;
                op(self.snapshot()).await
            }
        }
    }

    async fn reconnect_from(&self, failed_id: Uuid) -> AceResult<()> {
        let _gate = self.reconnect.lock().await;
        if self.closed.load(Ordering::SeqCst) {
            return Err(AceError::Connection("connection is closed".into()));
        }
        if self.snapshot().id() != failed_id {
            return Ok(());
        }

        let old = self.snapshot();
        let _ = old.close().await;
        if let Some(tunnel) = self.tunnel.lock().await.take() {
            let _ = tunnel.close().await;
        }

        let mut info = self.info.clone();
        let namespace = self.namespace.read().clone();
        if !matches!(info.engine, EngineKind::Oracle) && !namespace.trim().is_empty() {
            info.database = Some(namespace.clone());
        }

        let (inner, tunnel) = open_raw_connection(&info).await?;
        if info.engine == EngineKind::Oracle && !namespace.trim().is_empty() {
            if let Err(error) = inner.use_database(&namespace).await {
                let _ = inner.close().await;
                if let Some(tunnel) = tunnel {
                    let _ = tunnel.close().await;
                }
                return Err(error);
            }
        } else if !matches!(
            info.engine,
            EngineKind::Sqlite | EngineKind::Oracle
        ) && !info.engine.is_postgres_family()
            && !namespace.trim().is_empty()
        {
            let _ = inner.use_database(&namespace).await;
        }

        *self.inner.write() = inner;
        *self.tunnel.lock().await = tunnel;
        tracing::info!(engine = ?self.info.engine, "reconnected dropped database session");
        Ok(())
    }
}

#[async_trait::async_trait]
impl Connection for LiveSession {
    fn id(&self) -> Uuid {
        self.id
    }

    fn info(&self) -> &ConnectionInfo {
        &self.info
    }

    fn dialect(&self) -> Arc<dyn Dialect> {
        self.snapshot().dialect()
    }

    fn capabilities(&self) -> ace_driver::Capabilities {
        self.snapshot().capabilities()
    }

    async fn ping(&self) -> AceResult<()> {
        self.run(|inner| async move { inner.ping().await }).await
    }

    async fn close(&self) -> AceResult<()> {
        self.closed.store(true, Ordering::SeqCst);
        let inner = self.snapshot();
        let res = inner.close().await;
        if let Some(tunnel) = self.tunnel.lock().await.take() {
            let _ = tunnel.close().await;
        }
        self.keepalive.lock().await.clear();
        res
    }

    async fn server_info(&self) -> AceResult<ServerInfo> {
        self.run(|inner| async move { inner.server_info().await })
            .await
    }

    async fn list_databases(&self) -> AceResult<Vec<String>> {
        self.run(|inner| async move { inner.list_databases().await })
            .await
    }

    async fn use_database(&self, name: &str) -> AceResult<()> {
        let name = name.to_string();
        let result = self
            .run({
                let name = name.clone();
                move |inner| {
                    let name = name.clone();
                    async move { inner.use_database(&name).await }
                }
            })
            .await;
        if result.is_ok() {
            self.set_namespace(&name);
        }
        result
    }

    async fn current_database(&self) -> AceResult<Option<String>> {
        self.run(|inner| async move { inner.current_database().await })
            .await
    }

    async fn list_schemas(&self) -> AceResult<Vec<String>> {
        self.run(|inner| async move { inner.list_schemas().await })
            .await
    }

    async fn list_objects(&self, database: &str) -> AceResult<Vec<DatabaseObject>> {
        let database = database.to_string();
        self.run(move |inner| {
            let database = database.clone();
            async move { inner.list_objects(&database).await }
        })
        .await
    }

    async fn search_objects(&self, query: &str) -> AceResult<Vec<(String, DatabaseObject)>> {
        let query = query.to_string();
        self.run(move |inner| {
            let query = query.clone();
            async move { inner.search_objects(&query).await }
        })
        .await
    }

    async fn table_meta(&self, database: &str, table: &str) -> AceResult<TableMeta> {
        let database = database.to_string();
        let table = table.to_string();
        self.run(move |inner| {
            let database = database.clone();
            let table = table.clone();
            async move { inner.table_meta(&database, &table).await }
        })
        .await
    }

    async fn list_indexes(&self, database: &str, table: &str) -> AceResult<Vec<IndexMeta>> {
        let database = database.to_string();
        let table = table.to_string();
        self.run(move |inner| {
            let database = database.clone();
            let table = table.clone();
            async move { inner.list_indexes(&database, &table).await }
        })
        .await
    }

    async fn list_foreign_keys(
        &self,
        database: &str,
        table: &str,
    ) -> AceResult<Vec<ForeignKeyMeta>> {
        let database = database.to_string();
        let table = table.to_string();
        self.run(move |inner| {
            let database = database.clone();
            let table = table.clone();
            async move { inner.list_foreign_keys(&database, &table).await }
        })
        .await
    }

    async fn list_triggers(&self, database: &str, table: &str) -> AceResult<Vec<TriggerMeta>> {
        let database = database.to_string();
        let table = table.to_string();
        self.run(move |inner| {
            let database = database.clone();
            let table = table.clone();
            async move { inner.list_triggers(&database, &table).await }
        })
        .await
    }

    async fn execute(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        let sql = sql.to_string();
        self.run(move |inner| {
            let sql = sql.clone();
            let options = options.clone();
            let cancel = cancel.clone();
            async move { inner.execute(&sql, options, cancel).await }
        })
        .await
    }

    async fn execute_single(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        let sql = sql.to_string();
        self.run(move |inner| {
            let sql = sql.clone();
            let options = options.clone();
            let cancel = cancel.clone();
            async move { inner.execute_single(&sql, options, cancel).await }
        })
        .await
    }

    async fn execute_bound(
        &self,
        sql: &str,
        params: &[Value],
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        let sql = sql.to_string();
        let params = params.to_vec();
        self.run(move |inner| {
            let sql = sql.clone();
            let params = params.clone();
            let options = options.clone();
            let cancel = cancel.clone();
            async move { inner.execute_bound(&sql, &params, options, cancel).await }
        })
        .await
    }

    async fn begin_batch_writer(&self) -> AceResult<Box<dyn BatchWriter + '_>> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(AceError::Connection("connection is closed".into()));
        }
        let mut inner = self.snapshot();
        if inner.ping().await.is_err() {
            self.reconnect_from(inner.id()).await?;
            inner = self.snapshot();
        }
        self.keepalive.lock().await.push(inner.clone());
        // The writer borrows the driver connection inside `inner`. LiveSession keeps that
        // Arc alive in `keepalive` until close, so extending the borrow to `&self` is sound
        // as long as this session is not dropped while the writer is still in use.
        let writer = inner.begin_batch_writer().await?;
        Ok(unsafe {
            std::mem::transmute::<Box<dyn BatchWriter + '_>, Box<dyn BatchWriter + '_>>(writer)
        })
    }

    async fn execute_ddl_transaction(&self, statements: &[String]) -> AceResult<()> {
        let statements = statements.to_vec();
        self.run(move |inner| {
            let statements = statements.clone();
            async move { inner.execute_ddl_transaction(&statements).await }
        })
        .await
    }

    async fn stream_query(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<StreamingQueryResult> {
        let sql = sql.to_string();
        self.run(move |inner| {
            let sql = sql.clone();
            let options = options.clone();
            let cancel = cancel.clone();
            async move { inner.stream_query(&sql, options, cancel).await }
        })
        .await
    }

    async fn process_list(&self) -> AceResult<Vec<ProcessInfo>> {
        self.run(|inner| async move { inner.process_list().await })
            .await
    }

    async fn kill_query(&self, process_id: u64) -> AceResult<()> {
        self.run(move |inner| async move { inner.kill_query(process_id).await })
            .await
    }

    async fn kill_connection(&self, process_id: u64) -> AceResult<()> {
        self.run(move |inner| async move { inner.kill_connection(process_id).await })
            .await
    }

    async fn server_variables(&self) -> AceResult<HashMap<String, String>> {
        self.run(|inner| async move { inner.server_variables().await })
            .await
    }

    async fn list_users(&self) -> AceResult<Vec<UserPrivilege>> {
        self.run(|inner| async move { inner.list_users().await }).await
    }

    async fn thread_id(&self) -> AceResult<Option<u64>> {
        self.run(|inner| async move { inner.thread_id().await }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ace_core::ConnectionInfo;
    use ace_driver::query::CancelToken;
    use std::sync::atomic::AtomicUsize;

    struct FlakyConn {
        id: Uuid,
        info: ConnectionInfo,
        dialect: Arc<dyn Dialect>,
        alive: AtomicBool,
        executes: AtomicUsize,
    }

    impl FlakyConn {
        fn new(alive: bool) -> Self {
            Self {
                id: Uuid::new_v4(),
                info: ConnectionInfo {
                    engine: EngineKind::Sqlite,
                    database: Some(":memory:".into()),
                    ..Default::default()
                },
                dialect: Arc::new(ace_driver::dialect::SqliteDialect),
                alive: AtomicBool::new(alive),
                executes: AtomicUsize::new(0),
            }
        }
    }

    #[async_trait::async_trait]
    impl Connection for FlakyConn {
        fn id(&self) -> Uuid {
            self.id
        }
        fn info(&self) -> &ConnectionInfo {
            &self.info
        }
        fn dialect(&self) -> Arc<dyn Dialect> {
            self.dialect.clone()
        }
        async fn ping(&self) -> AceResult<()> {
            if self.alive.load(Ordering::SeqCst) {
                Ok(())
            } else {
                Err(AceError::Connection("server closed the connection".into()))
            }
        }
        async fn close(&self) -> AceResult<()> {
            self.alive.store(false, Ordering::SeqCst);
            Ok(())
        }
        async fn server_info(&self) -> AceResult<ServerInfo> {
            Err(AceError::NotSupported("server_info".into()))
        }
        async fn list_databases(&self) -> AceResult<Vec<String>> {
            Ok(vec!["main".into()])
        }
        async fn use_database(&self, _name: &str) -> AceResult<()> {
            Ok(())
        }
        async fn current_database(&self) -> AceResult<Option<String>> {
            Ok(Some("main".into()))
        }
        async fn list_objects(&self, _database: &str) -> AceResult<Vec<DatabaseObject>> {
            Ok(Vec::new())
        }
        async fn table_meta(&self, _database: &str, _table: &str) -> AceResult<TableMeta> {
            Err(AceError::NotSupported("table_meta".into()))
        }
        async fn list_indexes(&self, _database: &str, _table: &str) -> AceResult<Vec<IndexMeta>> {
            Ok(Vec::new())
        }
        async fn list_foreign_keys(
            &self,
            _database: &str,
            _table: &str,
        ) -> AceResult<Vec<ForeignKeyMeta>> {
            Ok(Vec::new())
        }
        async fn list_triggers(
            &self,
            _database: &str,
            _table: &str,
        ) -> AceResult<Vec<TriggerMeta>> {
            Ok(Vec::new())
        }
        async fn execute(
            &self,
            sql: &str,
            _options: QueryOptions,
            _cancel: CancelToken,
        ) -> AceResult<QueryResult> {
            self.executes.fetch_add(1, Ordering::SeqCst);
            if !self.alive.load(Ordering::SeqCst) {
                return Err(AceError::Query("server closed the connection".into()));
            }
            let conn = ace_sqlite::SqliteConnection::connect(&self.info).await?;
            conn.execute(sql, QueryOptions::default(), CancelToken::new())
                .await
        }
        async fn process_list(&self) -> AceResult<Vec<ProcessInfo>> {
            Ok(Vec::new())
        }
        async fn kill_query(&self, _process_id: u64) -> AceResult<()> {
            Ok(())
        }
        async fn kill_connection(&self, _process_id: u64) -> AceResult<()> {
            Ok(())
        }
        async fn server_variables(&self) -> AceResult<HashMap<String, String>> {
            Ok(HashMap::new())
        }
        async fn list_users(&self) -> AceResult<Vec<UserPrivilege>> {
            Ok(Vec::new())
        }
        async fn stream_query(
            &self,
            sql: &str,
            options: QueryOptions,
            cancel: CancelToken,
        ) -> AceResult<StreamingQueryResult> {
            let conn = ace_sqlite::SqliteConnection::connect(&self.info).await?;
            conn.stream_query(sql, options, cancel).await
        }
    }

    #[tokio::test]
    async fn dropped_connection_is_reopened_and_query_retried() {
        let info = ConnectionInfo {
            engine: EngineKind::Sqlite,
            database: Some(":memory:".into()),
            ..Default::default()
        };
        let dead = Arc::new(FlakyConn::new(false));
        let live = LiveSession::new(info, dead, None, "main".into());
        let result = live
            .execute("SELECT 1", QueryOptions::default(), CancelToken::new())
            .await
            .expect("reconnect should retry the query");
        assert_eq!(result.rows.len(), 1);
        assert_ne!(live.snapshot().id(), live.id);
    }
}
