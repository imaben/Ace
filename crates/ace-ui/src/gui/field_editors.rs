//! Specialized field-editor helpers for JSON, BLOB/Hex, Image, and Geometry values.
//!
//! Pure data inspection, formatting, parsing, and conversion logic lives here so it
//! stays thoroughly unit-tested and cleanly decoupled from GPUI modal rendering.

use ace_core::Value;
use ace_sql::CellWriteValue;
use base64::Engine as _;
use gpui_kit::ImageFormat;
use sha2::{Digest as _, Sha256};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonInspection {
    pub valid: bool,
    pub error: Option<String>,
    pub kind: Option<&'static str>,
    pub entries: Option<usize>,
    pub depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonTreeRow {
    pub depth: usize,
    pub key: Option<String>,
    pub type_tag: &'static str,
    pub preview: String,
}

pub fn inspect_json(raw: &str) -> JsonInspection {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return JsonInspection {
            valid: false,
            error: Some("Empty JSON input".into()),
            kind: None,
            entries: None,
            depth: 0,
        };
    }
    match serde_json::from_str::<serde_json::Value>(trimmed) {
        Ok(val) => {
            let (kind, entries) = match &val {
                serde_json::Value::Object(map) => ("Object", Some(map.len())),
                serde_json::Value::Array(arr) => ("Array", Some(arr.len())),
                serde_json::Value::String(_) => ("String", None),
                serde_json::Value::Number(_) => ("Number", None),
                serde_json::Value::Bool(_) => ("Boolean", None),
                serde_json::Value::Null => ("Null", None),
            };
            JsonInspection {
                valid: true,
                error: None,
                kind: Some(kind),
                entries,
                depth: json_depth(&val),
            }
        }
        Err(err) => JsonInspection {
            valid: false,
            error: Some(err.to_string()),
            kind: None,
            entries: None,
            depth: 0,
        },
    }
}

fn json_depth(val: &serde_json::Value) -> usize {
    match val {
        serde_json::Value::Array(arr) => {
            1 + arr.iter().map(json_depth).max().unwrap_or(0)
        }
        serde_json::Value::Object(map) => {
            1 + map.values().map(json_depth).max().unwrap_or(0)
        }
        _ => 0,
    }
}

pub fn pretty_json(raw: &str) -> Result<String, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&parsed).map_err(|e| e.to_string())
}

pub fn minify_json(raw: &str) -> Result<String, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    serde_json::to_string(&parsed).map_err(|e| e.to_string())
}

pub fn sort_json_keys(raw: &str) -> Result<String, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    let sorted = sort_json_value(parsed);
    serde_json::to_string_pretty(&sorted).map_err(|e| e.to_string())
}

fn sort_json_value(val: serde_json::Value) -> serde_json::Value {
    match val {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<(String, serde_json::Value)> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut out = serde_json::Map::with_capacity(entries.len());
            for (k, v) in entries {
                out.insert(k, sort_json_value(v));
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.into_iter().map(sort_json_value).collect())
        }
        other => other,
    }
}

pub fn build_json_tree(raw: &str, max_rows: usize) -> Result<Vec<JsonTreeRow>, String> {
    let parsed: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    collect_json_tree(&parsed, None, 0, max_rows, &mut rows);
    Ok(rows)
}

fn collect_json_tree(
    val: &serde_json::Value,
    key: Option<String>,
    depth: usize,
    max_rows: usize,
    out: &mut Vec<JsonTreeRow>,
) {
    if out.len() >= max_rows {
        return;
    }
    match val {
        serde_json::Value::Object(map) => {
            out.push(JsonTreeRow {
                depth,
                key,
                type_tag: "{}",
                preview: format!("{} keys", map.len()),
            });
            for (k, v) in map {
                collect_json_tree(v, Some(k.clone()), depth + 1, max_rows, out);
                if out.len() >= max_rows {
                    break;
                }
            }
        }
        serde_json::Value::Array(arr) => {
            out.push(JsonTreeRow {
                depth,
                key,
                type_tag: "[]",
                preview: format!("{} items", arr.len()),
            });
            for (i, v) in arr.iter().enumerate() {
                collect_json_tree(v, Some(format!("[{i}]")), depth + 1, max_rows, out);
                if out.len() >= max_rows {
                    break;
                }
            }
        }
        serde_json::Value::String(s) => out.push(JsonTreeRow {
            depth,
            key,
            type_tag: "str",
            preview: format!("\"{}\"", truncate_chars(s, 120)),
        }),
        serde_json::Value::Number(n) => out.push(JsonTreeRow {
            depth,
            key,
            type_tag: "num",
            preview: n.to_string(),
        }),
        serde_json::Value::Bool(b) => out.push(JsonTreeRow {
            depth,
            key,
            type_tag: "bool",
            preview: b.to_string(),
        }),
        serde_json::Value::Null => out.push(JsonTreeRow {
            depth,
            key,
            type_tag: "null",
            preview: "null".into(),
        }),
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max).collect();
        format!("{head}…")
    }
}

// ─── BLOB / Hex helpers ────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HexDumpLine {
    pub offset: String,
    pub hex_left: String,
    pub hex_right: String,
    pub ascii: String,
}

/// Format bytes as readable uppercase hex, 16 bytes per line with spaces.
pub fn format_hex_spaced(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(bytes.len() * 3 + bytes.len() / 16);
    for (idx, b) in bytes.iter().enumerate() {
        if idx > 0 {
            if idx % 16 == 0 {
                out.push('\n');
            } else {
                out.push(' ');
            }
        }
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    out
}

/// Parse user-entered hex text into raw bytes.
/// Accepts spaces, newlines, colons, hyphens, `0x` / `\x` prefixes, and `X'...'`.
pub fn parse_hex_input(raw: &str) -> Result<Vec<u8>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let stripped = if let Some(inner) = trimmed
        .strip_prefix("X'")
        .or_else(|| trimmed.strip_prefix("x'"))
        .and_then(|s| s.strip_suffix('\''))
    {
        inner
    } else if let Some(inner) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .or_else(|| trimmed.strip_prefix("\\x"))
        .or_else(|| trimmed.strip_prefix("\\X"))
    {
        inner
    } else {
        trimmed
    };

    let mut clean = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        if ch.is_ascii_hexdigit() {
            clean.push(ch);
        } else if ch.is_whitespace() || ch == ':' || ch == '-' || ch == '_' {
            continue;
        } else {
            return Err(format!("Invalid hex character '{ch}'"));
        }
    }

    if !clean.len().is_multiple_of(2) {
        return Err("Hex input must contain an even number of hex digits".into());
    }
    hex::decode(&clean).map_err(|e| e.to_string())
}

