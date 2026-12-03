//! Safe single-row UPDATE generation for Query-tab result cells.

use crate::classify::{updatable_select_table, TableRef};
use crate::dml::sql_literal_dialect;
use ace_core::Value;
use ace_driver::dialect::Dialect;
use ace_driver::meta::TableMeta;
use ace_driver::result::{QueryResult, ResultColumn};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryUpdatePlan {
    pub sql: String,
    pub database: Option<String>,
    pub table: String,
    pub column: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryUpdateError {
    /// The result cannot be updated safely; the string is a user-facing reason.
    Unsupported(String),
    /// A unique key could not be determined from the result set alone.
    NeedTableMeta { database: String, table: String },
}

impl std::fmt::Display for QueryUpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(msg) => f.write_str(msg),
            Self::NeedTableMeta { table, .. } => write!(
                f,
                "Cannot update `{table}`: need table metadata to find a primary or unique key"
            ),
        }
    }
}

pub struct QueryUpdateRequest<'a> {
    pub dialect: &'a Arc<dyn Dialect>,
    pub current_database: &'a str,
    pub source_sql: Option<&'a str>,
    pub result: &'a QueryResult,
    pub row_index: usize,
    pub col_index: usize,
    pub new_value: &'a str,
    pub set_null: bool,
    pub table_meta: Option<&'a TableMeta>,
    pub object_is_view: bool,
}

/// Build a single-row UPDATE for an edited query-result cell, or explain why
/// the result is not safely updatable.
pub fn build_query_result_update(
    req: QueryUpdateRequest<'_>,
) -> Result<QueryUpdatePlan, QueryUpdateError> {
    if req.object_is_view {
        return Err(QueryUpdateError::Unsupported(
            "Cannot update: the target is a view".into(),
        ));
    }

    let row = req.result.rows.get(req.row_index).ok_or_else(|| {
        QueryUpdateError::Unsupported(
            "Cannot update: the selected row is no longer available".into(),
        )
    })?;
    let column = req.result.columns.get(req.col_index).ok_or_else(|| {
        QueryUpdateError::Unsupported(
            "Cannot update: the selected column is no longer available".into(),
        )
    })?;
    let original = row.get(req.col_index).ok_or_else(|| {
        QueryUpdateError::Unsupported("Cannot update: the selected cell has no value".into())
    })?;

    if matches!(original, Value::Bytes(_)) {
        return Err(QueryUpdateError::Unsupported(
            "Cannot update: binary values cannot be edited in the result grid".into(),
        ));
    }

    if let Some(sql) = req.source_sql {
        // Prefer a hard refuse on clearly unsafe SQL even if column metadata looks fine.
        updatable_select_table(sql).map_err(QueryUpdateError::Unsupported)?;
    }

    let table_ref = resolve_table(req.source_sql, req.result, req.current_database)?;
    let set_column = resolve_column_name(column, req.table_meta)?;
    let keys = resolve_key_columns(req.result, row, req.table_meta, &table_ref)?;

    if keys.iter().any(|(name, _)| name == &set_column) {
        // Updating a key column is allowed; WHERE still uses the original values.
    }

    let database = table_ref.database.as_deref().filter(|s| !s.is_empty()).or(
        if req.current_database.is_empty() {
            None
        } else {
            Some(req.current_database)
        },
    );
    let target = req.dialect.qualified_name(database, &table_ref.table);
    let set = format!(
        "{} = {}",
        req.dialect.quote_ident(&set_column),
        sql_literal_dialect(req.dialect.as_ref(), req.new_value, req.set_null)
    );
    let where_parts: Vec<String> = keys
        .iter()
        .map(|(col, value)| {
            format!(
                "{} = {}",
                req.dialect.quote_ident(col),
                req.dialect.format_value(value)
            )
        })
        .collect();

    Ok(QueryUpdatePlan {
        sql: format!(
            "UPDATE {target} SET {set} WHERE {}",
            where_parts.join(" AND ")
        ),
        database: database.map(|s| s.to_string()),
        table: table_ref.table,
        column: set_column,
    })
}

