//! Runtime fragment.

use crate::gui::data_grid::GridCell;
use crate::gui::state::QueryResultOrigin;
use ace_core::{
    AceResult, EngineKind,
};
use ace_driver::query::{CancelToken, QueryOptions};
use ace_driver::result::QueryResult;
use ace_driver::Connection;
use std::sync::Arc;


fn pg_sql_string_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub(super) fn pg_quoted_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

/// Resolve the real table schema and relation kind for a custom query result using the
/// same underlying connection that executed the query.
///
/// For PostgreSQL / KingbaseES, clicking a sidebar object changes `session.current_schema`
/// without changing the connection's `search_path`. For unqualified table references
/// (`SELECT * FROM users`), this queries `pg_catalog.to_regclass` on `raw_conn` so we get
/// the exact schema that PostgreSQL resolved at execution time; if it cannot be determined,
/// `resolved_schema` is `None` and result-grid editing/deleting is disabled.
pub async fn resolve_query_result_origin(
    raw_conn: &Arc<dyn Connection>,
    engine: EngineKind,
    query_schema: &str,
    source_sql: String,
    result: &QueryResult,
) -> QueryResultOrigin {
    let mut explicit_db = result
        .columns
        .iter()
        .find_map(|c| c.database.as_deref().filter(|s| !s.is_empty()))
        .map(|s| s.to_string());

    let parsed = ace_sql::updatable_select_table(&source_sql).ok();
    if explicit_db.is_none() {
        explicit_db = parsed
            .as_ref()
            .and_then(|t| t.database.as_deref().filter(|s| !s.is_empty()))
            .map(|s| s.to_string());
    }

    if !engine.is_postgres_family() {
        let resolved_schema = explicit_db.or_else(|| {
            if query_schema.is_empty() {
                None
            } else {
                Some(query_schema.to_string())
            }
        });
        return QueryResultOrigin {
            source_sql,
            resolved_schema,
            resolved_is_view: None,
        };
    }

    let table_name = result
        .columns
        .iter()
        .find_map(|c| c.table.as_deref().filter(|s| !s.is_empty()))
        .map(|s| s.to_string())
        .or_else(|| parsed.as_ref().map(|t| t.table.clone()));

    let Some(table) = table_name else {
        return QueryResultOrigin {
            source_sql,
            resolved_schema: explicit_db,
            resolved_is_view: None,
        };
    };

    if let Some(schema) = explicit_db {
        // Explicit `schema.table`: verify relation kind if possible so views are rejected reliably.
        let sql = format!(
            "SELECT c.relkind::text \
             FROM pg_catalog.pg_class c \
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = {} AND c.relname IN ({}, {}) \
             LIMIT 1",
            pg_sql_string_literal(&schema),
            pg_sql_string_literal(&table),
            pg_sql_string_literal(&table.to_lowercase()),
        );
        let resolved_is_view = raw_conn
            .execute(&sql, QueryOptions::default(), CancelToken::new())
            .await
            .ok()
            .and_then(|r| r.rows.first().and_then(|row| row.first()).cloned())
            .and_then(|v| match v {
                ace_core::Value::String(s) => Some(matches!(s.as_str(), "v" | "m")),
                _ => None,
            });
        return QueryResultOrigin {
            source_sql,
            resolved_schema: Some(schema),
            resolved_is_view,
        };
    }

    // Unqualified table on Postgres/Kingbase: resolve via the connection's live search_path.
    let exact = pg_sql_string_literal(&pg_quoted_ident(&table));
    let folded = pg_sql_string_literal(&pg_quoted_ident(&table.to_lowercase()));
    let sql = format!(
        "SELECT n.nspname::text, c.relkind::text \
         FROM pg_catalog.pg_class c \
         JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
         WHERE c.oid = COALESCE(pg_catalog.to_regclass({exact}), pg_catalog.to_regclass({folded})) \
         LIMIT 1"
    );
    match raw_conn
        .execute(&sql, QueryOptions::default(), CancelToken::new())
        .await
    {
        Ok(res) => {
            if let Some(row) = res.rows.first() {
                let schema = match row.first() {
                    Some(ace_core::Value::String(s)) if !s.is_empty() => Some(s.clone()),
                    _ => None,
                };
                let is_view = match row.get(1) {
                    Some(ace_core::Value::String(k)) => Some(matches!(k.as_str(), "v" | "m")),
                    _ => None,
                };
                return QueryResultOrigin {
                    source_sql,
                    resolved_schema: schema,
                    resolved_is_view: is_view,
                };
            }
            QueryResultOrigin {
                source_sql,
                resolved_schema: None,
                resolved_is_view: None,
            }
        }
        Err(_) => QueryResultOrigin {
            source_sql,
            resolved_schema: None,
            resolved_is_view: None,
        },
    }
}


pub struct MultiQueryOutput {
    pub results: Vec<QueryResult>,
    pub statements: Vec<String>,
    pub total_affected: u64,
    pub total_duration_ms: u64,
    pub statement_count: usize,
}

