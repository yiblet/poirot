use crate::{ColumnWidth, FrozenPanes, MAX_ROWS, MergedRange, ModelError, RowHeight};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Sparse worksheet view, dimension and merge records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorksheetLayout {
    /// Frozen panes in the primary worksheet view.
    pub frozen_panes: Option<FrozenPanes>,
    /// Explicit heights keyed by zero-based row index.
    pub row_heights: BTreeMap<u32, RowHeight>,
    /// Explicit column-width spans in increasing order without overlap.
    pub column_widths: Vec<ColumnWidth>,
    /// Nonoverlapping merged ranges independent of stored cells.
    pub merged_ranges: Vec<MergedRange>,
}

impl WorksheetLayout {
    /// Whether the layout has any explicit records.
    pub fn is_empty(&self) -> bool {
        self.frozen_panes.is_none()
            && self.row_heights.is_empty()
            && self.column_widths.is_empty()
            && self.merged_ranges.is_empty()
    }

    /// Validate the layout independently of cell contents.
    pub fn validate(&self) -> Result<(), ModelError> {
        if let Some(panes) = self.frozen_panes {
            panes.validate()?;
        }
        for (&row, &height) in &self.row_heights {
            if row >= MAX_ROWS {
                return Err(ModelError::InvalidRow { row });
            }
            height.validate()?;
        }
        let mut previous_last = None;
        for &width in &self.column_widths {
            width.validate()?;
            if previous_last.is_some_and(|last| width.first() <= last) {
                return Err(ModelError::UnorderedColumnWidths);
            }
            previous_last = Some(width.last());
        }
        for &range in &self.merged_ranges {
            range.validate()?;
        }
        let mut rectangles: Vec<_> = self
            .merged_ranges
            .iter()
            .map(|range| (range.first(), range.last()))
            .collect();
        if crate::rectangles::overlap(&mut rectangles) {
            return Err(ModelError::OverlappingMergedRanges);
        }
        Ok(())
    }
}
