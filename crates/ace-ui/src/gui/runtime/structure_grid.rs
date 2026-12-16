//! Runtime fragment.

use crate::gui::data_grid::GridCell;
use crate::i18n::{t_str, Msg};
use ace_core::{
    parse_connection_string, AceResult, ConnectionInfo, EngineKind,
};
use ace_driver::meta::{
    ColumnMeta, DatabaseObject, ForeignKeyMeta, IndexMeta, ObjectKind,
    TableMeta, TriggerMeta,
};
use ace_driver::Connection;
use std::sync::Arc;

pub fn relation_table_names(objects: &[DatabaseObject]) -> Vec<String> {
    objects
        .iter()
        .filter(|o| {
            matches!(
                o.kind,
                ObjectKind::Table | ObjectKind::View | ObjectKind::MaterializedView
            )
        })
        .map(|o| o.name.clone())
        .collect()
}

pub fn demo_sqlite_path() -> String {
    let mut path = std::env::current_dir().unwrap_or_else(|_| ".".into());
    path.push("demo");
    path.push("demo.db");
    if !path.exists() {
        let fallback = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("demo")
            .join("demo.db");
        if fallback.exists() {
            path = fallback;
        }
    }
    path.display().to_string()
}

pub fn demo_connection() -> ConnectionInfo {
    let path = demo_sqlite_path();
    let mut info = parse_connection_string(&format!("sqlite://{path}")).unwrap_or_default();
    info.name = t_str(Msg::DemoSqlite).to_string();
    info.engine = EngineKind::Sqlite;
    info.color_index = 4;
    info.color = Some("#76b9e8".into());
    info
}

pub async fn fetch_structure(
    conn: &Arc<dyn Connection>,
    database: &str,
    table: &str,
) -> AceResult<(TableMeta, Vec<TriggerMeta>)> {
    let meta = conn.table_meta(database, table).await?;
    let triggers = conn
        .list_triggers(database, table)
        .await
        .unwrap_or_default();
    Ok((meta, triggers))
}

pub fn structure_column_rows(columns: &[ColumnMeta]) -> (Vec<String>, Vec<Vec<GridCell>>) {
    let headers = vec![
        t_str(Msg::Field).to_string(),
        t_str(Msg::Type).to_string(),
        t_str(Msg::Length).to_string(),
        t_str(Msg::Unsigned).to_string(),
        t_str(Msg::Zerofill).to_string(),
        t_str(Msg::Binary).to_string(),
        t_str(Msg::AllowNull).to_string(),
        t_str(Msg::Key).to_string(),
        t_str(Msg::Default).to_string(),
        t_str(Msg::Extra).to_string(),
        t_str(Msg::Encoding).to_string(),
        t_str(Msg::Collation).to_string(),
        t_str(Msg::Comment).to_string(),
    ];
    let rows = columns
        .iter()
        .map(|c| {
            let length = c
                .character_maximum_length
                .map(|n| n.to_string())
                .or_else(|| {
                    c.numeric_precision.map(|p| match c.numeric_scale {
                        Some(s) if s > 0 => format!("{p},{s}"),
                        _ => p.to_string(),
                    })
                })
                .unwrap_or_default();
            let key = if c.primary_key { "PRI" } else { "" };
            let binary = c.full_type.to_lowercase().contains("binary")
                || c.full_type.to_lowercase().contains("blob")
                || c.collation
                    .as_deref()
                    .map(|x| x.to_lowercase().contains("bin"))
                    .unwrap_or(false);
            let default_cell = match &c.default {
                Some(d) => GridCell::text(d.clone()),
                None if c.nullable => GridCell {
                    display: "NULL".into(),
                    is_null: true,
                    is_numeric: false,
                },
                None => GridCell::text(""),
            };
            vec![
                GridCell::text(c.name.clone()),
                GridCell::text(c.full_type.clone()),
                GridCell::text(length),
                GridCell::text(yn(c.unsigned)),
                GridCell::text(yn(c.zerofill)),
                GridCell::text(yn(binary)),
                GridCell::text(if c.nullable { "YES" } else { "NO" }),
                GridCell::text(key),
                default_cell,
                GridCell::text(c.extra.clone().unwrap_or_else(|| {
                    if c.auto_increment {
                        "auto_increment".into()
                    } else {
                        String::new()
                    }
                })),
                GridCell::text(c.charset.clone().unwrap_or_default()),
                GridCell::text(c.collation.clone().unwrap_or_default()),
                GridCell::text(c.comment.clone().unwrap_or_default()),
            ]
        })
        .collect();
    (headers, rows)
}

pub fn index_rows(indexes: &[IndexMeta]) -> (Vec<String>, Vec<Vec<GridCell>>) {
    let headers = vec![
        t_str(Msg::KeyName).to_string(),
        t_str(Msg::Type).to_string(),
        t_str(Msg::Unique).to_string(),
        t_str(Msg::Columns).to_string(),
        t_str(Msg::Comment).to_string(),
    ];
    let rows = indexes
        .iter()
        .map(|i| {
            let cols = i
                .columns
                .iter()
                .map(|c| match c.sub_part {
                    Some(n) => format!("{}({n})", c.name),
                    None => c.name.clone(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            vec![
                GridCell::text(i.name.clone()),
                GridCell::text(i.index_type.clone()),
                GridCell::text(if i.unique || i.primary { "YES" } else { "NO" }),
                GridCell::text(cols),
                GridCell::text(i.comment.clone().unwrap_or_default()),
            ]
        })
        .collect();
    (headers, rows)
}

pub fn relation_rows(fks: &[ForeignKeyMeta]) -> (Vec<String>, Vec<Vec<GridCell>>) {
    let headers = vec![
        t_str(Msg::Name).to_string(),
        t_str(Msg::Columns).to_string(),
        t_str(Msg::References).to_string(),
        t_str(Msg::OnUpdate).to_string(),
        t_str(Msg::OnDelete).to_string(),
    ];
    let rows = fks
        .iter()
        .map(|fk| {
            let refs = match fk.ref_database.as_deref().filter(|s| !s.is_empty()) {
                Some(db) => format!("{db}.{} ({})", fk.ref_table, fk.ref_columns.join(", ")),
                None => format!("{} ({})", fk.ref_table, fk.ref_columns.join(", ")),
            };
            vec![
                GridCell::text(fk.name.clone()),
                GridCell::text(fk.columns.join(", ")),
                GridCell::text(refs),
                GridCell::text(fk.on_update.clone()),
                GridCell::text(fk.on_delete.clone()),
            ]
        })
        .collect();
    (headers, rows)
}

pub fn trigger_rows(triggers: &[TriggerMeta]) -> (Vec<String>, Vec<Vec<GridCell>>) {
    let headers = vec![
        t_str(Msg::Name).to_string(),
        t_str(Msg::Timing).to_string(),
        t_str(Msg::Event).to_string(),
        t_str(Msg::Statement).to_string(),
        t_str(Msg::Definer).to_string(),
    ];
    let rows = triggers
        .iter()
        .map(|t| {
            vec![
                GridCell::text(t.name.clone()),
                GridCell::text(t.timing.clone()),
                GridCell::text(t.event.clone()),
                GridCell::text(t.statement.clone()),
                GridCell::text(t.definer.clone().unwrap_or_default()),
            ]
        })
        .collect();
    (headers, rows)
}

fn yn(v: bool) -> &'static str {
    if v {
        "YES"
    } else {
        ""
    }
}

