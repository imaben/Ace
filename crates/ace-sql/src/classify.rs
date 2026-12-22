use ace_driver::query::StatementKind;

fn skip_ws_and_comments(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if let Some(rest) = s.strip_prefix("/*") {
            match rest.find("*/") {
                Some(end) => s = &rest[end + 2..],
                None => return "",
            }
        } else if s.starts_with("--") || s.starts_with('#') {
            match s.find('\n') {
                Some(nl) => s = &s[nl + 1..],
                None => return "",
            }
        } else {
            return s;
        }
    }
}

fn first_keyword(sql: &str) -> String {
    let s = skip_ws_and_comments(sql);
    let end = s
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    s[..end].to_ascii_uppercase()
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

    if contains_sql_keyword(sql, "JOIN") {
        return Err("Cannot update: JOIN queries are not safely updatable".into());
    }
    for kw in ["UNION", "INTERSECT", "EXCEPT"] {
        if contains_sql_keyword(sql, kw) {
            return Err(format!(
                "Cannot update: queries with {kw} are not safely updatable"
            ));
        }
    }
    if contains_sql_keyword(sql, "GROUP") && contains_sql_keyword(sql, "BY") {
        return Err("Cannot update: aggregated / GROUP BY results are not safely updatable".into());
    }
    if contains_sql_keyword(sql, "HAVING") {
        return Err("Cannot update: queries with HAVING are not safely updatable".into());
    }
    if contains_sql_keyword(sql, "OVER") {
        return Err("Cannot update: window-function results are not safely updatable".into());
    }

    let after_from = find_after_from(sql)
        .ok_or_else(|| "Cannot update: could not determine the target table".to_string())?;
    if after_from.starts_with('(') {
        return Err("Cannot update: FROM-subquery results are not safely updatable".into());
    }

    let (first_tok, mut rest) = parse_ident_token(after_from)
        .ok_or_else(|| "Cannot update: could not determine the target table".to_string())?;
    let (database, table) = {
        let trimmed = rest.trim_start();
        if let Some(after_dot) = trimmed.strip_prefix('.') {
            let after_dot = after_dot.trim_start();
            let (second_tok, after_second) = parse_ident_token(after_dot)
                .ok_or_else(|| "Cannot update: could not determine the target table".to_string())?;
            rest = after_second;
            (Some(unquote_ident(first_tok)), unquote_ident(second_tok))
        } else {
            (None, unquote_ident(first_tok))
        }
    };
    if table.is_empty() {
        return Err("Cannot update: could not determine the target table".into());
    }

    // Reject comma-style multi-table FROM (FROM a, b).
    if starts_with_comma_table(rest) {
        return Err("Cannot update: multi-table FROM clauses are not safely updatable".into());
    }

    Ok(TableRef { database, table })
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn contains_sql_keyword(sql: &str, keyword: &str) -> bool {
    let bytes = sql.as_bytes();
    let kw = keyword.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\'' {
                        i += 1;
                        if i < bytes.len() && bytes[i] == b'\'' {
                            i += 1;
                            continue;
                        }
                        break;
                    }
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    i += 1;
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'-' if i + 1 < bytes.len() && bytes[i + 1] == b'-' => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            _ => {
                if i + kw.len() <= bytes.len()
                    && bytes[i..i + kw.len()].eq_ignore_ascii_case(kw)
                    && (i == 0 || !is_word_byte(bytes[i - 1]))
                    && (i + kw.len() == bytes.len() || !is_word_byte(bytes[i + kw.len()]))
                {
                    return true;
                }
                i += 1;
            }
        }
    }
    false
}

fn find_after_from(sql: &str) -> Option<&str> {
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i + 4 < bytes.len() {
        if bytes[i] == b'\'' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\'' {
                    i += 1;
                    if i < bytes.len() && bytes[i] == b'\'' {
                        i += 1;
                        continue;
                    }
                    break;
                }
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            continue;
        }
        if bytes[i..i + 4].eq_ignore_ascii_case(b"FROM")
            && (i == 0 || !is_word_byte(bytes[i - 1]))
            && bytes[i + 4].is_ascii_whitespace()
        {
            return Some(sql[i + 4..].trim_start());
        }
        i += 1;
    }
    None
}

