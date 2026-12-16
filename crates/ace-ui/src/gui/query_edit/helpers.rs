//! Method group extracted from `root.rs` so `AceApp` stays the GPUI entity.

use crate::gui::root::AceApp;
use ace_driver::query::StatementKind;
use crate::gui::state::{ModalState, NoticeTone, QueryResultOrigin, WorkspaceSession};
use ace_driver::meta::{ObjectKind, TableMeta};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

pub(super) fn explain_statement(source: &str, selected: &str, cursor: usize) -> Option<String> {
    let sql = if selected.trim().is_empty() {
        ace_sql::statement_at_cursor(source, cursor)?
    } else {
        selected.to_owned()
    };
    let statements = ace_sql::split_statements(&sql);
    let [statement] = statements.as_slice() else {
        return None;
    };
    if statement.sql.contains("/*!") || statement.sql.to_ascii_uppercase().contains("/*M!") {
        return None;
    }
    matches!(
        statement.kind,
        StatementKind::Select
            | StatementKind::Insert
            | StatementKind::Update
            | StatementKind::Delete
            | StatementKind::Replace
    )
    .then(|| format!("EXPLAIN {}", statement.sql))
}

fn resolve_query_schema_for_edit(
    uses_schema_browser: bool,
    query_schema: &str,
    origin: Option<&QueryResultOrigin>,
    explicit_from_sql: Option<&str>,
) -> Option<String> {
    if let Some(db) = explicit_from_sql.filter(|s| !s.is_empty()) {
        return Some(db.to_string());
    }
    if let Some(schema) = origin
        .and_then(|o| o.resolved_schema.as_deref())
        .filter(|s| !s.is_empty())
    {
        return Some(schema.to_string());
    }
    if !uses_schema_browser && !query_schema.is_empty() {
        return Some(query_schema.to_string());
    }
    None
}

fn table_meta_matches(meta: &TableMeta, schema: &str, table: &str) -> bool {
    meta.name == table && meta.database == schema
}


impl AceApp {
    pub(crate) fn current_query_source_sql(session: &WorkspaceSession) -> Option<String> {
        session
            .query_result_origins
            .get(session.active_result_idx)
            .map(|o| o.source_sql.clone())
            .or_else(|| {
                session
                    .query_source_sqls
                    .get(session.active_result_idx)
                    .cloned()
            })
            .filter(|s| !s.trim().is_empty())
    }

    pub(crate) fn current_query_origin(session: &WorkspaceSession) -> Option<&QueryResultOrigin> {
        session.query_result_origins.get(session.active_result_idx)
    }

    /// Resolve the real schema/database that served the active query result.
    /// Never falls back to `session.current_schema` (the sidebar selection) on PostgreSQL/Kingbase.
    pub(crate) fn resolved_query_result_schema(
        session: &WorkspaceSession,
        explicit_from_sql: Option<&str>,
    ) -> Option<String> {
        resolve_query_schema_for_edit(
            session.uses_schema_browser(),
            &session.query_schema,
            Self::current_query_origin(session),
            explicit_from_sql,
        )
    }

    pub(crate) fn query_edit_table_meta<'a>(
        session: &'a WorkspaceSession,
        database: &str,
        table: &str,
    ) -> Option<&'a TableMeta> {
        if let Some(meta) = session.query_edit_meta.as_ref() {
            if table_meta_matches(meta, database, table) {
                return Some(meta);
            }
        }
        if session.selected_table.as_deref() == Some(table)
            && session.object_schema() == database
        {
            if let Some(meta) = session.table_meta.as_ref() {
                if table_meta_matches(meta, database, table) {
                    return Some(meta);
                }
            }
        }
        None
    }

    pub(crate) fn object_is_view(session: &WorkspaceSession, schema: &str, table: &str) -> bool {
        session.objects_in_schema(schema).iter().any(|o| {
            o.name == table && matches!(o.kind, ObjectKind::View | ObjectKind::MaterializedView)
        })
    }

    pub(crate) fn focus_input(
        entity: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        entity.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
    }

    pub(crate) fn show_query_edit_notice(
        &mut self,
        title: &str,
        message: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.active_tab_mut().session.as_mut() {
            s.status = message.clone();
        }
        self.modal = Some(ModalState::Notice {
            title: title.into(),
            message,
            tone: NoticeTone::Info,
        });
        cx.notify();
    }
}

#[cfg(test)]
mod explain_tests {
    use super::explain_statement;

    #[test]
    fn explains_only_the_selected_or_current_statement() {
        let sql = "SELECT ';'; SELECT 2; DELETE FROM accounts;";
        assert_eq!(
            explain_statement(sql, "", 14).as_deref(),
            Some("EXPLAIN SELECT 2")
        );
        assert_eq!(
            explain_statement(sql, "SELECT ';';", 14).as_deref(),
            Some("EXPLAIN SELECT ';'")
        );
        assert!(explain_statement(sql, sql, 14).is_none());
        assert!(explain_statement("ANALYZE accounts", "", 0).is_none());
        assert!(explain_statement("EXPLAIN ANALYZE SELECT 1", "", 0).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve_query_schema_for_edit, table_meta_matches};
    use crate::gui::state::QueryResultOrigin;
    use ace_driver::meta::TableMeta;

    fn meta(schema: &str, table: &str) -> TableMeta {
        TableMeta {
            name: table.into(),
            database: schema.into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: Vec::new(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            create_sql: None,
        }
    }

    #[test]
    fn postgres_unqualified_query_uses_execution_origin_and_refuses_unknown() {
        let resolved_origin = QueryResultOrigin {
            source_sql: "SELECT * FROM users".into(),
            resolved_schema: Some("public".into()),
            resolved_is_view: Some(false),
        };
        assert_eq!(
            resolve_query_schema_for_edit(true, "business", Some(&resolved_origin), None),
            Some("public".into())
        );

        let unknown_origin = QueryResultOrigin {
            source_sql: "SELECT * FROM users".into(),
            resolved_schema: None,
            resolved_is_view: None,
        };
        // Even if query_schema or sidebar schema is set, unknown origin must refuse edit.
        assert_eq!(
            resolve_query_schema_for_edit(true, "public", Some(&unknown_origin), None),
            None
        );

        // Explicit schema in SQL always wins.
        assert_eq!(
            resolve_query_schema_for_edit(
                true,
                "public",
                Some(&unknown_origin),
                Some("business")
            ),
            Some("business".into())
        );
    }

    #[test]
    fn table_meta_matching_requires_both_schema_and_table_name() {
        let public_users = meta("public", "users");
        assert!(table_meta_matches(&public_users, "public", "users"));
        assert!(!table_meta_matches(&public_users, "business", "users"));
        assert!(!table_meta_matches(&public_users, "", "users"));
    }
}
