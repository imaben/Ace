//! Connection form draft state.

use uuid::Uuid;
use ace_core::{ConnectionMethod, EngineKind, TimeZoneMode};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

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
    pub selected_group: Option<Uuid>,
    pub engine: EngineKind,
    pub method: ConnectionMethod,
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
    /// Password retained from favorite / keychain when not explicitly retyped.
    pub retained_password: Option<String>,
    pub(crate) subscriptions: Vec<Subscription>,
}
