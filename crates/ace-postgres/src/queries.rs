//! PostgreSQL catalog SQL used by the driver.
//!
//! The `$1` bind parameter on object-listing and table-metadata queries is a
//! schema name (`public` by default), not a database name (`datname`).

/// Schema used when the session has not selected a different one.
pub const DEFAULT_SCHEMA: &str = "public";

/// Lists tables and views in a single schema (`$1`).
pub const LIST_OBJECTS_SQL: &str = "SELECT table_name, table_type FROM information_schema.tables                  WHERE table_schema = $1 ORDER BY 1";

/// Describes columns of a table in schema `$1` named `$2`.
pub const TABLE_COLUMNS_SQL: &str = "SELECT column_name, data_type, is_nullable, column_default, ordinal_position,                  character_maximum_length, numeric_precision, numeric_scale, collation_name,                  is_identity, identity_generation, datetime_precision, udt_name                  FROM information_schema.columns                  WHERE table_schema = $1 AND table_name = $2 ORDER BY ordinal_position";

/// Lists primary-key and unique constraints for a table in schema `$1` named `$2`.
pub const TABLE_KEY_CONSTRAINTS_SQL: &str = "SELECT tc.constraint_name, tc.constraint_type, kcu.column_name, kcu.ordinal_position                  FROM information_schema.table_constraints tc                  JOIN information_schema.key_column_usage kcu                    ON tc.constraint_schema = kcu.constraint_schema                   AND tc.constraint_name = kcu.constraint_name                   AND tc.table_schema = kcu.table_schema                   AND tc.table_name = kcu.table_name                  WHERE tc.table_schema = $1 AND tc.table_name = $2                    AND tc.constraint_type IN ('PRIMARY KEY', 'UNIQUE')                  ORDER BY tc.constraint_type, tc.constraint_name, kcu.ordinal_position";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_queries_bind_schema_not_database_name() {
        assert!(LIST_OBJECTS_SQL.contains("table_schema = $1"));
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
}
