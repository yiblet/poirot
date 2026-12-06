use crate::{CellAddress, ModelError};
use serde::{Deserialize, Serialize};

/// The inclusive rectangular footprint of a worksheet merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergedRange {
    first: CellAddress,
    last: CellAddress,
}

impl MergedRange {
    /// Validate an ordered rectangle spanning at least two cells.
    pub fn new(first: CellAddress, last: CellAddress) -> Result<Self, ModelError> {
        let range = Self { first, last };
        range.validate()?;
        Ok(range)
    }

    /// Top-left cell of the merge.
    pub fn first(self) -> CellAddress {
        self.first
    }

    /// Bottom-right cell of the merge.
    pub fn last(self) -> CellAddress {
        self.last
    }

    pub(crate) fn validate(self) -> Result<(), ModelError> {
        self.first.validate()?;
        self.last.validate()?;
        if self.first == self.last
            || self.first.row > self.last.row
            || self.first.col > self.last.col
        {
            return Err(ModelError::InvalidMergedRange {
                first: self.first,
                last: self.last,
            });
        }
        Ok(())
    }
    /// Return whether an ordered rectangle shares any cell with this merge.
    pub fn intersects(self, first: CellAddress, last: CellAddress) -> bool {
        first.row <= self.last.row
            && self.first.row <= last.row
            && first.col <= self.last.col
            && self.first.col <= last.col
    }
}
