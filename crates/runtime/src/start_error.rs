//! Why Pulse could not start.

/// Why Pulse could not start. Each variant is a screen in the UI (M3).
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The log file could not be set up.
    #[error("logging could not start: {0}")]
    Logging(String),
    /// The tokio runtime could not be built.
    #[error("the runtime could not start: {0}")]
    Runtime(#[from] std::io::Error),
}
