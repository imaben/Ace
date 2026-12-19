//! Connection form draft state.

use ace_core::{ConnectionMethod, EngineKind, TimeZoneMode};
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use uuid::Uuid;

/// Active sub-tab inside the connection form card. Pure UI state (excluded from
/// dirty-check signatures).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectionFormTab {
    #[default]
    General,
    Ssh,
    Advanced,
}

impl ConnectionFormTab {
    pub fn supports_ssh(engine: EngineKind) -> bool {
        engine != EngineKind::Sqlite
    }

    pub fn supports_advanced(engine: EngineKind) -> bool {
        matches!(engine, EngineKind::Mysql | EngineKind::MariaDb)
    }

    pub fn is_supported(self, engine: EngineKind) -> bool {
        match self {
            Self::General => true,
            Self::Ssh => Self::supports_ssh(engine),
            Self::Advanced => Self::supports_advanced(engine),
        }
    }

    /// Pick the tab that owns the field referenced by a `validate_connection` error.
    pub fn for_validation_error(err: &str) -> Self {
        if err.contains("SSH") {
            Self::Ssh
        } else {
            Self::General
        }
    }
}

/// Inputs for the Sequel Ace Connection screen.
pub struct ConnectionFormInputs {
    pub name: Entity<InputState>,
    pub host: Entity<InputState>,
    pub port: Entity<InputState>,
    pub user: Entity<InputState>,
    pub password: Entity<InputState>,
    pub database: Entity<InputState>,
    pub socket: Entity<InputState>,
    pub ssh_host: Entity<InputState>,
    pub ssh_user: Entity<InputState>,
    pub ssh_password: Entity<InputState>,
    pub ssh_port: Entity<InputState>,
    pub ssh_key: Entity<InputState>,
    pub ssh_remote_socket: Entity<InputState>,
    pub aws_profile: Entity<InputState>,
    pub aws_region: Entity<InputState>,
    pub vault_host: Entity<InputState>,
    pub vault_port: Entity<InputState>,
    pub vault_oidc: Entity<InputState>,
    pub vault_mount: Entity<InputState>,
    pub vault_role: Entity<InputState>,
    pub ssl_key: Entity<InputState>,
    pub ssl_cert: Entity<InputState>,
    pub ssl_ca: Entity<InputState>,
    pub timezone_fixed: Entity<InputState>,
    pub favorites_search: Entity<InputState>,
}

/// Per-tab connection form draft state (each window tab can independently be on
/// the Connection screen or connected to a live database Workspace).
pub struct ConnectionDraft {
    pub selected_favorite: Option<Uuid>,
    /// Destination in the form, independent of the focused sidebar group.
    pub selected_group: Option<Uuid>,
    pub sidebar_group: Option<Uuid>,
    pub baseline: u64,
    pub stale: bool,
    pub had_database_password: bool,
    pub had_ssh_password: bool,
    pub original_group: Option<Uuid>,
    pub new_connection: bool,
    pub engine: EngineKind,
    pub method: ConnectionMethod,
    pub form_tab: ConnectionFormTab,
    pub color_index: i32,
    pub timezone: TimeZoneMode,
    pub use_ssl: bool,
    pub verify_server_cert: bool,
    pub request_rsa_key: bool,
    pub allow_data_local_infile: bool,
    pub enable_cleartext_plugin: bool,
    pub use_compression: bool,
    pub form_error: Option<String>,
    pub test_status: Option<(bool, String)>,
    pub connecting: bool,
    pub testing: bool,
    pub inputs: ConnectionFormInputs,
    pub(crate) subscriptions: Vec<Subscription>,
}

impl ConnectionFormInputs {
    pub fn fields(&self) -> [&Entity<InputState>; 24] {
        [
            &self.name,
            &self.host,
            &self.port,
            &self.user,
            &self.password,
            &self.database,
            &self.socket,
            &self.ssh_host,
            &self.ssh_user,
            &self.ssh_password,
            &self.ssh_port,
            &self.ssh_key,
            &self.ssh_remote_socket,
            &self.aws_profile,
            &self.aws_region,
            &self.vault_host,
            &self.vault_port,
            &self.vault_oidc,
            &self.vault_mount,
            &self.vault_role,
            &self.ssl_key,
            &self.ssl_cert,
            &self.ssl_ca,
            &self.timezone_fixed,
        ]
    }
}

impl ConnectionDraft {
    // Compare raw inputs (including invalid ports) without retaining another credential copy.
    fn signature(&self, cx: &App) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for field in self.inputs.fields() {
            field.read(cx).value().as_ref().hash(&mut h);
        }
        format!("{:?}{:?}{:?}", self.engine, self.method, self.timezone).hash(&mut h);
        self.color_index.hash(&mut h);
        [
            self.use_ssl,
            self.verify_server_cert,
            self.request_rsa_key,
            self.allow_data_local_infile,
            self.enable_cleartext_plugin,
            self.use_compression,
        ]
        .hash(&mut h);
        h.finish()
    }
    pub fn mark_clean(&mut self, cx: &App) {
        self.baseline = self.signature(cx);
        self.original_group = self.selected_group;
    }
    pub fn fields_unchanged(&self, cx: &App) -> bool {
        self.signature(cx) == self.baseline
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.selected_group != self.original_group || self.signature(cx) != self.baseline
    }
    pub fn clamp_form_tab(&mut self) {
        if !self.form_tab.is_supported(self.engine) {
            self.form_tab = ConnectionFormTab::General;
        }
    }
}
