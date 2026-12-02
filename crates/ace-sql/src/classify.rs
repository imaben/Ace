use ace_driver::query::StatementKind;
use regex::Regex;
use std::sync::OnceLock;

fn first_keyword(sql: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?is)^\s*(?:/\*.*?\*/\s*|--[^\n]*\n\s*|#.*\n\s*)*([a-zA-Z]+)").unwrap()
    });
    re.captures(sql)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_uppercase())
        .unwrap_or_default()
}

pub fn classify_sql(sql: &str) -> StatementKind {
    match first_keyword(sql).as_str() {
        "SELECT" | "WITH" | "TABLE" | "VALUES" => StatementKind::Select,
        "INSERT" => StatementKind::Insert,
        "UPDATE" => StatementKind::Update,
        "DELETE" => StatementKind::Delete,
        "REPLACE" => StatementKind::Replace,
        "CREATE" => StatementKind::Create,
        "ALTER" => StatementKind::Alter,
        "DROP" => StatementKind::Drop,
        "TRUNCATE" => StatementKind::Truncate,
        "SHOW" => StatementKind::Show,
        "DESCRIBE" | "DESC" => StatementKind::Describe,
        "EXPLAIN" | "ANALYZE" => StatementKind::Explain,
        "USE" => StatementKind::Use,
        "SET" => StatementKind::Set,
        "CALL" => StatementKind::Call,
        "BEGIN" | "START" | "COMMIT" | "ROLLBACK" | "SAVEPOINT" => StatementKind::Transaction,
        _ => StatementKind::Other,
    }
}

/// A parsed schema/table reference from a FROM clause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRef {
    pub database: Option<String>,
    pub table: String,
}

/// Heuristic: a SELECT that references exactly one base table (no JOIN) may be editable.
pub fn is_single_table_select(sql: &str) -> Option<String> {
    updatable_select_table(sql).ok().map(|t| match t.database {
        Some(db) => format!("{db}.{}", t.table),
        None => t.table,
    })
}

/// Inspect a statement and, if it is a safely updatable single-table SELECT,
/// return the target table. Otherwise return a clear reason.
pub fn updatable_select_table(sql: &str) -> Result<TableRef, String> {
    let kind = classify_sql(sql);
    if kind != StatementKind::Select {
        return Err("Cannot update: the statement is not a SELECT".into());
    }
    if first_keyword(sql) == "WITH" {
        return Err("Cannot update: CTE / WITH queries are not safely updatable".into());
    }

    let upper = sql.to_uppercase();
    if contains_sql_keyword(&upper, "JOIN") {
        return Err("Cannot update: JOIN queries are not safely updatable".into());
    }
    for kw in ["UNION", "INTERSECT", "EXCEPT"] {
        if contains_sql_keyword(&upper, kw) {
            return Err(format!(
                "Cannot update: queries with {kw} are not safely updatable"
            ));
        }
    }
    if contains_sql_keyword(&upper, "GROUP") && upper.contains("GROUP BY") {
        return Err("Cannot update: aggregated / GROUP BY results are not safely updatable".into());
    }
    if contains_sql_keyword(&upper, "HAVING") {
        return Err("Cannot update: queries with HAVING are not safely updatable".into());
    }
    if contains_sql_keyword(&upper, "OVER") {
        return Err("Cannot update: window-function results are not safely updatable".into());
    }

    static FROM_KW: OnceLock<Regex> = OnceLock::new();
    let from_kw = FROM_KW.get_or_init(|| Regex::new(r"(?is)\bFROM\s+").unwrap());
    let from_match = from_kw
        .find(sql)
        .ok_or_else(|| "Cannot update: could not determine the target table".to_string())?;
    let after_from = sql[from_match.end()..].trim_start();
    if after_from.starts_with('(') {
        return Err("Cannot update: FROM-subquery results are not safely updatable".into());
    }

    static TABLE_RE: OnceLock<Regex> = OnceLock::new();
    let table_re = TABLE_RE.get_or_init(|| {
        Regex::new(
            r#"(?is)^(?:((?:`[^`]+`|"[^"]+"|\[[^\]]+\]|[A-Za-z_][A-Za-z0-9_$]*))\s*\.\s*)?((?:`[^`]+`|"[^"]+"|\[[^\]]+\]|[A-Za-z_][A-Za-z0-9_$]*))"#,
        )
        .unwrap()
    });
    let caps = table_re
        .captures(after_from)
        .ok_or_else(|| "Cannot update: could not determine the target table".to_string())?;

    let database = caps.get(1).map(|m| unquote_ident(m.as_str()));
    let table = unquote_ident(caps.get(2).map(|m| m.as_str()).unwrap_or_default());
    if table.is_empty() {
        return Err("Cannot update: could not determine the target table".into());
    }

    // Reject comma-style multi-table FROM (FROM a, b).
    let after_table = &after_from[caps.get(0).unwrap().end()..];
    if starts_with_comma_table(after_table) {
        return Err("Cannot update: multi-table FROM clauses are not safely updatable".into());
    }

    Ok(TableRef { database, table })
}