fn parse_ident_token(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let &first = bytes.first()?;
    match first {
        b'`' | b'"' => {
            let mut i = 1;
            while i < bytes.len() {
                if bytes[i] == first {
                    if i + 1 < bytes.len() && bytes[i + 1] == first {
                        i += 2;
                        continue;
                    }
                    return Some((&s[..=i], &s[i + 1..]));
                }
                i += 1;
            }
            None
        }
        b'[' => {
            let close = s[1..].find(']')?;
            let end = close + 2;
            Some((&s[..end], &s[end..]))
        }
        b if b.is_ascii_alphabetic() || b == b'_' => {
            let end = bytes
                .iter()
                .take_while(|&&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$')
                .count();
            Some((&s[..end], &s[end..]))
        }
        _ => None,
    }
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
    if let Some((tok, after_tok)) = parse_ident_token(rest) {
        if tok.eq_ignore_ascii_case("AS") && after_tok.starts_with(char::is_whitespace) {
            if let Some((_, after_alias)) = parse_ident_token(after_tok.trim_start()) {
                rest = after_alias.trim_start();
            }
        } else {
            let bare = unquote_ident(tok).to_ascii_uppercase();
            if !RESERVED.contains(&bare.as_str()) {
                rest = after_tok.trim_start();
            }
        }
    }
    rest.starts_with(',')
}

pub fn is_read_only(sql: &str) -> bool {
    !classify_sql(sql).is_mutating()
}

/// What the object browser should reload after a successful SQL script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogRefresh {
    None,
    Objects,
    Databases,
}

impl CatalogRefresh {
    fn max(self, other: Self) -> Self {
        match (self, other) {
            (Self::Databases, _) | (_, Self::Databases) => Self::Databases,
            (Self::Objects, _) | (_, Self::Objects) => Self::Objects,
            _ => Self::None,
        }
    }
}

/// Decide whether executing `sql` can change the sidebar object list or database list.
pub fn catalog_refresh_for_sql(sql: &str) -> CatalogRefresh {
    let mut refresh = CatalogRefresh::None;
    for statement in crate::split::split_statements(sql) {
        refresh = refresh.max(catalog_refresh_for_statement(&statement.sql));
    }
    refresh
}

fn catalog_refresh_for_statement(sql: &str) -> CatalogRefresh {
    let keyword = first_keyword(sql);
    match keyword.as_str() {
        "CREATE" | "DROP" => {
            if creates_or_drops_database(sql) {
                CatalogRefresh::Databases
            } else {
                CatalogRefresh::Objects
            }
        }
        "ALTER" | "RENAME" | "USE" => CatalogRefresh::Objects,
        _ => CatalogRefresh::None,
    }
}

fn creates_or_drops_database(sql: &str) -> bool {
    let rest = skip_ws_and_comments(sql);
    let mut words = rest.split_whitespace();
    let Some(verb) = words.next() else {
        return false;
    };
    if !verb.eq_ignore_ascii_case("CREATE") && !verb.eq_ignore_ascii_case("DROP") {
        return false;
    }
    matches!(
        words.next().map(|w| w.to_ascii_uppercase()).as_deref(),
        Some("DATABASE" | "SCHEMA")
    )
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
        // Keywords inside string literals must not trigger false positives.
        assert_eq!(
            updatable_select_table("SELECT * FROM users WHERE note = 'please join us'")
                .unwrap()
                .table,
            "users"
        );
        assert!(updatable_select_table("WITH x AS (SELECT 1) SELECT * FROM x").is_err());
        assert!(updatable_select_table("SELECT * FROM a, b").is_err());
        assert!(updatable_select_table("SELECT * FROM a AS t1, b").is_err());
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

    #[test]
    fn catalog_refresh_detects_ddl_and_use() {
        assert_eq!(
            catalog_refresh_for_sql("CREATE TABLE items (id INT)"),
            CatalogRefresh::Objects
        );
        assert_eq!(
            catalog_refresh_for_sql("SELECT 1; DROP VIEW v; SELECT 2"),
            CatalogRefresh::Objects
        );
        assert_eq!(
            catalog_refresh_for_sql("CREATE DATABASE shop"),
            CatalogRefresh::Databases
        );
        assert_eq!(
            catalog_refresh_for_sql("USE shop"),
            CatalogRefresh::Objects
        );
        assert_eq!(
            catalog_refresh_for_sql("RENAME TABLE a TO b"),
            CatalogRefresh::Objects
        );
        assert_eq!(catalog_refresh_for_sql("SELECT * FROM t"), CatalogRefresh::None);
        assert_eq!(
            catalog_refresh_for_sql("INSERT INTO t VALUES (1)"),
            CatalogRefresh::None
        );
    }
}
