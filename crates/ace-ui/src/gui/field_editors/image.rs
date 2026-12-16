//! Image detection and conversion helpers.

use ace_core::Value;
use ace_sql::CellWriteValue;
use gpui_kit::ImageFormat;

use super::hex::{decode_base64, encode_base64};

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
