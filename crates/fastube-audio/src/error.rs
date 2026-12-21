//! Audio engine errors.

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),

    #[error("decode: {0}")]
    Decode(String),

    #[error("device: {0}")]
    Device(String),
}

impl AudioError {
    pub fn with_hint(mut self, hint: &str) -> Self {
        if let AudioError::Decode(msg) = &mut self {
            msg.push_str(" [hint: ");
            msg.push_str(hint);
            msg.push(']');
        }
        self
    }
}

pub type Result<T> = std::result::Result<T, AudioError>;
