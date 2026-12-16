//! JSON inspection and formatting helpers.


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

pub(super) fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max).collect();
        format!("{head}…")
    }
}

// ─── BLOB / Hex helpers ────────────────────────────────────────────────────