/// Convert the edited text back into a `Value`, preserving the original type when possible.
pub fn value_from_edited_text(original: &Value, new_text: &str, set_null: bool) -> Value {
    if set_null || new_text.eq_ignore_ascii_case("NULL") {
        return Value::Null;
    }
    match original {
        Value::I64(_) | Value::Null if looks_like_signed_int(new_text) => new_text
            .parse()
            .map(Value::I64)
            .unwrap_or_else(|_| Value::String(new_text.into())),
        Value::U64(_) if looks_like_unsigned_int(new_text) => new_text
            .parse()
            .map(Value::U64)
            .unwrap_or_else(|_| Value::String(new_text.into())),
        Value::F64(_) if looks_like_float(new_text) => new_text
            .parse()
            .map(Value::F64)
            .unwrap_or_else(|_| Value::String(new_text.into())),
        Value::Bool(_) => match new_text.to_ascii_lowercase().as_str() {
            "true" | "1" | "t" | "yes" => Value::Bool(true),
            "false" | "0" | "f" | "no" => Value::Bool(false),
            _ => Value::String(new_text.into()),
        },
        _ => Value::String(new_text.to_string()),
    }
}


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryDeletePlan {
    pub sql: String,
    pub database: Option<String>,
    pub table: String,
    pub row_indexes: Vec<usize>,
}

pub struct QueryDeleteRequest<'a> {
    pub dialect: &'a Arc<dyn Dialect>,
    pub current_database: &'a str,
    pub source_sql: Option<&'a str>,
    pub result: &'a QueryResult,
    pub row_indexes: &'a [usize],
    pub table_meta: Option<&'a TableMeta>,
    pub object_is_view: bool,
}

impl QueryUpdateError {
    /// Rewrite user-facing "Cannot update" text when the same safety checks
    /// are used to refuse a DELETE.
    pub fn into_delete(self) -> Self {
        match self {
            Self::Unsupported(msg) => {
                Self::Unsupported(msg.replace("Cannot update", "Cannot delete"))
            }
            other => other,
        }
    }
}

/// Build one DELETE per selected row, or explain why the result is not safely
/// deletable. Each statement uses the primary key, or a unique key. A DELETE
/// without a precise WHERE clause is never generated.
pub fn build_query_result_delete(
    req: QueryDeleteRequest<'_>,
) -> Result<QueryDeletePlan, QueryUpdateError> {
    if req.object_is_view {
        return Err(QueryUpdateError::Unsupported(
            "Cannot delete: the target is a view".into(),
        ));
    }
    if req.row_indexes.is_empty() {
        return Err(QueryUpdateError::Unsupported(
            "Cannot delete: no rows are selected".into(),
        ));
    }

    if let Some(sql) = req.source_sql {
        updatable_select_table(sql)
            .map_err(QueryUpdateError::Unsupported)
            .map_err(QueryUpdateError::into_delete)?;
    }

    let table_ref = resolve_table(req.source_sql, req.result, req.current_database)
        .map_err(QueryUpdateError::into_delete)?;
    let database = table_ref.database.as_deref().filter(|s| !s.is_empty()).or(
        if req.current_database.is_empty() {
            None
        } else {
            Some(req.current_database)
        },
    );
    let target = req.dialect.qualified_name(database, &table_ref.table);

    let mut statements = Vec::new();
    for &row_index in req.row_indexes {
        let row = req.result.rows.get(row_index).ok_or_else(|| {
            QueryUpdateError::Unsupported(format!(
                "Cannot delete: selected row {} is no longer available",
                row_index + 1
            ))
        })?;
        let keys = resolve_key_columns(req.result, row, req.table_meta, &table_ref).map_err(
            |err| match err {
                QueryUpdateError::NeedTableMeta { .. } => err,
                other => match other.into_delete() {
                    QueryUpdateError::Unsupported(msg) => QueryUpdateError::Unsupported(format!(
                        "Row {}: {msg}",
                        row_index + 1
                    )),
                    other => other,
                },
            },
        )?;
        if keys.is_empty() {
            return Err(QueryUpdateError::Unsupported(format!(
                "Cannot delete: row {} cannot be identified uniquely",
                row_index + 1
            )));
        }
        let where_parts: Vec<String> = keys
            .iter()
            .map(|(col, value)| {
                format!(
                    "{} = {}",
                    req.dialect.quote_ident(col),
                    req.dialect.format_value(value)
                )
            })
            .collect();
        if where_parts.is_empty() {
            return Err(QueryUpdateError::Unsupported(
                "Cannot delete: refusing to generate a DELETE without a precise WHERE clause"
                    .into(),
            ));
        }
        statements.push(format!(
            "DELETE FROM {target} WHERE {}",
            where_parts.join(" AND ")
        ));
    }

    Ok(QueryDeletePlan {
        sql: statements.join(";\n") + ";",
        database: database.map(|s| s.to_string()),
        table: table_ref.table,
        row_indexes: req.row_indexes.to_vec(),
    })
}