pub fn format_hex_dump(bytes: &[u8], max_bytes: usize) -> Vec<HexDumpLine> {
    let slice = &bytes[..bytes.len().min(max_bytes)];
    let mut lines = Vec::with_capacity(slice.len().div_ceil(16));
    for (chunk_idx, chunk) in slice.chunks(16).enumerate() {
        let offset = format!("{:08X}", chunk_idx * 16);
        let mut hex_left = String::with_capacity(24);
        let mut hex_right = String::with_capacity(24);
        let mut ascii = String::with_capacity(16);
        for i in 0..16 {
            let target = if i < 8 { &mut hex_left } else { &mut hex_right };
            if i % 8 != 0 {
                target.push(' ');
            }
            if let Some(&b) = chunk.get(i) {
                use std::fmt::Write as _;
                let _ = write!(target, "{b:02X}");
                if (0x20..=0x7E).contains(&b) {
                    ascii.push(b as char);
                } else {
                    ascii.push('.');
                }
            } else {
                target.push_str("  ");
            }
        }
        lines.push(HexDumpLine {
            offset,
            hex_left,
            hex_right,
            ascii,
        });
    }
    lines
}

pub fn encode_base64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode_base64(raw: &str) -> Result<Vec<u8>, String> {
    let compact: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|e| e.to_string())
}

pub fn bytes_sha256_short(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(&digest[..8])
}

pub fn format_byte_size(len: usize) -> String {
    if len < 1024 {
        format!("{len} B")
    } else if len < 1024 * 1024 {
        format!("{:.1} KB", len as f64 / 1024.0)
    } else {
        format!("{:.2} MB", len as f64 / (1024.0 * 1024.0))
    }
}

pub fn detect_binary_signature(bytes: &[u8]) -> Option<&'static str> {
    if let Some(info) = detect_image_info(bytes) {
        return Some(info.format.label());
    }
    if bytes.starts_with(b"%PDF-") {
        return Some("PDF");
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return Some("ZIP");
    }
    if bytes.starts_with(&[0x1F, 0x8B]) {
        return Some("GZIP");
    }
    if bytes.starts_with(b"SQLite format 3\0") {
        return Some("SQLite");
    }
    if !bytes.is_empty() && std::str::from_utf8(bytes).is_ok() {
        return Some("UTF-8");
    }
    None
}

// ─── Image helpers ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Ico,
    Tiff,
    Svg,
}

impl DetectedImageFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Webp => "WebP",
            Self::Bmp => "BMP",
            Self::Ico => "ICO",
            Self::Tiff => "TIFF",
            Self::Svg => "SVG",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Ico => "ico",
            Self::Tiff => "tiff",
            Self::Svg => "svg",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Ico => "image/x-icon",
            Self::Tiff => "image/tiff",
            Self::Svg => "image/svg+xml",
        }
    }

    pub fn to_gpui_format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Gif => ImageFormat::Gif,
            Self::Webp => ImageFormat::Webp,
            Self::Bmp => ImageFormat::Bmp,
            Self::Ico => ImageFormat::Ico,
            Self::Tiff => ImageFormat::Tiff,
            Self::Svg => ImageFormat::Svg,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: DetectedImageFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub byte_len: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageStorageKind {
    RawBytes,
    DataUrl,
    Base64Text,
    SvgText,
}

pub fn extract_image_bytes(value: &Value) -> Option<(Vec<u8>, ImageStorageKind)> {
    match value {
        Value::Bytes(b) => {
            if detect_image_info(b).is_some() {
                Some((b.clone(), ImageStorageKind::RawBytes))
            } else {
                None
            }
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if looks_like_svg(trimmed.as_bytes()) {
                return Some((trimmed.as_bytes().to_vec(), ImageStorageKind::SvgText));
            }
            if let Some(rest) = trimmed.strip_prefix("data:image/") {
                if let Some((_, payload)) = rest.split_once(";base64,") {
                    if let Ok(decoded) = decode_base64(payload) {
                        if detect_image_info(&decoded).is_some() {
                            return Some((decoded, ImageStorageKind::DataUrl));
                        }
                    }
                }
            }
            // Recognize standalone base64 image blobs in TEXT columns.
            if trimmed.len() >= 32
                && trimmed.len() <= 8 * 1024 * 1024
                && trimmed
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'\n' | b'\r'))
            {
                if let Ok(decoded) = decode_base64(trimmed) {
                    if detect_image_info(&decoded).is_some() {
                        return Some((decoded, ImageStorageKind::Base64Text));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

pub fn detect_image_info(bytes: &[u8]) -> Option<ImageInfo> {
    let byte_len = bytes.len();
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let dims = if bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
            let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
            let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
            Some((w, h))
        } else {
            None
        };
        return Some(ImageInfo {
            format: DetectedImageFormat::Png,
            width: dims.map(|d| d.0),
            height: dims.map(|d| d.1),
            byte_len,
        });
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        let dims = parse_jpeg_dimensions(bytes);
        return Some(ImageInfo {
            format: DetectedImageFormat::Jpeg,
            width: dims.map(|d| d.0),
            height: dims.map(|d| d.1),
            byte_len,
        });
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        let dims = if bytes.len() >= 10 {
            let w = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
            let h = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
            Some((w, h))
        } else {
            None
        };
        return Some(ImageInfo {
            format: DetectedImageFormat::Gif,
            width: dims.map(|d| d.0),
            height: dims.map(|d| d.1),
            byte_len,
        });
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        let dims = parse_webp_dimensions(bytes);
        return Some(ImageInfo {
            format: DetectedImageFormat::Webp,
            width: dims.map(|d| d.0),
            height: dims.map(|d| d.1),
            byte_len,
        });
    }
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let w = i32::from_le_bytes(bytes[18..22].try_into().ok()?).unsigned_abs();
        let h = i32::from_le_bytes(bytes[22..26].try_into().ok()?).unsigned_abs();
        return Some(ImageInfo {
            format: DetectedImageFormat::Bmp,
            width: Some(w),
            height: Some(h),
            byte_len,
        });
    }
    if bytes.len() >= 8 && bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        let w = if bytes[6] == 0 { 256 } else { bytes[6] as u32 };
        let h = if bytes[7] == 0 { 256 } else { bytes[7] as u32 };
        return Some(ImageInfo {
            format: DetectedImageFormat::Ico,
            width: Some(w),
            height: Some(h),
            byte_len,
        });
    }
    if bytes.len() >= 4
        && (bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*"))
    {
        return Some(ImageInfo {
            format: DetectedImageFormat::Tiff,
            width: None,
            height: None,
            byte_len,
        });
    }
    if looks_like_svg(bytes) {
        return Some(ImageInfo {
            format: DetectedImageFormat::Svg,
            width: None,
            height: None,
            byte_len,
        });
    }
    None
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    if bytes.len() < 10 || bytes.len() > 8 * 1024 * 1024 {
        return false;
    }
    let Ok(s) = std::str::from_utf8(bytes) else {
        return false;
    };
    let trimmed = s.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with("<svg")
        || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
}

fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 4 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        // SOF0..SOF3, SOF5..SOF7, SOF9..SOF11, SOF13..SOF15
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 {
            let h = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return Some((w, h));
        }
        i += seg_len;
    }
    None
}

fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" => {
            let w = 1 + (bytes[24] as u32
                | ((bytes[25] as u32) << 8)
                | ((bytes[26] as u32) << 16));
            let h = 1 + (bytes[27] as u32
                | ((bytes[28] as u32) << 8)
                | ((bytes[29] as u32) << 16));
            Some((w, h))
        }
        b"VP8 " if bytes.len() >= 30 => {
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF) as u32;
            Some((w, h))
        }
        b"VP8L" if bytes.len() >= 25 => {
            let bits = u32::from_le_bytes(bytes[21..25].try_into().ok()?);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Some((w, h))
        }
        _ => None,
    }
}

/// Convert image bytes into the appropriate [`CellWriteValue`] honoring the original storage style.
pub fn image_bytes_to_write_value(
    bytes: &[u8],
    storage: ImageStorageKind,
    column_type: Option<String>,
) -> CellWriteValue {
    match storage {
        ImageStorageKind::RawBytes => CellWriteValue::Bytes(bytes.to_vec()),
        ImageStorageKind::SvgText => CellWriteValue::Scalar {
            raw: String::from_utf8_lossy(bytes).into_owned(),
            column_type,
        },
        ImageStorageKind::Base64Text => CellWriteValue::Scalar {
            raw: encode_base64(bytes),
            column_type,
        },
        ImageStorageKind::DataUrl => {
            let mime = detect_image_info(bytes)
                .map(|i| i.format.mime())
                .unwrap_or("application/octet-stream");
            CellWriteValue::Scalar {
                raw: format!("data:{mime};base64,{}", encode_base64(bytes)),
                column_type,
            }
        }
    }
}

// ─── Geometry helpers (WKT / EWKT / WKB / EWKB / MySQL SRID+WKB / GeoJSON / PG) ───

#[derive(Debug, Clone, PartialEq)]
pub enum ParsedGeometry {
    Point(f64, f64),
    LineString(Vec<(f64, f64)>),
    Polygon(Vec<Vec<(f64, f64)>>),
    MultiPoint(Vec<(f64, f64)>),
    MultiLineString(Vec<Vec<(f64, f64)>>),
    MultiPolygon(Vec<Vec<Vec<(f64, f64)>>>),
    GeometryCollection(Vec<ParsedGeometry>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GeometryStats {
    pub kind_label: &'static str,
    pub point_count: usize,
    pub part_count: usize,
    pub bbox: Option<(f64, f64, f64, f64)>,
}

impl ParsedGeometry {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Point(..) => "POINT",
            Self::LineString(..) => "LINESTRING",
            Self::Polygon(..) => "POLYGON",
            Self::MultiPoint(..) => "MULTIPOINT",
            Self::MultiLineString(..) => "MULTILINESTRING",
            Self::MultiPolygon(..) => "MULTIPOLYGON",
            Self::GeometryCollection(..) => "GEOMETRYCOLLECTION",
        }
    }

