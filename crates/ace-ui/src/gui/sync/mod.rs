//! Full-tab Database Sync workspace (schema diff, data comparison, and safe apply).

mod endpoints;
mod engine;
mod messages;
mod render;
mod types;

pub use types::{DataPolicy, SyncConfirmState, SyncScope, SyncState};

#[cfg(test)]
mod tests {
    use super::types::Site;
    use ace_core::{ConnectionInfo, EngineKind};

    #[test]
    fn retargeting_sync_schema_keeps_oracle_service() {
        let info = ConnectionInfo {
            engine: EngineKind::Oracle,
            database: Some("FREEPDB1".into()),
            ..ConnectionInfo::default()
        };
        let connection = Site::connection_for_database(info, "REPORTING");
        assert_eq!(connection.database.as_deref(), Some("FREEPDB1"));
    }
}