fn looks_like_signed_int(s: &str) -> bool {
    let t = s.as_bytes();
    if t.is_empty() {
        return false;
    }
    let start = if t[0] == b'-' { 1 } else { 0 };
    start < t.len() && t[start..].iter().all(|b| b.is_ascii_digit())
}

fn looks_like_unsigned_int(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn looks_like_float(s: &str) -> bool {
    s.parse::<f64>().is_ok()
}

fn resolve_table(
    source_sql: Option<&str>,
    result: &QueryResult,
    current_database: &str,
) -> Result<TableRef, QueryUpdateError> {
    let from_sql = source_sql
        .map(updatable_select_table)
        .transpose()
        .map_err(QueryUpdateError::Unsupported)?;

    let mut tables = Vec::new();
    let mut databases = Vec::new();
    for col in &result.columns {
        if let Some(t) = col.table.as_deref().filter(|s| !s.is_empty()) {
            if !tables.iter().any(|existing: &String| existing == t) {
                tables.push(t.to_string());
            }
        }
        if let Some(db) = col.database.as_deref().filter(|s| !s.is_empty()) {
            if !databases.iter().any(|existing: &String| existing == db) {
                databases.push(db.to_string());
            }
        }
    }

    if tables.len() > 1 {
        return Err(QueryUpdateError::Unsupported(
            "Cannot update: the result includes columns from more than one table".into(),
        ));
    }

    let table = if let Some(t) = tables.into_iter().next() {
        t
    } else if let Some(parsed) = from_sql.clone() {
        parsed.table
    } else {
        return Err(QueryUpdateError::Unsupported(
            "Cannot update: could not determine the target table. Use a single-table SELECT."
                .into(),
        ));
    };

    let database = databases
        .into_iter()
        .next()
        .or_else(|| from_sql.and_then(|t| t.database))
        .or_else(|| {
            if current_database.is_empty() {
                None
            } else {
                Some(current_database.to_string())
            }
        });

    Ok(TableRef { database, table })
}

fn resolve_column_name(
    column: &ResultColumn,
    table_meta: Option<&TableMeta>,
) -> Result<String, QueryUpdateError> {
    if let Some(org) = column
        .org_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Ok(org.to_string());
    }

    let name = column.name.trim();
    if name.is_empty() || !is_simple_ident(name) {
        return Err(QueryUpdateError::Unsupported(format!(
            "Cannot update: `{name}` looks like a computed or aliased expression"
        )));
    }

    if let Some(meta) = table_meta {
        if let Some(col) = find_meta_column(meta, name) {
            return Ok(col.name.clone());
        }
        return Err(QueryUpdateError::Unsupported(format!(
            "Cannot update: `{name}` is not a column on `{}` (it may be an alias or expression)",
            meta.name
        )));
    }

    // Without org_name or table metadata, only allow a simple identifier.
    Ok(name.to_string())
}

