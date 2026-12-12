use super::legacy_filter_column::LegacyFilterColumn;
use crate::model::{CellAddress, TableAutoFilter};
use serde::Deserialize;

/// Table filter before custom comparisons.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyTableFilter {
    range: Option<(CellAddress, CellAddress)>,
    columns: Vec<LegacyFilterColumn>,
}
impl From<LegacyTableFilter> for TableAutoFilter {
    fn from(value: LegacyTableFilter) -> Self {
        Self {
            range: value.range,
            columns: value.columns.into_iter().map(Into::into).collect(),
        }
    }
}
#[cfg(test)]
impl From<TableAutoFilter> for LegacyTableFilter {
    fn from(value: TableAutoFilter) -> Self {
        Self {
            range: value.range,
            columns: value.columns.into_iter().map(Into::into).collect(),
        }
    }
}
