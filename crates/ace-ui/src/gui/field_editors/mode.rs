//! Field editor mode detection and write-value helpers.

use ace_core::Value;
use ace_sql::CellWriteValue;

use super::geometry::looks_like_geometry_text;
use super::image::{detect_image_info, extract_image_bytes};
use super::geometry::extract_geometry_from_value;
use super::hex::format_byte_size;
use super::json::{inspect_json, truncate_chars};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldEditorMode {
    Text,
    Json,
    Hex,
    Image,
    Geometry,
}

impl FieldEditorMode {
    pub const ALL: [FieldEditorMode; 5] = [
        FieldEditorMode::Text,
        FieldEditorMode::Json,
        FieldEditorMode::Hex,
        FieldEditorMode::Image,
        FieldEditorMode::Geometry,
    ];

    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Text => "TEXT",
            Self::Json => "JSON",
            Self::Hex => "BLOB",
            Self::Image => "IMG",
            Self::Geometry => "GEOM",
        }
    }
}

/// Choose the most appropriate specialized editor for a cell given its value and column type.
pub fn detect_field_editor_mode(value: &Value, column_type: Option<&str>) -> FieldEditorMode {
    let lower_ty = column_type
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if matches!(value, Value::Json(_)) || lower_ty.contains("json") {
        return FieldEditorMode::Json;
    }

    if is_geometry_column_type(&lower_ty) {
        return FieldEditorMode::Geometry;
    }

    if let Some((bytes, _)) = extract_image_bytes(value) {
        if detect_image_info(&bytes).is_some() {
            return FieldEditorMode::Image;
        }
    }

    if matches!(value, Value::Bytes(_)) || is_binary_column_type(&lower_ty) {
        return FieldEditorMode::Hex;
    }

    if let Value::String(s) = value {
        let trimmed = s.trim();
        if ((trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('[') && trimmed.ends_with(']')))
            && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
        {
            return FieldEditorMode::Json;
        }
        if looks_like_geometry_text(trimmed) {
            return FieldEditorMode::Geometry;
        }
    }

    FieldEditorMode::Text
}

pub fn is_binary_column_type(lower_ty: &str) -> bool {
    lower_ty.contains("blob")
        || lower_ty.contains("bytea")
        || lower_ty.contains("binary")
        || lower_ty.contains("varbinary")
        || lower_ty == "bit"
        || lower_ty.starts_with("bit(")
}

pub fn is_geometry_column_type(lower_ty: &str) -> bool {
    let base = lower_ty.split('(').next().unwrap_or(lower_ty).trim();
    matches!(
        base,
        "geometry"
            | "geography"
            | "point"
            | "linestring"
            | "polygon"
            | "multipoint"
            | "multilinestring"
            | "multipolygon"
            | "geometrycollection"
            | "geomcollection"
            | "box"
            | "path"
            | "circle"
            | "lseg"
            | "line"
    ) || lower_ty.starts_with("geometry(")
        || lower_ty.starts_with("geography(")
}

pub fn is_native_pg_geometry_column(column_type: Option<&str>) -> bool {
    let Some(ty) = column_type else {
        return false;
    };
    let lower = ty.to_ascii_lowercase();
    let base = lower.split('(').next().unwrap_or(&lower).trim();
    matches!(
        base,
        "point" | "line" | "lseg" | "box" | "path" | "polygon" | "circle"
    )
}

// ─── JSON helpers ──────────────────────────────────────────────────────────


pub fn summarize_write_value(val: &CellWriteValue) -> String {
    match val {
        CellWriteValue::Null => "NULL".into(),
        CellWriteValue::Scalar { raw, .. } => {
            let first = raw.lines().next().unwrap_or("");
            if raw.contains('\n') {
                format!("{}… ({} chars)", truncate_chars(first, 48), raw.chars().count())
            } else {
                truncate_chars(raw, 64)
            }
        }
        CellWriteValue::Json { text, .. } => {
            let info = inspect_json(text);
            if info.valid {
                match (info.kind, info.entries) {
                    (Some(k), Some(n)) => format!("JSON {k} ({n})"),
                    (Some(k), None) => format!("JSON {k}"),
                    _ => format!("JSON ({} chars)", text.chars().count()),
                }
            } else {
                format!("JSON ({} chars)", text.chars().count())
            }
        }
        CellWriteValue::Bytes(bytes) => {
            if let Some(img) = detect_image_info(bytes) {
                match (img.width, img.height) {
                    (Some(w), Some(h)) => {
                        format!(
                            "{} {}×{} ({})",
                            img.format.label(),
                            w,
                            h,
                            format_byte_size(bytes.len())
                        )
                    }
                    _ => format!("{} ({})", img.format.label(), format_byte_size(bytes.len())),
                }
            } else {
                format!("BLOB ({})", format_byte_size(bytes.len()))
            }
        }
        CellWriteValue::Geometry { wkt, srid, .. } => {
            let short = truncate_chars(wkt.trim(), 48);
            match srid {
                Some(id) if *id > 0 => format!("SRID={id}; {short}"),
                _ => short,
            }
        }
    }
}

/// Convert a live database [`Value`] to an initial [`CellWriteValue`].
pub fn value_to_write_value(value: &Value, column_type: Option<&str>) -> CellWriteValue {
    let col_ty = column_type.map(|s| s.to_string());
    match value {
        Value::Null => CellWriteValue::Null,
        Value::Json(j) => CellWriteValue::Json {
            text: j.to_string(),
            column_type: col_ty,
        },
        Value::Bytes(b) => {
            if column_type.is_some_and(|t| is_geometry_column_type(&t.to_ascii_lowercase())) {
                let (wkt, srid, parsed) = extract_geometry_from_value(value);
                if parsed.is_some() {
                    return CellWriteValue::Geometry {
                        wkt,
                        srid,
                        column_type: col_ty,
                    };
                }
            }
            CellWriteValue::Bytes(b.clone())
        }
        Value::String(s) => {
            if column_type.is_some_and(|t| t.to_ascii_lowercase().contains("json")) {
                return CellWriteValue::Json {
                    text: s.clone(),
                    column_type: col_ty,
                };
            }
            if column_type.is_some_and(|t| is_geometry_column_type(&t.to_ascii_lowercase())) {
                let (wkt, srid, _) = extract_geometry_from_value(value);
                return CellWriteValue::Geometry {
                    wkt,
                    srid,
                    column_type: col_ty,
                };
            }
            CellWriteValue::Scalar {
                raw: s.clone(),
                column_type: col_ty,
            }
        }
        other => CellWriteValue::Scalar {
            raw: other.to_string(),
            column_type: col_ty,
        },
    }
}

/// Convert a [`CellWriteValue`] back into a [`Value`] so opening a nested field editor
/// from the row editor starts from the unsaved draft value rather than the stale DB value.
pub fn write_value_to_preview_value(val: &CellWriteValue) -> Value {
    match val {
        CellWriteValue::Null => Value::Null,
        CellWriteValue::Scalar { raw, .. } => Value::String(raw.clone()),
        CellWriteValue::Json { text, .. } => serde_json::from_str::<serde_json::Value>(text)
            .map(Value::Json)
            .unwrap_or_else(|_| Value::String(text.clone())),
        CellWriteValue::Bytes(b) => Value::Bytes(b.clone()),
        CellWriteValue::Geometry { wkt, srid, .. } => match srid {
            Some(id) if *id > 0 => Value::String(format!("SRID={id};{wkt}")),
            _ => Value::String(wkt.clone()),
        },
    }
}


