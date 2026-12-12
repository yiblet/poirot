use crate::model::{ColumnWidth, FrozenPanes, MergedRange, RowHeight, WorksheetLayout};
use serde::Deserialize;
use std::collections::BTreeMap;

/// Worksheet layout wire shape before row and column default styles.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyWorksheetLayout {
    frozen_panes: Option<FrozenPanes>,
    row_heights: BTreeMap<u32, RowHeight>,
    column_widths: Vec<ColumnWidth>,
    merged_ranges: Vec<MergedRange>,
}

impl From<LegacyWorksheetLayout> for WorksheetLayout {
    fn from(value: LegacyWorksheetLayout) -> Self {
        Self {
            frozen_panes: value.frozen_panes,
            row_heights: value.row_heights,
            column_widths: value.column_widths,
            merged_ranges: value.merged_ranges,
            ..Self::default()
        }
    }
}

#[cfg(test)]
impl From<WorksheetLayout> for LegacyWorksheetLayout {
    fn from(value: WorksheetLayout) -> Self {
        Self {
            frozen_panes: value.frozen_panes,
            row_heights: value.row_heights,
            column_widths: value.column_widths,
            merged_ranges: value.merged_ranges,
        }
    }
}
