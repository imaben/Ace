use crate::error::UpdateError;
use crate::verify::verify_artifact;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PENDING_FILE: &str = "pending.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingUpdate {
    pub version: String,
    pub file: String,
    pub signature: String,
    pub notes: Option<String>,
    pub platform: String,
    pub download_url: String,
}

pub fn updates_root() -> PathBuf {
    if let Ok(path) = std::env::var("ACE_UPDATE_DIR") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    ace_store::updates_dir()
}

pub fn pending_path() -> PathBuf {
    updates_root().join(PENDING_FILE)
}

pub fn store(pending: &PendingUpdate, bytes: &[u8], public_key: &str) -> Result<PathBuf, UpdateError> {
    verify_artifact(bytes, &pending.signature, public_key, &pending.version)?;
    let dir = updates_root();
    std::fs::create_dir_all(&dir)?;
    let artifact = dir.join(&pending.file);
    let temp = dir.join(format!("{}.partial", pending.file));
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, &artifact)?;
    let record = serde_json::to_vec_pretty(pending)
        .map_err(|err| UpdateError::message(err.to_string()))?;
    let meta_temp = dir.join(format!("{PENDING_FILE}.partial"));
    std::fs::write(&meta_temp, record)?;
    std::fs::rename(meta_temp, pending_path())?;
    discard_others(&dir, &pending.file)?;
    Ok(artifact)
}

pub fn load_and_verify(public_key: &str, current_version: &str) -> Option<(PendingUpdate, PathBuf, Vec<u8>)> {
    let text = std::fs::read_to_string(pending_path()).ok()?;
    let pending: PendingUpdate = serde_json::from_str(&text).ok()?;
    if crate::manifest::is_newer(&pending.version, current_version).ok() != Some(true) {
        discard();
        return None;
    }
    let path = updates_root().join(&pending.file);
    let bytes = std::fs::read(&path).ok()?;
    if verify_artifact(&bytes, &pending.signature, public_key, &pending.version).is_err() {
        discard();
        return None;
    }
    Some((pending, path, bytes))
}

pub fn discard() {
    let dir = updates_root();
    let _ = std::fs::remove_file(pending_path());
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn discard_others(dir: &Path, keep: &str) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != keep && name != PENDING_FILE {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

pub fn file_name_for(version: &str, url: &str) -> String {
    url.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string())
        .unwrap_or_else(|| format!("ace-{version}-update.bin"))
}
