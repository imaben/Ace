use super::*;
use ace_driver::ColumnMeta;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
const PAGE: usize = 128;
type Row = Vec<Value>;

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Counts {
    pub insert: u64,
    pub update: u64,
    pub keep: u64,
    pub equal: u64,
    pub examples: Vec<String>,
    pub insert_sql: Option<String>,
    pub update_sql: Option<String>,
    digest: [u8; 32],
}

struct Pages<'a> {
    end: &'a Endpoint,
    projection: String,
    key: String,
    table: String,
    rows: VecDeque<Row>,
    after: Option<i128>,
    done: bool,
    lock: bool,
}

fn key(row: &Row) -> AceResult<i128> {
    match row.first() {
        Some(Value::I64(n)) => Ok(*n as i128),
        Some(Value::U64(n)) => Ok(*n as i128),
        Some(Value::String(s)) => s.parse().map_err(|_| AceError::msg("Invalid integer key")),
        _ => Err(AceError::msg("Expected non-null integer key")),
    }
}

impl<'a> Pages<'a> {
    fn new(end: &'a Endpoint, name: &str, cols: &[&ColumnMeta], lock: bool) -> Self {
        let d = end.conn.dialect();
        let projection = cols
            .iter()
            .map(|c| {
                let q = d.quote_ident(&c.name);
                match end.engine() {
                    EngineKind::Sqlite => q,
                    EngineKind::Mysql | EngineKind::MariaDb => format!("HEX(CAST({q} AS BINARY))"),
                    _ => format!("{q}::text"),
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        Self {
            end,
            projection,
            key: d.quote_ident(&cols[0].name),
            table: end.name(name),
            rows: VecDeque::new(),
            after: None,
            done: false,
            lock,
        }
    }
    async fn peek(&mut self, cancel: &CancelToken) -> AceResult<Option<i128>> {
        if self.rows.is_empty() && !self.done {
            let filter = self
                .after
                .map(|k| format!(" WHERE {} > {k}", self.key))
                .unwrap_or_default();
            let lock = if self.lock && self.end.engine() != EngineKind::Sqlite {
                " FOR UPDATE"
            } else {
                ""
            };
            let sql = format!(
                "SELECT {} FROM {} AS sync_rows{filter} ORDER BY sync_rows.{} ASC LIMIT {PAGE}{lock}",
                self.projection, self.table, self.key
            );
            let mut rows = self.end.query(&sql, cancel).await?;
            self.done = rows.len() < PAGE;
            for row in &mut rows {
                if matches!(self.end.engine(), EngineKind::Mysql | EngineKind::MariaDb) {
                    for (i, v) in row.iter_mut().enumerate() {
                        if matches!(v, Value::Null) {
                            continue;
                        }
                        let bytes = hex::decode(
                            v.as_str()
                                .ok_or_else(|| AceError::msg("Expected hex value"))?,
                        )
                        .map_err(|_| AceError::msg("Invalid hex"))?;
                        *v = if i == 0 {
                            Value::String(
                                String::from_utf8(bytes)
                                    .map_err(|_| AceError::msg("Invalid key"))?,
                            )
                        } else {
                            Value::Bytes(bytes)
                        };
                    }
                }
                let n = key(row)?;
                if self.after.is_some_and(|k| n <= k) {
                    return Err(AceError::msg("Unstable key order"));
                }
                self.after = Some(n);
            }
            self.rows = rows.into();
        }
        self.rows.front().map(key).transpose()
    }
}

fn columns(t: &TablePlan) -> AceResult<Vec<&ColumnMeta>> {
    let dst = t
        .target
        .as_ref()
        .ok_or_else(|| AceError::msg("Create target table first"))?;
    let src = &t.source;
    let mut cols: Vec<_> = src.columns.iter().collect();
    cols.sort_by_key(|c| !c.primary_key);
    let pk = cols[0];
    if !pk.primary_key
        || cols.iter().skip(1).any(|c| c.primary_key)
        || !matches!(
            pk.data_type.to_ascii_lowercase().as_str(),
            "integer" | "int" | "bigint" | "smallint" | "tinyint" | "mediumint"
        )
    {
        return Err(AceError::msg("Requires a single integer primary key"));
    }
    for c in &cols {
        let Some(other) = dst.columns.iter().find(|x| x.name == c.name) else {
            return Err(AceError::msg(format!("Missing column: {}", c.name)));
        };
        if c.primary_key != other.primary_key
            || !c.full_type.eq_ignore_ascii_case(&other.full_type)
            || c.charset != other.charset
            || !schema::builtin(&c.full_type)
            || other.extra.as_deref().is_some_and(|s| {
                !matches!(
                    s.to_lowercase().as_str(),
                    "" | "auto_increment"
                        | "identity by default"
                        | "identity always"
                        | "default_generated"
                )
            })
        {
            return Err(AceError::msg(format!(
                "Incompatible / generated column: {}",
                c.name
            )));
        }
    }
    for c in &dst.columns {
        if !cols.iter().any(|s| s.name == c.name)
            && (c.primary_key
                || !c.nullable && c.default.is_none()
                || c.extra.as_deref().is_some_and(|s| !s.is_empty()))
        {
            return Err(AceError::msg(format!(
                "Required or generated target column: {}",
                c.name
            )));
        }
    }
    Ok(cols)
}

async fn preflight(pair: &Pair, t: &TablePlan, cancel: &CancelToken) -> AceResult<()> {
    let dst = t
        .target
        .as_ref()
        .ok_or_else(|| AceError::msg("Create target table first"))?;
    let end = &pair.target;
    if matches!(end.engine(), EngineKind::Mysql | EngineKind::MariaDb)
        && !dst
            .engine
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("innodb"))
    {
        return Err(AceError::msg("Target must use InnoDB"));
    }
    let triggers = if end.engine().is_postgres_family() {
        let rel = end.conn.dialect().quote_string(&end.name(&t.name));
        !end.query(&format!("SELECT 1 FROM pg_trigger WHERE tgrelid={rel}::regclass AND NOT tgisinternal LIMIT 1"),cancel).await?.is_empty()
            || dst.create_options.as_deref().is_some_and(|s|s.contains("complex table"))
    } else if end.engine() == EngineKind::Sqlite {
        let table = end.conn.dialect().quote_string(&t.name);
        !end.query(
            &format!("SELECT 1 FROM pragma_table_xinfo({table}) WHERE hidden<>0"),
            cancel,
        )
        .await?
        .is_empty()
            || !end
                .conn
                .list_triggers(&end.schema, &t.name)
                .await?
                .is_empty()
    } else {
        let table = hex::encode(t.name.as_bytes());
        let schema = hex::encode(end.schema.as_bytes());
        !end.query(&format!("SELECT 1 FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA=0x{schema} AND EVENT_OBJECT_TABLE=0x{table} LIMIT 1"),cancel).await?.is_empty()
    };
    if triggers {
        return Err(AceError::msg(
            "Triggers, generated columns or special tables require manual review",
        ));
    }
    Ok(())
}

fn statement(
    engine: EngineKind,
    d: &dyn ace_driver::Dialect,
    table: &str,
    cols: &[&ColumnMeta],
    row: &Row,
    old: Option<&Row>,
) -> (String, Row) {
    let mut params = vec![];
    let mut bind = |i: usize| {
        params.push(row[i].clone());
        if engine.is_postgres_family() {
            format!("(${}::text)::{}", params.len(), cols[i].full_type)
        } else {
            "?".into()
        }
    };
    let q = |i: usize| d.quote_ident(&cols[i].name);
    let conflict = if engine == EngineKind::Sqlite {
        " OR ABORT"
    } else {
        ""
    };
    let sql = if let Some(old) = old {
        let set = (1..cols.len())
            .filter(|&i| row[i] != old[i])
            .map(|i| format!("{}={}", q(i), bind(i)))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "UPDATE{conflict} {table} SET {set} WHERE {}={}",
            q(0),
            bind(0)
        )
    } else {
        let names = (0..cols.len()).map(q).collect::<Vec<_>>().join(", ");
        let values = (0..cols.len()).map(bind).collect::<Vec<_>>().join(", ");
        let override_id = if engine.is_postgres_family()
            && cols
                .iter()
                .any(|c| c.extra.as_deref() == Some("identity always"))
        {
            " OVERRIDING SYSTEM VALUE"
        } else {
            ""
        };
        format!("INSERT{conflict} INTO {table} ({names}){override_id} VALUES ({values})")
    };
    (sql, params)
}

async fn write(end: &Endpoint, sql: &str, params: &[Value]) -> AceResult<()> {
    if end.conn.execute_bound(sql, params).await? != 1 {
        return Err(AceError::msg("Unexpected affected row count"));
    }
    Ok(())
}

async fn scan(
    pair: &Pair,
    t: &TablePlan,
    cancel: &CancelToken,
    write_mode: Option<Mode>,
    lock: bool,
) -> AceResult<Counts> {
    let cols = columns(t)?;
    let mut a = Pages::new(&pair.source, &t.name, &cols, false);
    let mut b = Pages::new(&pair.target, &t.name, &cols, lock);
    let mut result = Counts::default();
    let dialect = pair.target.conn.dialect();
    let engine = pair.target.engine();
    let mut hash = Sha256::new();
    loop {
        check(cancel)?;
        let (left, right) = (a.peek(cancel).await?, b.peek(cancel).await?);
        let Some(id) = left.into_iter().chain(right).min() else {
            break;
        };
        let src = if left == Some(id) {
            a.rows.pop_front()
        } else {
            None
        };
        let dst = if right == Some(id) {
            b.rows.pop_front()
        } else {
            None
        };
        for r in [&src, &dst] {
            hash.update([u8::from(r.is_some())]);
            for v in r.iter().flatten() {
                match v {
                    Value::Null => hash.update([0]),
                    Value::I64(n) => {
                        hash.update([1]);
                        hash.update(n.to_le_bytes());
                    }
                    Value::U64(n) => {
                        hash.update([2]);
                        hash.update(n.to_le_bytes());
                    }
                    Value::F64(n) if n.is_finite() => {
                        hash.update([3]);
                        hash.update(n.to_le_bytes());
                    }
                    Value::Bytes(bytes) => {
                        hash.update([4]);
                        hash.update(bytes.len().to_le_bytes());
                        hash.update(bytes);
                    }
                    Value::String(s) if !s.contains('\u{fffd}') => {
                        hash.update([5]);
                        hash.update(s.len().to_le_bytes());
                        hash.update(s.as_bytes());
                    }
                    _ => return Err(AceError::msg("Cannot guarantee lossless conversion")),
                }
            }
        }
        let example = match (&src, &dst) {
            (Some(row), None) => {
                result.insert += 1;
                if write_mode.is_some() || result.insert_sql.is_none() {
                    let (sql, params) =
                        statement(engine, dialect.as_ref(), &b.table, &cols, row, None);
                    if write_mode.is_some() {
                        write(&pair.target, &sql, &params).await?;
                    }
                    result.insert_sql.get_or_insert(sql);
                }
                format!("+ {id}")
            }
            (None, Some(_)) => {
                result.keep += 1;
                format!("= {id} (target only)")
            }
            (Some(row), Some(old)) if row != old => {
                result.update += 1;
                if write_mode == Some(Mode::Merge) || result.update_sql.is_none() {
                    let (sql, params) =
                        statement(engine, dialect.as_ref(), &b.table, &cols, row, Some(old));
                    if write_mode == Some(Mode::Merge) {
                        write(&pair.target, &sql, &params).await?;
                    }
                    result.update_sql.get_or_insert(sql);
                }
                let names = cols
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| row[*i] != old[*i])
                    .map(|(_, c)| c.name.as_str())
                    .collect::<Vec<_>>();
                format!("~ {id} [{}]", names.join(", "))
            }
            _ => {
                result.equal += 1;
                continue;
            }
        };
        if result.examples.len() < 6 {
            result.examples.push(example);
        }
    }
    result.digest = hash.finalize().into();
    Ok(result)
}

