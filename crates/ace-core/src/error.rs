use thiserror::Error;

#[derive(Debug, Error)]
pub enum AceError {
    #[error("{0}")]
    Message(String),
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("query failed: {0}")]
    Query(String),
    #[error("query failed ({context}): {message}")]
    QueryContext {
        context: &'static str,
        message: String,
    },
    #[error("auth failed: {0}")]
    Auth(String),
    #[error("io error: {0}")]
    Io(String),
    #[error("not supported: {0}")]
    NotSupported(String),
    #[error("cancelled")]
    Cancelled,
}

impl AceError {
    pub fn msg(s: impl Into<String>) -> Self {
        Self::Message(s.into())
    }

    pub fn query_with_context(context: &'static str, message: impl Into<String>) -> Self {
        Self::QueryContext {
            context,
            message: message.into(),
        }
    }

    /// Concise error reason without internal wrapper prefixes, suitable for UI notices.
    pub fn user_message(&self) -> &str {
        match self {
            Self::Message(m)
            | Self::Connection(m)
            | Self::Query(m)
            | Self::QueryContext { message: m, .. }
            | Self::Auth(m)
            | Self::Io(m)
            | Self::NotSupported(m) => m.as_str(),
            Self::Cancelled => "cancelled",
        }
    }
}

pub type AceResult<T> = Result<T, AceError>;

impl From<std::io::Error> for AceError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<serde_json::Error> for AceError {
    fn from(e: serde_json::Error) -> Self {
        Self::Message(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::AceError;

    #[test]
    fn user_message_omits_wrapper_context_while_display_keeps_it() {
        let err = AceError::query_with_context("execute", "permission denied to create database");
        assert_eq!(err.user_message(), "permission denied to create database");
        assert_eq!(
            err.to_string(),
            "query failed (execute): permission denied to create database"
        );

        let plain = AceError::Query("syntax error".into());
        assert_eq!(plain.user_message(), "syntax error");
        assert_eq!(plain.to_string(), "query failed: syntax error");
    }
}
