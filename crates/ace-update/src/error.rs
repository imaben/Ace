use thiserror::Error;

#[derive(Debug, Error)]
pub enum UpdateError {
    #[error("{0}")]
    Message(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("signature verification failed: {0}")]
    Signature(String),
    #[error("no update artifact for this platform")]
    UnsupportedPlatform,
    #[error("update is disabled")]
    Disabled,
    #[error("install was cancelled")]
    Cancelled,
}

impl UpdateError {
    pub fn message(msg: impl Into<String>) -> Self {
        Self::Message(msg.into())
    }
}

impl From<reqwest::Error> for UpdateError {
    fn from(err: reqwest::Error) -> Self {
        Self::Network(err.to_string())
    }
}

impl From<std::io::Error> for UpdateError {
    fn from(err: std::io::Error) -> Self {
        Self::Message(err.to_string())
    }
}