pub async fn run_sql_multi(
    conn: &Arc<dyn Connection>,
    sql: &str,
    cancel: CancelToken,
) -> AceResult<MultiQueryOutput> {
    let statements: Vec<String> = ace_sql::split_statements(sql)
        .into_iter()
        .map(|s| s.sql)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if statements.is_empty() {
        return Ok(MultiQueryOutput {
            results: Vec::new(),
            statements: Vec::new(),
            total_affected: 0,
            total_duration_ms: 0,
            statement_count: 0,
        });
    }
    let results = conn
        .execute_many(&statements, QueryOptions::default(), cancel.child())
        .await?;
    Ok(query_output(statements, results))
}

pub async fn run_explain(
    conn: &Arc<dyn Connection>,
    sql: &str,
    cancel: CancelToken,
) -> AceResult<MultiQueryOutput> {
    let result = conn
        .execute_single(
            sql,
            QueryOptions {
                max_rows: Some(2000),
                ..Default::default()
            },
            cancel,
        )
        .await?;
    Ok(query_output(vec![sql.to_owned()], vec![result]))
}

fn query_output(statements: Vec<String>, results: Vec<QueryResult>) -> MultiQueryOutput {
    let statement_count = statements.len();
    let total_affected = results.iter().map(|r| r.affected_rows).sum();
    let total_duration_ms = results.iter().map(|r| r.duration_ms).sum();
    MultiQueryOutput {
        results,
        statements,
        total_affected,
        total_duration_ms,
        statement_count,
    }
}

pub async fn exec_single_sql(conn: &Arc<dyn Connection>, sql: &str) -> AceResult<QueryResult> {
    conn.execute(sql, QueryOptions::default(), CancelToken::new())
        .await
}

pub fn query_result_to_cells(res: &QueryResult) -> (Vec<String>, Vec<Vec<GridCell>>) {
    let cols = res.columns.iter().map(|c| c.name.clone()).collect();
    let rows = res
        .rows
        .iter()
        .map(|r| r.iter().map(GridCell::from_value).collect())
        .collect();
    (cols, rows)
}


#[cfg(test)]
mod query_limit_tests {
    use super::*;
    use super::super::connection::LoggedConnection;
    use super::super::content_io::fetch_table_page;
    use crate::gui::console::ConsoleLog;
    use ace_core::{ConnectionInfo, Value};
    use ace_driver::query::CancelToken;
    use ace_driver::Connection;
    use std::sync::Arc;


    #[tokio::test]
    async fn custom_sql_returns_all_rows_and_respects_explicit_limit() {
        let info = ConnectionInfo {
            database: Some(":memory:".into()),
            ..Default::default()
        };
        let conn: Arc<dyn Connection> =
            Arc::new(ace_sqlite::SqliteConnection::connect(&info).await.unwrap());
        run_sql_multi(&conn, "CREATE TABLE sample (id INTEGER); WITH RECURSIVE numbers(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM numbers WHERE n<2501) INSERT INTO sample SELECT n FROM numbers;", CancelToken::new()).await.unwrap();
        let result = run_sql_multi(
            &conn,
            "SELECT * FROM sample ORDER BY id",
            CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(result.results[0].rows.len(), 2501);
        let limited = run_sql_multi(
            &conn,
            "SELECT * FROM sample ORDER BY id LIMIT 3",
            CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(limited.results[0].rows.len(), 3);

        let console = ConsoleLog::new();
        let conn: Arc<dyn Connection> = Arc::new(LoggedConnection::new(
            info.clone(),
            conn,
            console.clone(),
            "main".into(),
            None,
        ));
        let page = fetch_table_page(
            &conn,
            "main",
            "sample",
            3,
            3,
            Some("id"),
            None,
            CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(page.raw_result.rows.len(), 3);
        assert_eq!(page.raw_result.rows[0][0], Value::I64(4));
        assert_eq!(page.total_count, None);
        assert_eq!(
            console.len(),
            1,
            "a page should only execute its limited SELECT"
        );
        assert!(!console.as_text().to_uppercase().contains("COUNT("));
        let tail = fetch_table_page(
            &conn,
            "main",
            "sample",
            1000,
            2000,
            Some("id"),
            None,
            CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(tail.total_count, Some(2501));
        let empty = fetch_table_page(
            &conn,
            "main",
            "sample",
            1000,
            3000,
            None,
            None,
            CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(empty.total_count, None);
        let all = fetch_table_page(
            &conn,
            "main",
            "sample",
            0,
            0,
            Some("id DESC"),
            Some("id > 2"),
            CancelToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(all.raw_result.rows.len(), 2499);
        assert_eq!(all.raw_result.rows[0][0], Value::I64(2501));
        assert_eq!(all.total_count, Some(2499));
        assert!(!console.as_text().to_uppercase().contains("COUNT("));
    }
}
