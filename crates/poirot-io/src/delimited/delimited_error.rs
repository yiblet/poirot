use crate::CellAddress;

/// Failure to decode or represent a delimited text workbook.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum DelimitedError {
    /// The source bytes are not valid UTF-8.
    #[error("delimited input is not UTF-8")]
    Utf8(#[source] std::str::Utf8Error),
    /// A quote appeared outside a quoted field.
    #[error("unexpected quote in field {address}")]
    UnexpectedQuote {
        /// Location of the malformed field.
        address: CellAddress,
    },
    /// A quoted field reached the end of the input before closing.
    #[error("unterminated quoted field at {address}")]
    UnclosedQuote {
        /// Location of the malformed field.
        address: CellAddress,
    },
    /// A closed quoted field must end at a separator, line ending, or EOF.
    #[error("unexpected data after quoted field {address}")]
    TrailingFieldData {
        /// Location of the malformed field.
        address: CellAddress,
    },
    /// The selected sheet index is outside the workbook.
    #[error("delimited export requires an existing sheet at index {index}")]
    MissingSheet {
        /// Zero-based sheet index requested by the caller.
        index: usize,
    },
    /// The source did not iterate cells in strictly increasing coordinate order.
    #[error("delimited export encountered an unordered or repeated cell at {address}")]
    CellOrder {
        /// Coordinate that broke the ordered source contract.
        address: CellAddress,
    },
    /// The source text has an unpaired UTF-16 surrogate.
    #[error("text at {address} cannot be represented as UTF-8")]
    InvalidText {
        /// Coordinate of the affected source cell.
        address: CellAddress,
    },
}
