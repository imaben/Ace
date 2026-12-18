use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    pub general: GeneralSettings,
    pub table: TableSettings,
    pub editor: EditorSettings,
    pub network: NetworkSettings,
    pub mcp: McpSettings,
    pub appearance: AppearanceSettings,
    #[serde(default)]
    pub layout: LayoutSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            general: GeneralSettings::default(),
            table: TableSettings::default(),
            editor: EditorSettings::default(),
            network: NetworkSettings::default(),
            mcp: McpSettings::default(),
            appearance: AppearanceSettings::default(),
            layout: LayoutSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub language: String,
    pub check_for_updates: bool,
    pub confirm_delete: bool,
    /// RFC 3339 timestamp of the last successful update check, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_check_at: Option<String>,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            // "system" follows the OS locale (zh* → Simplified Chinese, else English)
            // until the user picks a language in the app.
            language: "system".into(),
            check_for_updates: true,
            confirm_delete: true,
            last_check_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableSettings {
    #[serde(default = "default_limit_results")]
    pub limit_results: bool,
    pub rows_per_page: usize,
    pub null_display: String,
    pub font_size: f32,
    pub row_height: f32,
    pub show_row_numbers: bool,
}

fn default_limit_results() -> bool {
    true
}

impl TableSettings {
    /// Zero disables pagination. Enabled limits always use at least one row.
    pub fn page_size(&self) -> usize {
        if self.limit_results {
            self.rows_per_page.max(1)
        } else {
            0
        }
    }
}

impl Default for TableSettings {
    fn default() -> Self {
        Self {
            limit_results: true,
            rows_per_page: 1000,
            null_display: "NULL".into(),
            font_size: 13.0,
            row_height: 22.0,
            show_row_numbers: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    pub font_family: String,
    pub font_size: f32,
    pub tab_width: usize,
    pub soft_wrap: bool,
    pub auto_complete: bool,
    pub theme: String,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_family: "Menlo".into(),
            font_size: 13.0,
            tab_width: 4,
            soft_wrap: false,
            auto_complete: true,
            theme: "Dark Ace".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkSettings {
    pub connect_timeout_secs: u64,
    pub keep_alive_secs: u64,
    pub ssh_binary: String,
    pub query_timeout_secs: u64,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            connect_timeout_secs: 30,
            keep_alive_secs: 60,
            ssh_binary: "ssh".into(),
            query_timeout_secs: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpSettings {
    pub enabled: bool,
    pub bind_host: String,
    pub bind_port: u16,
    pub read_only: bool,
    pub auth_token: Option<String>,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            bind_host: "127.0.0.1".into(),
            bind_port: 3847,
            read_only: true,
            auth_token: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppearanceSettings {
    pub theme_mode: ThemeMode,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
        }
    }
}

pub const DEFAULT_QUERY_EDITOR_HEIGHT_PX: f32 = 230.0;
pub const QUERY_EDITOR_HEIGHT_MIN_PX: f32 = 100.0;
pub const QUERY_EDITOR_HEIGHT_MAX_PX: f32 = 520.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutSettings {
    #[serde(default = "default_query_editor_height_px")]
    pub query_editor_height_px: f32,
}

fn default_query_editor_height_px() -> f32 {
    DEFAULT_QUERY_EDITOR_HEIGHT_PX
}

pub fn clamp_query_editor_height(height: f32) -> f32 {
    if !height.is_finite() {
        return DEFAULT_QUERY_EDITOR_HEIGHT_PX;
    }
    height
        .round()
        .clamp(QUERY_EDITOR_HEIGHT_MIN_PX, QUERY_EDITOR_HEIGHT_MAX_PX)
}

impl LayoutSettings {
    pub fn clamped_query_editor_height(&self) -> f32 {
        clamp_query_editor_height(self.query_editor_height_px)
    }
}

impl Default for LayoutSettings {
    fn default() -> Self {
        Self {
            query_editor_height_px: DEFAULT_QUERY_EDITOR_HEIGHT_PX,
        }
    }
}

impl AppSettings {
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_roundtrip_toml() {
        let original = AppSettings::default();
        let raw = original.to_toml().expect("serialize default settings");
        let parsed = AppSettings::from_toml(&raw).expect("deserialize default settings");
        assert_eq!(parsed, original);
        assert!(raw.contains("check_for_updates"));
        assert!(raw.contains("rows_per_page"));
    }

    #[test]
    fn settings_toml_preserves_edits() {
        let mut settings = AppSettings::default();
        settings.general.language = "zh-Hans".into();
        settings.general.check_for_updates = false;
        settings.table.rows_per_page = 200;
        settings.appearance.theme_mode = ThemeMode::Dark;
        settings.layout.query_editor_height_px = 360.0;
        settings.mcp.enabled = true;
        settings.mcp.bind_port = 4000;
        settings.mcp.auth_token = None;
        let parsed = AppSettings::from_toml(&settings.to_toml().unwrap()).unwrap();
        assert_eq!(parsed, settings);
    }

    #[test]
    fn empty_toml_is_rejected() {
        assert!(AppSettings::from_toml("").is_err());
    }

    #[test]
    fn missing_last_check_at_still_loads() {
        let raw = r#"
[general]
language = "en"
check_for_updates = true
confirm_delete = true

[table]
rows_per_page = 1000
null_display = "NULL"
font_size = 13.0
row_height = 22.0
show_row_numbers = true

[editor]
font_family = "Menlo"
font_size = 13.0
tab_width = 4
soft_wrap = false
auto_complete = true
theme = "Dark Ace"

[network]
connect_timeout_secs = 30
keep_alive_secs = 60
ssh_binary = "ssh"
query_timeout_secs = 0

[mcp]
enabled = false
bind_host = "127.0.0.1"
bind_port = 3847
read_only = true

[appearance]
theme_mode = "system"
"#;
        let parsed = AppSettings::from_toml(raw).expect("old settings without last_check_at");
        assert_eq!(parsed.general.last_check_at, None);
        assert!(parsed.general.check_for_updates);
        assert_eq!(parsed.appearance.theme_mode, ThemeMode::System);
        assert!(parsed.table.limit_results);
        assert_eq!(parsed.table.page_size(), 1000);
        assert_eq!(
            parsed.layout.query_editor_height_px,
            DEFAULT_QUERY_EDITOR_HEIGHT_PX
        );
    }

    #[test]
    fn clamp_query_editor_height_enforces_bounds() {
        assert_eq!(clamp_query_editor_height(40.0), QUERY_EDITOR_HEIGHT_MIN_PX);
        assert_eq!(clamp_query_editor_height(900.0), QUERY_EDITOR_HEIGHT_MAX_PX);
        assert_eq!(clamp_query_editor_height(312.6), 313.0);
        assert_eq!(
            clamp_query_editor_height(f32::NAN),
            DEFAULT_QUERY_EDITOR_HEIGHT_PX
        );
    }

    #[test]
    fn table_row_limit_roundtrips_enabled_and_disabled_values() {
        for enabled in [true, false] {
            let mut settings = AppSettings::default();
            settings.table.limit_results = enabled;
            settings.table.rows_per_page = 500;
            let parsed = AppSettings::from_toml(&settings.to_toml().unwrap()).unwrap();
            assert_eq!(parsed.table.page_size(), if enabled { 500 } else { 0 });
        }
    }
}