pub(super) async fn compare(pair: &Pair, t: &TablePlan, cancel: &CancelToken) -> AceResult<Counts> {
    preflight(pair, t, cancel).await?;
    scan(pair, t, cancel, None, false).await
}

/// Explicit PostgreSQL keys bypass nextval. Only advance a table-owned increasing
/// sequence under the target table lock. RESTART participates in rollback.
async fn advance_sequences(end: &Endpoint, t: &TablePlan, cancel: &CancelToken) -> AceResult<()> {
    let d = end.conn.dialect();
    let table = end.name(&t.name);
    for col in t
        .target
        .iter()
        .flat_map(|m| &m.columns)
        .filter(|c| c.auto_increment)
    {
        let seq=end.query(&format!("SELECT ns.nspname::text,c.relname::text FROM pg_class c
            JOIN pg_namespace ns ON ns.oid=c.relnamespace JOIN pg_sequence s ON s.seqrelid=c.oid
            WHERE c.oid=pg_get_serial_sequence({},{})::regclass AND s.seqincrement=1 AND NOT s.seqcycle",
            d.quote_string(&table),d.quote_string(&col.name)),cancel).await?;
        let Some([Value::String(schema), Value::String(name)]) = seq.first().map(Vec::as_slice)
        else {
            return Err(AceError::msg("Cannot safely advance target sequence"));
        };
        let seq = d.qualified_name(Some(schema), name);
        let rows = end
            .query(
                &format!(
                    "SELECT (m+1)::text FROM (SELECT max({}) AS m FROM {table}) v, {seq}
            WHERE m > last_value OR (m=last_value AND NOT is_called)",
                    d.quote_ident(&col.name)
                ),
                cancel,
            )
            .await?;
        if let Some(row) = rows.first() {
            let next = key(row)?;
            end.command(&format!("ALTER SEQUENCE {seq} RESTART WITH {next}"))
                .await?;
        }
    }
    Ok(())
}

