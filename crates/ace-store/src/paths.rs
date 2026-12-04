use directories::{ProjectDirs, UserDirs};
use std::path::PathBuf;

/// Reverse-DNS bundle identifier used by installers and the data directory.
pub const BUNDLE_IDENTIFIER: &str = "com.ace.app";

pub fn project_dirs() -> Option<ProjectDirs> {
    // Reconstruct `com.ace.app` on macOS. On Windows and Linux, passing the
    // full identifier as the application name avoids a generic `app` folder
    // (Linux) and keeps the on-disk directory aligned with the bundle id.
    #[cfg(target_os = "macos")]
    {
        ProjectDirs::from("com", "ace", "app")
    }
    #[cfg(not(target_os = "macos"))]
    {
        ProjectDirs::from("", "", BUNDLE_IDENTIFIER)
    }
}

pub fn data_dir() -> PathBuf {
    project_dirs()
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".ace"))
}

pub fn config_dir() -> PathBuf {
    project_dirs()
        .map(|p| p.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".ace"))
}

pub fn updates_dir() -> PathBuf {
    data_dir().join("updates")
}

pub fn ensure_dirs() -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir())?;
    std::fs::create_dir_all(config_dir())?;
    Ok(())
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.toml")
}

pub fn favorites_path() -> PathBuf {
    data_dir().join("favorites.json")
}

pub fn credentials_path() -> PathBuf {
    data_dir().join("credentials.json")
}

pub fn history_db_path() -> PathBuf {
    data_dir().join("history.sqlite3")
}

pub fn query_drafts_path() -> PathBuf {
    data_dir().join("query_drafts.json")
}

pub fn home_dir() -> Option<PathBuf> {
    UserDirs::new().map(|u| u.home_dir().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_directory_uses_bundle_identifier() {
        let data = data_dir();
        let config = config_dir();
        let rendered_data = data.to_string_lossy();
        let rendered_config = config.to_string_lossy();
        assert!(
            !rendered_data.contains("com.Ace.Ace") && !rendered_config.contains("com.Ace.Ace"),
            "old identifier leaked: data={rendered_data}, config={rendered_config}"
        );
        assert!(
            rendered_data.contains(BUNDLE_IDENTIFIER) || rendered_data.ends_with(".ace"),
            "data dir should be rooted at {BUNDLE_IDENTIFIER}: {rendered_data}"
        );
        assert!(
            rendered_config.contains(BUNDLE_IDENTIFIER) || rendered_config.ends_with(".ace"),
            "config dir should be rooted at {BUNDLE_IDENTIFIER}: {rendered_config}"
        );
        assert_eq!(updates_dir(), data.join("updates"));
    }
}
