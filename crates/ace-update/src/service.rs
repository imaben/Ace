use crate::error::UpdateError;
use crate::github::{download_artifact, resolve_update};
use crate::install::{launch_and_quit, UPDATED_ARG};
use crate::manifest::{current_platform, is_newer};
use crate::pending::{file_name_for, load_and_verify, store, PendingUpdate};
use crate::verify::{bundled_public_key, public_key_configured};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;

const FIRST_CHECK: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(60 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(6 * 60 * 60);

static GLOBAL: OnceLock<Updater> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePhase {
    Disabled,
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Installing,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateStatus {
    pub phase: UpdatePhase,
    pub current_version: String,
    pub available_version: Option<String>,
    pub notes_url: Option<String>,
    pub received: u64,
    pub total: Option<u64>,
    pub error: Option<String>,
    pub checked_at: Option<String>,
    pub auto_check: bool,
}

impl UpdateStatus {
    fn disabled(current_version: String, auto_check: bool) -> Self {
        Self {
            phase: UpdatePhase::Disabled,
            current_version,
            available_version: None,
            notes_url: None,
            received: 0,
            total: None,
            error: None,
            checked_at: None,
            auto_check,
        }
    }
}

#[derive(Clone)]
pub struct Updater {
    inner: Arc<Mutex<Inner>>,
    wake: Arc<Notify>,
    dirty: Arc<AtomicBool>,
}

struct Inner {
    status: UpdateStatus,
    config: UpdaterConfig,
    last_check: Option<std::time::Instant>,
    last_error: Option<std::time::Instant>,
    pending: Option<(PendingUpdate, std::path::PathBuf, Vec<u8>)>,
    manual: bool,
}

#[derive(Debug, Clone)]
pub struct UpdaterConfig {
    pub current_version: String,
    pub repo: String,
    pub api_base: String,
    pub public_key: String,
    pub auto_check: bool,
    pub enabled: bool,
}

impl Default for UpdaterConfig {
    fn default() -> Self {
        Self {
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            repo: "imaben/Ace".into(),
            api_base: "https://api.github.com".into(),
            public_key: bundled_public_key().to_string(),
            auto_check: true,
            enabled: updater_enabled(),
        }
    }
}

pub fn updater_enabled() -> bool {
    if !public_key_configured(bundled_public_key()) {
        return false;
    }
    if cfg!(debug_assertions) {
        return std::env::var("ACE_UPDATER_FORCE").ok().as_deref() == Some("1");
    }
    true
}

impl Updater {
    pub fn new(config: UpdaterConfig) -> Self {
        let auto_check = config.auto_check;
        let current_version = config.current_version.clone();
        let enabled = config.enabled && public_key_configured(&config.public_key);
        let mut status = if enabled {
            UpdateStatus {
                phase: UpdatePhase::Idle,
                current_version: current_version.clone(),
                available_version: None,
                notes_url: None,
                received: 0,
                total: None,
                error: None,
                checked_at: None,
                auto_check,
            }
        } else {
            UpdateStatus::disabled(current_version.clone(), auto_check)
        };
        let mut pending = None;
        if enabled {
            if let Some(restored) = load_and_verify(&config.public_key, &current_version) {
                status.phase = UpdatePhase::Ready;
                status.available_version = Some(restored.0.version.clone());
                status.notes_url = restored.0.notes.clone();
                pending = Some(restored);
            }
        }
        Self {
            inner: Arc::new(Mutex::new(Inner {
                status,
                config,
                last_check: None,
                last_error: None,
                pending,
                manual: false,
            })),
            wake: Arc::new(Notify::new()),
            dirty: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn install_global(self) -> Updater {
        GLOBAL.get_or_init(|| self.clone()).clone()
    }

    pub fn global() -> Option<&'static Updater> {
        GLOBAL.get()
    }

    pub fn status(&self) -> UpdateStatus {
        self.inner.lock().expect("updater mutex").status.clone()
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::SeqCst)
    }

    pub fn request_check(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            if matches!(
                inner.status.phase,
                UpdatePhase::Disabled | UpdatePhase::Installing | UpdatePhase::Downloading
            ) {
                return;
            }
            inner.manual = true;
        }
        self.wake.notify_one();
    }

    pub fn set_auto_check(&self, enabled: bool) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.config.auto_check = enabled;
            inner.status.auto_check = enabled;
        }
        self.mark_dirty();
        if enabled {
            self.request_check();
        }
    }

    pub fn install(&self) -> Result<(), UpdateError> {
        let (pending, path, bytes, key) = {
            let mut inner = self.inner.lock().expect("updater mutex");
            if inner.status.phase != UpdatePhase::Ready {
                return Err(UpdateError::message("no verified update is ready to install"));
            }
            let Some(ready) = inner.pending.clone() else {
                return Err(UpdateError::message("no verified update is ready to install"));
            };
            inner.status.phase = UpdatePhase::Installing;
            inner.status.error = None;
            self.mark_dirty();
            (ready.0, ready.1, ready.2, inner.config.public_key.clone())
        };
        match launch_and_quit(&pending, &path, &bytes, &key) {
            Ok(()) => Ok(()),
            Err(err) => {
                let mut inner = self.inner.lock().expect("updater mutex");
                if matches!(&err, UpdateError::Cancelled) {
                    inner.status.phase = UpdatePhase::Ready;
                    inner.status.error = None;
                } else {
                    crate::pending::discard();
                    inner.pending = None;
                    inner.status.phase = UpdatePhase::Error;
                    inner.status.error = Some(err.to_string());
                }
                self.mark_dirty();
                Err(err)
            }
        }
    }

    pub async fn run(self) {
        let first_delay = {
            let inner = self.inner.lock().expect("updater mutex");
            if inner.status.phase == UpdatePhase::Disabled {
                return;
            }
            FIRST_CHECK
        };
        let sleep = tokio::time::sleep(first_delay);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => {
                    self.maybe_check(false).await;
                    sleep.as_mut().reset(tokio::time::Instant::now() + TICK);
                }
                _ = self.wake.notified() => {
                    self.maybe_check(true).await;
                }
            }
        }
    }

    async fn maybe_check(&self, manual: bool) {
        let (config, should_check) = {
            let mut inner = self.inner.lock().expect("updater mutex");
            let requested = manual || inner.manual;
            inner.manual = false;
            if matches!(
                inner.status.phase,
                UpdatePhase::Disabled | UpdatePhase::Installing | UpdatePhase::Downloading
            ) {
                return;
            }
            if !requested && !inner.config.auto_check {
                return;
            }
            if !requested {
                if let Some(last) = inner.last_check {
                    let wait = if inner.last_error.is_some() {
                        RETRY_AFTER
                    } else {
                        CHECK_EVERY
                    };
                    if last.elapsed() < wait {
                        return;
                    }
                }
            }
            inner.status.phase = UpdatePhase::Checking;
            inner.status.error = None;
            self.mark_dirty();
            (inner.config.clone(), true)
        };
        if !should_check {
            return;
        }
        let result = self.check_and_maybe_download(config).await;
        let mut inner = self.inner.lock().expect("updater mutex");
        if inner.status.phase == UpdatePhase::Installing {
            return;
        }
        match result {
            Ok(()) => {}
            Err(err) => {
                inner.status.phase = UpdatePhase::Error;
                inner.status.error = Some(err.to_string());
                inner.last_error = Some(std::time::Instant::now());
                inner.last_check = Some(std::time::Instant::now());
                self.mark_dirty();
            }
        }
    }

    async fn check_and_maybe_download(&self, config: UpdaterConfig) -> Result<(), UpdateError> {
        let platform = current_platform().ok_or(UpdateError::UnsupportedPlatform)?;
        let found = resolve_update(&config.api_base, &config.repo, &config.current_version, platform)
            .await?;
        let checked_at = chrono::Utc::now().to_rfc3339();
        persist_last_check(&checked_at);
        let Some(update) = found else {
            let mut inner = self.inner.lock().expect("updater mutex");
            let pending_version = inner
                .pending
                .as_ref()
                .map(|(pending, _, _)| pending.version.clone());
            if let Some(version) = pending_version {
                if is_newer(&version, &config.current_version).unwrap_or(false) {
                    inner.status.phase = UpdatePhase::Ready;
                    inner.status.available_version = Some(version);
                    inner.status.checked_at = Some(checked_at);
                    inner.last_check = Some(std::time::Instant::now());
                    inner.last_error = None;
                    self.mark_dirty();
                    return Ok(());
                }
            }
            inner.pending = None;
            inner.status.phase = UpdatePhase::UpToDate;
            inner.status.available_version = None;
            inner.status.notes_url = None;
            inner.status.received = 0;
            inner.status.total = None;
            inner.status.checked_at = Some(checked_at);
            inner.status.error = None;
            inner.last_check = Some(std::time::Instant::now());
            inner.last_error = None;
            self.mark_dirty();
            return Ok(());
        };

        {
            let mut inner = self.inner.lock().expect("updater mutex");
            let already = inner
                .pending
                .as_ref()
                .is_some_and(|(pending, _, _)| pending.version == update.version);
            if already {
                inner.status.phase = UpdatePhase::Ready;
                inner.status.available_version = Some(update.version);
                inner.status.notes_url = update.notes;
                inner.status.checked_at = Some(checked_at);
                inner.last_check = Some(std::time::Instant::now());
                inner.last_error = None;
                self.mark_dirty();
                return Ok(());
            }
            inner.status.phase = UpdatePhase::Downloading;
            inner.status.available_version = Some(update.version.clone());
            inner.status.notes_url = update.notes.clone();
            inner.status.received = 0;
            inner.status.total = None;
            inner.status.checked_at = Some(checked_at.clone());
            inner.status.error = None;
            self.mark_dirty();
        }

        let updater = self.clone();
        let bytes = download_artifact(&update.download_url, move |received, total| {
            if let Ok(mut inner) = updater.inner.lock() {
                inner.status.received = received;
                inner.status.total = total;
            }
            updater.mark_dirty();
        })
        .await?;

        let pending = PendingUpdate {
            version: update.version.clone(),
            file: file_name_for(&update.version, &update.download_url),
            signature: update.signature.clone(),
            notes: update.notes.clone(),
            platform: update.platform.clone(),
            download_url: update.download_url.clone(),
        };
        let path = store(&pending, &bytes, &config.public_key)?;
        let mut inner = self.inner.lock().expect("updater mutex");
        inner.pending = Some((pending, path, bytes));
        inner.status.phase = UpdatePhase::Ready;
        inner.status.available_version = Some(update.version);
        inner.status.notes_url = update.notes;
        inner.status.checked_at = Some(checked_at);
        inner.status.error = None;
        inner.last_check = Some(std::time::Instant::now());
        inner.last_error = None;
        self.mark_dirty();
        Ok(())
    }

    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::SeqCst);
    }
}

fn persist_last_check(timestamp: &str) {
    if std::env::var("ACE_UPDATE_DIR").is_ok() {
        return;
    }
    match ace_store::load_settings() {
        Ok(mut settings) => {
            settings.general.last_check_at = Some(timestamp.to_string());
            if let Err(err) = ace_store::save_settings(&settings) {
                tracing::warn!("failed to store last update check time: {err}");
            }
        }
        Err(err) => tracing::warn!("failed to load settings after update check: {err}"),
    }
}

pub fn strip_updated_arg<I, S>(args: I) -> Vec<S>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .filter(|arg| arg.as_ref() != UPDATED_ARG)
        .collect()
}
