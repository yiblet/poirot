use crate::{CellAddress, ModelError};

/// An inclusive rectangular region whose cells Excel displays as one.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MergedRange {
    /// Upper-left coordinate of the merge.
    pub first: CellAddress,
    /// Lower-right coordinate of the merge.
    pub last: CellAddress,
}

impl MergedRange {
    /// Check that ranges cover at least two cells and never overlap one another.
    pub fn validate_all(ranges: &[Self]) -> Result<(), ModelError> {
        let mut rectangles = Vec::new();
        for range in ranges {
            range.first.validate()?;
            range.last.validate()?;
            if range.first.row > range.last.row
                || range.first.col > range.last.col
                || range.first == range.last
            {
                return Err(ModelError::InvalidMergedRanges);
            }
            rectangles.push((range.first, range.last));
        }
        if !crate::range_geometry::sort_disjoint(&mut rectangles) {
            return Err(ModelError::InvalidMergedRanges);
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
