//! One-way synchronization on dedicated connections.

mod data;
mod schema;

use ace_core::{AceError, AceResult, EngineKind, Value};
use ace_driver::{CancelToken, Connection, ObjectKind, TableMeta};
pub use data::Counts;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Structure,
    Insert,
    Merge,
}

#[derive(Clone)]
pub struct Endpoint {
    pub conn: Arc<dyn Connection>,
    pub schema: String,
}

impl Endpoint {
    fn engine(&self) -> EngineKind {
        self.conn.info().engine
    }
    fn name(&self, table: &str) -> String {
        self.conn
            .dialect()
            .qualified_name(Some(&self.schema), table)
    }
    async fn query(&self, sql: &str, cancel: &CancelToken) -> AceResult<Vec<Vec<Value>>> {
        check(cancel)?;
        Ok(self
            .conn
            .execute(sql, Default::default(), cancel.child())
            .await?
            .rows)
    }
    async fn command(&self, sql: &str) -> AceResult<()> {
        self.query(sql, &CancelToken::new()).await.map(|_| ())
    }
}

fn check(cancel: &CancelToken) -> AceResult<()> {
    if cancel.is_cancelled() {
        Err(AceError::Cancelled)
    } else {
        Ok(())
    }
}

#[derive(Clone)]
pub struct Pair {
    source: Endpoint,
    target: Endpoint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePlan {
    pub name: String,
    pub notes: Vec<String>,
    pub ddl: Vec<String>,
    omitted: std::collections::BTreeSet<usize>,
    pub counts: Option<Counts>,
    pub blocked: Option<String>,
    source: TableMeta,
    target: Option<TableMeta>,
}

impl TablePlan {
    pub fn selected(&self, index: usize) -> bool {
        index < self.ddl.len() && !self.omitted.contains(&index)
    }
    fn statements(&self) -> impl Iterator<Item = &String> {
        self.ddl
            .iter()
            .enumerate()
            .filter(|(i, _)| self.selected(*i))
            .map(|(_, sql)| sql)
    }
    pub fn pending(&self, mode: Mode) -> bool {
        self.blocked.is_none()
            && (self.statements().next().is_some()
                || self
                    .counts
                    .as_ref()
                    .is_some_and(|c| c.insert > 0 || mode == Mode::Merge && c.update > 0))
    }
}

#[derive(Clone)]
pub struct Plan {
    pair: Pair,
    mode: Mode,
    tables: Vec<TablePlan>,
}

impl Plan {
    /// Index creation follows the selected column additions. A missing table
    /// must be created before any of its indexes can be selected.
    pub fn toggle(&mut self, table: usize, index: usize) {
        let Some(t) = self.tables.get_mut(table) else {
            return;
        };
        if index >= t.ddl.len() {
            return;
        }
        if t.omitted.remove(&index) {
            if t.ddl[index].starts_with("CREATE INDEX ") {
                t.omitted.retain(|i| t.ddl[*i].starts_with("CREATE INDEX "));
            }
        } else {
            t.omitted.insert(index);
            if !t.ddl[index].starts_with("CREATE INDEX ") {
                for (i, sql) in t.ddl.iter().enumerate() {
                    if sql.starts_with("CREATE INDEX ") {
                        t.omitted.insert(i);
                    }
                }
            }
        }
    }
    pub fn tables(&self) -> &[TablePlan] {
        &self.tables
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn sql(&self) -> String {
        self.tables
            .iter()
            .filter(|t| t.blocked.is_none())
            .flat_map(TablePlan::statements)
            .map(|s| format!("{s};\n"))
            .collect()
    }
    pub fn pending(&self) -> bool {
        self.tables.iter().any(|t| t.pending(self.mode))
    }
    pub fn pair(&self) -> Pair {
        self.pair.clone()
    }

    /// Consume the reviewed plan. Never accept SQL from the view.
    pub async fn apply(self, cancel: &CancelToken, progress: impl Fn(String)) -> AceResult<()> {
        let pair = self.pair;
        let mut committed = 0;
        for table in self.tables.iter().filter(|t| t.pending(self.mode)) {
            let name = &table.name;
            let result: AceResult<()> = async {
                check(cancel)?;
                progress(format!("{committed} ✓  ·  {name}"));
                let catalogs = pair.catalogs(cancel).await?;
                let (src, dst) = pair.metadata(name, cancel, &catalogs).await?;
                if src != table.source || dst != table.target {
                    return Err(AceError::msg("Schema changed. Compare again."));
                }
                if let Some(counts) = &table.counts {
                    data::apply(&pair, table, counts, self.mode, cancel).await?;
                    committed += 1;
                } else {
                    for sql in table.statements() {
                        check(cancel)?;
                        pair.target.command(sql).await?;
                        committed += 1;
                    }
                }
                Ok(())
            }
            .await;
            result.map_err(|e| {
                AceError::msg(format!(
                    "{committed} ✓ · {name}: {e} · Recheck target before retrying"
                ))
            })?;
        }
        Ok(())
    }
}

impl Pair {
    pub async fn target_objects(&self) -> AceResult<Vec<ace_driver::DatabaseObject>> {
        self.target.conn.list_objects(&self.target.schema).await
    }

