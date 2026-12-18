use crate::error::UpdateError;
use crate::manifest::{is_allowed_download_url, is_newer, parse_version, resolve_for_platform, UpdateManifest, ResolvedUpdate};
use futures::StreamExt;
use serde::Deserialize;
use std::time::Duration;

const USER_AGENT: &str = "Ace-Updater (https://github.com/imaben/Ace)";
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_BYTES: u64 = 250 * 1024 * 1024;
pub const MANIFEST_ASSET: &str = "latest.json";

#[derive(Debug, Clone, Deserialize)]
pub struct GithubRelease {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    #[allow(dead_code)]
    pub prerelease: bool,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
}

pub fn client(timeout: Duration) -> Result<reqwest::Client, UpdateError> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .build()
        .map_err(|err| UpdateError::Network(err.to_string()))
}

pub async fn fetch_releases(
    api_base: &str,
    repo: &str,
) -> Result<Vec<GithubRelease>, UpdateError> {
    let url = format!("{}/repos/{}/releases?per_page=30", api_base.trim_end_matches('/'), repo);
    let response = client(MANIFEST_TIMEOUT)?.get(url).send().await?;
    if !response.status().is_success() {
        return Err(UpdateError::Network(format!(
            "GitHub releases returned {}",
            response.status()
        )));
    }
    Ok(response.json().await?)
}

pub fn newest_applicable<'a>(
    releases: &'a [GithubRelease],
    current_version: &str,
) -> Result<Option<&'a GithubRelease>, UpdateError> {
    let mut best: Option<(&GithubRelease, semver::Version)> = None;
    for release in releases {
        if release.draft {
            continue;
        }
        let version = match parse_version(&release.tag_name) {
            Ok(version) => version,
            Err(err) => {
                tracing::debug!("skipping unparsable release {}: {err}", release.tag_name);
                continue;
            }
        };
        if !is_newer(&release.tag_name, current_version)? {
            continue;
        }
        if best.as_ref().is_none_or(|(_, current)| version > *current) {
            best = Some((release, version));
        }
    }
    Ok(best.map(|(release, _)| release))
}

pub async fn fetch_manifest(url: &str) -> Result<UpdateManifest, UpdateError> {
    if !is_allowed_download_url(url) {
        return Err(UpdateError::message("manifest URL must use https"));
    }
    let response = client(MANIFEST_TIMEOUT)?.get(url).send().await?;
    if !response.status().is_success() {
        return Err(UpdateError::Network(format!(
            "manifest returned {}",
            response.status()
        )));
    }
    let body = response.text().await?;
    serde_json::from_str(&body).map_err(|err| UpdateError::message(format!("invalid manifest: {err}")))
}

pub fn manifest_url(release: &GithubRelease) -> Option<&str> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == MANIFEST_ASSET)
        .map(|asset| asset.browser_download_url.as_str())
}

pub async fn resolve_update(
    api_base: &str,
    repo: &str,
    current_version: &str,
    platform: &str,
) -> Result<Option<ResolvedUpdate>, UpdateError> {
    let releases = fetch_releases(api_base, repo).await?;
    let Some(release) = newest_applicable(&releases, current_version)? else {
        return Ok(None);
    };
    let Some(url) = manifest_url(release) else {
        return Err(UpdateError::message(format!(
            "release {} is missing {MANIFEST_ASSET}",
            release.tag_name
        )));
    };
    let manifest = fetch_manifest(url).await?;
    if parse_version(&manifest.version)? != parse_version(&release.tag_name)? {
        return Err(UpdateError::message(
            "manifest version does not match the release tag",
        ));
    }
    let mut resolved = resolve_for_platform(&manifest, platform)?;
    if resolved.notes.is_none() {
        resolved.notes = release.html_url.clone();
    }
    Ok(Some(resolved))
}

pub async fn download_artifact(
    url: &str,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<Vec<u8>, UpdateError> {
    if !is_allowed_download_url(url) {
        return Err(UpdateError::message("artifact URL must use https"));
    }
    let response = client(DOWNLOAD_TIMEOUT)?.get(url).send().await?;
    if !response.status().is_success() {
        return Err(UpdateError::Network(format!(
            "download returned {}",
            response.status()
        )));
    }
    let total = response.content_length();
    if let Some(total) = total {
        if total > MAX_BYTES {
            return Err(UpdateError::message("update artifact is larger than the allowed size"));
        }
    }
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MAX_BYTES {
            return Err(UpdateError::message("update artifact is larger than the allowed size"));
        }
        on_progress(bytes.len() as u64, total);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drafts_and_older_tags_are_ignored() {
        let releases = vec![
            GithubRelease {
                tag_name: "v0.1.0-preview".into(),
                draft: false,
                prerelease: true,
                html_url: None,
                assets: vec![],
            },
            GithubRelease {
                tag_name: "v0.1.1-preview".into(),
                draft: true,
                prerelease: true,
                html_url: None,
                assets: vec![],
            },
            GithubRelease {
                tag_name: "v0.1.2-preview".into(),
                draft: false,
                prerelease: true,
                html_url: None,
                assets: vec![],
            },
        ];
        let chosen = newest_applicable(&releases, "0.1.0-preview")
            .unwrap()
            .unwrap();
        assert_eq!(chosen.tag_name, "v0.1.2-preview");
        assert!(newest_applicable(&releases, "0.1.2-preview")
            .unwrap()
            .is_none());
    }

    #[test]
    fn pre_releases_are_visible_unlike_latest_endpoint() {
        let releases = vec![GithubRelease {
            tag_name: "v0.1.0-preview".into(),
            draft: false,
            prerelease: true,
            html_url: None,
            assets: vec![],
        }];
        assert!(newest_applicable(&releases, "0.0.1").unwrap().is_some());
    }
}
