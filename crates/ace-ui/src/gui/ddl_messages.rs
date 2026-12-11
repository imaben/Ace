//! User-facing messages for dialect-aware DDL errors.

use crate::i18n::{t_str, Msg};
use ace_sql::{DdlError, UnsupportedDdl};

/// Strip driver noise like `query failed: execute:` so the modal shows the
/// server reason (e.g. `permission denied to create database`).
pub fn format_query_error(err: &str) -> String {
    let mut s = err.trim();
    for prefix in [
        "query failed: ",
        "connection failed: ",
        "execute: ",
        "query: ",
        "list objects: ",
        "table columns: ",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
        }
    }
    s.to_string()
}

pub fn ddl_error_message(err: &DdlError) -> String {
    match err {
        DdlError::SqliteAlterUnsupported => t_str(Msg::SqliteCannotModifyColumn).to_string(),
        DdlError::Unsupported { operation, .. } => unsupported_ddl_message(*operation),
        other => other.to_string(),
    }
}

fn unsupported_ddl_message(operation: UnsupportedDdl) -> String {
    let msg = match operation {
        UnsupportedDdl::CreateDatabase => Msg::SqliteCannotCreateDatabase,
        UnsupportedDdl::DropDatabase => Msg::SqliteCannotDropDatabase,
        UnsupportedDdl::AddForeignKey => Msg::SqliteCannotAddForeignKey,
        UnsupportedDdl::DropForeignKey => Msg::SqliteCannotDropForeignKey,
        UnsupportedDdl::TableComment => Msg::SqliteCannotAlterTableComment,
        UnsupportedDdl::DropPrimaryKey => Msg::SqliteCannotDropPrimaryKey,
    };
    t_str(msg).to_string()
}

#[cfg(test)]
mod tests {
    use ace_core::EngineKind;
    use ace_sql::{DdlError, UnsupportedDdl};

    use super::*;

    #[test]
    fn strips_driver_prefixes_from_query_errors() {
        assert_eq!(
            format_query_error("query failed: execute: permission denied to create database"),
            "permission denied to create database"
        );
        assert_eq!(
            format_query_error("permission denied to create database"),
            "permission denied to create database"
        );
    }

    #[test]
    fn maps_sqlite_unsupported_operations() {
        assert_eq!(
            ddl_error_message(&DdlError::SqliteAlterUnsupported),
            t_str(Msg::SqliteCannotModifyColumn)
        );
        assert_eq!(
            ddl_error_message(&DdlError::Unsupported {
                engine: EngineKind::Sqlite,
                operation: UnsupportedDdl::CreateDatabase,
            }),
            t_str(Msg::SqliteCannotCreateDatabase)
        );
        assert_eq!(
            ddl_error_message(&DdlError::Unsupported {
                engine: EngineKind::Sqlite,
                operation: UnsupportedDdl::DropPrimaryKey,
            }),
            t_str(Msg::SqliteCannotDropPrimaryKey)
        );
        assert_eq!(ddl_error_message(&DdlError::EmptyName), "name is required");
    }
}
