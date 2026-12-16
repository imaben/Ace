//! Object identity and action permissions.

use ace_core::EngineKind;
use ace_driver::meta::ObjectKind;

/// Canonical identity of a database object across multi-schema engines.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ObjectRef {
    pub database: String,
    pub schema: String,
    pub name: String,
    pub kind: ObjectKind,
}

/// Capabilities gated by `ObjectKind` so UI controls and execution paths share one rule set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectAction {
    BrowseData,
    EditData,
    Truncate,
    EditStructure,
    Rename,
    Duplicate,
    Sync,
    Export,
    Drop,
}

/// Central permission matrix for database objects. Unknown kinds are rejected everywhere.
pub fn object_allows(
    engine: EngineKind,
    kind: Option<ObjectKind>,
    action: ObjectAction,
) -> bool {
    match kind {
        Some(ObjectKind::Table) => true,
        Some(ObjectKind::View) => match action {
            ObjectAction::BrowseData | ObjectAction::Export | ObjectAction::Drop => true,
            ObjectAction::Rename => engine != EngineKind::Sqlite,
            _ => false,
        },
        Some(ObjectKind::MaterializedView) => match action {
            ObjectAction::BrowseData | ObjectAction::Export | ObjectAction::Drop => true,
            ObjectAction::Rename => engine.is_postgres_family(),
            _ => false,
        },
        Some(
            ObjectKind::Function
            | ObjectKind::Procedure
            | ObjectKind::Trigger
            | ObjectKind::Event,
        )
        | None => false,
    }
}

/// Pure helper for [`WorkspaceSession::is_sidebar_row_selected`] so ambiguous
/// selection rules can be unit-tested without constructing GPUI entities.
pub(crate) fn sidebar_row_matches_selection(
    selected_schema: &str,
    selected_table: Option<&str>,
    selected_kind: Option<ObjectKind>,
    inferred_kind: Option<ObjectKind>,
    row_schema: &str,
    row_name: &str,
    row_kind: ObjectKind,
) -> bool {
    if selected_table != Some(row_name) || selected_schema != row_schema {
        return false;
    }
    match selected_kind.or(inferred_kind) {
        Some(selected) => selected == row_kind,
        None => false,
    }
}
#[cfg(test)]
mod tests {
    use super::{object_allows, sidebar_row_matches_selection, ObjectAction};
    use ace_core::EngineKind;
    use ace_driver::meta::ObjectKind;

    #[test]
    fn object_permission_matrix_enforces_kind_boundaries() {
        let all_engines = [
            EngineKind::Mysql,
            EngineKind::MariaDb,
            EngineKind::Postgres,
            EngineKind::Kingbase,
            EngineKind::Sqlite,
        ];
        let all_actions = [
            ObjectAction::BrowseData,
            ObjectAction::EditData,
            ObjectAction::Truncate,
            ObjectAction::EditStructure,
            ObjectAction::Rename,
            ObjectAction::Duplicate,
            ObjectAction::Sync,
            ObjectAction::Export,
            ObjectAction::Drop,
        ];

        // Table allows everything across all engines
        for engine in all_engines {
            for action in all_actions {
                assert!(
                    object_allows(engine, Some(ObjectKind::Table), action),
                    "{engine:?} {action:?}"
                );
            }
        }

        // Views allow browse, export, drop on all engines, and rename on non-SQLite engines
        for engine in all_engines {
            assert!(object_allows(engine, Some(ObjectKind::View), ObjectAction::BrowseData));
            assert!(object_allows(engine, Some(ObjectKind::View), ObjectAction::Export));
            assert!(object_allows(engine, Some(ObjectKind::View), ObjectAction::Drop));
            assert_eq!(
                object_allows(engine, Some(ObjectKind::View), ObjectAction::Rename),
                engine != EngineKind::Sqlite,
                "{engine:?}"
            );
            assert!(!object_allows(engine, Some(ObjectKind::View), ObjectAction::EditData));
            assert!(!object_allows(engine, Some(ObjectKind::View), ObjectAction::Truncate));
            assert!(!object_allows(engine, Some(ObjectKind::View), ObjectAction::EditStructure));
            assert!(!object_allows(engine, Some(ObjectKind::View), ObjectAction::Duplicate));
            assert!(!object_allows(engine, Some(ObjectKind::View), ObjectAction::Sync));
        }

        // Materialized views allow rename on Postgres/Kingbase only
        for engine in all_engines {
            assert!(object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::BrowseData
            ));
            assert!(object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::Export
            ));
            assert!(object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::Drop
            ));
            assert_eq!(
                object_allows(
                    engine,
                    Some(ObjectKind::MaterializedView),
                    ObjectAction::Rename
                ),
                engine.is_postgres_family(),
                "{engine:?}"
            );
            assert!(!object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::EditData
            ));
            assert!(!object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::Truncate
            ));
            assert!(!object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::EditStructure
            ));
            assert!(!object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::Duplicate
            ));
            assert!(!object_allows(
                engine,
                Some(ObjectKind::MaterializedView),
                ObjectAction::Sync
            ));
        }

        // Routines and unknown kinds reject every action (no fallback to DROP TABLE)
        for engine in all_engines {
            for kind in [
                Some(ObjectKind::Function),
                Some(ObjectKind::Procedure),
                Some(ObjectKind::Trigger),
                Some(ObjectKind::Event),
                None,
            ] {
                for action in all_actions {
                    assert!(
                        !object_allows(engine, kind, action),
                        "expected {engine:?} {kind:?} to reject {action:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn sidebar_selection_does_not_highlight_ambiguous_unknown_kind() {
        // Explicit kind matches only that kind
        assert!(sidebar_row_matches_selection(
            "public",
            Some("sys_stat_statements"),
            Some(ObjectKind::Function),
            None,
            "public",
            "sys_stat_statements",
            ObjectKind::Function,
        ));
        assert!(!sidebar_row_matches_selection(
            "public",
            Some("sys_stat_statements"),
            Some(ObjectKind::Function),
            None,
            "public",
            "sys_stat_statements",
            ObjectKind::View,
        ));

        // Unknown kind with ambiguous inference (None) must NOT match any row
        assert!(!sidebar_row_matches_selection(
            "public",
            Some("sys_stat_statements"),
            None,
            None,
            "public",
            "sys_stat_statements",
            ObjectKind::View,
        ));
        assert!(!sidebar_row_matches_selection(
            "public",
            Some("sys_stat_statements"),
            None,
            None,
            "public",
            "sys_stat_statements",
            ObjectKind::Function,
        ));

        // Unknown kind with unambiguous inference highlights only the inferred kind
        assert!(sidebar_row_matches_selection(
            "public",
            Some("users"),
            None,
            Some(ObjectKind::Table),
            "public",
            "users",
            ObjectKind::Table,
        ));
        assert!(!sidebar_row_matches_selection(
            "public",
            Some("users"),
            None,
            Some(ObjectKind::Table),
            "public",
            "users",
            ObjectKind::View,
        ));
    }
}