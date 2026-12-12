use super::*;
use ace_driver::{ColumnMeta, IndexColumn, IndexMeta};

pub(super) async fn enrich(
    end: &Endpoint,
    m: &mut TableMeta,
    cancel: &CancelToken,
) -> AceResult<()> {
    let d = end.conn.dialect();
    if end.engine().is_postgres_family() {
        let rel = d.quote_string(&end.name(&m.name));
        let refs = end
            .query(
                &format!(
                    "SELECT con.conname::text,ns.nspname::text,c.relname::text
            FROM pg_constraint con JOIN pg_class c ON c.oid=con.confrelid
            JOIN pg_namespace ns ON ns.oid=c.relnamespace
            WHERE con.conrelid={rel}::regclass AND con.contype='f' ORDER BY 1"
                ),
                cancel,
            )
            .await?;
        for row in refs {
            m.foreign_keys.push(ace_driver::ForeignKeyMeta {
                name: row[0].to_string(),
                ref_database: Some(row[1].to_string()),
                ref_table: row[2].to_string(),
                columns: vec![],
                ref_columns: vec![],
                on_update: String::new(),
                on_delete: String::new(),
            });
        }
        // Also read ordinary indexes. Preserve unsupported definitions for drift checks.
        let sql = format!(
            "SELECT c.relname::text, pg_get_indexdef(i.indexrelid)::text,
            (i.indisunique OR i.indpred IS NOT NULL OR i.indexprs IS NOT NULL
             OR a.amname <> 'btree' OR NOT i.indisvalid)::text,
            att.attname::text, pg_get_indexdef(i.indexrelid,k.n,true)::text, i.indisunique::text
            FROM pg_index i JOIN pg_class c ON c.oid=i.indexrelid
            JOIN pg_am a ON a.oid=c.relam
            CROSS JOIN LATERAL generate_series(1,i.indnatts) k(n)
            LEFT JOIN pg_attribute att ON att.attrelid=i.indrelid AND att.attnum=i.indkey[k.n-1]
            WHERE i.indrelid={rel}::regclass AND NOT i.indisprimary ORDER BY 1,k.n"
        );
        for row in end.query(&sql, cancel).await? {
            let name = row[0].as_str().unwrap_or_default();
            if m.indexes.iter().any(|i| i.name == name && i.unique) {
                continue;
            }
            let col = row[3].as_str().unwrap_or_default();
            let def = row[4].as_str().unwrap_or_default();
            let simple = row[2].as_str() == Some("false")
                && !col.is_empty()
                && (def == col || def == d.quote_ident(col))
                && !row[1].as_str().unwrap_or("").contains(" INCLUDE ");
            if !m.indexes.iter().any(|i| i.name == name) {
                m.indexes.push(IndexMeta {
                    name: name.into(),
                    primary: false,
                    unique: row[5].as_str() == Some("true"),
                    columns: vec![],
                    index_type: "BTREE".into(),
                    comment: None,
                });
            }
            let idx = m.indexes.iter_mut().find(|i| i.name == name).unwrap();
            if !simple {
                idx.index_type = row[1].as_str().unwrap_or("complex").into();
            }
            idx.columns.push(IndexColumn {
                name: col.into(),
                sub_part: None,
                descending: false,
            });
        }
        let flags = end.query(&format!("SELECT pg_get_constraintdef(oid)::text FROM pg_constraint
            WHERE conrelid={rel}::regclass AND contype NOT IN ('p','u','n')
            UNION ALL SELECT 'complex table'::text FROM pg_class WHERE oid={rel}::regclass AND
            (relkind <> 'r' OR relispartition OR relrowsecurity OR relhasrules OR
            EXISTS (SELECT 1 FROM pg_inherits WHERE inhrelid=pg_class.oid OR inhparent=pg_class.oid)) ORDER BY 1"),cancel).await?;
        if !flags.is_empty() {
            m.create_options = Some(format!("{flags:?}"));
        }
        // format_type places precision before the time-zone suffix.
        let types = end
            .query(
                &format!(
                    "SELECT attname::text,format_type(atttypid,atttypmod)::text,
            COALESCE(to_jsonb(a)->>'attgenerated','') FROM pg_attribute a
            WHERE attrelid={rel}::regclass AND attnum>0 AND NOT attisdropped ORDER BY attnum"
                ),
                cancel,
            )
            .await?;
        if types.len() != m.columns.len() {
            return Err(AceError::msg("Incomplete column metadata"));
        }
        for (c, row) in m.columns.iter_mut().zip(types) {
            if row[0].as_str() != Some(&c.name) {
                return Err(AceError::msg("Column metadata changed"));
            }
            c.full_type = row[1].as_str().unwrap_or("").into();
            if row[2].as_str() != Some("") {
                c.extra = Some("generated".into());
            }
        }
    } else if end.engine() == EngineKind::Sqlite {
        for idx in &mut m.indexes {
            let sql = format!(
                "SELECT name,desc,coll FROM pragma_index_xinfo({}) WHERE key=1 ORDER BY seqno",
                d.quote_string(&idx.name)
            );
            let rows = end.query(&sql, cancel).await?;
            let partial = end
                .query(
                    &format!(
                        "SELECT partial FROM pragma_index_list({}) WHERE name={}",
                        d.quote_string(&m.name),
                        d.quote_string(&idx.name)
                    ),
                    cancel,
                )
                .await?;
            if partial != [vec![Value::I64(0)]] || rows.len() != idx.columns.len() {
                idx.index_type = "complex".into();
            }
            for (col, row) in idx.columns.iter_mut().zip(rows) {
                col.descending = row[1] == Value::I64(1);
                if row[2].as_str() != Some("BINARY") {
                    idx.index_type = "complex".into();
                }
            }
        }
    }
    Ok(())
}

// DDL may contain types from another database. Accept only built-in type grammar.
pub(super) fn builtin(raw: &str) -> bool {
    let mut base = raw.trim().to_ascii_lowercase();
    if let Some(start) = base.find('(') {
        let Some(end) = base.find(')') else {
            return false;
        };
        if end <= start + 1
            || !base[start + 1..end]
                .split(',')
                .all(|n| n.trim().parse::<u32>().is_ok())
        {
            return false;
        }
        base.replace_range(start..=end, "");
    }
    matches!(
        base.trim_end_matches(" unsigned"),
        "int"
            | "integer"
            | "smallint"
            | "bigint"
            | "tinyint"
            | "mediumint"
            | "real"
            | "double"
            | "double precision"
            | "float"
            | "numeric"
            | "decimal"
            | "bool"
            | "boolean"
            | "char"
            | "varchar"
            | "character varying"
            | "character"
            | "text"
            | "longtext"
            | "mediumtext"
            | "tinytext"
            | "uuid"
            | "json"
            | "jsonb"
            | "binary"
            | "varbinary"
            | "blob"
            | "mediumblob"
            | "longblob"
            | "tinyblob"
            | "bytea"
            | "date"
            | "datetime"
            | "timestamp"
            | "time"
            | "time without time zone"
            | "time with time zone"
            | "timestamp without time zone"
            | "timestamp with time zone"
    )
}

fn definition(end: &Endpoint, c: &ColumnMeta) -> Option<String> {
    let d = end.conn.dialect();
    if !builtin(&c.full_type)
        || c.extra.as_deref().is_some_and(|e| {
            !matches!(
                e.to_ascii_lowercase().as_str(),
                "" | "auto_increment"
                    | "identity by default"
                    | "identity always"
                    | "default_generated"
            )
        })
    {
        return None;
    }
    let mut sql = format!("{} {}", d.quote_ident(&c.name), c.full_type);
    if let Some(coll) = &c.collation {
        if end.engine().is_postgres_family() {
            return None;
        }
        if let Some(charset) = &c.charset {
            sql.push_str(&format!(" CHARACTER SET {}", d.quote_ident(charset)));
        }
        sql.push_str(&format!(" COLLATE {}", d.quote_ident(coll)));
    }
    if c.auto_increment {
        if end.engine().is_postgres_family() {
            sql.push_str(if c.extra.as_deref() == Some("identity always") {
                " GENERATED ALWAYS AS IDENTITY"
            } else {
                " GENERATED BY DEFAULT AS IDENTITY"
            });
        } else {
            sql.push_str(" AUTO_INCREMENT");
        }
    }
    if !c.nullable {
        sql.push_str(" NOT NULL");
    }
    if let Some(v) = c.default.as_deref().filter(|_| !c.auto_increment) {
        let mysql = matches!(end.engine(), EngineKind::Mysql | EngineKind::MariaDb);
        let literal = if matches!(
            v.to_ascii_uppercase().as_str(),
            "CURRENT_TIMESTAMP" | "CURRENT_TIMESTAMP()" | "CURRENT_DATE" | "CURRENT_TIME"
        ) && matches!(
            c.data_type.as_str(),
            "timestamp" | "datetime" | "date" | "time"
        ) {
            v.into()
        } else if mysql && end.engine() == EngineKind::Mysql {
            if v.contains('\\') || c.extra.as_deref() == Some("DEFAULT_GENERATED") {
                return None;
            }
            d.quote_string(v)
        } else if v.parse::<i128>().is_ok()
            || matches!(v.to_ascii_lowercase().as_str(), "true" | "false" | "null")
        {
            v.into()
        } else {
            let inner = v.strip_prefix('\'')?.strip_suffix('\'')?;
            if inner.contains('\\') || inner.replace("''", "").contains('\'') {
                return None;
            }
            d.quote_string(&inner.replace("''", "'"))
        };
        sql.push_str(&format!(" DEFAULT {literal}"));
    }
    if let Some(comment) = c.comment.as_deref().filter(|s| !s.is_empty()) {
        if comment.contains('\\') || end.engine().is_postgres_family() {
            return None;
        }
        sql.push_str(&format!(" COMMENT {}", d.quote_string(comment)));
    }
    Some(sql)
}

pub(super) fn diff(end: &Endpoint, t: &mut TablePlan) {
    let d = end.conn.dialect();
    let src = &t.source;
    let name = end.name(&t.name);
    let sqlite = end.engine() == EngineKind::Sqlite;
    let complex = src.create_sql.as_deref().unwrap_or("").to_ascii_uppercase();
    let special = complex.contains("CHECK")
        || complex.contains("GENERATED")
        || complex.contains("PARTITION BY")
        || sqlite
            && [
                "VIRTUAL",
                "WITHOUT ROWID",
                "STRICT",
                "COLLATE",
                "CONFLICT",
                "REFERENCES",
                " AS ",
            ]
            .iter()
            .any(|k| complex.contains(k));
    if let Some(dst) = &t.target {
        for c in &src.columns {
            match dst.columns.iter().find(|x| x.name == c.name) {
                None => {
                    if c.nullable && !c.primary_key && !c.auto_increment && !special {
                        if let Some(def) = definition(end, c) {
                            t.ddl.push(format!("ALTER TABLE {name} ADD COLUMN {def}"));
                            continue;
                        }
                    }
                    t.notes
                        .push(format!("+ {} {} · manual", c.name, c.full_type));
                }
                Some(other) if c != other => {
                    let describe = |x: &ColumnMeta| {
                        format!(
                            "{} {} {:?} {} {} #{}",
                            x.full_type,
                            if x.nullable { "NULL" } else { "NOT NULL" },
                            x.default,
                            if x.primary_key { "PK" } else { "" },
                            x.extra.as_deref().unwrap_or(""),
                            x.ordinal_position
                        )
                    };
                    t.notes.push(format!(
                        "{} · {} → {} · manual",
                        c.name,
                        describe(other),
                        describe(c)
                    ));
                }
                _ => (),
            }
        }
        for c in &dst.columns {
            if !src.columns.iter().any(|x| x.name == c.name) {
                t.notes.push(format!("{} · target only", c.name));
            }
        }
        for idx in &dst.indexes {
            if !src.indexes.iter().any(|x| x.name == idx.name) {
                t.notes.push(format!("{} · target index only", idx.name));
            }
        }
        if src.foreign_keys != dst.foreign_keys
            || src.create_options != dst.create_options
            || src.charset != dst.charset
            || src.collation != dst.collation
            || src.comment != dst.comment
            || src.engine != dst.engine
        {
            t.notes
                .push("Table options / constraints differ · manual".into());
        }
    } else {
        let Some(mut defs) = src
            .columns
            .iter()
            .map(|c| definition(end, c))
            .collect::<Option<Vec<_>>>()
        else {
            t.blocked = Some("Complex column definition · create manually".into());
            return;
        };
        let pk: Vec<_> = src.columns.iter().filter(|c| c.primary_key).collect();
        if special
            || !src.foreign_keys.is_empty()
            || pk.len() > 1
            || src.indexes.iter().any(|i| i.unique && !i.primary)
            || src.create_options.as_deref().is_some_and(|s| !s.is_empty())
        {
            t.blocked = Some("Complex table / constraints · create manually".into());
            return;
        }
        if let Some(key) = pk.first() {
            if sqlite && complex.contains("AUTOINCREMENT") {
                let i = src.columns.iter().position(|x| x.name == key.name).unwrap();
                defs[i].push_str(" PRIMARY KEY AUTOINCREMENT");
            } else {
                defs.push(format!("PRIMARY KEY ({})", d.quote_ident(&key.name)));
            }
        }
        let mut sql = format!("CREATE TABLE {name} ({})", defs.join(", "));
        if matches!(end.engine(), EngineKind::Mysql | EngineKind::MariaDb) {
            if !src
                .engine
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("InnoDB"))
            {
                t.blocked = Some("Requires InnoDB".into());
                return;
            }
            sql.push_str(" ENGINE=InnoDB");
            if let Some(charset) = &src.charset {
                sql.push_str(&format!(
                    " DEFAULT CHARACTER SET={}",
                    d.quote_ident(charset)
                ));
            }
            if let Some(coll) = &src.collation {
                sql.push_str(&format!(" COLLATE={}", d.quote_ident(coll)));
            }
        }
        t.ddl.push(sql);
    }
    for i in &src.indexes {
        if let Some(other) = t
            .target
            .as_ref()
            .and_then(|m| m.indexes.iter().find(|x| x.name == i.name))
        {
            if other != i {
                t.notes.push(format!("{} · index differs", i.name));
            }
            continue;
        }
        if i.primary {
            continue;
        }
        if i.unique
            || !i.index_type.eq_ignore_ascii_case("btree")
            || i.columns.is_empty()
            || i.columns.iter().any(|x| {
                x.sub_part.is_some()
                    || x.name.is_empty()
                    || !src.columns.iter().any(|c| c.name == x.name)
                    || t.target.as_ref().is_some_and(|m| {
                        !m.columns.iter().any(|c| c.name == x.name)
                            && !t.ddl.iter().any(|s| {
                                s.starts_with(&format!(
                                    "ALTER TABLE {name} ADD COLUMN {} ",
                                    d.quote_ident(&x.name)
                                ))
                            })
                    })
            })
        {
            t.notes.push(format!("{} · index needs review", i.name));
            continue;
        }
        let cols = i
            .columns
            .iter()
            .map(|x| {
                format!(
                    "{}{}",
                    d.quote_ident(&x.name),
                    if x.descending { " DESC" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        t.ddl.push(format!(
            "CREATE INDEX {} ON {name} ({cols})",
            d.quote_ident(&i.name)
        ));
    }
}