    pub fn stats(&self) -> GeometryStats {
        let mut points = Vec::new();
        self.collect_points(&mut points);
        let bbox = if points.is_empty() {
            None
        } else {
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &(x, y) in &points {
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
            Some((min_x, min_y, max_x, max_y))
        };
        let part_count = match self {
            Self::Point(..) => 1,
            Self::LineString(..) => 1,
            Self::Polygon(rings) => rings.len(),
            Self::MultiPoint(pts) => pts.len(),
            Self::MultiLineString(lines) => lines.len(),
            Self::MultiPolygon(polys) => polys.len(),
            Self::GeometryCollection(items) => items.len(),
        };
        GeometryStats {
            kind_label: self.kind_label(),
            point_count: points.len(),
            part_count,
            bbox,
        }
    }

    fn collect_points(&self, out: &mut Vec<(f64, f64)>) {
        match self {
            Self::Point(x, y) => out.push((*x, *y)),
            Self::LineString(pts) | Self::MultiPoint(pts) => out.extend_from_slice(pts),
            Self::Polygon(rings) | Self::MultiLineString(rings) => {
                for r in rings {
                    out.extend_from_slice(r);
                }
            }
            Self::MultiPolygon(polys) => {
                for p in polys {
                    for r in p {
                        out.extend_from_slice(r);
                    }
                }
            }
            Self::GeometryCollection(items) => {
                for item in items {
                    item.collect_points(out);
                }
            }
        }
    }
}

pub fn looks_like_geometry_text(trimmed: &str) -> bool {
    let upper = trimmed.to_ascii_uppercase();
    upper.starts_with("POINT")
        || upper.starts_with("LINESTRING")
        || upper.starts_with("POLYGON")
        || upper.starts_with("MULTIPOINT")
        || upper.starts_with("MULTILINESTRING")
        || upper.starts_with("MULTIPOLYGON")
        || upper.starts_with("GEOMETRYCOLLECTION")
        || upper.starts_with("SRID=")
}

/// Extract editable WKT/native text, optional SRID, and parsed geometry from any cell value
/// (supports MySQL 4-byte-SRID+WKB, standard WKB/EWKB, PostGIS hex EWKB, EWKT, WKT, PG native).
pub fn extract_geometry_from_value(
    value: &Value,
) -> (String, Option<u32>, Option<ParsedGeometry>) {
    match value {
        Value::Null => (String::new(), None, None),
        Value::Bytes(bytes) => {
            if let Ok((srid, geom)) = parse_wkb_or_mysql_geom(bytes) {
                let wkt = geometry_to_wkt(&geom);
                return (wkt, srid, Some(geom));
            }
            (format_hex_spaced(bytes), None, None)
        }
        Value::String(s) => {
            let trimmed = s.trim();
            // PostGIS often returns hex-encoded EWKB strings (e.g. `0101000020E6100000...`).
            if trimmed.len() >= 18
                && trimmed.len().is_multiple_of(2)
                && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
            {
                if let Ok(raw) = hex::decode(trimmed) {
                    if let Ok((srid, geom)) = parse_wkb_or_mysql_geom(&raw) {
                        return (geometry_to_wkt(&geom), srid, Some(geom));
                    }
                }
            }
            if let Ok((srid, geom)) = parse_geometry_text(trimmed) {
                let clean_wkt = if trimmed.to_ascii_uppercase().starts_with("SRID=") {
                    geometry_to_wkt(&geom)
                } else {
                    trimmed.to_string()
                };
                return (clean_wkt, srid, Some(geom));
            }
            if let Ok(geom) = geojson_to_geometry(trimmed) {
                return (geometry_to_wkt(&geom), None, Some(geom));
            }
            (trimmed.to_string(), None, None)
        }
        Value::Json(j) => {
            let raw = j.to_string();
            if let Ok(geom) = geojson_to_geometry(&raw) {
                return (geometry_to_wkt(&geom), None, Some(geom));
            }
            (raw, None, None)
        }
        other => (other.to_string(), None, None),
    }
}

/// Parse WKB / EWKB or MySQL internal geometry binary (`[u32 LE srid][WKB]`).
pub fn parse_wkb_or_mysql_geom(bytes: &[u8]) -> Result<(Option<u32>, ParsedGeometry), String> {
    // Try standard WKB/EWKB first (byte order 0 = BE, 1 = LE).
    if let Ok((srid, geom, consumed)) = parse_wkb_at(bytes, 0) {
        if consumed == bytes.len() {
            return Ok((srid, geom));
        }
    }
    // Try MySQL internal format: 4-byte little-endian SRID followed by standard WKB.
    if bytes.len() >= 9 {
        let srid = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        if let Ok((inner_srid, geom, consumed)) = parse_wkb_at(bytes, 4) {
            if consumed == bytes.len() {
                let final_srid = inner_srid.or(if srid > 0 { Some(srid) } else { None });
                return Ok((final_srid, geom));
            }
        }
    }
    Err("Not a recognized WKB / EWKB / MySQL geometry payload".into())
}

fn parse_wkb_at(bytes: &[u8], mut pos: usize) -> Result<(Option<u32>, ParsedGeometry, usize), String> {
    if pos >= bytes.len() {
        return Err("Unexpected end of WKB".into());
    }
    let byte_order = bytes[pos];
    pos += 1;
    let le = match byte_order {
        0 => false,
        1 => true,
        _ => return Err("Invalid WKB byte order".into()),
    };

    let read_u32 = |p: &mut usize| -> Result<u32, String> {
        if *p + 4 > bytes.len() {
            return Err("Unexpected EOF reading u32".into());
        }
        let arr: [u8; 4] = bytes[*p..*p + 4].try_into().unwrap();
        *p += 4;
        Ok(if le {
            u32::from_le_bytes(arr)
        } else {
            u32::from_be_bytes(arr)
        })
    };

    let read_f64 = |p: &mut usize| -> Result<f64, String> {
        if *p + 8 > bytes.len() {
            return Err("Unexpected EOF reading f64".into());
        }
        let arr: [u8; 8] = bytes[*p..*p + 8].try_into().unwrap();
        *p += 8;
        Ok(if le {
            f64::from_le_bytes(arr)
        } else {
            f64::from_be_bytes(arr)
        })
    };

    let raw_type = read_u32(&mut pos)?;
    let has_srid = (raw_type & 0x2000_0000) != 0;
    let has_z = (raw_type & 0x8000_0000) != 0;
    let has_m = (raw_type & 0x4000_0000) != 0;
    let stripped_type = raw_type & 0x0FFF_FFFF;
    let (base_type, iso_dims) = if stripped_type >= 3000 {
        (stripped_type - 3000, 4usize)
    } else if stripped_type >= 2000 {
        (stripped_type - 2000, 3usize)
    } else if stripped_type >= 1000 {
        (stripped_type - 1000, 3usize)
    } else {
        (
            stripped_type,
            2 + usize::from(has_z) + usize::from(has_m),
        )
    };
    let srid = if has_srid {
        Some(read_u32(&mut pos)?)
    } else {
        None
    };

    let read_point = |p: &mut usize| -> Result<(f64, f64), String> {
        let x = read_f64(p)?;
        let y = read_f64(p)?;
        for _ in 2..iso_dims {
            let _ = read_f64(p)?;
        }
        Ok((x, y))
    };

    let read_point_ring = |p: &mut usize| -> Result<Vec<(f64, f64)>, String> {
        let count = read_u32(p)? as usize;
        if count > 1_000_000 {
            return Err("WKB point count too large".into());
        }
        let mut pts = Vec::with_capacity(count);
        for _ in 0..count {
            pts.push(read_point(p)?);
        }
        Ok(pts)
    };

    let geom = match base_type {
        1 => {
            let (x, y) = read_point(&mut pos)?;
            ParsedGeometry::Point(x, y)
        }
        2 => ParsedGeometry::LineString(read_point_ring(&mut pos)?),
        3 => {
            let ring_count = read_u32(&mut pos)? as usize;
            if ring_count > 100_000 {
                return Err("WKB ring count too large".into());
            }
            let mut rings = Vec::with_capacity(ring_count);
            for _ in 0..ring_count {
                rings.push(read_point_ring(&mut pos)?);
            }
            ParsedGeometry::Polygon(rings)
        }
        4 => {
            let count = read_u32(&mut pos)? as usize;
            let mut pts = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                if let ParsedGeometry::Point(x, y) = sub {
                    pts.push((x, y));
                }
            }
            ParsedGeometry::MultiPoint(pts)
        }
        5 => {
            let count = read_u32(&mut pos)? as usize;
            let mut lines = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                if let ParsedGeometry::LineString(pts) = sub {
                    lines.push(pts);
                }
            }
            ParsedGeometry::MultiLineString(lines)
        }
        6 => {
            let count = read_u32(&mut pos)? as usize;
            let mut polys = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                if let ParsedGeometry::Polygon(rings) = sub {
                    polys.push(rings);
                }
            }
            ParsedGeometry::MultiPolygon(polys)
        }
        7 => {
            let count = read_u32(&mut pos)? as usize;
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                let (_, sub, next_pos) = parse_wkb_at(bytes, pos)?;
                pos = next_pos;
                items.push(sub);
            }
            ParsedGeometry::GeometryCollection(items)
        }
        _ => return Err(format!("Unsupported WKB geometry type {base_type}")),
    };

    Ok((srid, geom, pos))
}

/// Parse WKT, EWKT (`SRID=...;...`), or PostgreSQL native geometry text (`(x,y)`, `((x1,y1),(x2,y2))`, `<(x,y),r>`).
pub fn parse_geometry_text(input: &str) -> Result<(Option<u32>, ParsedGeometry), String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Empty geometry".into());
    }

    // Handle EWKT prefix `SRID=4326;...`
    let (srid, body) = if let Some(rest) = trimmed
        .strip_prefix("SRID=")
        .or_else(|| trimmed.strip_prefix("srid="))
    {
        if let Some((num, geom_str)) = rest.split_once(';') {
            let parsed = num
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("Invalid SRID '{num}'"))?;
            (Some(parsed), geom_str.trim())
        } else {
            return Err("Missing ';' after SRID prefix".into());
        }
    } else {
        (None, trimmed)
    };

    // Native PostgreSQL geometric literals: `(x,y)`, `<(x,y),r>`, `[(x1,y1),(x2,y2)]`, `((x1,y1),...)`
    if body.starts_with('(') || body.starts_with('[') || body.starts_with('<') {
        if let Ok(geom) = parse_pg_native_geometry(body) {
            return Ok((srid, geom));
        }
    }

    let mut parser = WktParser::new(body);
    let geom = parser.parse_geometry()?;
    parser.skip_ws();
    if !parser.is_eof() {
        return Err(format!("Unexpected trailing text near '{}'", parser.rest()));
    }
    Ok((srid, geom))
}

