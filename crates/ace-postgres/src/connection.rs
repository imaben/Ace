use ace_core::{AceError, AceResult, ConnectionInfo, EngineKind, Value};
use ace_driver::dialect::{Dialect, PostgresDialect};
use ace_driver::meta::*;
use ace_driver::query::{CancelToken, QueryOptions};
use ace_driver::result::{QueryResult, ResultColumn, StreamingQueryResult};
use ace_driver::Connection;
use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use futures::stream;
use std::collections::HashMap;
use std::error::Error as StdError;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use tokio_postgres::types::{FromSql, Type};
use tokio_postgres::{Client, Config, NoTls, Row};
use uuid::Uuid;

use crate::queries::{
    LIST_OBJECTS_SQL, PROCESS_LIST_SQL, TABLE_COLUMNS_SQL, TABLE_KEY_CONSTRAINTS_SQL,
};

fn map_pg_error(context: &str, e: tokio_postgres::Error) -> AceError {
    if let Some(db) = e.as_db_error() {
        let mut msg = format!("{context}: {}", db.message());
        if let Some(detail) = db.detail() {
            msg.push_str(" (");
            msg.push_str(detail);
            msg.push(')');
        }
        if let Some(hint) = db.hint() {
            msg.push_str(" hint: ");
            msg.push_str(hint);
        }
        AceError::Query(msg)
    } else {
        AceError::Query(format!("{context}: {e}"))
    }
}

pub struct PostgresConnection {
    id: Uuid,
    info: ConnectionInfo,
    client: Mutex<Client>,
    dialect: Arc<dyn Dialect>,
}

impl PostgresConnection {
    pub async fn connect(info: &ConnectionInfo) -> AceResult<Self> {
        let db = info
            .database
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| info.engine.default_database().unwrap_or("postgres"));

        let mut config = Config::new();
        if !info.host.trim().is_empty() {
            config.host(info.host.trim());
        }
        config.port(info.port);
        if !info.user.is_empty() {
            config.user(&info.user);
        }
        if let Some(password) = info.password.as_deref() {
            config.password(password);
        }
        config.dbname(db);

        if let Some(options) = search_path_options(info) {
            config.options(&options);
        }

        let (client, connection) = config
            .connect(NoTls)
            .await
            .map_err(|e| AceError::Connection(e.to_string()))?;
        tokio::spawn(async move {
            if let Err(e) = connection.await {
                tracing::error!("postgres connection error: {e}");
            }
        });
        Ok(Self {
            id: Uuid::new_v4(),
            info: info.clone(),
            client: Mutex::new(client),
            dialect: Arc::new(PostgresDialect::new(info.engine)),
        })
    }
}

/// Kingbase JDBC `currentSchema` maps to PostgreSQL `search_path`.
/// Default Kingbase path includes `sys_catalog` alongside `public`.
fn search_path_options(info: &ConnectionInfo) -> Option<String> {
    let raw = info
        .search_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if info.engine == EngineKind::Kingbase {
                Some("public,sys_catalog".into())
            } else {
                None
            }
        })?;
    if !is_safe_search_path(&raw) {
        return None;
    }
    Some(format!("-c search_path={raw}"))
}

fn is_safe_search_path(value: &str) -> bool {
    !value.is_empty()
        && value.split(',').all(|part| {
            let ident = part.trim();
            !ident.is_empty()
                && ident
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        })
}

#[derive(Debug, Clone, PartialEq)]
enum PgCell {
    Missing,
    Null,
    Text(String),
    I64(i64),
    F64(f64),
    Bool(bool),
}

/// Accepts every Postgres type so we can detect SQL NULL before typed decoding.
struct AnyNull;

impl<'a> FromSql<'a> for AnyNull {
    fn from_sql(_: &Type, _: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        Ok(AnyNull)
    }

    fn accepts(_: &Type) -> bool {
        true
    }
}

/// Raw binary payload for types tokio-postgres does not map (Kingbase extensions).
struct RawCell(Vec<u8>);

impl<'a> FromSql<'a> for RawCell {
    fn from_sql(_: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        Ok(RawCell(raw.to_vec()))
    }

    fn accepts(_: &Type) -> bool {
        true
    }
}

