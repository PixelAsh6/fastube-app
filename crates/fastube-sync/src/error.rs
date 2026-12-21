//! Sync session errors.

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("connect failed: {0}")]
    Connect(String),
    #[error("wire protocol error: {0}")]
    Protocol(String),
    #[error("serialization failed: {0}")]
    Serde(#[from] serde_json::Error),
}