fn parse_pg_native_geometry(body: &str) -> Result<ParsedGeometry, String> {
    // Circle: `<(x,y),r>` -> approximate as 32-vertex polygon for preview
    if let Some(inner) = body.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
        if let Some((pt_str, r_str)) = inner.rsplit_once(',') {
            let (cx, cy) = parse_pg_pair(pt_str.trim())?;
            let r: f64 = r_str.trim().parse().map_err(|_| "Invalid circle radius")?;
            let mut ring = Vec::with_capacity(33);
            for i in 0..=32 {
                let angle = (i as f64 / 32.0) * std::f64::consts::TAU;
                ring.push((cx + r * angle.cos(), cy + r * angle.sin()));
            }
            return Ok(ParsedGeometry::Polygon(vec![ring]));
        }
    }

    // Open path / lseg: `[(x1,y1),(x2,y2),...]`
    if let Some(inner) = body.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let pts = parse_pg_pair_list(inner)?;
        if pts.len() >= 2 {
            return Ok(ParsedGeometry::LineString(pts));
        }
    }

    // Single point `(x,y)`
    if let Ok((x, y)) = parse_pg_pair(body) {
        return Ok(ParsedGeometry::Point(x, y));
    }

    // Box `(x1,y1),(x2,y2)`
    let pts = parse_pg_pair_list(body)?;
    if pts.len() == 2 {
        let (x1, y1) = pts[0];
        let (x2, y2) = pts[1];
        return Ok(ParsedGeometry::Polygon(vec![vec![
            (x1, y1),
            (x2, y1),
            (x2, y2),
            (x1, y2),
            (x1, y1),
        ]]));
    }

    // Polygon / closed path `((x1,y1),(x2,y2),...)`
    if let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let mut poly_pts = parse_pg_pair_list(inner)?;
        if poly_pts.len() >= 3 {
            if poly_pts.first() != poly_pts.last() {
                poly_pts.push(poly_pts[0]);
            }
            return Ok(ParsedGeometry::Polygon(vec![poly_pts]));
        }
    }

    Err("Unrecognized PostgreSQL native geometry".into())
}

fn parse_pg_pair(s: &str) -> Result<(f64, f64), String> {
    let inner = s
        .strip_prefix('(')
        .and_then(|v| v.strip_suffix(')'))
        .ok_or_else(|| "Expected (x,y)".to_string())?;
    let (a, b) = inner
        .split_once(',')
        .ok_or_else(|| "Expected comma in (x,y)".to_string())?;
    if a.contains('(') || b.contains('(') {
        return Err("Nested pair".into());
    }
    let x: f64 = a.trim().parse().map_err(|_| "Invalid x")?;
    let y: f64 = b.trim().parse().map_err(|_| "Invalid y")?;
    Ok((x, y))
}

fn parse_pg_pair_list(s: &str) -> Result<Vec<(f64, f64)>, String> {
    let mut pts = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            ')' => {
                if depth == 0 {
                    return Err("Unmatched ')'".into());
                }
                depth -= 1;
                if depth == 0 {
                    if let Some(st) = start.take() {
                        pts.push(parse_pg_pair(&s[st..=i])?);
                    }
                }
            }
            _ => {}
        }
    }
    if pts.is_empty() {
        return Err("No coordinate pairs found".into());
    }
    Ok(pts)
}

struct WktParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> WktParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.src.len()
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.rest().chars().next() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_ws();
        self.rest().chars().next()
    }

    fn expect_char(&mut self, expected: char) -> Result<(), String> {
        self.skip_ws();
        match self.rest().chars().next() {
            Some(c) if c == expected => {
                self.pos += c.len_utf8();
                Ok(())
            }
            other => Err(format!(
                "Expected '{expected}', found {}",
                other.map(|c| format!("'{c}'")).unwrap_or_else(|| "EOF".into())
            )),
        }
    }

    fn read_word(&mut self) -> Result<String, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(ch) = self.rest().chars().next() {
            if ch.is_ascii_alphabetic() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("Expected geometry type near '{}'", self.rest()));
        }
        Ok(self.src[start..self.pos].to_ascii_uppercase())
    }

    fn read_number(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(ch) = self.rest().chars().next() {
            if ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+' | 'e' | 'E') {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("Expected number near '{}'", self.rest()));
        }
        self.src[start..self.pos]
            .parse::<f64>()
            .map_err(|_| format!("Invalid number '{}'", &self.src[start..self.pos]))
    }

    fn skip_optional_zm(&mut self) {
        let saved = self.pos;
        if let Ok(w) = self.read_word() {
            if !matches!(w.as_str(), "Z" | "M" | "ZM") {
                self.pos = saved;
            }
        } else {
            self.pos = saved;
        }
    }

    fn try_consume_empty(&mut self) -> bool {
        let saved = self.pos;
        if let Ok(w) = self.read_word() {
            if w == "EMPTY" {
                return true;
            }
        }
        self.pos = saved;
        false
    }

    fn read_coord(&mut self) -> Result<(f64, f64), String> {
        let x = self.read_number()?;
        let y = self.read_number()?;
        // Consume optional Z / M dimensions gracefully.
        while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '-' || c == '+' || c == '.') {
            let _ = self.read_number()?;
        }
        Ok((x, y))
    }

    fn read_coord_list(&mut self) -> Result<Vec<(f64, f64)>, String> {
        self.expect_char('(')?;
        let mut pts = Vec::new();
        loop {
            pts.push(self.read_coord()?);
            match self.peek() {
                Some(',') => {
                    self.expect_char(',')?;
                }
                Some(')') => {
                    self.expect_char(')')?;
                    break;
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ')', found {}",
                        other.map(|c| format!("'{c}'")).unwrap_or_else(|| "EOF".into())
                    ));
                }
            }
        }
        Ok(pts)
    }

    fn read_ring_list(&mut self) -> Result<Vec<Vec<(f64, f64)>>, String> {
        self.expect_char('(')?;
        let mut rings = Vec::new();
        loop {
            rings.push(self.read_coord_list()?);
            match self.peek() {
                Some(',') => {
                    self.expect_char(',')?;
                }
                Some(')') => {
                    self.expect_char(')')?;
                    break;
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ')', found {}",
                        other.map(|c| format!("'{c}'")).unwrap_or_else(|| "EOF".into())
                    ));
                }
            }
        }
        Ok(rings)
    }

    fn parse_geometry(&mut self) -> Result<ParsedGeometry, String> {
        let kind = self.read_word()?;
        self.skip_optional_zm();
        match kind.as_str() {
            "POINT" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiPoint(Vec::new()));
                }
                self.expect_char('(')?;
                let (x, y) = self.read_coord()?;
                self.expect_char(')')?;
                Ok(ParsedGeometry::Point(x, y))
            }
            "LINESTRING" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::LineString(Vec::new()));
                }
                Ok(ParsedGeometry::LineString(self.read_coord_list()?))
            }
            "POLYGON" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::Polygon(Vec::new()));
                }
                Ok(ParsedGeometry::Polygon(self.read_ring_list()?))
            }
            "MULTIPOINT" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiPoint(Vec::new()));
                }
                self.expect_char('(')?;
                let mut pts = Vec::new();
                loop {
                    if self.peek() == Some('(') {
                        self.expect_char('(')?;
                        let pt = self.read_coord()?;
                        self.expect_char(')')?;
                        pts.push(pt);
                    } else {
                        pts.push(self.read_coord()?);
                    }
                    match self.peek() {
                        Some(',') => self.expect_char(',')?,
                        Some(')') => {
                            self.expect_char(')')?;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in MULTIPOINT".into()),
                    }
                }
                Ok(ParsedGeometry::MultiPoint(pts))
            }
            "MULTILINESTRING" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiLineString(Vec::new()));
                }
                Ok(ParsedGeometry::MultiLineString(self.read_ring_list()?))
            }
            "MULTIPOLYGON" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::MultiPolygon(Vec::new()));
                }
                self.expect_char('(')?;
                let mut polys = Vec::new();
                loop {
                    polys.push(self.read_ring_list()?);
                    match self.peek() {
                        Some(',') => self.expect_char(',')?,
                        Some(')') => {
                            self.expect_char(')')?;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in MULTIPOLYGON".into()),
                    }
                }
                Ok(ParsedGeometry::MultiPolygon(polys))
            }
            "GEOMETRYCOLLECTION" | "GEOMCOLLECTION" => {
                if self.try_consume_empty() {
                    return Ok(ParsedGeometry::GeometryCollection(Vec::new()));
                }
                self.expect_char('(')?;
                let mut items = Vec::new();
                loop {
                    items.push(self.parse_geometry()?);
                    match self.peek() {
                        Some(',') => self.expect_char(',')?,
                        Some(')') => {
                            self.expect_char(')')?;
                            break;
                        }
                        _ => return Err("Expected ',' or ')' in GEOMETRYCOLLECTION".into()),
                    }
                }
                Ok(ParsedGeometry::GeometryCollection(items))
            }
            other => Err(format!("Unsupported WKT geometry type '{other}'")),
        }
    }
}