fn pg_epoch_date() -> NaiveDate {
    // PostgreSQL / Kingbase binary date & timestamp epoch.
    NaiveDate::from_ymd_opt(2000, 1, 1).expect("epoch")
}

fn pg_timestamp_micros_to_naive(micros: i64) -> Option<NaiveDateTime> {
    pg_epoch_date()
        .and_hms_opt(0, 0, 0)?
        .checked_add_signed(ChronoDuration::microseconds(micros))
}

fn pg_date_days_to_naive(days: i32) -> Option<NaiveDate> {
    pg_epoch_date().checked_add_signed(ChronoDuration::days(i64::from(days)))
}

fn pg_time_micros_to_naive(micros: i64) -> Option<NaiveTime> {
    let micros = u64::try_from(micros).ok()?;
    let secs = (micros / 1_000_000) as u32;
    let nanos = ((micros % 1_000_000) * 1000) as u32;
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let secs = secs % 60;
    NaiveTime::from_hms_nano_opt(hours, mins, secs, nanos)
}

fn text_like_value(raw: &[u8]) -> Value {
    match String::from_utf8(raw.to_vec()) {
        Ok(s) => Value::String(s),
        Err(_) => Value::Bytes(raw.to_vec()),
    }
}

/// Decode PostgreSQL/Kingbase `numeric`/`decimal` binary into a decimal string.
fn pg_numeric_to_string(raw: &[u8]) -> Option<String> {
    if raw.len() < 8 {
        return None;
    }
    let ndigits = usize::try_from(i16::from_be_bytes(raw[0..2].try_into().ok()?)).ok()?;
    let weight = i32::from(i16::from_be_bytes(raw[2..4].try_into().ok()?));
    let sign = u16::from_be_bytes(raw[4..6].try_into().ok()?);
    let dscale = usize::try_from(i16::from_be_bytes(raw[6..8].try_into().ok()?)).ok()?;

    const NUMERIC_NEG: u16 = 0x4000;
    const NUMERIC_NAN: u16 = 0xC000;
    const NUMERIC_PINF: u16 = 0xD000;
    const NUMERIC_NINF: u16 = 0xF000;

    match sign {
        NUMERIC_NAN => return Some("NaN".into()),
        NUMERIC_PINF => return Some("Infinity".into()),
        NUMERIC_NINF => return Some("-Infinity".into()),
        _ => {}
    }

    if ndigits == 0 {
        if dscale == 0 {
            return Some("0".into());
        }
        return Some(format!("0.{}", "0".repeat(dscale)));
    }
    if raw.len() < 8 + ndigits * 2 {
        return None;
    }

    // weight -> base-10000 digit (0..=9999)
    let mut by_weight = HashMap::with_capacity(ndigits);
    for i in 0..ndigits {
        let off = 8 + i * 2;
        let digit = i16::from_be_bytes(raw[off..off + 2].try_into().ok()?);
        by_weight.insert(weight - i as i32, digit);
    }

    let mut int_part = String::new();
    for w in (0..=weight.max(0)).rev() {
        let d = i32::from(*by_weight.get(&w).unwrap_or(&0));
        if int_part.is_empty() {
            if d != 0 || w == 0 {
                int_part.push_str(&d.to_string());
            }
        } else {
            int_part.push_str(&format!("{d:04}"));
        }
    }
    if int_part.is_empty() {
        int_part.push('0');
    }

    let mut frac_part = String::new();
    if dscale > 0 {
        let frac_groups = dscale.div_ceil(4) as i32;
        for w in (-frac_groups..=-1).rev() {
            let d = i32::from(*by_weight.get(&w).unwrap_or(&0));
            frac_part.push_str(&format!("{d:04}"));
        }
        while frac_part.len() < dscale {
            frac_part.push('0');
        }
        frac_part.truncate(dscale);
    }

    let mut out = String::new();
    if sign == NUMERIC_NEG {
        out.push('-');
    }
    out.push_str(&int_part);
    if dscale > 0 {
        out.push('.');
        out.push_str(&frac_part);
    }
    Some(out)
}

