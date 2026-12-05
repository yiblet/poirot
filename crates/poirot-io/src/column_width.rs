use crate::{MAX_COLUMNS, ModelError};
use serde::{Deserialize, Serialize};

/// One explicit width for an inclusive span of worksheet columns.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColumnWidth {
    first: u32,
    last: u32,
    width: f64,
}

impl ColumnWidth {
    /// Validate ordered zero-based columns and an Excel width from 0 to 255.
    pub fn new(first: u32, last: u32, width: f64) -> Result<Self, ModelError> {
        let columns = Self { first, last, width };
        columns.validate()?;
        Ok(columns)
    }

    /// Inclusive zero-based first column.
    pub fn first(self) -> u32 {
        self.first
    }

    /// Inclusive zero-based last column.
    pub fn last(self) -> u32 {
        self.last
    }

    /// Width in Excel character-width units.
    pub fn width(self) -> f64 {
        self.width
    }

    pub(crate) fn validate(self) -> Result<(), ModelError> {
        if self.first > self.last
            || self.last >= MAX_COLUMNS
            || !(0.0..=255.0).contains(&self.width)
        {
            return Err(ModelError::InvalidColumnWidth {
                first: self.first,
                last: self.last,
                width: self.width,
            });
        }
        Ok(())
    }
}
