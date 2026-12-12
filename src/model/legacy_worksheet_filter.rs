use super::legacy_filter_column::LegacyFilterColumn;
use crate::model::{CellAddress, WorksheetAutoFilter};
use serde::Deserialize;

/// Worksheet filter before custom comparisons.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyWorksheetFilter {
    first: CellAddress,
    last: CellAddress,
    columns: Vec<LegacyFilterColumn>,
}
impl From<LegacyWorksheetFilter> for WorksheetAutoFilter {
    fn from(value: LegacyWorksheetFilter) -> Self {
        Self {
            first: value.first,
            last: value.last,
            columns: value.columns.into_iter().map(Into::into).collect(),
        }
    }
}
#[cfg(test)]
impl From<WorksheetAutoFilter> for LegacyWorksheetFilter {
    fn from(value: WorksheetAutoFilter) -> Self {
        Self {
            first: value.first,
            last: value.last,
            columns: value.columns.into_iter().map(Into::into).collect(),
        }
    }
}