/// Decode Kingbase / alternate-OID types by type name using PG binary layouts.
fn decode_raw_by_typename(type_name: &str, raw: &[u8]) -> Option<Value> {
    match type_name {
        "tinyint" | "int1" | "byteint" if raw.len() == 1 => {
            Some(Value::I64(i64::from(i8::from_be_bytes([raw[0]]))))
        }
        "datetime" | "timestamp" | "timestamptz" if raw.len() == 8 => {
            let micros = i64::from_be_bytes(raw.try_into().ok()?);
            pg_timestamp_micros_to_naive(micros).map(Value::DateTime)
        }
        "date" if raw.len() == 4 => {
            let days = i32::from_be_bytes(raw.try_into().ok()?);
            pg_date_days_to_naive(days).map(Value::Date)
        }
        "time" if raw.len() == 8 => {
            let micros = i64::from_be_bytes(raw.try_into().ok()?);
            pg_time_micros_to_naive(micros).map(Value::Time)
        }
        "numeric" | "decimal" => pg_numeric_to_string(raw).map(Value::String),
        // Kingbase byte-oriented string types share text/varchar wire bytes.
        "varcharbyte" | "bpcharbyte" | "longtext" | "mediumtext" | "tinytext" | "clob" => {
            Some(text_like_value(raw))
        }
        name if name.contains("char") || name.contains("text") || name.contains("varchar") => {
            Some(text_like_value(raw))
        }
        _ => None,
    }
}

/// Postgres/Kingbase `interval` binary: int64 us + int32 days + int32 months.
#[derive(Debug, Clone, Copy)]
struct PgInterval {
    microseconds: i64,
    days: i32,
    months: i32,
}

impl<'a> FromSql<'a> for PgInterval {
    fn from_sql(_: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        if raw.len() != 16 {
            return Err("invalid interval length".into());
        }
        let microseconds = i64::from_be_bytes(raw[0..8].try_into()?);
        let days = i32::from_be_bytes(raw[8..12].try_into()?);
        let months = i32::from_be_bytes(raw[12..16].try_into()?);
        Ok(PgInterval {
            microseconds,
            days,
            months,
        })
    }

    fn accepts(ty: &Type) -> bool {
        // Prefer name so Kingbase forks with remapped OIDs still work.
        ty.name() == "interval" || *ty == Type::INTERVAL
    }
}

/// `inet`/`cidr` by type name for Kingbase compatibility.
#[derive(Debug, Clone)]
struct PgInet(IpAddr);

impl<'a> FromSql<'a> for PgInet {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        IpAddr::from_sql(ty, raw).map(PgInet).or_else(|_| {
            // When OID differs, still decode with the standard inet binary layout.
            IpAddr::from_sql(&Type::INET, raw).map(PgInet)
        })
    }

    fn accepts(ty: &Type) -> bool {
        matches!(ty.name(), "inet" | "cidr") || *ty == Type::INET || *ty == Type::CIDR
    }
}

fn format_pg_interval(interval: PgInterval) -> String {
    let mut months = interval.months;
    let mut days = interval.days;
    let mut us = interval.microseconds;
    let negative = months < 0 || days < 0 || us < 0;
    if negative {
        months = months.saturating_neg();
        days = days.saturating_neg();
        us = us.saturating_neg();
    }

    let years = months / 12;
    months %= 12;

    let mut parts = Vec::new();
    if years != 0 {
        parts.push(format!(
            "{years} year{}",
            if years == 1 { "" } else { "s" }
        ));
    }
    if months != 0 {
        parts.push(format!(
            "{months} mon{}",
            if months == 1 { "" } else { "s" }
        ));
    }
    if days != 0 {
        parts.push(format!("{days} day{}", if days == 1 { "" } else { "s" }));
    }

    let hours = us / 3_600_000_000;
    us %= 3_600_000_000;
    let mins = us / 60_000_000;
    us %= 60_000_000;
    let secs = us / 1_000_000;
    let micros = (us % 1_000_000).unsigned_abs();

    if hours != 0 || mins != 0 || secs != 0 || micros != 0 || parts.is_empty() {
        if micros != 0 {
            parts.push(format!(
                "{hours:02}:{mins:02}:{secs:02}.{micros:06}"
            ));
        } else {
            parts.push(format!("{hours:02}:{mins:02}:{secs:02}"));
        }
    }

    let body = parts.join(" ");
    if negative {
        format!("-{body}")
    } else {
        body
    }
}

enum DecodedCell {
    Null,
    Value(Value),
    Unknown,
}