pub(super) async fn apply(
    pair: &Pair,
    t: &TablePlan,
    expected: &Counts,
    mode: Mode,
    cancel: &CancelToken,
) -> AceResult<()> {
    let end = &pair.target;
    end.command(if end.engine() == EngineKind::Sqlite {
        "BEGIN IMMEDIATE"
    } else {
        "BEGIN"
    })
    .await?;
    let result: AceResult<()> = async {
        if end.engine().is_postgres_family() {
            end.command(&format!(
                "LOCK TABLE {} IN SHARE ROW EXCLUSIVE MODE",
                end.name(&t.name)
            ))
            .await?;
        }
        preflight(pair, t, cancel).await?;
        if scan(pair, t, cancel, None, true).await?.digest != expected.digest {
            return Err(AceError::msg("Rows changed since preview"));
        }
        if scan(pair, t, cancel, Some(mode), true).await?.digest != expected.digest {
            return Err(AceError::msg("Rows changed during synchronization"));
        }
        if expected.insert > 0 && end.engine().is_postgres_family() {
            advance_sequences(end, t, cancel).await?;
        }
        let verify = scan(pair, t, cancel, None, false).await?;
        if verify.insert != 0
            || verify.keep != expected.keep
            || verify.update
                != if mode == Mode::Merge {
                    0
                } else {
                    expected.update
                }
        {
            return Err(AceError::msg("Verification failed"));
        }
        check(cancel)
    }
    .await;
    if let Err(e) = result {
        end.command("ROLLBACK")
            .await
            .map_err(|_| AceError::msg("Rollback unconfirmed"))?;
        return Err(e);
    }
    end.command("COMMIT")
        .await
        .map_err(|_| AceError::msg("Commit outcome unknown"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ace_driver::{Dialect, MysqlDialect, PostgresDialect};
    #[tokio::test]
    async fn server_dialects_keep_values_out_of_statements() {
        let db = ace_sqlite::SqliteConnection::connect(&ace_core::ConnectionInfo {
            engine: EngineKind::Sqlite,
            database: Some(":memory:".into()),
            ..Default::default()
        })
        .await
        .unwrap();
        db.execute(
            "CREATE TABLE t(id integer PRIMARY KEY, [select] text)",
            Default::default(),
            Default::default(),
        )
        .await
        .unwrap();
        let meta = db.table_meta("main", "t").await.unwrap();
        let cols = meta.columns.iter().collect::<Vec<_>>();
        let new = vec![Value::String("5".into()), Value::String("O'Brien".into())];
        let old = vec![new[0].clone(), Value::Null];
        for engine in [
            EngineKind::Mysql,
            EngineKind::MariaDb,
            EngineKind::Postgres,
            EngineKind::Kingbase,
        ] {
            let pg = PostgresDialect::new(engine);
            let d: &dyn Dialect = if engine.is_postgres_family() {
                &pg
            } else {
                &MysqlDialect
            };
            let table = d.qualified_name(Some("dst"), "order");
            let (insert, params) = statement(engine, d, &table, &cols, &new, None);
            assert_eq!(params, new);
            assert!(!insert.contains("Brien"));
            let (update, params) = statement(engine, d, &table, &cols, &new, Some(&old));
            assert_eq!(params, [new[1].clone(), new[0].clone()]);
            if engine.is_postgres_family() {
                assert_eq!(
                    update.to_ascii_lowercase(),
                    r#"update "dst"."order" set "select"=($1::text)::text where "id"=($2::text)::integer"#
                );
            } else {
                assert_eq!(update, "UPDATE `dst`.`order` SET `select`=? WHERE `id`=?");
            }
        }
    }
}