fn fmt_coord((x, y): (f64, f64)) -> String {
    format!("{x} {y}")
}

fn fmt_ring(pts: &[(f64, f64)]) -> String {
    let body = pts
        .iter()
        .map(|&p| fmt_coord(p))
        .collect::<Vec<_>>()
        .join(", ");
    format!("({body})")
}

pub fn geometry_to_wkt(geom: &ParsedGeometry) -> String {
    match geom {
        ParsedGeometry::Point(x, y) => format!("POINT({x} {y})"),
        ParsedGeometry::LineString(pts) => {
            if pts.is_empty() {
                "LINESTRING EMPTY".into()
            } else {
                format!("LINESTRING{}", fmt_ring(pts))
            }
        }
        ParsedGeometry::Polygon(rings) => {
            if rings.is_empty() {
                "POLYGON EMPTY".into()
            } else {
                let body = rings.iter().map(|r| fmt_ring(r)).collect::<Vec<_>>().join(", ");
                format!("POLYGON({body})")
            }
        }
        ParsedGeometry::MultiPoint(pts) => {
            if pts.is_empty() {
                "MULTIPOINT EMPTY".into()
            } else {
                let body = pts
                    .iter()
                    .map(|&(x, y)| format!("({x} {y})"))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("MULTIPOINT({body})")
            }
        }
        ParsedGeometry::MultiLineString(lines) => {
            if lines.is_empty() {
                "MULTILINESTRING EMPTY".into()
            } else {
                let body = lines.iter().map(|l| fmt_ring(l)).collect::<Vec<_>>().join(", ");
                format!("MULTILINESTRING({body})")
            }
        }
        ParsedGeometry::MultiPolygon(polys) => {
            if polys.is_empty() {
                "MULTIPOLYGON EMPTY".into()
            } else {
                let body = polys
                    .iter()
                    .map(|rings| {
                        let inner = rings.iter().map(|r| fmt_ring(r)).collect::<Vec<_>>().join(", ");
                        format!("({inner})")
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("MULTIPOLYGON({body})")
            }
        }
        ParsedGeometry::GeometryCollection(items) => {
            if items.is_empty() {
                "GEOMETRYCOLLECTION EMPTY".into()
            } else {
                let body = items
                    .iter()
                    .map(geometry_to_wkt)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("GEOMETRYCOLLECTION({body})")
            }
        }
    }
}

pub fn geometry_to_geojson(geom: &ParsedGeometry) -> serde_json::Value {
    let pt_json = |(x, y): (f64, f64)| serde_json::json!([x, y]);
    let ring_json = |pts: &[(f64, f64)]| {
        serde_json::Value::Array(pts.iter().copied().map(pt_json).collect())
    };
    match geom {
        ParsedGeometry::Point(x, y) => serde_json::json!({
            "type": "Point",
            "coordinates": [x, y]
        }),
        ParsedGeometry::LineString(pts) => serde_json::json!({
            "type": "LineString",
            "coordinates": ring_json(pts)
        }),
        ParsedGeometry::Polygon(rings) => serde_json::json!({
            "type": "Polygon",
            "coordinates": rings.iter().map(|r| ring_json(r)).collect::<Vec<_>>()
        }),
        ParsedGeometry::MultiPoint(pts) => serde_json::json!({
            "type": "MultiPoint",
            "coordinates": ring_json(pts)
        }),
        ParsedGeometry::MultiLineString(lines) => serde_json::json!({
            "type": "MultiLineString",
            "coordinates": lines.iter().map(|l| ring_json(l)).collect::<Vec<_>>()
        }),
        ParsedGeometry::MultiPolygon(polys) => serde_json::json!({
            "type": "MultiPolygon",
            "coordinates": polys
                .iter()
                .map(|rings| rings.iter().map(|r| ring_json(r)).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        }),
        ParsedGeometry::GeometryCollection(items) => serde_json::json!({
            "type": "GeometryCollection",
            "geometries": items.iter().map(geometry_to_geojson).collect::<Vec<_>>()
        }),
    }
}

pub fn geojson_to_geometry(raw: &str) -> Result<ParsedGeometry, String> {
    let val: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    geojson_value_to_geometry(&val)
}

fn geojson_value_to_geometry(val: &serde_json::Value) -> Result<ParsedGeometry, String> {
    let obj = val
        .as_object()
        .ok_or_else(|| "GeoJSON must be an object".to_string())?;
    let ty = obj
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "GeoJSON missing 'type'".to_string())?;
    if ty == "Feature" {
        let geom = obj
            .get("geometry")
            .ok_or_else(|| "GeoJSON Feature missing 'geometry'".to_string())?;
        return geojson_value_to_geometry(geom);
    }
    let parse_pt = |v: &serde_json::Value| -> Result<(f64, f64), String> {
        let arr = v
            .as_array()
            .ok_or_else(|| "Expected coordinate array".to_string())?;
        if arr.len() < 2 {
            return Err("Coordinate needs at least [x, y]".into());
        }
        let x = arr[0].as_f64().ok_or_else(|| "Invalid x coordinate".to_string())?;
        let y = arr[1].as_f64().ok_or_else(|| "Invalid y coordinate".to_string())?;
        Ok((x, y))
    };
    let parse_ring = |v: &serde_json::Value| -> Result<Vec<(f64, f64)>, String> {
        let arr = v
            .as_array()
            .ok_or_else(|| "Expected coordinate list".to_string())?;
        arr.iter().map(parse_pt).collect()
    };
    let coords = obj.get("coordinates");
    match ty {
        "Point" => {
            let (x, y) = parse_pt(coords.ok_or("Missing coordinates")?)?;
            Ok(ParsedGeometry::Point(x, y))
        }
        "LineString" => Ok(ParsedGeometry::LineString(parse_ring(
            coords.ok_or("Missing coordinates")?,
        )?)),
        "Polygon" => {
            let rings = coords
                .ok_or("Missing coordinates")?
                .as_array()
                .ok_or("Polygon coordinates must be array")?
                .iter()
                .map(parse_ring)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::Polygon(rings))
        }
        "MultiPoint" => Ok(ParsedGeometry::MultiPoint(parse_ring(
            coords.ok_or("Missing coordinates")?,
        )?)),
        "MultiLineString" => {
            let lines = coords
                .ok_or("Missing coordinates")?
                .as_array()
                .ok_or("MultiLineString coordinates must be array")?
                .iter()
                .map(parse_ring)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::MultiLineString(lines))
        }
        "MultiPolygon" => {
            let polys = coords
                .ok_or("Missing coordinates")?
                .as_array()
                .ok_or("MultiPolygon coordinates must be array")?
                .iter()
                .map(|poly| {
                    poly.as_array()
                        .ok_or_else(|| "Polygon must be array".to_string())?
                        .iter()
                        .map(parse_ring)
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::MultiPolygon(polys))
        }
        "GeometryCollection" => {
            let items = obj
                .get("geometries")
                .and_then(|v| v.as_array())
                .ok_or("GeometryCollection missing 'geometries'")?
                .iter()
                .map(geojson_value_to_geometry)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ParsedGeometry::GeometryCollection(items))
        }
        other => Err(format!("Unsupported GeoJSON type '{other}'")),
    }
}