fn decode_cell(row: &Row, idx: usize) -> DecodedCell {
    if let Ok(None) = row.try_get::<_, Option<AnyNull>>(idx) {
        return DecodedCell::Null;
    }

    if let Ok(v) = row.try_get::<_, String>(idx) {
        return DecodedCell::Value(Value::String(v));
    }
    if let Ok(v) = row.try_get::<_, bool>(idx) {
        return DecodedCell::Value(Value::Bool(v));
    }
    if let Ok(v) = row.try_get::<_, i64>(idx) {
        return DecodedCell::Value(Value::I64(v));
    }
    if let Ok(v) = row.try_get::<_, i32>(idx) {
        return DecodedCell::Value(Value::I64(i64::from(v)));
    }
    if let Ok(v) = row.try_get::<_, i16>(idx) {
        return DecodedCell::Value(Value::I64(i64::from(v)));
    }
    if let Ok(v) = row.try_get::<_, u32>(idx) {
        return DecodedCell::Value(Value::U64(u64::from(v)));
    }
    if let Ok(v) = row.try_get::<_, f64>(idx) {
        return DecodedCell::Value(Value::F64(v));
    }
    if let Ok(v) = row.try_get::<_, f32>(idx) {
        return DecodedCell::Value(Value::F64(f64::from(v)));
    }
    if let Ok(v) = row.try_get::<_, NaiveDateTime>(idx) {
        return DecodedCell::Value(Value::DateTime(v));
    }
    if let Ok(v) = row.try_get::<_, DateTime<Utc>>(idx) {
        return DecodedCell::Value(Value::DateTime(v.naive_utc()));
    }
    if let Ok(v) = row.try_get::<_, NaiveDate>(idx) {
        return DecodedCell::Value(Value::Date(v));
    }
    if let Ok(v) = row.try_get::<_, NaiveTime>(idx) {
        return DecodedCell::Value(Value::Time(v));
    }
    if let Ok(v) = row.try_get::<_, PgInet>(idx) {
        return DecodedCell::Value(Value::String(v.0.to_string()));
    }
    if let Ok(v) = row.try_get::<_, PgInterval>(idx) {
        return DecodedCell::Value(Value::String(format_pg_interval(v)));
    }
    if let Ok(v) = row.try_get::<_, Uuid>(idx) {
        return DecodedCell::Value(Value::String(v.to_string()));
    }
    if let Ok(v) = row.try_get::<_, serde_json::Value>(idx) {
        return DecodedCell::Value(Value::Json(v));
    }
    if let Ok(v) = row.try_get::<_, Vec<u8>>(idx) {
        return DecodedCell::Value(Value::Bytes(v));
    }

    // Kingbase advertises MySQL-compatible types (tinyint/datetime/longtext, …)
    // with non-Postgres OIDs; decode by type name + standard PG binary layout.
    if let Ok(RawCell(raw)) = row.try_get::<_, RawCell>(idx) {
        let type_name = row
            .columns()
            .get(idx)
            .map(|c| c.type_().name())
            .unwrap_or("");
        if let Some(v) = decode_raw_by_typename(type_name, &raw) {
            return DecodedCell::Value(v);
        }
    }

    DecodedCell::Unknown
}

fn cell_value(row: &Row, idx: usize) -> Value {
    match decode_cell(row, idx) {
        DecodedCell::Null => Value::Null,
        DecodedCell::Value(v) => v,
        DecodedCell::Unknown => {
            let type_name = row
                .columns()
                .get(idx)
                .map(|c| c.type_().name())
                .unwrap_or("unknown");
            Value::String(format!("<{type_name}>"))
        }
    }
}

fn read_cell(row: &Row, idx: usize) -> PgCell {
    match decode_cell(row, idx) {
        DecodedCell::Null => PgCell::Null,
        DecodedCell::Unknown => PgCell::Missing,
        DecodedCell::Value(Value::Bool(b)) => PgCell::Bool(b),
        DecodedCell::Value(Value::I64(n)) => PgCell::I64(n),
        DecodedCell::Value(Value::U64(n)) => {
            if n <= i64::MAX as u64 {
                PgCell::I64(n as i64)
            } else {
                PgCell::Text(n.to_string())
            }
        }
        DecodedCell::Value(Value::F64(n)) => PgCell::F64(n),
        DecodedCell::Value(Value::String(s)) => PgCell::Text(s),
        DecodedCell::Value(other) => PgCell::Text(other.to_string()),
    }
}

