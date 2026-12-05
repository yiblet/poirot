use crate::{CellError, CellValue, TextRef};

/// Scalar data borrowed from a source cell, including its saved formula result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellValueRef<'a> {
    /// A blank value.
    Blank,
    /// A spreadsheet number.
    Number(f64),
    /// Exact spreadsheet text.
    Text(TextRef<'a>),
    /// A logical value.
    Boolean(bool),
    /// A spreadsheet error.
    Error(CellError),
}

impl<'a> From<&'a CellValue> for CellValueRef<'a> {
    fn from(value: &'a CellValue) -> Self {
        match value {
            CellValue::Blank => Self::Blank,
            CellValue::Number(value) => Self::Number(*value),
            CellValue::Text(text) => Self::Text(TextRef::Utf8(text)),
            CellValue::TextUtf16(text) => Self::Text(TextRef::Utf16(text.units())),
            CellValue::Boolean(value) => Self::Boolean(*value),
            CellValue::Error(error) => Self::Error(*error),
        }
    }
}
