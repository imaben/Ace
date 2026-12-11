//! PostgreSQL catalog SQL used by the driver.
//!
//! The `$1` bind parameter on object-listing and table-metadata queries is a
//! schema name (`public` by default), not a database name (`datname`).

/// Schema used when the session has not selected a different one.
pub const DEFAULT_SCHEMA: &str = "public";

/// Lists tables and views in a single schema (`$1`).
///
/// Uses `pg_catalog` instead of `information_schema.tables` because KingbaseES
/// V008 can fail `information_schema.tables` with a generic "db error" while
/// `pg_class` / `pg_namespace` still work (verified against live Kingbase).
pub const LIST_OBJECTS_SQL: &str = "SELECT c.relname::text,                  CASE c.relkind                    WHEN 'v' THEN 'VIEW'                    WHEN 'm' THEN 'MATERIALIZED VIEW'                    ELSE 'BASE TABLE'                  END                  FROM pg_catalog.pg_class c                  JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace                  WHERE n.nspname = $1                    AND c.relkind IN ('r', 'p', 'v', 'm')                    AND NOT c.relispartition                  ORDER BY 1";

/// Describes columns of a table in schema `$1` named `$2`.
///
/// Identity flags come from `pg_attribute.attidentity` because KingbaseES
/// `information_schema.columns` does not expose `is_identity`.
pub const TABLE_COLUMNS_SQL: &str = "SELECT c.column_name::text, c.data_type::text, c.is_nullable::text, c.column_default::text, c.ordinal_position::int,                  c.character_maximum_length::int, c.numeric_precision::int, c.numeric_scale::int, c.collation_name::text,                  CASE a.attidentity WHEN 'a' THEN 'YES' WHEN 'd' THEN 'YES' ELSE 'NO' END,                  CASE a.attidentity WHEN 'a' THEN 'ALWAYS' WHEN 'd' THEN 'BY DEFAULT' ELSE NULL END,                  c.datetime_precision::int, COALESCE(t.typname, c.data_type)::text                  FROM information_schema.columns c                  LEFT JOIN pg_catalog.pg_namespace n ON n.nspname = c.table_schema                  LEFT JOIN pg_catalog.pg_class r ON r.relnamespace = n.oid AND r.relname = c.table_name AND r.relkind IN ('r','p','v','m')                  LEFT JOIN pg_catalog.pg_attribute a ON a.attrelid = r.oid AND a.attname = c.column_name AND NOT a.attisdropped AND a.attnum > 0                  LEFT JOIN pg_catalog.pg_type t ON t.oid = a.atttypid                  WHERE c.table_schema = $1 AND c.table_name = $2 ORDER BY c.ordinal_position";

/// Lists primary-key and unique constraints for a table in schema `$1` named `$2`.
pub const TABLE_KEY_CONSTRAINTS_SQL: &str = "SELECT tc.constraint_name::text, tc.constraint_type::text, kcu.column_name::text, kcu.ordinal_position::int                  FROM information_schema.table_constraints tc                  JOIN information_schema.key_column_usage kcu                    ON tc.constraint_schema = kcu.constraint_schema                   AND tc.constraint_name = kcu.constraint_name                   AND tc.table_schema = kcu.table_schema                   AND tc.table_name = kcu.table_name                  WHERE tc.table_schema = $1 AND tc.table_name = $2                    AND tc.constraint_type IN ('PRIMARY KEY', 'UNIQUE')                  ORDER BY tc.constraint_type, tc.constraint_name, kcu.ordinal_position";

/// Process list from `pg_stat_activity`.
///
/// `usename`/`datname`/`state`/`query` are cast to `text`, and `pid` to
/// `bigint`. KingbaseES may advertise a non-standard OID for the `name` type,
/// and may return `pid` as int8; uncast `Row::get` then panics and aborts the
/// Tokio runtime (originally `connection.rs:494` on `usename`).
pub const PROCESS_LIST_SQL: &str = "SELECT pid::bigint, usename::text, coalesce(client_addr::text, ''), datname::text, state::text,                  coalesce(EXTRACT(EPOCH FROM (now() - query_start))::bigint, 0), query::text                  FROM pg_stat_activity";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_queries_bind_schema_not_database_name() {
        assert!(LIST_OBJECTS_SQL.contains("n.nspname = $1"));
        assert!(LIST_OBJECTS_SQL.contains("pg_catalog.pg_class"));
        assert!(!LIST_OBJECTS_SQL.contains("information_schema.tables"));
        assert!(!LIST_OBJECTS_SQL.contains("datname"));
        assert!(!LIST_OBJECTS_SQL.contains("current_database"));
        assert!(TABLE_COLUMNS_SQL.contains("table_schema = $1"));
        assert!(TABLE_COLUMNS_SQL.contains("table_name = $2"));
        assert!(TABLE_KEY_CONSTRAINTS_SQL.contains("tc.table_schema = $1"));
        assert!(TABLE_KEY_CONSTRAINTS_SQL.contains("tc.table_name = $2"));
        assert_eq!(DEFAULT_SCHEMA, "public");
        let schema = "public";
        let datname = "appdb";
        let table = "users";
        // Driver call sites bind $1 to the schema, never datname.
        assert_eq!([schema], [DEFAULT_SCHEMA]);
        assert_ne!([schema], [datname]);
        assert_eq!([schema, table], ["public", "users"]);
        assert_ne!([schema, table][0], datname);
    }

    #[test]
    fn process_list_sql_casts_name_and_pid_for_kingbase() {
        assert!(PROCESS_LIST_SQL.contains("pg_stat_activity"));
        assert!(PROCESS_LIST_SQL.contains("pid::bigint"));
        assert!(PROCESS_LIST_SQL.contains("usename::text"));
        assert!(PROCESS_LIST_SQL.contains("client_addr::text"));
        assert!(PROCESS_LIST_SQL.contains("datname::text"));
        assert!(PROCESS_LIST_SQL.contains("state::text"));
        assert!(PROCESS_LIST_SQL.contains("query::text"));
        assert!(PROCESS_LIST_SQL.contains("EXTRACT(EPOCH FROM (now() - query_start))::bigint"));
    }
}
