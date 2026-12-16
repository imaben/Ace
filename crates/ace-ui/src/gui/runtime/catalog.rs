//! Runtime fragment.

use crate::gui::sql_complete::ColumnHint;
use ace_core::{
    EngineKind,
    Value,
};
use ace_driver::query::{CancelToken, QueryOptions};
use ace_driver::Connection;
use ace_sql::{apply_catalog_result, catalog_queries, DdlCatalog};
use std::collections::HashMap;
use std::sync::Arc;


pub async fn load_ddl_catalog(conn: &Arc<dyn Connection>, engine: EngineKind) -> DdlCatalog {
    let mut catalog = DdlCatalog::fallback(engine);
    for (kind, sql) in catalog_queries(engine) {
        if let Ok(result) = conn
            .execute(&sql, QueryOptions::default(), CancelToken::new())
            .await
        {
            let _ = apply_catalog_result(&mut catalog, kind, &result);
        }
    }
    catalog
}


/// Silently fetch all `(table -> columns)` for autocomplete without cluttering the SQL Console.
///
/// `namespace` is the object schema: a MySQL database, a PostgreSQL schema, or
/// SQLite `main`.
pub async fn fetch_database_columns(
    raw_conn: &Arc<dyn Connection>,
    engine: EngineKind,
    namespace: &str,
    table_names: &[String],
) -> HashMap<String, Vec<ColumnHint>> {
    let mut map: HashMap<String, Vec<ColumnHint>> = HashMap::new();
    if namespace.is_empty() {
        return map;
    }

    // Every engine returns the same five columns: table, column, type, nullable (YES/Y), key (MySQL COLUMN_KEY).
    let sql = match engine {
        EngineKind::Mysql | EngineKind::MariaDb => {
            "SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_KEY \
             FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME, ORDINAL_POSITION"
        }
        EngineKind::Postgres | EngineKind::Kingbase => {
            "SELECT table_name::text, column_name::text, data_type::text, is_nullable::text, '' \
             FROM information_schema.columns WHERE table_schema = $1::text \
             ORDER BY table_name, ordinal_position"
        }
        EngineKind::Oracle => {
            "SELECT table_name, column_name, data_type, nullable, '' \
             FROM SYS.ALL_TAB_COLUMNS WHERE owner = :1 \
             ORDER BY table_name, column_id"
        }
        EngineKind::Sqlite => {
            for tbl in table_names.iter().take(200) {
                if let Ok(meta) = raw_conn.table_meta(namespace, tbl).await {
                    let cols = meta.columns.iter().map(ColumnHint::from).collect();
                    map.insert(tbl.clone(), cols);
                }
            }
            return map;
        }
    };
    let Ok(res) = raw_conn
        .execute_bound(
            sql,
            &[Value::from(namespace)],
            QueryOptions {
                max_rows: Some(50_000),
                ..Default::default()
            },
            CancelToken::new(),
        )
        .await
    else {
        return map;
    };
    for row in res.rows {
        let text = |index: usize| row.get(index).map(|v| v.to_string()).unwrap_or_default();
        let (tbl, col) = (text(0), text(1));
        if tbl.is_empty() || col.is_empty() {
            continue;
        }
        map.entry(tbl).or_default().push(ColumnHint {
            name: col,
            data_type: text(2),
            nullable: matches!(text(3).to_ascii_uppercase().as_str(), "YES" | "Y"),
            primary_key: text(4).contains("PRI"),
        });
    }
    map
}


