//! Hex / binary buffer helpers.

use base64::Engine as _;
use sha2::{Digest as _, Sha256};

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
    ::hex::decode(&clean).map_err(|e| e.to_string())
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
    ::hex::encode(&digest[..8])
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
