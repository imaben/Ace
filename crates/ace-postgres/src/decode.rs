//! PostgreSQL / Kingbase binary result-cell decoding.
//!
//! Uses a single [`FromSql`] adapter ([`PgDecoded`]) so every cell is inspected
//! once via its column [`Type`] OID and type name without repeated `try_get`
//! trial-and-error or intermediate buffer copies.

use ace_core::Value;
use ace_driver::meta::ProcessInfo;
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use std::error::Error as StdError;
use std::fmt::Write as _;
use std::net::IpAddr;
use tokio_postgres::types::{FromSql, Type};
use tokio_postgres::Row;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PgCell {
    Missing,
    Null,
    Text(String),
    I64(i64),
    F64(f64),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum DecodedCell {
    Null,
    Value(Value),
    Unknown,
}

/// Postgres/Kingbase `interval` binary layout: int64 us + int32 days + int32 months.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PgInterval {
    pub(crate) microseconds: i64,
    pub(crate) days: i32,
    pub(crate) months: i32,
}

struct PgDecoded(DecodedCell);

impl<'a> FromSql<'a> for PgDecoded {
    fn from_sql(ty: &Type, raw: &'a [u8]) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        Ok(PgDecoded(decode_non_null(ty, raw)))
    }

    fn from_sql_null(_: &Type) -> Result<Self, Box<dyn StdError + Sync + Send>> {
        Ok(PgDecoded(DecodedCell::Null))
    }

    fn accepts(_: &Type) -> bool {
        true
    }
}

pub(crate) fn decode_cell(row: &Row, idx: usize) -> DecodedCell {
    match row.try_get::<_, PgDecoded>(idx) {
        Ok(PgDecoded(cell)) => cell,
        Err(_) => DecodedCell::Unknown,
    }
}

