use crate::error::UpdateError;
use semver::Version;
use serde::{Deserialize, Serialize};

/// Per-release update manifest uploaded next to the installers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: std::collections::BTreeMap<String, PlatformAsset>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlatformAsset {
    pub url: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedUpdate {
    pub version: String,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub download_url: String,
    pub signature: String,
    pub platform: String,
}

pub fn is_allowed_download_url(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://127.0.0.1")
        || url.starts_with("http://localhost")
        || url.starts_with("http://[::1]")
}

pub fn current_platform() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("windows-x86_64"),
        ("macos", "aarch64") => Some("darwin-aarch64"),
        ("linux", "x86_64") => Some("linux-x86_64"),
        _ => None,
    }
}

pub fn parse_version(raw: &str) -> Result<Version, UpdateError> {
    let trimmed = raw.trim().trim_start_matches('v');
    Version::parse(trimmed)
        .map_err(|err| UpdateError::message(format!("invalid version {raw}: {err}")))
}

pub fn is_newer(candidate: &str, current: &str) -> Result<bool, UpdateError> {
    Ok(parse_version(candidate)? > parse_version(current)?)
}

pub fn resolve_for_platform(
    manifest: &UpdateManifest,
    platform: &str,
) -> Result<ResolvedUpdate, UpdateError> {
    let asset = manifest
        .platforms
        .get(platform)
        .ok_or(UpdateError::UnsupportedPlatform)?;
    if !is_allowed_download_url(&asset.url) {
        return Err(UpdateError::message(
            "update artifact URL must use https",
        ));
    }
    Ok(ResolvedUpdate {
        version: manifest.version.clone(),
        notes: manifest.notes.clone(),
        pub_date: manifest.pub_date.clone(),
        download_url: asset.url.clone(),
        signature: asset.signature.clone(),
        platform: platform.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_is_older_than_the_final_release() {
        assert!(is_newer("0.1.0", "0.1.0-preview").unwrap());
        assert!(!is_newer("0.1.0-preview", "0.1.0-preview").unwrap());
        assert!(is_newer("0.1.0-preview.2", "0.1.0-preview").unwrap());
    }

    #[test]
    fn tag_prefix_is_ignored() {
        assert!(is_newer("v0.2.0", "0.1.0-preview").unwrap());
        assert_eq!(parse_version("v0.1.0-preview").unwrap().to_string(), "0.1.0-preview");
    }

    #[test]
    fn http_artifact_urls_are_rejected() {
        let manifest = UpdateManifest {
            version: "0.2.0".into(),
            notes: None,
            pub_date: None,
            platforms: [(
                "windows-x86_64".into(),
                PlatformAsset {
                    url: "http://example.com/ace.exe".into(),
                    signature: "sig".into(),
                },
            )]
            .into(),
        };
        let err = resolve_for_platform(&manifest, "windows-x86_64").unwrap_err();
        assert!(err.to_string().contains("https"));
    }
}
