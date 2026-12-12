use crate::{CellAddress, CellStyle, ModelError};

/// Default cell style for an inclusive span of worksheet columns.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ColumnStyle {
    /// First zero-based column in the span.
    pub first: u32,
    /// Last zero-based column in the span.
    pub last: u32,
    /// Default style applied to cells without a row or explicit cell style.
    pub style: CellStyle,
}

impl ColumnStyle {
    /// Validate the ordered column endpoints.
    pub(crate) fn validate(&self) -> Result<(), ModelError> {
        CellAddress::new(0, self.first)?;
        CellAddress::new(0, self.last)?;
        if self.first > self.last {
            return Err(ModelError::InvalidZeroBasedColumn);
        }
        Ok(())
    }
}
