//! PostgreSQL catalog SQL used by the driver.
//!
//! All catalog queries read directly from `pg_catalog` (rather than
//! `information_schema`) so PostgreSQL 10+ and KingbaseES V008 behave
//! consistently without tripping over Kingbase `information_schema` quirks.
//! The `$1` bind parameter on object-listing and table-metadata queries is a
//! schema name (`public` by default), not a database name (`datname`).

/// Schema used when the session has not selected a different one.
pub const DEFAULT_SCHEMA: &str = "public";

/// Lists tables and views in a single schema (`$1`).
pub const LIST_OBJECTS_SQL: &str = "\
SELECT c.relname::text, \
CASE c.relkind \
  WHEN 'v' THEN 'VIEW' \
  WHEN 'm' THEN 'MATERIALIZED VIEW' \
  ELSE 'BASE TABLE' \
END \
FROM pg_catalog.pg_class c \
JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
WHERE n.nspname = $1 \
  AND c.relkind IN ('r', 'p', 'v', 'm') \
  AND NOT c.relispartition \
ORDER BY 1";

/// Describes columns of a table or view in schema `$1` named `$2`.
pub const TABLE_COLUMNS_SQL: &str = "\
SELECT a.attname::text, \
pg_catalog.format_type(a.atttypid, NULL)::text, \
CASE WHEN a.attnotnull THEN 'NO' ELSE 'YES' END, \
pg_catalog.pg_get_expr(ad.adbin, ad.adrelid)::text, \
a.attnum::int, \
CASE \
  WHEN a.atttypmod > 4 AND t.typname IN ('varchar', 'bpchar', 'varcharbyte', 'bpcharbyte') THEN (a.atttypmod - 4)::int \
  WHEN a.atttypmod >= 0 AND t.typname IN ('bit', 'varbit') THEN a.atttypmod::int \
  ELSE NULL \
END, \
CASE \
  WHEN a.atttypmod > 4 AND t.typname = 'numeric' THEN (((a.atttypmod - 4) >> 16) & 65535)::int \
  ELSE NULL \
END, \
CASE \
  WHEN a.atttypmod > 4 AND t.typname = 'numeric' THEN ((a.atttypmod - 4) & 65535)::int \
  ELSE NULL \
END, \
CASE WHEN col.collname IS NOT NULL AND col.collname <> 'default' THEN col.collname::text ELSE NULL END, \
CASE a.attidentity WHEN 'a' THEN 'YES' WHEN 'd' THEN 'YES' ELSE 'NO' END, \
CASE a.attidentity WHEN 'a' THEN 'ALWAYS' WHEN 'd' THEN 'BY DEFAULT' ELSE NULL END, \
CASE \
  WHEN a.atttypmod >= 0 AND t.typname IN ('time', 'timetz', 'timestamp', 'timestamptz', 'datetime') THEN a.atttypmod::int \
  WHEN a.atttypmod >= 0 AND t.typname = 'interval' THEN (a.atttypmod & 65535)::int \
  ELSE NULL \
END, \
t.typname::text \
FROM pg_catalog.pg_attribute a \
JOIN pg_catalog.pg_class r ON r.oid = a.attrelid \
JOIN pg_catalog.pg_namespace n ON n.oid = r.relnamespace \
JOIN pg_catalog.pg_type t ON t.oid = a.atttypid \
LEFT JOIN pg_catalog.pg_attrdef ad ON ad.adrelid = a.attrelid AND ad.adnum = a.attnum \
LEFT JOIN pg_catalog.pg_collation col ON col.oid = a.attcollation \
WHERE n.nspname = $1 \
  AND r.relname = $2 \
  AND r.relkind IN ('r', 'p', 'v', 'm', 'f') \
  AND a.attnum > 0 \
  AND NOT a.attisdropped \
ORDER BY a.attnum";

/// Lists primary-key and unique constraints for a table in schema `$1` named `$2`.
pub const TABLE_KEY_CONSTRAINTS_SQL: &str = "\
SELECT con.conname::text, \
CASE con.contype WHEN 'p' THEN 'PRIMARY KEY' ELSE 'UNIQUE' END, \
a.attname::text, \
k.ord::int \
FROM pg_catalog.pg_constraint con \
JOIN pg_catalog.pg_class r ON r.oid = con.conrelid \
JOIN pg_catalog.pg_namespace n ON n.oid = r.relnamespace \
JOIN LATERAL unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord) ON true \
JOIN pg_catalog.pg_attribute a ON a.attrelid = r.oid AND a.attnum = k.attnum AND NOT a.attisdropped \
WHERE n.nspname = $1 \
  AND r.relname = $2 \
  AND con.contype IN ('p', 'u') \
ORDER BY con.contype, con.conname, k.ord";

/// Process list from `pg_stat_activity`.
///
/// `usename`/`datname`/`state`/`query` are cast to `text`, and `pid` to
/// `bigint`. KingbaseES may advertise a non-standard OID for the `name` type,
/// and may return `pid` as int8; uncast `Row::get` then panics and aborts the
/// Tokio runtime.
pub const PROCESS_LIST_SQL: &str = "\
SELECT pid::bigint, usename::text, coalesce(client_addr::text, ''), datname::text, state::text, \
coalesce(EXTRACT(EPOCH FROM (now() - query_start))::bigint, 0), query::text \
FROM pg_stat_activity";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_queries_use_pg_catalog_and_bind_schema() {
        for sql in [LIST_OBJECTS_SQL, TABLE_COLUMNS_SQL, TABLE_KEY_CONSTRAINTS_SQL] {
            assert!(sql.contains("n.nspname = $1"));
            assert!(sql.contains("pg_catalog."));
            assert!(!sql.contains("information_schema."));
            assert!(!sql.contains("datname"));
            assert!(!sql.contains("current_database"));
        }
        assert!(TABLE_COLUMNS_SQL.contains("r.relname = $2"));
        assert!(TABLE_KEY_CONSTRAINTS_SQL.contains("r.relname = $2"));
        assert_eq!(DEFAULT_SCHEMA, "public");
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