    /// Both connections must be reserved exclusively for this task.
    pub async fn new(source: Endpoint, target: Endpoint) -> AceResult<Self> {
        let a = source.conn.info();
        let b = target.conn.info();
        if a.engine != b.engine || source.schema.is_empty() || target.schema.is_empty() {
            return Err(AceError::msg("Select two schemas of the same engine"));
        }
        let same = if a.engine == EngineKind::Sqlite {
            let path = |p: &Option<String>| p.as_ref().and_then(|p| std::fs::canonicalize(p).ok());
            path(&a.database).is_some_and(|x| Some(x) == path(&b.database))
        } else {
            a.host.eq_ignore_ascii_case(&b.host)
                && a.port == b.port
                && a.socket_path == b.socket_path
                && (!a.engine.is_postgres_family() || a.database == b.database)
                && source.schema == target.schema
        };
        if same || source.conn.id() == target.conn.id() {
            return Err(AceError::msg("Source and target must differ"));
        }
        for end in [&source, &target] {
            match a.engine {
                EngineKind::Sqlite => end.command("PRAGMA foreign_keys=ON").await?,
                EngineKind::Mysql | EngineKind::MariaDb => {
                    let modes = end
                        .query("SELECT @@SESSION.sql_mode", &CancelToken::new())
                        .await?;
                    if modes
                        .first()
                        .and_then(|r| r.first())
                        .and_then(Value::as_str)
                        .is_none_or(|s| s.contains("NO_BACKSLASH_ESCAPES"))
                    {
                        return Err(AceError::msg("Unsupported MySQL SQL mode"));
                    }
                    end.command("SET SESSION time_zone = '+00:00'").await?;
                    end.command("SET SESSION foreign_key_checks = 1").await?;
                    end.command("SET NAMES utf8mb4").await?;
                }
                _ => {
                    end.command("SET TIME ZONE 'UTC'").await?;
                    end.command("SET DateStyle TO ISO, YMD").await?;
                    end.command("SET standard_conforming_strings = on").await?;
                    end.command("SET search_path TO pg_catalog").await?;
                    end.command("SET extra_float_digits = 3").await?;
                }
            }
        }
        Ok(Self { source, target })
    }

    async fn catalogs(
        &self,
        cancel: &CancelToken,
    ) -> AceResult<[std::collections::HashMap<String, ObjectKind>; 2]> {
        let mut catalogs: [std::collections::HashMap<String, ObjectKind>; 2] = Default::default();
        for (end, catalog) in [&self.source, &self.target].into_iter().zip(&mut catalogs) {
            check(cancel)?;
            *catalog = end
                .conn
                .list_objects(&end.schema)
                .await?
                .into_iter()
                .filter(|o| matches!(o.kind, ObjectKind::Table | ObjectKind::View))
                .map(|o| (o.name, o.kind))
                .collect();
        }
        Ok(catalogs)
    }

    async fn metadata(
        &self,
        name: &str,
        cancel: &CancelToken,
        catalogs: &[std::collections::HashMap<String, ObjectKind>; 2],
    ) -> AceResult<(TableMeta, Option<TableMeta>)> {
        let mut result = Vec::new();
        for (end, catalog) in [&self.source, &self.target].into_iter().zip(catalogs) {
            check(cancel)?;
            match catalog.get(name).copied() {
                None => result.push(None),
                Some(ObjectKind::Table) => {
                    let mut m = end.conn.table_meta(&end.schema, name).await?;
                    if m.columns.is_empty() {
                        return Err(AceError::msg("Incomplete column metadata"));
                    }
                    schema::enrich(end, &mut m, cancel).await?;
                    result.push(Some(m));
                }
                _ => return Err(AceError::msg("Expected a base table")),
            }
        }
        let target = result.pop().flatten();
        let source = result
            .pop()
            .flatten()
            .ok_or_else(|| AceError::msg("Source table missing"))?;
        Ok((source, target))
    }

    pub async fn compare(
        &self,
        names: &[String],
        mode: Mode,
        cancel: &CancelToken,
        progress: impl Fn(String),
    ) -> AceResult<Plan> {
        let mut tables = Vec::new();
        let catalogs = self.catalogs(cancel).await?;
        for (i, name) in names.iter().enumerate() {
            check(cancel)?;
            progress(format!("{}/{} · {name}", i + 1, names.len()));
            let (source, target) = self
                .metadata(name, cancel, &catalogs)
                .await
                .map_err(|e| AceError::msg(format!("{name}: {e}")))?;
            let mut t = TablePlan {
                name: name.clone(),
                source,
                target,
                notes: vec![],
                ddl: vec![],
                omitted: Default::default(),
                counts: None,
                blocked: None,
            };
            if mode == Mode::Structure {
                schema::diff(&self.target, &mut t);
            } else {
                match data::compare(self, &t, cancel).await {
                    Ok(c) => {
                        if c.insert > 0
                            && self.target.engine().is_postgres_family()
                            && t.target
                                .iter()
                                .any(|m| m.columns.iter().any(|c| c.auto_increment))
                        {
                            t.notes.push("Advance owned target sequences if needed (requires sequence privileges)".into());
                        }
                        t.counts = Some(c);
                    }
                    Err(AceError::Cancelled) => return Err(AceError::Cancelled),
                    Err(e) => t.blocked = Some(e.to_string()),
                }
            }
            tables.push(t);
        }
        check(cancel)?;
        if mode != Mode::Structure {
            // Only pending parents constrain order. Never disable FK checks.
            let mut pending = std::mem::take(&mut tables);
            while !pending.is_empty() {
                let ready = pending.iter().position(|t| {
                    !t.pending(mode)
                        || !t.target.iter().flat_map(|m| &m.foreign_keys).any(|fk| {
                            fk.ref_database
                                .as_deref()
                                .is_none_or(|s| s == self.target.schema)
                                && pending
                                    .iter()
                                    .any(|other| other.name == fk.ref_table && other.pending(mode))
                        })
                });
                if let Some(i) = ready {
                    tables.push(pending.remove(i));
                } else {
                    for mut t in pending.drain(..) {
                        t.blocked = Some("Circular foreign key dependency".into());
                        tables.push(t);
                    }
                }
            }
        }
        Ok(Plan {
            pair: self.clone(),
            mode,
            tables,
        })
    }
}
