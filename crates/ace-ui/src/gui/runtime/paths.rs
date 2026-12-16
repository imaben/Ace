//! Runtime fragment.

use ace_io::ExportFormat;
use std::path::{Path, PathBuf};


pub fn home_dir() -> Option<PathBuf> {
    directories::UserDirs::new()
        .map(|dirs| dirs.home_dir().to_path_buf())
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
        })
}

pub fn default_export_dir() -> PathBuf {
    if let Some(dirs) = directories::UserDirs::new() {
        if let Some(desktop) = dirs.desktop_dir() {
            if desktop.is_dir() {
                return desktop.to_path_buf();
            }
        }
        if let Some(docs) = dirs.document_dir() {
            if docs.is_dir() {
                return docs.to_path_buf();
            }
        }
        return dirs.home_dir().to_path_buf();
    }
    home_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn sanitize_export_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim_matches(|c: char| c == ' ' || c == '.' || c == '_');
    if cleaned.is_empty() {
        "export".into()
    } else {
        cleaned.to_string()
    }
}

pub fn default_export_path(file_stem: &str, ext: &str) -> String {
    default_export_dir()
        .join(format!("{}.{ext}", sanitize_export_stem(file_stem)))
        .to_string_lossy()
        .into_owned()
}

pub fn export_format_ext(fmt: ExportFormat) -> &'static str {
    match fmt {
        ExportFormat::Sql => "sql",
        ExportFormat::Csv => "csv",
        ExportFormat::Json => "json",
        ExportFormat::Xml => "xml",
        ExportFormat::Html => "html",
        ExportFormat::Dot => "dot",
    }
}

const KNOWN_EXPORT_EXTS: &[&str] = &["sql", "csv", "json", "xml", "html", "htm", "dot"];

pub fn export_format_from_ext(ext: Option<&std::ffi::OsStr>) -> Option<ExportFormat> {
    let ext = ext?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "sql" => ExportFormat::Sql,
        "csv" => ExportFormat::Csv,
        "json" => ExportFormat::Json,
        "xml" => ExportFormat::Xml,
        "html" | "htm" => ExportFormat::Html,
        "dot" => ExportFormat::Dot,
        _ => return None,
    })
}

/// Replace the file extension when it is a known export format (or missing).
/// Custom extensions such as `.backup` are left unchanged.
pub fn with_export_extension(path: &str, fmt: ExportFormat) -> String {
    let ext = export_format_ext(fmt);
    let path = path.trim();
    if path.is_empty() {
        return format!("export.{ext}");
    }
    let p = Path::new(path);
    let current = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match current.as_deref() {
        Some(cur) if KNOWN_EXPORT_EXTS.contains(&cur) => {
            p.with_extension(ext).to_string_lossy().into_owned()
        }
        Some(_) => path.to_string(),
        None => format!("{path}.{ext}"),
    }
}

pub fn expand_home(path: &str) -> String {
    expand_home_in(path, home_dir())
}

