use crate::{CellAddress, ModelError};

/// Inclusive worksheet rectangle used by worksheet rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorksheetRange {
    /// Top-left cell.
    pub first: CellAddress,
    /// Bottom-right cell.
    pub last: CellAddress,
}

impl WorksheetRange {
    /// Check that the range lies in the worksheet and is ordered.
    pub fn validate(self) -> Result<(), ModelError> {
        self.first.validate()?;
        self.last.validate()?;
        if self.first.row > self.last.row || self.first.col > self.last.col {
            return Err(ModelError::InvalidWorksheetRule);
        }
        Ok(())
    }
}