pub(crate) fn cell_value(row: &Row, idx: usize) -> Value {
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

pub(crate) fn row_values(row: &Row) -> Vec<Value> {
    (0..row.len()).map(|i| cell_value(row, i)).collect()
}

pub(crate) fn read_cell(row: &Row, idx: usize) -> PgCell {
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

pub(crate) fn cell_text(cell: &PgCell) -> String {
    match cell {
        PgCell::Text(s) => s.clone(),
        PgCell::I64(n) => n.to_string(),
        PgCell::F64(n) => n.to_string(),
        PgCell::Bool(b) => b.to_string(),
        PgCell::Null | PgCell::Missing => String::new(),
    }
}

pub(crate) fn cell_optional_text(cell: &PgCell) -> Option<String> {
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

pub(crate) fn cell_u64(cell: &PgCell) -> u64 {
    match cell {
        PgCell::I64(n) if *n >= 0 => *n as u64,
        PgCell::F64(n) if n.is_finite() && *n >= 0.0 => *n as u64,
        PgCell::Text(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

pub(crate) fn process_info_from_cells(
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

pub(crate) fn process_info_from_row(row: &Row) -> ProcessInfo {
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

fn decode_non_null(ty: &Type, raw: &[u8]) -> DecodedCell {
    // Fast-path standard PostgreSQL OIDs.
    let standard = match *ty {
        Type::BOOL => bool::from_sql(ty, raw).ok().map(Value::Bool),
        Type::INT2 => i16::from_sql(ty, raw).ok().map(|v| Value::I64(i64::from(v))),
        Type::INT4 => i32::from_sql(ty, raw).ok().map(|v| Value::I64(i64::from(v))),
        Type::INT8 => i64::from_sql(ty, raw).ok().map(Value::I64),
        Type::OID => u32::from_sql(ty, raw).ok().map(|v| Value::U64(u64::from(v))),
        Type::FLOAT4 => f32::from_sql(ty, raw).ok().map(|v| Value::F64(f64::from(v))),
        Type::FLOAT8 => f64::from_sql(ty, raw).ok().map(Value::F64),
        Type::TIMESTAMP => NaiveDateTime::from_sql(ty, raw).ok().map(Value::DateTime),
        Type::TIMESTAMPTZ => DateTime::<Utc>::from_sql(ty, raw)
            .ok()
            .map(|v| Value::DateTime(v.naive_utc())),
        Type::DATE => NaiveDate::from_sql(ty, raw).ok().map(Value::Date),
        Type::TIME => NaiveTime::from_sql(ty, raw).ok().map(Value::Time),
        Type::INTERVAL => decode_pg_interval(raw).map(|iv| Value::String(format_pg_interval(iv))),
        Type::INET | Type::CIDR => IpAddr::from_sql(ty, raw)
            .ok()
            .map(|ip| Value::String(ip.to_string())),
        Type::UUID => Uuid::from_sql(ty, raw)
            .ok()
            .map(|u| Value::String(u.to_string())),
        Type::JSON | Type::JSONB => serde_json::Value::from_sql(ty, raw).ok().map(Value::Json),
        Type::NUMERIC => pg_numeric_to_string(raw).map(Value::String),
        Type::BYTEA => Some(Value::Bytes(raw.to_vec())),
        _ if <String as FromSql>::accepts(ty) => String::from_sql(ty, raw).ok().map(Value::String),
        _ => None,
    };

    if let Some(value) = standard {
        return DecodedCell::Value(value);
    }

    // Fallback by type name for Kingbase / forks with remapped OIDs or
    // MySQL-compatible extension types (tinyint, datetime, varcharbyte, ...).
    match decode_raw_by_typename(ty.name(), raw) {
        Some(value) => DecodedCell::Value(value),
        None => DecodedCell::Unknown,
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

fn decode_pg_interval(raw: &[u8]) -> Option<PgInterval> {
    if raw.len() != 16 {
        return None;
    }
    let microseconds = i64::from_be_bytes(raw[0..8].try_into().ok()?);
    let days = i32::from_be_bytes(raw[8..12].try_into().ok()?);
    let months = i32::from_be_bytes(raw[12..16].try_into().ok()?);
    Some(PgInterval {
        microseconds,
        days,
        months,
    })
}

fn text_like_value(raw: &[u8]) -> Value {
    match std::str::from_utf8(raw) {
        Ok(s) => Value::String(s.to_owned()),
        Err(_) => Value::Bytes(raw.to_vec()),
    }
}

/// Decode PostgreSQL/Kingbase `numeric`/`decimal` binary into a decimal string.
pub(crate) fn pg_numeric_to_string(raw: &[u8]) -> Option<String> {
    if raw.len() < 8 {
        return None;
    }
    let ndigits = usize::try_from(i16::from_be_bytes(raw[0..2].try_into().ok()?)).ok()?;
    let weight = i32::from(i16::from_be_bytes(raw[2..4].try_into().ok()?));
    let sign = u16::from_be_bytes(raw[4..6].try_into().ok()?);
    let dscale = usize::try_from(i16::from_be_bytes(raw[6..8].try_into().ok()?)).ok()?;

    const NUMERIC_POS: u16 = 0x0000;
    const NUMERIC_NEG: u16 = 0x4000;
    const NUMERIC_NAN: u16 = 0xC000;
    const NUMERIC_PINF: u16 = 0xD000;
    const NUMERIC_NINF: u16 = 0xF000;

    match sign {
        NUMERIC_NAN => return Some("NaN".into()),
        NUMERIC_PINF => return Some("Infinity".into()),
        NUMERIC_NINF => return Some("-Infinity".into()),
        NUMERIC_POS | NUMERIC_NEG => {}
        _ => return None,
    }

    let expected_len = 8usize.checked_add(ndigits.checked_mul(2)?)?;
    if raw.len() != expected_len {
        return None;
    }

    if ndigits == 0 {
        if dscale == 0 {
            return Some("0".into());
        }
        let mut out = String::with_capacity(2 + dscale);
        out.push_str("0.");
        for _ in 0..dscale {
            out.push('0');
        }
        return Some(out);
    }

    // Validate every base-10000 digit up front (0..=9999).
    let digits_bytes = &raw[8..];
    for &chunk in digits_bytes.as_chunks::<2>().0 {
        let digit = i16::from_be_bytes(chunk);
        if !(0..=9999).contains(&digit) {
            return None;
        }
    }

    let digit_at = |w: i32| -> u16 {
        let Some(idx) = weight.checked_sub(w) else {
            return 0;
        };
        if idx < 0 || (idx as usize) >= ndigits {
            return 0;
        }
        let off = (idx as usize) * 2;
        u16::from_be_bytes([digits_bytes[off], digits_bytes[off + 1]])
    };

    let int_groups = if weight >= 0 { (weight + 1) as usize } else { 1 };
    let mut out = String::with_capacity(int_groups * 4 + dscale + 2);
    if sign == NUMERIC_NEG {
        out.push('-');
    }

    if weight < 0 {
        out.push('0');
    } else {
        let mut started = false;
        for w in (0..=weight).rev() {
            let d = digit_at(w);
            if !started {
                if d != 0 || w == 0 {
                    let _ = write!(out, "{d}");
                    started = true;
                }
            } else {
                let _ = write!(out, "{d:04}");
            }
        }
    }

    if dscale > 0 {
        out.push('.');
        let mut remaining = dscale;
        let mut w = -1i32;
        while remaining > 0 {
            let d = digit_at(w);
            if remaining >= 4 {
                let _ = write!(out, "{d:04}");
                remaining -= 4;
            } else {
                let mut buf = [0u8; 4];
                buf[0] = b'0' + (d / 1000) as u8;
                buf[1] = b'0' + ((d / 100) % 10) as u8;
                buf[2] = b'0' + ((d / 10) % 10) as u8;
                buf[3] = b'0' + (d % 10) as u8;
                for &b in &buf[..remaining] {
                    out.push(b as char);
                }
                remaining = 0;
            }
            w -= 1;
        }
    }

    Some(out)
}

/// Decode Kingbase / alternate-OID types by type name using PG binary layouts.
pub(crate) fn decode_raw_by_typename(type_name: &str, raw: &[u8]) -> Option<Value> {
    let lower = type_name.to_ascii_lowercase();
    // PostgreSQL array types are named `_text`, `_varchar`, etc. and use the
    // binary array header layout, never plain scalar wire bytes.
    if lower.starts_with('_') {
        return None;
    }

    match lower.as_str() {
        "bool" | "boolean" if raw.len() == 1 => Some(Value::Bool(raw[0] != 0)),
        "tinyint" | "int1" | "byteint" if raw.len() == 1 => {
            Some(Value::I64(i64::from(i8::from_be_bytes([raw[0]]))))
        }
        "int2" | "smallint" if raw.len() == 2 => {
            let v = i16::from_be_bytes(raw.try_into().ok()?);
            Some(Value::I64(i64::from(v)))
        }
        "int4" | "int" | "integer" if raw.len() == 4 => {
            let v = i32::from_be_bytes(raw.try_into().ok()?);
            Some(Value::I64(i64::from(v)))
        }
        "int8" | "bigint" if raw.len() == 8 => {
            let v = i64::from_be_bytes(raw.try_into().ok()?);
            Some(Value::I64(v))
        }
        "oid" if raw.len() == 4 => {
            let v = u32::from_be_bytes(raw.try_into().ok()?);
            Some(Value::U64(u64::from(v)))
        }
        "float4" | "real" if raw.len() == 4 => {
            let v = f32::from_be_bytes(raw.try_into().ok()?);
            Some(Value::F64(f64::from(v)))
        }
        "float8" | "double" if raw.len() == 8 => {
            let v = f64::from_be_bytes(raw.try_into().ok()?);
            Some(Value::F64(v))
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
        "interval" => decode_pg_interval(raw).map(|iv| Value::String(format_pg_interval(iv))),
        "inet" | "cidr" => IpAddr::from_sql(&Type::INET, raw)
            .ok()
            .map(|ip| Value::String(ip.to_string())),
        "uuid" => Uuid::from_sql(&Type::UUID, raw)
            .ok()
            .map(|u| Value::String(u.to_string())),
        "json" => serde_json::Value::from_sql(&Type::JSON, raw)
            .ok()
            .map(Value::Json),
        "jsonb" => serde_json::Value::from_sql(&Type::JSONB, raw)
            .ok()
            .map(Value::Json),
        "numeric" | "decimal" => pg_numeric_to_string(raw).map(Value::String),
        "bytea" | "blob" | "longblob" | "mediumblob" | "tinyblob" | "varbinary" | "binary" => {
            Some(Value::Bytes(raw.to_vec()))
        }
        "geometry" | "geography" => Some(text_like_value(raw)),
        "point" if raw.len() == 16 => {
            let x = f64::from_be_bytes(raw[0..8].try_into().ok()?);
            let y = f64::from_be_bytes(raw[8..16].try_into().ok()?);
            Some(Value::String(format!("({x},{y})")))
        }
        "box" if raw.len() == 32 => {
            let x1 = f64::from_be_bytes(raw[0..8].try_into().ok()?);
            let y1 = f64::from_be_bytes(raw[8..16].try_into().ok()?);
            let x2 = f64::from_be_bytes(raw[16..24].try_into().ok()?);
            let y2 = f64::from_be_bytes(raw[24..32].try_into().ok()?);
            Some(Value::String(format!("({x1},{y1}),({x2},{y2})")))
        }
        "circle" if raw.len() == 24 => {
            let x = f64::from_be_bytes(raw[0..8].try_into().ok()?);
            let y = f64::from_be_bytes(raw[8..16].try_into().ok()?);
            let r = f64::from_be_bytes(raw[16..24].try_into().ok()?);
            Some(Value::String(format!("<({x},{y}),{r}>")))
        }
        "lseg" if raw.len() == 32 => {
            let x1 = f64::from_be_bytes(raw[0..8].try_into().ok()?);
            let y1 = f64::from_be_bytes(raw[8..16].try_into().ok()?);
            let x2 = f64::from_be_bytes(raw[16..24].try_into().ok()?);
            let y2 = f64::from_be_bytes(raw[24..32].try_into().ok()?);
            Some(Value::String(format!("[({x1},{y1}),({x2},{y2})]")))
        }
        "polygon" if raw.len() >= 4 => {
            let n = i32::from_be_bytes(raw[0..4].try_into().ok()?);
            if n >= 0 && raw.len() == 4 + (n as usize) * 16 {
                let mut pts = Vec::with_capacity(n as usize);
                for i in 0..(n as usize) {
                    let off = 4 + i * 16;
                    let x = f64::from_be_bytes(raw[off..off + 8].try_into().ok()?);
                    let y = f64::from_be_bytes(raw[off + 8..off + 16].try_into().ok()?);
                    pts.push(format!("({x},{y})"));
                }
                Some(Value::String(format!("({})", pts.join(","))))
            } else {
                None
            }
        }
        "path" if raw.len() >= 5 => {
            let closed = raw[0] != 0;
            let n = i32::from_be_bytes(raw[1..5].try_into().ok()?);
            if n >= 0 && raw.len() == 5 + (n as usize) * 16 {
                let mut pts = Vec::with_capacity(n as usize);
                for i in 0..(n as usize) {
                    let off = 5 + i * 16;
                    let x = f64::from_be_bytes(raw[off..off + 8].try_into().ok()?);
                    let y = f64::from_be_bytes(raw[off + 8..off + 16].try_into().ok()?);
                    pts.push(format!("({x},{y})"));
                }
                if closed {
                    Some(Value::String(format!("({})", pts.join(","))))
                } else {
                    Some(Value::String(format!("[{}]", pts.join(","))))
                }
            } else {
                None
            }
        }
        // Kingbase byte-oriented string types share text/varchar wire bytes.
        "varcharbyte" | "bpcharbyte" | "longtext" | "mediumtext" | "tinytext" | "clob"
        | "name" => Some(text_like_value(raw)),
        name if name.contains("char") || name.contains("text") => Some(text_like_value(raw)),
        _ => None,
    }
}

/// Format a PostgreSQL `interval` matching Postgres's per-component signed output.
pub(crate) fn format_pg_interval(interval: PgInterval) -> String {
    let years = interval.months / 12;
    let months = interval.months % 12;
    let days = interval.days;

    let mut parts = Vec::new();
    if years != 0 {
        parts.push(format!(
            "{years} year{}",
            if years.unsigned_abs() == 1 { "" } else { "s" }
        ));
    }
    if months != 0 {
        parts.push(format!(
            "{months} mon{}",
            if months.unsigned_abs() == 1 { "" } else { "s" }
        ));
    }
    if days != 0 {
        parts.push(format!(
            "{days} day{}",
            if days.unsigned_abs() == 1 { "" } else { "s" }
        ));
    }

    let abs_us = interval.microseconds.unsigned_abs();
    if abs_us != 0 || parts.is_empty() {
        let sign = if interval.microseconds < 0 { "-" } else { "" };
        let hours = abs_us / 3_600_000_000;
        let rem = abs_us % 3_600_000_000;
        let mins = rem / 60_000_000;
        let rem = rem % 60_000_000;
        let secs = rem / 1_000_000;
        let micros = rem % 1_000_000;

        if micros != 0 {
            parts.push(format!(
                "{sign}{hours:02}:{mins:02}:{secs:02}.{micros:06}"
            ));
        } else {
            parts.push(format!("{sign}{hours:02}:{mins:02}:{secs:02}"));
        }
    }

    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numeric_bytes(weight: i16, sign: u16, dscale: i16, digits: &[i16]) -> Vec<u8> {
        let mut raw = Vec::with_capacity(8 + digits.len() * 2);
        raw.extend_from_slice(&(digits.len() as i16).to_be_bytes());
        raw.extend_from_slice(&weight.to_be_bytes());
        raw.extend_from_slice(&sign.to_be_bytes());
        raw.extend_from_slice(&dscale.to_be_bytes());
        for &d in digits {
            raw.extend_from_slice(&d.to_be_bytes());
        }
        raw
    }

    #[test]
    fn decodes_kingbase_tinyint_and_datetime_bytes() {
        assert_eq!(decode_raw_by_typename("tinyint", &[1]), Some(Value::I64(1)));
        assert_eq!(
            decode_raw_by_typename("tinyint", &[0xFF]),
            Some(Value::I64(-1))
        );
        // Live Kingbase sample: 2025-08-04 09:25:55
        let dt = decode_raw_by_typename("datetime", &807_614_755_000_000i64.to_be_bytes());
        assert_eq!(
            dt.map(|v| v.to_string()).as_deref(),
            Some("2025-08-04 09:25:55")
        );
    }

    #[test]
    fn decodes_varcharbyte_and_rejects_array_typenames() {
        assert_eq!(
            decode_raw_by_typename("varcharbyte", "区块链实训室".as_bytes()),
            Some(Value::String("区块链实训室".into()))
        );
        assert_eq!(
            decode_raw_by_typename("bpcharbyte", b"12062"),
            Some(Value::String("12062".into()))
        );
        // Array wire payloads must not be misinterpreted as UTF-8 strings.
        assert_eq!(decode_raw_by_typename("_text", b"\x00\x00\x00\x01"), None);
        assert_eq!(
            decode_raw_by_typename("_varchar", b"\x00\x00\x00\x01"),
            None
        );
        assert_eq!(
            decode_raw_by_typename("_bpchar", b"\x00\x00\x00\x01"),
            None
        );
    }

    #[test]
    fn decodes_numeric_edge_cases() {
        // Live sample numeric 669
        assert_eq!(
            pg_numeric_to_string(&[0, 1, 0, 0, 0, 0, 0, 0, 2, 157]),
            Some("669".into())
        );
        // Zero and scaled zero
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0x0000, 0, &[])),
            Some("0".into())
        );
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0x0000, 3, &[])),
            Some("0.000".into())
        );
        // Negative decimal with leading fractional zero groups: -0.00001230
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(-2, 0x4000, 8, &[1230])),
            Some("-0.00001230".into())
        );
        // Trailing implicit zero groups in integer part: 10000.05
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(1, 0x0000, 2, &[1, 0, 500])),
            Some("10000.05".into())
        );
        // Multi-group integer with inner zeros: 100050009
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(2, 0x0000, 0, &[1, 5, 9])),
            Some("100050009".into())
        );
        // Special values
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0xC000, 0, &[])),
            Some("NaN".into())
        );
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0xD000, 0, &[])),
            Some("Infinity".into())
        );
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0xF000, 0, &[])),
            Some("-Infinity".into())
        );
        // Reject malformed digits, unknown sign, or trailing garbage
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0x0000, 0, &[-1])),
            None
        );
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0x0000, 0, &[10_000])),
            None
        );
        assert_eq!(
            pg_numeric_to_string(&numeric_bytes(0, 0x1234, 0, &[1])),
            None
        );
        let mut with_extra = numeric_bytes(0, 0x0000, 0, &[1]);
        with_extra.push(0);
        assert_eq!(pg_numeric_to_string(&with_extra), None);
    }

    #[test]
    fn formats_intervals_including_mixed_signs() {
        assert_eq!(
            format_pg_interval(PgInterval {
                microseconds: 74_597_056,
                days: 0,
                months: 0,
            }),
            "00:01:14.597056"
        );
        assert_eq!(
            format_pg_interval(PgInterval {
                microseconds: -3_600_000_000,
                days: -2,
                months: 0,
            }),
            "-2 days -01:00:00"
        );
        // Mixed signs (e.g. `interval '1 day -2 hours'`) must preserve each component's sign.
        assert_eq!(
            format_pg_interval(PgInterval {
                microseconds: -7_200_000_000,
                days: 1,
                months: 0,
            }),
            "1 day -02:00:00"
        );
        assert_eq!(
            format_pg_interval(PgInterval {
                microseconds: 3_600_000_000,
                days: -2,
                months: 0,
            }),
            "-2 days 01:00:00"
        );
        assert_eq!(
            format_pg_interval(PgInterval {
                microseconds: 0,
                days: 0,
                months: -13,
            }),
            "-1 year -1 mon"
        );
        assert_eq!(
            format_pg_interval(PgInterval {
                microseconds: 0,
                days: 0,
                months: 0,
            }),
            "00:00:00"
        );
    }

    #[test]
    fn process_list_cells_tolerate_null_usename_and_int8_pid() {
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
        assert_eq!(info.state.as_deref(), Some("idle"));
        assert_eq!(info.time_secs, 12);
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
        assert_eq!(cell_u64(&PgCell::Text("42".into())), 42);
        assert_eq!(cell_optional_text(&PgCell::Null), None);
        assert_eq!(cell_optional_text(&PgCell::Text(String::new())), None);
        assert_eq!(
            cell_optional_text(&PgCell::Text("x".into())),
            Some("x".into())
        );
    }
}