fn cell_text(cell: &PgCell) -> String {
    match cell {
        PgCell::Text(s) => s.clone(),
        PgCell::I64(n) => n.to_string(),
        PgCell::F64(n) => n.to_string(),
        PgCell::Bool(b) => b.to_string(),
        PgCell::Null | PgCell::Missing => String::new(),
    }
}

fn cell_optional_text(cell: &PgCell) -> Option<String> {
    match cell {
        PgCell::Null | PgCell::Missing => None,
        other => {
            let s = cell_text(other);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        }
    }
}

fn cell_u64(cell: &PgCell) -> u64 {
    match cell {
        PgCell::I64(n) if *n >= 0 => *n as u64,
        PgCell::F64(n) if n.is_finite() && *n >= 0.0 => *n as u64,
        PgCell::Text(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

fn process_info_from_cells(
    pid: &PgCell,
    user: &PgCell,
    host: &PgCell,
    database: &PgCell,
    state: &PgCell,
    time_secs: &PgCell,
    query: &PgCell,
) -> ProcessInfo {
    ProcessInfo {
        id: cell_u64(pid),
        user: cell_text(user),
        host: cell_text(host),
        database: cell_optional_text(database),
        command: cell_text(state),
        time_secs: cell_u64(time_secs),
        state: cell_optional_text(state),
        info: cell_optional_text(query),
    }
}

fn process_info_from_row(row: &Row) -> ProcessInfo {
    process_info_from_cells(
        &read_cell(row, 0),
        &read_cell(row, 1),
        &read_cell(row, 2),
        &read_cell(row, 3),
        &read_cell(row, 4),
        &read_cell(row, 5),
        &read_cell(row, 6),
    )
}

fn row_values(row: &Row) -> Vec<Value> {
    (0..row.len()).map(|i| cell_value(row, i)).collect()
}

#[async_trait]
impl Connection for PostgresConnection {
    fn id(&self) -> Uuid {
        self.id
    }
    fn info(&self) -> &ConnectionInfo {
        &self.info
    }
    fn dialect(&self) -> Arc<dyn Dialect> {
        self.dialect.clone()
    }

    async fn ping(&self) -> AceResult<()> {
        let client = self.client.lock().await;
        client
            .simple_query("SELECT 1")
            .await
            .map_err(|e| AceError::Connection(e.to_string()))?;
        Ok(())
    }

    async fn close(&self) -> AceResult<()> {
        Ok(())
    }

    async fn server_info(&self) -> AceResult<ServerInfo> {
        let client = self.client.lock().await;
        let row = client
            .query_one("SELECT version(), current_user, current_database()", &[])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(ServerInfo {
            version: row.get(0),
            version_comment: String::new(),
            host: self.info.host.clone(),
            port: self.info.port,
            current_user: row.get(1),
            current_database: row.get(2),
            charset: "UTF8".into(),
            engine_name: self.info.engine.display_name().into(),
        })
    }

    async fn list_databases(&self) -> AceResult<Vec<String>> {
        let client = self.client.lock().await;
        let rows = client
            .query(
                "SELECT datname::text FROM pg_database WHERE datistemplate = false ORDER BY 1",
                &[],
            )
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn use_database(&self, _name: &str) -> AceResult<()> {
        Err(AceError::NotSupported(
            "PostgreSQL requires a new connection to change database".into(),
        ))
    }

    async fn current_database(&self) -> AceResult<Option<String>> {
        let client = self.client.lock().await;
        let row = client
            .query_one("SELECT current_database()", &[])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(Some(row.get(0)))
    }

    async fn list_objects(&self, schema: &str) -> AceResult<Vec<DatabaseObject>> {
        let client = self.client.lock().await;
        let rows = client
            .query(LIST_OBJECTS_SQL, &[&schema])
            .await
            .map_err(|e| map_pg_error("list objects", e))?;
        Ok(rows
            .iter()
            .map(|r| {
                let name: String = r.get(0);
                let t: String = r.get(1);
                DatabaseObject {
                    name,
                    kind: if t.contains("VIEW") {
                        ObjectKind::View
                    } else {
                        ObjectKind::Table
                    },
                    engine: None,
                    rows_estimate: None,
                    data_length: None,
                    comment: None,
                    pinned: false,
                }
            })
            .collect())
    }

    async fn table_meta(&self, schema: &str, table: &str) -> AceResult<TableMeta> {
        let client = self.client.lock().await;
        let rows = client
            .query(TABLE_COLUMNS_SQL, &[&schema, &table])
            .await
            .map_err(|e| map_pg_error("table columns", e))?;
        let mut columns: Vec<ColumnMeta> = rows
            .iter()
            .map(|r| {
                let data_type: String = r.get(1);
                let nullable: String = r.get(2);
                let default: Option<String> = r.get(3);
                let char_len: Option<i32> = r.get(5);
                let num_prec: Option<i32> = r.get(6);
                let num_scale: Option<i32> = r.get(7);
                let collation: Option<String> = r.get(8);
                let is_identity: String = r.get(9);
                let identity_generation: Option<String> = r.get(10);
                let dt_prec: Option<i32> = r.get(11);
                let udt_name: String = r.get(12);
                let lower = data_type.to_ascii_lowercase();
                let typmod = if matches!(
                    lower.as_str(),
                    "character varying" | "character" | "char" | "varchar" | "bit" | "bit varying"
                ) {
                    char_len.map(|n| n.to_string())
                } else if matches!(lower.as_str(), "numeric" | "decimal") {
                    match (num_prec, num_scale) {
                        (Some(p), Some(s)) => Some(format!("{p},{s}")),
                        (Some(p), None) => Some(p.to_string()),
                        _ => None,
                    }
                } else if matches!(
                    lower.as_str(),
                    "timestamp"
                        | "timestamp without time zone"
                        | "timestamp with time zone"
                        | "time"
                        | "time without time zone"
                        | "time with time zone"
                        | "interval"
                ) {
                    dt_prec.filter(|n| *n > 0).map(|n| n.to_string())
                } else {
                    None
                };
                let base = if lower == "user-defined" && !udt_name.is_empty() {
                    udt_name
                } else {
                    data_type.clone()
                };
                let full_type = match typmod {
                    Some(m) => format!("{base}({m})"),
                    None => base,
                };
                let auto_increment = is_identity.eq_ignore_ascii_case("YES")
                    || default
                        .as_deref()
                        .is_some_and(|d| d.to_ascii_lowercase().starts_with("nextval("));
                let extra = if is_identity.eq_ignore_ascii_case("YES") {
                    Some(format!(
                        "identity {}",
                        identity_generation
                            .unwrap_or_else(|| "BY DEFAULT".into())
                            .to_ascii_lowercase()
                    ))
                } else {
                    None
                };
                ColumnMeta {
                    name: r.get(0),
                    data_type,
                    full_type,
                    nullable: nullable.eq_ignore_ascii_case("YES"),
                    primary_key: false,
                    auto_increment,
                    default,
                    extra,
                    comment: None,
                    charset: None,
                    collation,
                    unsigned: false,
                    zerofill: false,
                    character_maximum_length: char_len.map(|n| n as u64),
                    numeric_precision: num_prec.map(|n| n as u32),
                    numeric_scale: num_scale.map(|n| n as u32),
                    ordinal_position: {
                        let n: i32 = r.get(4);
                        n as u32
                    },
                }
            })
            .collect();

        let key_rows = client
            .query(TABLE_KEY_CONSTRAINTS_SQL, &[&schema, &table])
            .await
            .map_err(|e| map_pg_error("key constraints", e))?;

        let mut indexes: Vec<IndexMeta> = Vec::new();
        for row in &key_rows {
            let name: String = row.get(0);
            let kind: String = row.get(1);
            let column: String = row.get(2);
            let is_primary = kind.eq_ignore_ascii_case("PRIMARY KEY");
            if is_primary {
                if let Some(col) = columns.iter_mut().find(|c| c.name == column) {
                    col.primary_key = true;
                }
            }
            match indexes.iter_mut().find(|idx| idx.name == name) {
                Some(idx) => idx.columns.push(IndexColumn {
                    name: column,
                    sub_part: None,
                    descending: false,
                }),
                None => indexes.push(IndexMeta {
                    name,
                    columns: vec![IndexColumn {
                        name: column,
                        sub_part: None,
                        descending: false,
                    }],
                    unique: true,
                    primary: is_primary,
                    index_type: if is_primary {
                        "PRIMARY".into()
                    } else {
                        "UNIQUE".into()
                    },
                    comment: None,
                }),
            }
        }

        Ok(TableMeta {
            name: table.to_string(),
            database: schema.to_string(),
            engine: None,
            charset: None,
            collation: None,
            comment: None,
            auto_increment: None,
            create_options: None,
            columns,
            indexes,
            foreign_keys: Vec::new(),
            create_sql: None,
        })
    }

    async fn list_indexes(&self, _database: &str, _table: &str) -> AceResult<Vec<IndexMeta>> {
        Ok(Vec::new())
    }
    async fn list_foreign_keys(
        &self,
        _database: &str,
        _table: &str,
    ) -> AceResult<Vec<ForeignKeyMeta>> {
        Ok(Vec::new())
    }
    async fn list_triggers(&self, _database: &str, _table: &str) -> AceResult<Vec<TriggerMeta>> {
        Ok(Vec::new())
    }

    async fn execute(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<QueryResult> {
        if cancel.is_cancelled() {
            return Err(AceError::Cancelled);
        }
        let started = Instant::now();
        let client = self.client.lock().await;
        let rows = client
            .query(sql, &[])
            .await
            .map_err(|e| map_pg_error("execute", e))?;
        let columns = if let Some(first) = rows.first() {
            (0..first.columns().len())
                .map(|i| {
                    let col = &first.columns()[i];
                    ResultColumn {
                        name: col.name().to_string(),
                        table: None,
                        database: None,
                        data_type: format!("{:?}", col.type_()),
                        nullable: true,
                        primary_key: false,
                        org_name: None,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let max = options.max_rows.unwrap_or(usize::MAX);
        let data: Vec<_> = rows.iter().take(max).map(row_values).collect();
        Ok(QueryResult {
            columns,
            rows: data,
            affected_rows: 0,
            last_insert_id: None,
            warnings: 0,
            info: String::new(),
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    async fn stream_query(
        &self,
        sql: &str,
        options: QueryOptions,
        cancel: CancelToken,
    ) -> AceResult<StreamingQueryResult> {
        let result = self.execute(sql, options, cancel).await?;
        Ok(StreamingQueryResult {
            columns: result.columns.clone(),
            stream: Box::pin(stream::iter(result.rows.into_iter().map(Ok))),
            affected_rows: result.affected_rows,
        })
    }

    async fn process_list(&self) -> AceResult<Vec<ProcessInfo>> {
        let client = self.client.lock().await;
        let rows = client
            .query(PROCESS_LIST_SQL, &[])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(rows.iter().map(process_info_from_row).collect())
    }

    async fn kill_query(&self, process_id: u64) -> AceResult<()> {
        let client = self.client.lock().await;
        client
            .execute("SELECT pg_cancel_backend($1)", &[&(process_id as i32)])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(())
    }

    async fn kill_connection(&self, process_id: u64) -> AceResult<()> {
        let client = self.client.lock().await;
        client
            .execute("SELECT pg_terminate_backend($1)", &[&(process_id as i32)])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(())
    }

    async fn server_variables(&self) -> AceResult<HashMap<String, String>> {
        let client = self.client.lock().await;
        let rows = client
            .query("SHOW ALL", &[])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        let mut map = HashMap::new();
        for r in rows {
            map.insert(cell_text(&read_cell(&r, 0)), cell_text(&read_cell(&r, 1)));
        }
        Ok(map)
    }

    async fn list_users(&self) -> AceResult<Vec<UserPrivilege>> {
        let client = self.client.lock().await;
        let rows = client
            .query("SELECT usename::text FROM pg_user ORDER BY 1", &[])
            .await
            .map_err(|e| AceError::Query(e.to_string()))?;
        Ok(rows
            .iter()
            .map(|r| UserPrivilege {
                user: cell_text(&read_cell(r, 0)),
                host: String::new(),
                global_privileges: Vec::new(),
                database_privileges: Vec::new(),
                max_questions: None,
                max_updates: None,
                max_connections: None,
                max_user_connections: None,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cell_optional_text, cell_text, cell_u64, decode_raw_by_typename, format_pg_interval,
        process_info_from_cells, PgCell, PgInterval,
    };
    use ace_core::Value;

    #[test]
    fn decodes_kingbase_tinyint_and_datetime_bytes() {
        assert_eq!(
            decode_raw_by_typename("tinyint", &[1]),
            Some(Value::I64(1))
        );
        assert_eq!(
            decode_raw_by_typename("tinyint", &[0xFF]),
            Some(Value::I64(-1))
        );
        // Live Kingbase sample: 2025-08-04 09:25:55
        let dt = decode_raw_by_typename(
            "datetime",
            &807614755000000i64.to_be_bytes(),
        );
        assert_eq!(
            dt.map(|v| v.to_string()).as_deref(),
            Some("2025-08-04 09:25:55")
        );
    }

    #[test]
    fn decodes_varcharbyte_utf8_and_numeric() {
        assert_eq!(
            decode_raw_by_typename("varcharbyte", "区块链实训室".as_bytes()),
            Some(Value::String("区块链实训室".into()))
        );
        assert_eq!(
            decode_raw_by_typename("bpcharbyte", b"12062"),
            Some(Value::String("12062".into()))
        );
        // Live sample numeric 669
        assert_eq!(
            decode_raw_by_typename("numeric", &[0, 1, 0, 0, 0, 0, 0, 0, 2, 157]),
            Some(Value::String("669".into()))
        );
    }

    #[test]
    fn formats_time_only_interval_like_postgres() {
        let s = format_pg_interval(PgInterval {
            microseconds: 74_597_056,
            days: 0,
            months: 0,
        });
        assert_eq!(s, "00:01:14.597056");
    }

    #[test]
    fn formats_negative_and_day_interval() {
        let s = format_pg_interval(PgInterval {
            microseconds: -3_600_000_000,
            days: -2,
            months: 0,
        });
        assert_eq!(s, "-2 days 01:00:00");
    }

    #[test]
    fn process_list_cells_tolerate_null_usename_and_int8_pid() {
        // Kingbase (and idle Postgres backends) can return NULL usename, or a
        // pid typed as int8. Row::get::<String>/i32 used to panic here.
        let info = process_info_from_cells(
            &PgCell::I64(84609),
            &PgCell::Null,
            &PgCell::Text("10.0.0.1".into()),
            &PgCell::Null,
            &PgCell::Text("idle".into()),
            &PgCell::I64(12),
            &PgCell::Null,
        );
        assert_eq!(info.id, 84609);
        assert_eq!(info.user, "");
        assert_eq!(info.host, "10.0.0.1");
        assert_eq!(info.database, None);
        assert_eq!(info.command, "idle");
        assert_eq!(info.time_secs, 12);
        assert_eq!(info.state.as_deref(), Some("idle"));
        assert_eq!(info.info, None);
    }

    #[test]
    fn process_list_cells_accept_text_pid_and_missing_types() {
        let info = process_info_from_cells(
            &PgCell::Text("42".into()),
            &PgCell::Text("system".into()),
            &PgCell::Null,
            &PgCell::Text("appdb".into()),
            &PgCell::Missing,
            &PgCell::F64(3.9),
            &PgCell::Text("SELECT 1".into()),
        );
        assert_eq!(info.id, 42);
        assert_eq!(info.user, "system");
        assert_eq!(info.host, "");
        assert_eq!(info.database.as_deref(), Some("appdb"));
        assert_eq!(info.command, "");
        assert_eq!(info.time_secs, 3);
        assert_eq!(info.state, None);
        assert_eq!(info.info.as_deref(), Some("SELECT 1"));
    }

    #[test]
    fn cell_helpers_do_not_panic_on_null_or_missing() {
        assert_eq!(cell_text(&PgCell::Null), "");
        assert_eq!(cell_text(&PgCell::Missing), "");
        assert_eq!(cell_u64(&PgCell::Null), 0);
        assert_eq!(cell_u64(&PgCell::I64(-1)), 0);
        assert_eq!(cell_optional_text(&PgCell::Null), None);
        assert_eq!(cell_optional_text(&PgCell::Text(String::new())), None);
        assert_eq!(
            cell_optional_text(&PgCell::Text("x".into())),
            Some("x".into())
        );
    }
}
