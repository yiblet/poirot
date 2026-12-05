use crate::{CellAddress, ModelError, TableFilterColumn};

/// Worksheet-level filter controls and value selections for an ordinary range.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorksheetAutoFilter {
    /// First header cell of the filtered rectangle.
    pub first: CellAddress,
    /// Inclusive lower-right coordinate of the filtered rectangle.
    pub last: CellAddress,
    /// Filter criteria and controls, ordered as stored in the source.
    pub columns: Vec<TableFilterColumn>,
}

impl WorksheetAutoFilter {
    /// Check that the range and column offsets fit the worksheet.
    pub fn validate(&self) -> Result<(), ModelError> {
        self.first.validate()?;
        self.last.validate()?;
        let width = self
            .last
            .col
            .checked_sub(self.first.col)
            .and_then(|delta| delta.checked_add(1))
            .ok_or(ModelError::InvalidWorksheetAutoFilter)?;
        if self.first.row > self.last.row || !TableFilterColumn::valid_indices(&self.columns, width)
        {
            return Err(ModelError::InvalidWorksheetAutoFilter);
        }
        Ok(())
    }
}
