//! Check, verify, cache, and install Ace updates from public GitHub Releases.

mod error;
mod github;
mod install;
mod manifest;
mod pending;
mod service;
mod verify;

pub use error::UpdateError;
pub use install::UPDATED_ARG;
pub use manifest::{current_platform, is_newer, parse_version, UpdateManifest};
pub use service::{strip_updated_arg, updater_enabled, UpdatePhase, UpdateStatus, Updater, UpdaterConfig};
pub use verify::{bundled_public_key, public_key_configured, verify_artifact};

pub const GITHUB_REPO: &str = "imaben/Ace";

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// CLI helper: report whether a newer public release exists. Does not download.
pub async fn check_latest_version() -> Result<Option<String>, UpdateError> {
    let config = UpdaterConfig::default();
    let platform = current_platform().ok_or(UpdateError::UnsupportedPlatform)?;
    Ok(
        github::resolve_update(&config.api_base, &config.repo, current_version(), platform)
            .await?
            .map(|update| update.version),
    )
}