/// Produce a short human-readable summary of a [`CellWriteValue`] for row-editor rows.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_modes_from_value_and_column_type() {
        assert_eq!(
            detect_field_editor_mode(&Value::String(r#"{"a":1}"#.into()), Some("text")),
            FieldEditorMode::Json
        );
        assert_eq!(
            detect_field_editor_mode(&Value::Null, Some("jsonb")),
            FieldEditorMode::Json
        );
        assert_eq!(
            detect_field_editor_mode(&Value::Bytes(vec![1, 2, 3]), Some("blob")),
            FieldEditorMode::Hex
        );
        // 1x1 minimal PNG header
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&16u32.to_be_bytes());
        png.extend_from_slice(&32u32.to_be_bytes());
        assert_eq!(
            detect_field_editor_mode(&Value::Bytes(png), Some("longblob")),
            FieldEditorMode::Image
        );
        assert_eq!(
            detect_field_editor_mode(&Value::Null, Some("geometry")),
            FieldEditorMode::Geometry
        );
        assert_eq!(
            detect_field_editor_mode(&Value::String("POINT(1 2)".into()), None),
            FieldEditorMode::Geometry
        );
    }

    #[test]
    fn json_format_minify_sort_and_inspect() {
        let raw = r#"{"b":2,"a":{"z":true,"c":[1,2,3]}}"#;
        let info = inspect_json(raw);
        assert!(info.valid);
        assert_eq!(info.kind, Some("Object"));
        assert_eq!(info.entries, Some(2));
        assert_eq!(info.depth, 3);

        let sorted = sort_json_keys(raw).unwrap();
        let a_pos = sorted.find("\"a\"").unwrap();
        let b_pos = sorted.find("\"b\"").unwrap();
        let c_pos = sorted.find("\"c\"").unwrap();
        let z_pos = sorted.find("\"z\"").unwrap();
        assert!(a_pos < b_pos);
        assert!(c_pos < z_pos);

        assert_eq!(minify_json(&sorted).unwrap(), r#"{"a":{"c":[1,2,3],"z":true},"b":2}"#);
        let tree = build_json_tree(raw, 50).unwrap();
        assert!(tree.len() >= 6);
    }

    #[test]
    fn hex_parse_format_and_dump() {
        let bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        let spaced = format_hex_spaced(&bytes);
        assert_eq!(spaced, "89 50 4E 47 0D 0A 1A 0A");
        assert_eq!(parse_hex_input(&spaced).unwrap(), bytes);
        assert_eq!(parse_hex_input("0x89504e470d0a1a0a").unwrap(), bytes);
        assert_eq!(parse_hex_input("X'89504E470D0A1A0A'").unwrap(), bytes);
        assert!(parse_hex_input("123").is_err());
        assert!(parse_hex_input("ZZ").is_err());

        let dump = format_hex_dump(&bytes, 1024);
        assert_eq!(dump.len(), 1);
        assert_eq!(dump[0].offset, "00000000");
        assert_eq!(dump[0].ascii, ".PNG....");
    }

    #[test]
    fn detects_png_gif_and_svg_images() {
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        let info = detect_image_info(&png).unwrap();
        assert_eq!(info.format, DetectedImageFormat::Png);
        assert_eq!(info.width, Some(640));
        assert_eq!(info.height, Some(480));

        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&32u16.to_le_bytes());
        gif.extend_from_slice(&16u16.to_le_bytes());
        let ginfo = detect_image_info(&gif).unwrap();
        assert_eq!(ginfo.format, DetectedImageFormat::Gif);
        assert_eq!(ginfo.width, Some(32));
        assert_eq!(ginfo.height, Some(16));

        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"></svg>";
        assert_eq!(detect_image_info(svg).unwrap().format, DetectedImageFormat::Svg);

        // Data URL detection
        let data_url = format!("data:image/png;base64,{}", encode_base64(&png));
        let (extracted, kind) = extract_image_bytes(&Value::String(data_url)).unwrap();
        assert_eq!(extracted, png);
        assert_eq!(kind, ImageStorageKind::DataUrl);
    }

    #[test]
    fn parses_mysql_wkb_ewkt_pg_and_roundtrips_geojson() {
        // MySQL internal format: 4-byte LE SRID (4326) + LE WKB POINT(116.5, 39.25)
        let mut mysql_pt = Vec::new();
        mysql_pt.extend_from_slice(&4326u32.to_le_bytes());
        mysql_pt.push(1u8); // LE
        mysql_pt.extend_from_slice(&1u32.to_le_bytes()); // POINT
        mysql_pt.extend_from_slice(&116.5f64.to_le_bytes());
        mysql_pt.extend_from_slice(&39.25f64.to_le_bytes());

        let (wkt, srid, geom) = extract_geometry_from_value(&Value::Bytes(mysql_pt));
        assert_eq!(wkt, "POINT(116.5 39.25)");
        assert_eq!(srid, Some(4326));
        assert_eq!(geom, Some(ParsedGeometry::Point(116.5, 39.25)));

        // PostGIS hex EWKB POINT(1, 2) with SRID 4326
        let mut ewkb = Vec::new();
        ewkb.push(1u8);
        ewkb.extend_from_slice(&(1u32 | 0x2000_0000).to_le_bytes());
        ewkb.extend_from_slice(&4326u32.to_le_bytes());
        ewkb.extend_from_slice(&1.0f64.to_le_bytes());
        ewkb.extend_from_slice(&2.0f64.to_le_bytes());
        let (wkt2, srid2, _) = extract_geometry_from_value(&Value::String(hex::encode(ewkb)));
        assert_eq!(wkt2, "POINT(1 2)");
        assert_eq!(srid2, Some(4326));

        // Polygon WKT <-> GeoJSON roundtrip
        let poly_wkt = "POLYGON((0 0, 10 0, 10 10, 0 10, 0 0))";
        let (srid3, poly) = parse_geometry_text(poly_wkt).unwrap();
        assert_eq!(srid3, None);
        let stats = poly.stats();
        assert_eq!(stats.kind_label, "POLYGON");
        assert_eq!(stats.point_count, 5);
        assert_eq!(stats.bbox, Some((0.0, 0.0, 10.0, 10.0)));

        let gj = geometry_to_geojson(&poly).to_string();
        let back = geojson_to_geometry(&gj).unwrap();
        assert_eq!(back, poly);

        // PostgreSQL native box `(0,0),(10,20)`
        let (_, pg_box) = parse_geometry_text("(0,0),(10,20)").unwrap();
        assert_eq!(pg_box.stats().bbox, Some((0.0, 0.0, 10.0, 20.0)));
    }

    #[tokio::test]
    async fn sqlite_roundtrips_json_blob_image_geometry_and_batch_row_updates() {
        use ace_core::ConnectionInfo;
        use ace_driver::query::{CancelToken, QueryOptions};
        use ace_driver::Connection;
        use ace_sql::build_update_row_values;
        use std::sync::Arc;

        let info = ConnectionInfo {
            database: Some(":memory:".into()),
            ..Default::default()
        };
        let conn: Arc<dyn Connection> = Arc::new(
            ace_sqlite::SqliteConnection::connect(&info)
                .await
                .unwrap(),
        );
        conn.execute(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, title TEXT, meta JSON, raw_blob BLOB, shape TEXT)",
            QueryOptions::default(),
            CancelToken::new(),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO items VALUES (1, 'a', '{}', X'0102', 'POINT(0 0)'), (2, 'b', '{}', X'0304', 'POINT(1 1)')",
            QueryOptions::default(),
            CancelToken::new(),
        )
        .await
        .unwrap();

        let dialect = conn.dialect();
        // Minimal PNG signature + IHDR bytes
        let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        png.extend_from_slice(&64u32.to_be_bytes());
        png.extend_from_slice(&48u32.to_be_bytes());

        // Single-row multi-column update with JSON, PNG BLOB, Geometry WKT, and scalar text
        let sql_row1 = build_update_row_values(
            &dialect,
            "main",
            "items",
            &[
                (
                    "title".into(),
                    CellWriteValue::Scalar {
                        raw: "NULL".into(),
                        column_type: Some("TEXT".into()),
                    },
                ),
                (
                    "meta".into(),
                    CellWriteValue::Json {
                        text: r#"{"tags":["a","b"],"ok":true}"#.into(),
                        column_type: Some("JSON".into()),
                    },
                ),
                ("raw_blob".into(), CellWriteValue::Bytes(png.clone())),
                (
                    "shape".into(),
                    CellWriteValue::Geometry {
                        wkt: "POLYGON((0 0, 10 0, 10 10, 0 10, 0 0))".into(),
                        srid: Some(4326),
                        column_type: Some("TEXT".into()),
                    },
                ),
            ],
            &[("id".into(), Value::I64(1))],
            &[],
        )
        .unwrap();
        conn.execute(&sql_row1, QueryOptions::default(), CancelToken::new())
            .await
            .unwrap();

        // Batch update both rows' meta column
        for row_id in [1i64, 2i64] {
            let batch_sql = build_update_row_values(
                &dialect,
                "main",
                "items",
                &[(
                    "title".into(),
                    CellWriteValue::Scalar {
                        raw: "batch_done".into(),
                        column_type: Some("TEXT".into()),
                    },
                )],
                &[("id".into(), Value::I64(row_id))],
                &[],
            )
            .unwrap();
            conn.execute(&batch_sql, QueryOptions::default(), CancelToken::new())
                .await
                .unwrap();
        }

        let res = conn
            .execute(
                "SELECT id, title, meta, raw_blob, shape FROM items ORDER BY id",
                QueryOptions::default(),
                CancelToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(res.rows.len(), 2);
        assert_eq!(res.rows[0][1], Value::String("batch_done".into()));
        assert_eq!(res.rows[1][1], Value::String("batch_done".into()));
        assert_eq!(
            detect_field_editor_mode(&res.rows[0][2], Some("JSON")),
            FieldEditorMode::Json
        );
        assert_eq!(res.rows[0][3], Value::Bytes(png));
        assert_eq!(
            detect_field_editor_mode(&res.rows[0][3], Some("BLOB")),
            FieldEditorMode::Image
        );
        assert_eq!(
            detect_field_editor_mode(&res.rows[0][4], Some("TEXT")),
            FieldEditorMode::Geometry
        );
    }
}