fn is_simple_ident(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn resolve_key_columns(
    result: &QueryResult,
    row: &[Value],
    table_meta: Option<&TableMeta>,
    table_ref: &TableRef,
) -> Result<Vec<(String, Value)>, QueryUpdateError> {
    let from_flags: Vec<usize> = result
        .columns
        .iter()
        .enumerate()
        .filter(|(_, c)| c.primary_key)
        .map(|(i, _)| i)
        .collect();
    if !from_flags.is_empty() {
        return keys_from_indexes(result, row, &from_flags);
    }

    if let Some(meta) = table_meta {
        let pk_names: Vec<&str> = meta
            .columns
            .iter()
            .filter(|c| c.primary_key)
            .map(|c| c.name.as_str())
            .collect();
        if !pk_names.is_empty() {
            return keys_from_names(result, row, &pk_names);
        }

        if let Some(unique) = pick_unique_index(meta) {
            return keys_from_names(result, row, &unique);
        }

        return Err(QueryUpdateError::Unsupported(format!(
            "Cannot update: `{}` has no primary or unique key, or the key columns are missing from the result. Include the key columns in the SELECT.",
            table_ref.table
        )));
    }

    let db = table_ref.database.clone().unwrap_or_default();
    Err(QueryUpdateError::NeedTableMeta {
        database: db,
        table: table_ref.table.clone(),
    })
}

fn pick_unique_index(meta: &TableMeta) -> Option<Vec<&str>> {
    let mut candidates: Vec<Vec<&str>> = meta
        .indexes
        .iter()
        .filter(|idx| idx.primary || idx.unique)
        .map(|idx| idx.columns.iter().map(|c| c.name.as_str()).collect())
        .filter(|cols: &Vec<&str>| !cols.is_empty())
        .collect();
    if candidates.is_empty() {
        return None;
    }
    // Prefer PRIMARY, then the shortest unique index.
    if let Some(primary) = meta.indexes.iter().find(|i| i.primary) {
        let cols: Vec<&str> = primary.columns.iter().map(|c| c.name.as_str()).collect();
        if !cols.is_empty() {
            return Some(cols);
        }
    }
    candidates.sort_by_key(|c| c.len());
    candidates.into_iter().next()
}

fn keys_from_names(
    result: &QueryResult,
    row: &[Value],
    names: &[&str],
) -> Result<Vec<(String, Value)>, QueryUpdateError> {
    let mut indexes = Vec::new();
    for name in names {
        let idx = result
            .columns
            .iter()
            .position(|c| column_matches(c, name))
            .ok_or_else(|| {
                QueryUpdateError::Unsupported(format!(
                    "Cannot update: key column `{name}` is not in the result. Include the primary (or unique) key columns in the SELECT."
                ))
            })?;
        indexes.push(idx);
    }
    keys_from_indexes(result, row, &indexes)
}

fn column_matches(col: &ResultColumn, name: &str) -> bool {
    col.org_name
        .as_deref()
        .is_some_and(|org| org.eq_ignore_ascii_case(name))
        || col.name.eq_ignore_ascii_case(name)
}

fn keys_from_indexes(
    result: &QueryResult,
    row: &[Value],
    indexes: &[usize],
) -> Result<Vec<(String, Value)>, QueryUpdateError> {
    let mut keys = Vec::new();
    for &idx in indexes {
        let col = result.columns.get(idx).ok_or_else(|| {
            QueryUpdateError::Unsupported(
                "Cannot update: key column is missing from the result".into(),
            )
        })?;
        let value = row.get(idx).cloned().unwrap_or(Value::Null);
        if value.is_null() {
            let name = col.org_name.as_deref().unwrap_or(col.name.as_str());
            return Err(QueryUpdateError::Unsupported(format!(
                "Cannot update: key column `{name}` is NULL, so the row cannot be identified uniquely"
            )));
        }
        let name = col
            .org_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(col.name.as_str())
            .to_string();
        keys.push((name, value));
    }
    if keys.is_empty() {
        return Err(QueryUpdateError::Unsupported(
            "Cannot update: no key columns were found in the result".into(),
        ));
    }
    Ok(keys)
}

fn find_meta_column<'a>(
    meta: &'a TableMeta,
    name: &str,
) -> Option<&'a ace_driver::meta::ColumnMeta> {
    meta.columns
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ace_core::Value;
    use ace_driver::dialect::{MysqlDialect, PostgresDialect};
    use ace_driver::meta::{ColumnMeta, IndexColumn, IndexMeta, TableMeta};
    use ace_driver::result::{QueryResult, ResultColumn};

    fn mysql() -> Arc<dyn Dialect> {
        Arc::new(MysqlDialect)
    }

    fn postgres() -> Arc<dyn Dialect> {
        Arc::new(PostgresDialect)
    }

    fn col(name: &str, table: Option<&str>, org: Option<&str>, pk: bool) -> ResultColumn {
        ResultColumn {
            name: name.into(),
            table: table.map(|s| s.into()),
            database: None,
            data_type: "varchar".into(),
            nullable: true,
            primary_key: pk,
            org_name: org.map(|s| s.into()),
        }
    }

    fn result(columns: Vec<ResultColumn>, rows: Vec<Vec<Value>>) -> QueryResult {
        QueryResult {
            columns,
            rows,
            affected_rows: 0,
            last_insert_id: None,
            warnings: 0,
            info: String::new(),
            duration_ms: 0,
        }
    }

    fn empty_col(name: &str, pk: bool) -> ColumnMeta {
        ColumnMeta {
            name: name.into(),
            data_type: "int".into(),
            full_type: "int".into(),
            nullable: !pk,
            primary_key: pk,
            auto_increment: pk,
            default: None,
            extra: None,
            comment: None,
            charset: None,
            collation: None,
            unsigned: false,
            zerofill: false,
            character_maximum_length: None,
            numeric_precision: None,
            numeric_scale: None,
            ordinal_position: 1,
        }
    }

    #[test]
    fn updates_mysql_select_star_using_pk_flag() {
        let res = result(
            vec![
                col("id", Some("tbl_teacher"), Some("id"), true),
                col("name", Some("tbl_teacher"), Some("name"), false),
            ],
            vec![vec![Value::I64(7), Value::String("肖梅".into())]],
        );
        let dialect = mysql();
        let plan = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "classroom-recorder",
            source_sql: Some("SELECT * from tbl_teacher where name = '肖梅'"),
            result: &res,
            row_index: 0,
            col_index: 1,
            new_value: "小梅",
            set_null: false,
            table_meta: None,
            object_is_view: false,
        })
        .unwrap();
        assert_eq!(
            plan.sql,
            "UPDATE `classroom-recorder`.`tbl_teacher` SET `name` = '小梅' WHERE `id` = 7"
        );
    }

    #[test]
    fn uses_org_name_for_aliased_column() {
        let res = result(
            vec![
                col("id", Some("users"), Some("id"), true),
                col("n", Some("users"), Some("name"), false),
            ],
            vec![vec![Value::I64(1), Value::String("Ada".into())]],
        );
        let dialect = mysql();
        let plan = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT id, name AS n FROM users"),
            result: &res,
            row_index: 0,
            col_index: 1,
            new_value: "Grace",
            set_null: false,
            table_meta: None,
            object_is_view: false,
        })
        .unwrap();
        assert_eq!(
            plan.sql,
            "UPDATE `app`.`users` SET `name` = 'Grace' WHERE `id` = 1"
        );
    }

    #[test]
    fn refuses_join_and_computed_columns() {
        let res = result(
            vec![col("id", Some("users"), Some("id"), true)],
            vec![vec![Value::I64(1)]],
        );
        let dialect = mysql();
        let err = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT u.id FROM users u JOIN roles r ON r.id = u.role_id"),
            result: &res,
            row_index: 0,
            col_index: 0,
            new_value: "2",
            set_null: false,
            table_meta: None,
            object_is_view: false,
        })
        .unwrap_err();
        assert!(err.to_string().contains("JOIN"));

        let computed = result(
            vec![
                col("id", Some("users"), Some("id"), true),
                col("upper(name)", Some("users"), None, false),
            ],
            vec![vec![Value::I64(1), Value::String("ADA".into())]],
        );
        let err = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT id, upper(name) FROM users"),
            result: &computed,
            row_index: 0,
            col_index: 1,
            new_value: "GRACE",
            set_null: false,
            table_meta: None,
            object_is_view: false,
        })
        .unwrap_err();
        assert!(err.to_string().contains("computed") || err.to_string().contains("aliased"));
    }

    #[test]
    fn asks_for_meta_when_pk_is_unknown() {
        let res = result(
            vec![col("id", None, None, false), col("name", None, None, false)],
            vec![vec![Value::I64(1), Value::String("Ada".into())]],
        );
        let dialect = postgres();
        let err = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "public",
            source_sql: Some("SELECT id, name FROM teachers"),
            result: &res,
            row_index: 0,
            col_index: 1,
            new_value: "Grace",
            set_null: false,
            table_meta: None,
            object_is_view: false,
        })
        .unwrap_err();
        match err {
            QueryUpdateError::NeedTableMeta { table, .. } => assert_eq!(table, "teachers"),
            other => panic!("unexpected {other}"),
        }
    }

    #[test]
    fn uses_table_meta_pk_and_postgres_quoting() {
        let res = result(
            vec![col("id", None, None, false), col("name", None, None, false)],
            vec![vec![Value::I64(1), Value::String("Ada".into())]],
        );
        let meta = TableMeta {
            name: "teachers".into(),
            database: "public".into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: vec![empty_col("id", true), empty_col("name", false)],
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            create_sql: None,
        };
        let dialect = postgres();
        let plan = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "public",
            source_sql: Some("SELECT id, name FROM teachers"),
            result: &res,
            row_index: 0,
            col_index: 1,
            new_value: "O'Brien",
            set_null: false,
            table_meta: Some(&meta),
            object_is_view: false,
        })
        .unwrap();
        assert_eq!(
            plan.sql,
            "UPDATE \"public\".\"teachers\" SET \"name\" = 'O''Brien' WHERE \"id\" = 1"
        );
    }

    #[test]
    fn uses_unique_index_when_no_primary_key() {
        let res = result(
            vec![
                col("email", None, None, false),
                col("name", None, None, false),
            ],
            vec![vec![
                Value::String("a@x.com".into()),
                Value::String("Ada".into()),
            ]],
        );
        let meta = TableMeta {
            name: "accounts".into(),
            database: "app".into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: vec![empty_col("email", false), empty_col("name", false)],
            indexes: vec![IndexMeta {
                name: "accounts_email_key".into(),
                columns: vec![IndexColumn {
                    name: "email".into(),
                    sub_part: None,
                    descending: false,
                }],
                unique: true,
                primary: false,
                index_type: "UNIQUE".into(),
                comment: None,
            }],
            foreign_keys: Vec::new(),
            create_sql: None,
        };
        let dialect = mysql();
        let plan = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT email, name FROM accounts"),
            result: &res,
            row_index: 0,
            col_index: 1,
            new_value: "Grace",
            set_null: false,
            table_meta: Some(&meta),
            object_is_view: false,
        })
        .unwrap();
        assert_eq!(
            plan.sql,
            "UPDATE `app`.`accounts` SET `name` = 'Grace' WHERE `email` = 'a@x.com'"
        );
    }

    #[test]
    fn refuses_when_key_missing_from_result() {
        let res = result(
            vec![col("name", None, None, false)],
            vec![vec![Value::String("Ada".into())]],
        );
        let meta = TableMeta {
            name: "users".into(),
            database: "app".into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: vec![empty_col("id", true), empty_col("name", false)],
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            create_sql: None,
        };
        let dialect = mysql();
        let err = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT name FROM users"),
            result: &res,
            row_index: 0,
            col_index: 0,
            new_value: "Grace",
            set_null: false,
            table_meta: Some(&meta),
            object_is_view: false,
        })
        .unwrap_err();
        assert!(err.to_string().contains("id") || err.to_string().contains("key column"));
    }

    #[test]
    fn refuses_views_and_null_keys() {
        let res = result(
            vec![
                col("id", Some("v"), Some("id"), true),
                col("name", Some("v"), Some("name"), false),
            ],
            vec![vec![Value::I64(1), Value::String("Ada".into())]],
        );
        let dialect = mysql();
        let err = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT * FROM v"),
            result: &res,
            row_index: 0,
            col_index: 1,
            new_value: "Grace",
            set_null: false,
            table_meta: None,
            object_is_view: true,
        })
        .unwrap_err();
        assert!(err.to_string().contains("view"));

        let null_key = result(
            vec![
                col("id", Some("users"), Some("id"), true),
                col("name", Some("users"), Some("name"), false),
            ],
            vec![vec![Value::Null, Value::String("Ada".into())]],
        );
        let err = build_query_result_update(QueryUpdateRequest {
            dialect: &dialect,
            current_database: "app",
            source_sql: Some("SELECT * FROM users"),
            result: &null_key,
            row_index: 0,
            col_index: 1,
            new_value: "Grace",
            set_null: false,
            table_meta: None,
            object_is_view: false,
        })
        .unwrap_err();
        assert!(err.to_string().contains("NULL"));
    }

    fn delete_req<'a>(
        dialect: &'a Arc<dyn Dialect>,
        result: &'a QueryResult,
        rows: &'a [usize],
        source_sql: Option<&'a str>,
        table_meta: Option<&'a TableMeta>,
        object_is_view: bool,
    ) -> QueryDeleteRequest<'a> {
        QueryDeleteRequest {
            dialect,
            current_database: "app",
            source_sql,
            result,
            row_indexes: rows,
            table_meta,
            object_is_view,
        }
    }

    #[test]
    fn deletes_single_row_using_pk_flag() {
        let res = result(
            vec![
                col("id", Some("users"), Some("id"), true),
                col("name", Some("users"), Some("name"), false),
            ],
            vec![
                vec![Value::I64(1), Value::String("Ada".into())],
                vec![Value::I64(2), Value::String("Grace".into())],
            ],
        );
        let dialect = mysql();
        let plan = build_query_result_delete(delete_req(
            &dialect,
            &res,
            &[0],
            Some("SELECT * FROM users"),
            None,
            false,
        ))
        .unwrap();
        assert_eq!(
            plan.sql,
            "DELETE FROM `app`.`users` WHERE `id` = 1;"
        );
        assert_eq!(plan.table, "users");
        assert_eq!(plan.row_indexes, vec![0]);
    }

    #[test]
    fn deletes_multiple_rows_as_separate_statements() {
        let res = result(
            vec![
                col("id", Some("users"), Some("id"), true),
                col("name", Some("users"), Some("name"), false),
            ],
            vec![
                vec![Value::I64(1), Value::String("Ada".into())],
                vec![Value::I64(2), Value::String("Grace".into())],
                vec![Value::I64(3), Value::String("Alan".into())],
            ],
        );
        let dialect = mysql();
        let plan = build_query_result_delete(delete_req(
            &dialect,
            &res,
            &[0, 2],
            Some("SELECT * FROM users"),
            None,
            false,
        ))
        .unwrap();
        assert_eq!(
            plan.sql,
            "DELETE FROM `app`.`users` WHERE `id` = 1;\nDELETE FROM `app`.`users` WHERE `id` = 3;"
        );
        assert_eq!(plan.row_indexes, vec![0, 2]);
    }

    #[test]
    fn deletes_using_unique_index_when_no_primary_key() {
        let res = result(
            vec![
                col("email", None, None, false),
                col("name", None, None, false),
            ],
            vec![vec![
                Value::String("a@x.com".into()),
                Value::String("Ada".into()),
            ]],
        );
        let meta = TableMeta {
            name: "accounts".into(),
            database: "app".into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: vec![empty_col("email", false), empty_col("name", false)],
            indexes: vec![IndexMeta {
                name: "accounts_email_key".into(),
                columns: vec![IndexColumn {
                    name: "email".into(),
                    sub_part: None,
                    descending: false,
                }],
                unique: true,
                primary: false,
                index_type: "UNIQUE".into(),
                comment: None,
            }],
            foreign_keys: Vec::new(),
            create_sql: None,
        };
        let dialect = mysql();
        let plan = build_query_result_delete(delete_req(
            &dialect,
            &res,
            &[0],
            Some("SELECT email, name FROM accounts"),
            Some(&meta),
            false,
        ))
        .unwrap();
        assert_eq!(
            plan.sql,
            "DELETE FROM `app`.`accounts` WHERE `email` = 'a@x.com';"
        );
    }

    #[test]
    fn refuses_delete_when_key_missing_from_result() {
        let res = result(
            vec![col("name", None, None, false)],
            vec![vec![Value::String("Ada".into())]],
        );
        let meta = TableMeta {
            name: "users".into(),
            database: "app".into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: vec![empty_col("id", true), empty_col("name", false)],
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            create_sql: None,
        };
        let dialect = mysql();
        let err = build_query_result_delete(delete_req(
            &dialect,
            &res,
            &[0],
            Some("SELECT name FROM users"),
            Some(&meta),
            false,
        ))
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("id") || msg.contains("key column"), "{msg}");
        assert!(msg.contains("Cannot delete") || msg.starts_with("Row "), "{msg}");
    }

    #[test]
    fn refuses_unsafe_deletes() {
        let dialect = mysql();
        let view = result(
            vec![
                col("id", Some("v"), Some("id"), true),
                col("name", Some("v"), Some("name"), false),
            ],
            vec![vec![Value::I64(1), Value::String("Ada".into())]],
        );
        let err = build_query_result_delete(delete_req(
            &dialect,
            &view,
            &[0],
            Some("SELECT * FROM v"),
            None,
            true,
        ))
        .unwrap_err();
        assert!(err.to_string().contains("view"));

        let null_key = result(
            vec![
                col("id", Some("users"), Some("id"), true),
                col("name", Some("users"), Some("name"), false),
            ],
            vec![vec![Value::Null, Value::String("Ada".into())]],
        );
        let err = build_query_result_delete(delete_req(
            &dialect,
            &null_key,
            &[0],
            Some("SELECT * FROM users"),
            None,
            false,
        ))
        .unwrap_err();
        assert!(err.to_string().contains("NULL"), "{}", err);

        let err = build_query_result_delete(delete_req(
            &dialect,
            &view,
            &[],
            Some("SELECT * FROM users"),
            None,
            false,
        ))
        .unwrap_err();
        assert!(err.to_string().contains("no rows"), "{}", err);

        let no_key = result(
            vec![col("name", Some("notes"), Some("name"), false)],
            vec![vec![Value::String("Ada".into())]],
        );
        let meta = TableMeta {
            name: "notes".into(),
            database: "app".into(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns: vec![empty_col("name", false)],
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            create_sql: None,
        };
        let err = build_query_result_delete(delete_req(
            &dialect,
            &no_key,
            &[0],
            Some("SELECT name FROM notes"),
            Some(&meta),
            false,
        ))
        .unwrap_err();
        assert!(
            err.to_string().contains("primary or unique key"),
            "{}",
            err
        );
    }
}
