//! Sync workspace types and per-tab state.

use crate::gui::ddl_form::SelectOption;
use crate::gui::runtime::{open_raw_connection, tokio_rt, LoggedConnection};
use crate::gui::state::WorkspaceSession;
use crate::gui::console::ConsoleLog;
use crate::i18n::{t_str, Msg};
use ace_core::{AceError, AceResult, ConnectionInfo, EngineKind};
use ace_driver::CancelToken;
use ace_sync::{Endpoint, Mode, Plan};
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::{SearchableVec, SelectState};
use gpui_kit::*;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncScope {
    Structure,
    StructureAndData,
    Data,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataPolicy {
    InsertOnly,
    InsertAndUpdate,
}

impl DataPolicy {
    pub(super) fn to_mode(self) -> Mode {
        match self {
            Self::InsertOnly => Mode::Insert,
            Self::InsertAndUpdate => Mode::Merge,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Site {
    pub(super) key: String,
    pub(super) info: ConnectionInfo,
    pub(super) schema: String,
    pub(super) short_name: String,
    pub(super) label: String,
}

impl Site {
    pub(crate) fn connection_for_database(mut info: ConnectionInfo, database: &str) -> ConnectionInfo {
        if !matches!(info.engine, EngineKind::Sqlite | EngineKind::Oracle) && !database.is_empty() {
            info.database = Some(database.to_owned());
        }
        info
    }

    pub(super) fn from_session(s: &WorkspaceSession) -> Self {
        let info = Self::connection_for_database(s.info.clone(), &s.current_db);
        let schema = s.object_schema().to_owned();
        let conn_name = if s.info.name.trim().is_empty() {
            s.info.display_host().to_string()
        } else {
            s.info.name.clone()
        };
        let short_name = if info.engine == EngineKind::Sqlite || s.current_db.is_empty() {
            conn_name.clone()
        } else if info.engine.is_postgres_family() && !schema.is_empty() && schema != "public" {
            format!("{conn_name} / {}.{}", s.current_db, schema)
        } else {
            format!("{conn_name} / {}", s.current_db)
        };
        let label = if info.engine == EngineKind::Sqlite {
            format!("{conn_name} · {}", info.database.as_deref().unwrap_or(""))
        } else {
            format!(
                "{conn_name} · {}:{} / {}{}",
                s.info.host,
                s.info.port,
                s.current_db,
                if info.engine.is_postgres_family() {
                    format!(" / {schema}")
                } else {
                    String::new()
                }
            )
        };
        Self {
            key: format!("tab:{}", s.conn.id()),
            info,
            schema,
            short_name,
            label,
        }
    }

    pub(super) fn from_same_server_db(s: &WorkspaceSession, db: &str) -> Self {
        let info = Self::connection_for_database(s.info.clone(), db);
        let schema = if info.engine.is_postgres_family() {
            if s.current_schema.is_empty() {
                "public".to_string()
            } else {
                s.current_schema.clone()
            }
        } else {
            db.to_string()
        };
        let conn_name = if s.info.name.trim().is_empty() {
            s.info.display_host().to_string()
        } else {
            s.info.name.clone()
        };
        let short_name =
            if info.engine.is_postgres_family() && !schema.is_empty() && schema != "public" {
                format!("{conn_name} / {db}.{schema}")
            } else {
                format!("{conn_name} / {db}")
            };
        let label = format!(
            "{conn_name} · {}:{} / {}{}  ({})",
            s.info.host,
            s.info.port,
            db,
            if info.engine.is_postgres_family() {
                format!(" / {schema}")
            } else {
                String::new()
            },
            t_str(Msg::SyncSameServerTag)
        );
        Self {
            key: format!("srv:{}:{db}:{schema}", s.conn.id()),
            info,
            schema,
            short_name,
            label,
        }
    }

    pub(super) fn from_same_db_schema(s: &WorkspaceSession, schema: &str) -> Self {
        let db = s.current_db.as_str();
        let info = Self::connection_for_database(s.info.clone(), db);
        let conn_name = if s.info.name.trim().is_empty() {
            s.info.display_host().to_string()
        } else {
            s.info.name.clone()
        };
        let short_name = if !schema.is_empty() && schema != "public" {
            format!("{conn_name} / {db}.{schema}")
        } else {
            format!("{conn_name} / {db}")
        };
        let label = format!(
            "{conn_name} · {}:{} / {db} / {schema}  ({})",
            s.info.host,
            s.info.port,
            t_str(Msg::SyncSameServerTag)
        );
        Self {
            key: format!("sch:{}:{db}:{schema}", s.conn.id()),
            info,
            schema: schema.to_string(),
            short_name,
            label,
        }
    }

    pub(super) async fn open(self) -> AceResult<Endpoint> {
        if self.info.engine == EngineKind::Sqlite {
            let path = self.info.database.as_deref().unwrap_or("");
            if !std::path::Path::new(path).is_file() {
                return Err(AceError::msg("Select an existing SQLite file"));
            }
        }
        let (conn, tunnel) = open_raw_connection(&self.info).await?;
        let conn = std::sync::Arc::new(LoggedConnection::new(
            self.info.clone(),
            conn,
            ConsoleLog::new(),
            self.schema.clone(),
            tunnel,
        ));
        Ok(Endpoint {
            connection: conn,
            namespace: self.schema,
        })
    }
}

pub(super) fn same_endpoint(a: &Site, b: &Site) -> bool {
    if a.info.engine != b.info.engine {
        return false;
    }
    if a.info.engine == EngineKind::Sqlite {
        let canon = |p: &Option<String>| {
            p.as_ref()
                .and_then(|s| std::fs::canonicalize(s).ok())
                .or_else(|| p.as_ref().map(std::path::PathBuf::from))
        };
        canon(&a.info.database).is_some_and(|x| Some(x) == canon(&b.info.database))
    } else {
        a.info.host.eq_ignore_ascii_case(&b.info.host)
            && a.info.port == b.info.port
            && a.info.socket_path == b.info.socket_path
            && a.info.database == b.info.database
            && a.info.method == b.info.method
            && a.info.ssh == b.info.ssh
            && a.schema == b.schema
    }
}

pub(super) fn is_system_database(engine: EngineKind, db: &str) -> bool {
    match engine {
        EngineKind::Mysql | EngineKind::MariaDb => matches!(
            db.to_ascii_lowercase().as_str(),
            "information_schema" | "mysql" | "performance_schema" | "sys"
        ),
        e if e.is_postgres_family() => {
            matches!(db.to_ascii_lowercase().as_str(), "template0" | "template1")
        }
        _ => false,
    }
}

#[derive(Clone, Debug)]
pub struct SyncConfirmState {
    pub tab_id: Uuid,
    pub engine_name: String,
    pub source_label: String,
    pub target_label: String,
    pub mode: Mode,
    pub table_count: usize,
    pub ddl_count: usize,
    pub insert_rows: u64,
    pub update_rows: u64,
    pub skipped_count: usize,
}

#[derive(Clone, PartialEq, Eq, Default)]
pub(super) struct EndpointFingerprint {
    pub(super) sources: Vec<(String, String)>,
    pub(super) targets: Vec<(String, String)>,
    pub(super) source_key: String,
    pub(super) target_key: Option<String>,
}

pub struct SyncState {
    pub(super) source: Site,
    pub(super) target: Option<Site>,
    pub(super) sources: Vec<Site>,
    pub(super) targets: Vec<Site>,
    pub(super) source_select: Entity<SelectState<SearchableVec<SelectOption>>>,
    pub(super) target_select: Entity<SelectState<SearchableVec<SelectOption>>>,
    pub(super) endpoint_fingerprint: EndpointFingerprint,

    pub(super) scope: SyncScope,
    pub(super) data_policy: DataPolicy,
    /// When set, each table is one write transaction and rolls back as a whole on error; otherwise commits per batch.
    pub(super) use_transaction: bool,
    pub(super) tables: Vec<(String, bool)>,
    pub(super) loading_tables: bool,
    pub(crate) table_filter: Entity<InputState>,
    pub(super) only_diffs: bool,
    pub(super) active_table: Option<String>,

    pub(super) plan: Option<Plan>,
    pub(super) status: String,
    pub(super) status_is_error: bool,
    pub(super) running: Option<CancelToken>,
    pub(super) running_apply: bool,
    pub(super) _subscriptions: Vec<Subscription>,
}

pub(super) fn is_system_schema(schema: &str) -> bool {
    let lower = schema.to_ascii_lowercase();
    matches!(lower.as_str(), "pg_catalog" | "information_schema")
        || lower.starts_with("pg_toast")
        || lower.starts_with("pg_temp")
}

pub(super) fn close_plan_in_background(plan: Option<Plan>) {
    if let Some(plan) = plan {
        let pair = plan.into_pair();
        tokio_rt().spawn(async move {
            pair.close().await;
        });
    }
}

impl Drop for SyncState {
    fn drop(&mut self) {
        if let Some(c) = &self.running {
            c.cancel();
        }
        close_plan_in_background(self.plan.take());
    }
}

impl SyncState {
    pub fn tab_title(&self) -> String {
        let prefix = t_str(Msg::SyncShortTitle);
        if let Some(target) = &self.target {
            format!(
                "{prefix} · {} → {}",
                self.source.short_name, target.short_name
            )
        } else {
            format!("{prefix} · {}", self.source.short_name)
        }
    }

    pub(super) fn reset_plan(&mut self) {
        close_plan_in_background(self.plan.take());
        self.status.clear();
        self.status_is_error = false;
        self.active_table = None;
    }

    pub(super) fn initial_compare_mode(&self) -> Mode {
        match self.scope {
            SyncScope::Structure | SyncScope::StructureAndData => Mode::Structure,
            SyncScope::Data => self.data_policy.to_mode(),
        }
    }

    pub(super) fn current_display_mode(&self) -> Mode {
        self.plan
            .as_ref()
            .map(Plan::mode)
            .unwrap_or_else(|| self.initial_compare_mode())
    }
}
