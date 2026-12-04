//! minisign verification of update artifacts.
//!
//! The trusted comment must contain `version:<semver>` matching the manifest
//! version so a substituted older artifact cannot be presented as a newer one.

use crate::error::UpdateError;
use minisign_verify::{PublicKey, Signature};

const VERSION_PREFIX: &str = "version:";

/// Public key shipped with the application (minisign `.pub` file contents).
pub fn bundled_public_key() -> &'static str {
    include_str!("../resources/minisign.pub")
}

pub fn public_key_configured(raw: &str) -> bool {
    extract_key_line(raw).is_some()
}

pub fn verify_artifact(
    data: &[u8],
    signature: &str,
    public_key: &str,
    expected_version: &str,
) -> Result<(), UpdateError> {
    let key_line = extract_key_line(public_key).ok_or_else(|| {
        UpdateError::Signature("update public key is missing or malformed".into())
    })?;
    let pk = PublicKey::from_base64(key_line)
        .map_err(|err| UpdateError::Signature(err.to_string()))?;
    let signature = decode_signature(signature)?;
    pk.verify(data, &signature, false)
        .map_err(|err| UpdateError::Signature(err.to_string()))?;
    let trusted = signature.trusted_comment();
    let signed_version = version_from_trusted_comment(trusted).ok_or_else(|| {
        UpdateError::Signature("signed trusted comment does not include a version".into())
    })?;
    if signed_version != expected_version {
        return Err(UpdateError::Signature(format!(
            "signed version {signed_version} does not match manifest version {expected_version}"
        )));
    }
    Ok(())
}

fn decode_signature(signature: &str) -> Result<Signature, UpdateError> {
    let trimmed = signature.trim();
    if looks_like_minisign(trimmed) {
        return Signature::decode(trimmed)
            .map_err(|err| UpdateError::Signature(err.to_string()));
    }
    // Accept compact base64 of the minisign text, if a host stores it that way.
    if let Ok(bytes) = decode_base64(trimmed) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            if looks_like_minisign(text) {
                return Signature::decode(text)
                    .map_err(|err| UpdateError::Signature(err.to_string()));
            }
        }
    }
    Signature::decode(trimmed).map_err(|err| UpdateError::Signature(err.to_string()))
}

fn looks_like_minisign(text: &str) -> bool {
    text.starts_with("untrusted comment:") || text.contains("trusted comment:")
}

fn extract_key_line(raw: &str) -> Option<&str> {
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("untrusted comment:"))
}

pub fn version_from_trusted_comment(comment: &str) -> Option<&str> {
    comment.split_whitespace().find_map(|token| {
        token
            .strip_prefix(VERSION_PREFIX)
            .filter(|value| !value.is_empty())
    })
}

fn decode_base64(input: &str) -> Result<Vec<u8>, ()> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;
    STANDARD.decode(input.trim()).map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trusted_comment_extracts_the_version_token() {
        assert_eq!(
            version_from_trusted_comment("timestamp:1 version:0.1.0-preview file:ace.exe"),
            Some("0.1.0-preview")
        );
        assert_eq!(version_from_trusted_comment("timestamp:1"), None);
    }

    #[test]
    #[ignore = "writes a keypair when ACE_KEYGEN_PUB and ACE_KEYGEN_SEC are set"]
    fn generate_release_keypair() {
        let pub_path = std::env::var("ACE_KEYGEN_PUB").expect("ACE_KEYGEN_PUB");
        let sec_path = std::env::var("ACE_KEYGEN_SEC").expect("ACE_KEYGEN_SEC");
        let minisign::KeyPair { pk, sk } =
            minisign::KeyPair::generate_unencrypted_keypair().expect("generate keypair");
        let public = pk.to_box().expect("public box").to_string();
        let secret = sk.to_box(None).expect("secret box").to_string();
        if let Some(parent) = std::path::Path::new(&sec_path).parent() {
            std::fs::create_dir_all(parent).expect("secret dir");
        }
        std::fs::write(&pub_path, public).expect("write public key");
        std::fs::write(&sec_path, secret).expect("write secret key");
        println!("wrote public key to {pub_path}");
        println!("wrote secret key to {sec_path}");
    }
}

