use crate::{IoError, ModelError};

/// Failure from the codec or the caller's workbook sink.
#[derive(Debug, thiserror::Error)]
pub enum ReadIntoError<E> {
    /// The input could not be read or decoded.
    #[error(transparent)]
    Codec(#[from] IoError),
    /// The sink rejected a decoded record.
    #[error("workbook sink rejected a record: {0}")]
    Sink(#[source] E),
}

impl From<ReadIntoError<ModelError>> for IoError {
    fn from(error: ReadIntoError<ModelError>) -> Self {
        match error {
            ReadIntoError::Codec(error) => error,
            ReadIntoError::Sink(error) => error.into(),
        }
    }
}
