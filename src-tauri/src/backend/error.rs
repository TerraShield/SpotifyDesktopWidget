use std::{error::Error, fmt};

/// Common error type for backend services.
///
/// Error messages are deliberately static: they must never contain OAuth
/// tokens, authorization headers, or other sensitive values.
#[derive(Debug)]
pub enum BackendError {
    NotImplemented(&'static str),
    InvalidInput(&'static str),
    OperationFailed(&'static str),
}

impl fmt::Display for BackendError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotImplemented(feature) => {
                write!(formatter, "Feature not implemented: {feature}")
            }
            Self::InvalidInput(message) => write!(formatter, "Invalid input: {message}"),
            Self::OperationFailed(message) => formatter.write_str(message),
        }
    }
}

impl Error for BackendError {}
