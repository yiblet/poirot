use crate::{
    CellAddress, CellStyle, CellStyleOrigin, ColumnStyle, ColumnWidth, FrozenPanes, MAX_ROWS,
    MergedRange, ModelError, RowHeight,
};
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
    /// Default styles keyed by zero-based row index.
    pub row_styles: BTreeMap<u32, CellStyle>,
    /// Nonoverlapping column spans carrying default styles.
    pub column_styles: Vec<ColumnStyle>,
    /// Style provenance for cells affected by row or column defaults.
    pub cell_style_origins: BTreeMap<CellAddress, CellStyleOrigin>,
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
            && self.row_styles.is_empty()
            && self.column_styles.is_empty()
            && self.cell_style_origins.is_empty()
    }

    /// Find the applicable column default in the validated, ordered spans.
    pub fn column_style(&self, column: u32) -> Option<&CellStyle> {
        let index = self
            .column_styles
            .partition_point(|span| span.first <= column)
            .checked_sub(1)?;
        self.column_styles
            .get(index)
            .filter(|span| column <= span.last)
            .map(|span| &span.style)
    }

    /// Read the row or column default, with the row taking precedence.
    pub fn range_style(&self, address: CellAddress) -> Option<&CellStyle> {
        self.row_styles
            .get(&address.row)
            .or_else(|| self.column_style(address.col))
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
        for &row in self.row_styles.keys() {
            CellAddress::new(row, 0)?;
        }
        for &address in self.cell_style_origins.keys() {
            address.validate()?;
        }
        let mut previous_style = None;
        for style in &self.column_styles {
            style.validate()?;
            if previous_style.is_some_and(|last| style.first <= last) {
                return Err(ModelError::UnorderedColumnStyles);
            }
            previous_style = Some(style.last);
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