pub fn expand_home_in(path: &str, home: Option<PathBuf>) -> String {
    let rest = if path == "~" {
        Some("")
    } else {
        path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\"))
    };
    match (rest, home) {
        (Some(""), Some(home)) => home.to_string_lossy().into_owned(),
        (Some(rest), Some(home)) => {
            // Split on both slash styles so Windows-style remainders
            // after ~ expand correctly on Unix as well as Windows.
            let mut out = home;
            for part in rest.split(['/', '\\']) {
                if !part.is_empty() {
                    out.push(part);
                }
            }
            out.to_string_lossy().into_owned()
        }
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod export_path_tests {
    use super::*;
    use super::super::content_io::export_table;
    use super::super::query::exec_single_sql;
    use super::super::structure_grid::relation_table_names;
    use crate::gui::state::EntireTableExport;
    use ace_core::{AceError, ConnectionInfo, EngineKind};
    use ace_driver::meta::{DatabaseObject, ObjectKind};
    use ace_driver::query::CancelToken;
    use ace_io::ExportFormat;
    use std::path::PathBuf;
    use uuid::Uuid;


    #[tokio::test]
    async fn exports_filtered_sorted_pages_and_preserves_file_on_cancel() {
        let conn = ace_sqlite::driver()
            .connect(&ConnectionInfo {
                engine: EngineKind::Sqlite,
                ..ConnectionInfo::default()
            })
            .await
            .unwrap();
        exec_single_sql(&conn, "CREATE TABLE items (n INTEGER PRIMARY KEY)")
            .await
            .unwrap();
        exec_single_sql(
            &conn,
            "WITH RECURSIVE numbers(n) AS (
                 SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < 2500
             ) INSERT INTO items SELECT n FROM numbers",
        )
        .await
        .unwrap();

        let path = std::env::temp_dir().join(format!("ace-export-{}.csv", Uuid::new_v4()));
        let spec = EntireTableExport {
            database: "main".into(),
            table: "items".into(),
            where_clause: Some("n > 400".into()),
            order_by: Some("n DESC".into()),
            total_count: None,
        };
        let path_str = path.to_str().unwrap();
        let mut pages = Vec::new();
        let written = export_table(
            &conn,
            path_str,
            spec.clone(),
            ExportFormat::Csv,
            CancelToken::new(),
            |done, _| pages.push(done),
        )
        .await
        .unwrap();
        assert_eq!(written, 2100);
        assert_eq!(pages, [1000, 2000, 2100]);
        let expected = std::fs::read_to_string(&path).unwrap();
        assert_eq!(expected.lines().next(), Some("n"));
        assert_eq!(expected.lines().nth(1), Some("2500"));
        assert_eq!(expected.lines().last(), Some("401"));

        let cancel = CancelToken::new();
        let result = export_table(
            &conn,
            path_str,
            spec,
            ExportFormat::Csv,
            cancel.child(),
            |done, _| {
                if done == 1000 {
                    cancel.cancel();
                }
            },
        )
        .await;
        assert!(matches!(result, Err(AceError::Cancelled)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn expand_home_uses_userprofile_style_home() {
        let home = PathBuf::from(if cfg!(windows) {
            r"C:\Users\ace"
        } else {
            "/home/ace"
        });
        let expanded = expand_home_in("~/Desktop/export.csv", Some(home.clone()));
        assert_eq!(
            PathBuf::from(&expanded),
            home.join("Desktop").join("export.csv")
        );
        assert!(!expanded.starts_with("~/"), "expanded path was {expanded}");
    }

    #[test]
    fn expand_home_accepts_backslash_tilde() {
        let home = PathBuf::from(r"C:\Users\ace");
        let expanded = expand_home_in(r"~\Desktop\export.sql", Some(home.clone()));
        assert_eq!(
            PathBuf::from(&expanded),
            home.join("Desktop").join("export.sql")
        );
    }

    #[test]
    fn expand_home_leaves_absolute_and_unresolvable_paths() {
        assert_eq!(
            expand_home_in(r"C:\tmp\export.csv", Some(PathBuf::from(r"C:\Users\ace"))),
            r"C:\tmp\export.csv"
        );
        assert_eq!(
            expand_home_in("~/Desktop/export.csv", None),
            "~/Desktop/export.csv"
        );
        assert_eq!(
            expand_home_in("export.csv", Some(PathBuf::from(r"C:\Users\ace"))),
            "export.csv"
        );
    }

    #[test]
    fn default_export_path_is_absolute_and_not_tilde() {
        let path = default_export_path("orders", "csv");
        let p = PathBuf::from(&path);
        assert!(
            p.is_absolute(),
            "default path should be absolute, got {path}"
        );
        assert!(
            !path.starts_with('~'),
            "default path must not use unexpanded tilde: {path}"
        );
        assert!(
            path.ends_with("orders.csv") || path.ends_with(r"orders.csv"),
            "got {path}"
        );
    }

    #[test]
    fn with_export_extension_replaces_known_or_missing_ext() {
        assert_eq!(
            with_export_extension(r"C:\Users\ace\Desktop\export.sql", ExportFormat::Csv),
            r"C:\Users\ace\Desktop\export.csv"
        );
        assert_eq!(
            with_export_extension("~/Desktop/export.sql", ExportFormat::Json),
            "~/Desktop/export.json"
        );
        assert_eq!(
            with_export_extension("/tmp/export", ExportFormat::Xml),
            "/tmp/export.xml"
        );
        assert_eq!(with_export_extension("", ExportFormat::Html), "export.html");
        assert_eq!(
            with_export_extension(r"C:\tmp\my.data.backup", ExportFormat::Csv),
            r"C:\tmp\my.data.backup"
        );
    }

    #[test]
    fn sanitize_export_stem_strips_illegal_filename_chars() {
        assert_eq!(sanitize_export_stem("orders"), "orders");
        assert_eq!(sanitize_export_stem(r"db/table:name"), "db_table_name");
        assert_eq!(sanitize_export_stem("..."), "export");
    }

    #[test]
    fn relation_table_names_skips_functions_and_procedures() {
        let obj = |name: &str, kind: ObjectKind| DatabaseObject {
            name: name.into(),
            kind,
            engine: None,
            rows_estimate: None,
            data_length: None,
            comment: None,
            pinned: false,
        };
        let list = vec![
            obj("users", ObjectKind::Table),
            obj("v_users", ObjectKind::View),
            obj("mv_stats", ObjectKind::MaterializedView),
            obj("calc_total", ObjectKind::Function),
            obj("sync_proc", ObjectKind::Procedure),
        ];
        assert_eq!(
            relation_table_names(&list),
            vec!["users", "v_users", "mv_stats"]
        );
    }
}
