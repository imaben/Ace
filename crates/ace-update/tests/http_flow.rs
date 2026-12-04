use ace_update::{verify_artifact, UpdatePhase, Updater, UpdaterConfig};
use axum::response::IntoResponse;
use minisign::{sign, KeyPair};
use serde_json::json;
use std::collections::HashMap;

struct Fixture {
    pubkey: String,
    secret: minisign::SecretKey,
    public: minisign::PublicKey,
}

impl Fixture {
    fn new() -> Self {
        let KeyPair { pk, sk } = KeyPair::generate_unencrypted_keypair().expect("keypair");
        let pubkey = pk.to_box().unwrap().to_string();
        Self {
            pubkey,
            secret: sk,
            public: pk,
        }
    }

    fn sign(&self, data: &[u8], version: &str) -> String {
        sign(
            Some(&self.public),
            &self.secret,
            data,
            Some(format!("version:{version}").as_str()),
            Some("ace-test"),
        )
        .expect("sign")
        .to_string()
    }
}

fn platform() -> &'static str {
    ace_update::current_platform().expect("test platform")
}

#[tokio::test]
async fn lists_pre_releases_downloads_and_verifies() {
    let fixture = Fixture::new();
    let artifact = b"ace-installer-bytes";
    let version = "0.1.1-preview";
    let signature = fixture.sign(artifact, version);
    verify_artifact(artifact, &signature, &fixture.pubkey, version).unwrap();

    let tmp = std::env::temp_dir().join(format!("ace-update-test-{}", uuid_like()));
    std::fs::create_dir_all(&tmp).unwrap();
    std::env::set_var("ACE_UPDATE_DIR", &tmp);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let installer_name = "Ace_0.1.1-preview_update.bin";
    let manifest = json!({
        "version": version,
        "notes": "https://github.com/imaben/Ace/releases/tag/v0.1.1-preview",
        "platforms": {
            platform(): {
                "url": format!("{base}/files/{installer_name}"),
                "signature": signature,
            }
        }
    });
    let mut files = HashMap::new();
    files.insert("latest.json".to_string(), serde_json::to_vec(&manifest).unwrap());
    files.insert(installer_name.to_string(), artifact.to_vec());
    let releases = json!([{
        "tag_name": format!("v{version}"),
        "draft": false,
        "prerelease": true,
        "html_url": "https://github.com/imaben/Ace/releases/tag/v0.1.1-preview",
        "assets": [{
            "name": "latest.json",
            "browser_download_url": format!("{base}/files/latest.json")
        }]
    }]);
    let files = std::sync::Arc::new(std::sync::Mutex::new(files));
    let releases_body = releases.to_string();
    let app = axum::Router::new()
        .route(
            "/repos/imaben/Ace/releases",
            axum::routing::get({
                let body = releases_body;
                move || {
                    let body = body.clone();
                    async move { axum::response::Response::new(axum::body::Body::from(body)) }
                }
            }),
        )
        .route(
            "/files/{name}",
            axum::routing::get({
                let files = files.clone();
                move |axum::extract::Path(name): axum::extract::Path<String>| {
                    let files = files.clone();
                    async move {
                        let files = files.lock().unwrap();
                        match files.get(&name) {
                            Some(bytes) => {
                                axum::response::Response::new(axum::body::Body::from(bytes.clone()))
                            }
                            None => (axum::http::StatusCode::NOT_FOUND, "missing").into_response(),
                        }
                    }
                }
            }),
        );
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = rx.await;
            })
            .await
            .ok();
    });

    let updater = Updater::new(UpdaterConfig {
        current_version: "0.1.0-preview".into(),
        repo: "imaben/Ace".into(),
        api_base: base,
        public_key: fixture.pubkey,
        auto_check: true,
        enabled: true,
    });
    updater.request_check();
    let worker = updater.clone();
    let handle = tokio::spawn(async move {
        tokio::time::timeout(std::time::Duration::from_secs(10), worker.run()).await
    });
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        let status = updater.status();
        if status.phase == UpdatePhase::Ready {
            assert_eq!(status.available_version.as_deref(), Some(version));
            break;
        }
        if status.phase == UpdatePhase::Error {
            panic!("update failed: {:?}", status.error);
        }
        if tokio::time::Instant::now() > deadline {
            panic!("timed out in phase {:?}", updater.status());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    handle.abort();
    let _ = tx;
    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn tampered_artifact_or_version_is_rejected() {
    let fixture = Fixture::new();
    let data = b"good-bytes";
    let signature = fixture.sign(data, "0.1.1-preview");
    let err = verify_artifact(b"tampered", &signature, &fixture.pubkey, "0.1.1-preview")
        .unwrap_err();
    assert!(
        err.to_string().contains("signature")
            || err.to_string().to_lowercase().contains("verif")
    );
    let err = verify_artifact(data, &signature, &fixture.pubkey, "9.9.9").unwrap_err();
    assert!(err.to_string().contains("does not match"));
}

fn uuid_like() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