fn contains_sql_keyword(upper_sql: &str, keyword: &str) -> bool {
    static CACHE: OnceLock<std::sync::Mutex<Vec<(String, Regex)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, re)) = guard.iter().find(|(k, _)| k == keyword) {
        return re.is_match(upper_sql);
    }
    let re = Regex::new(&format!(r"\b{}\b", keyword)).expect("keyword regex");
    let matched = re.is_match(upper_sql);
    guard.push((keyword.to_string(), re));
    matched
}

fn unquote_ident(s: &str) -> String {
    let s = s.trim();
    if s.len() >= 2 {
        let bytes = s.as_bytes();
        let last = s.len() - 1;
        if bytes[0] == b'`' && bytes[last] == b'`' {
            return s[1..last].replace("``", "`");
        }
        if bytes[0] == b'"' && bytes[last] == b'"' {
            return s[1..last].replace("\"\"", "\"");
        }
        if bytes[0] == b'[' && bytes[last] == b']' {
            return s[1..last].to_string();
        }
    }
    s.to_string()
}

fn starts_with_comma_table(after_table: &str) -> bool {
    let mut rest = after_table.trim_start();
    // Optional alias: [AS] ident
    static ALIAS_RE: OnceLock<Regex> = OnceLock::new();
    let re = ALIAS_RE.get_or_init(|| {
        Regex::new(r#"(?is)^(AS\s+)?(?:`[^`]+`|"[^"]+"|\[[^\]]+\]|[A-Za-z_][A-Za-z0-9_$]*)\s*"#)
            .unwrap()
    });
    const RESERVED: &[&str] = &[
        "WHERE",
        "ORDER",
        "GROUP",
        "HAVING",
        "LIMIT",
        "OFFSET",
        "WINDOW",
        "UNION",
        "INTERSECT",
        "EXCEPT",
        "FOR",
        "INTO",
        "RETURNING",
        "FETCH",
        "ON",
    ];
    if let Some(caps) = re.captures(rest) {
        let token = caps.get(0).map(|m| m.as_str().trim()).unwrap_or_default();
        let name = token
            .trim_start_matches("AS")
            .trim_start_matches("as")
            .trim_start_matches("As")
            .trim();
        let bare = unquote_ident(name).to_uppercase();
        if !RESERVED.contains(&bare.as_str()) {
            rest = rest[caps.get(0).unwrap().end()..].trim_start();
        }
    }
    rest.starts_with(',')
}

pub fn is_read_only(sql: &str) -> bool {
    !classify_sql(sql).is_mutating()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_select() {
        assert_eq!(classify_sql("  select * from t"), StatementKind::Select);
        assert_eq!(
            classify_sql("WITH x AS (SELECT 1) SELECT * FROM x"),
            StatementKind::Select
        );
    }

    #[test]
    fn single_table() {
        assert_eq!(
            is_single_table_select("SELECT * FROM users").as_deref(),
            Some("users")
        );
        assert!(is_single_table_select("SELECT * FROM a JOIN b ON 1=1").is_none());
        assert!(is_single_table_select("SELECT * FROM a UNION SELECT * FROM b").is_none());
        assert!(is_single_table_select("DELETE FROM users").is_none());
    }

    #[test]
    fn updatable_select_handles_quotes_and_rejects_unsafe() {
        assert_eq!(
            updatable_select_table("SELECT * from tbl_teacher where name = '肖梅'").unwrap(),
            TableRef {
                database: None,
                table: "tbl_teacher".into()
            }
        );
        assert_eq!(
            updatable_select_table("SELECT * FROM `classroom-recorder`.`tbl_teacher`").unwrap(),
            TableRef {
                database: Some("classroom-recorder".into()),
                table: "tbl_teacher".into()
            }
        );
        assert_eq!(
            updatable_select_table("SELECT id, name FROM users u WHERE id = 1")
                .unwrap()
                .table,
            "users"
        );
        assert!(updatable_select_table("WITH x AS (SELECT 1) SELECT * FROM x").is_err());
        assert!(updatable_select_table("SELECT * FROM a, b").is_err());
        assert!(updatable_select_table("SELECT * FROM (SELECT * FROM t) x").is_err());
        assert!(updatable_select_table("SELECT COUNT(*) FROM t GROUP BY id").is_err());
        assert!(updatable_select_table("SELECT id, RANK() OVER (ORDER BY id) FROM t").is_err());
    }

    #[test]
    fn classify_skips_leading_comments_and_covers_kinds() {
        assert_eq!(
            classify_sql("/* note */\nDELETE FROM t"),
            StatementKind::Delete
        );
        assert_eq!(classify_sql("EXPLAIN SELECT 1"), StatementKind::Explain);
        assert_eq!(classify_sql("USE app"), StatementKind::Use);
        assert_eq!(classify_sql("BEGIN"), StatementKind::Transaction);
        assert_eq!(classify_sql("SHOW TABLES"), StatementKind::Show);
        assert!(is_read_only("SELECT 1"));
        assert!(!is_read_only("UPDATE t SET a = 1"));
        assert_eq!(classify_sql(""), StatementKind::Other);
    }
}
