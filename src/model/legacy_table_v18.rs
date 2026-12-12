use super::legacy_table_filter::LegacyTableFilter;
use crate::model::{CellAddress, TableColumn, TableStyleInfo, WorksheetTable};
use serde::Deserialize;

/// Table record before custom comparisons.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyTableV18 {
    id: u32,
    name: Option<String>,
    display_name: String,
    first: CellAddress,
    last: CellAddress,
    header_row: bool,
    totals_row: bool,
    insert_row: bool,
    columns: Vec<TableColumn>,
    style: Option<TableStyleInfo>,
    auto_filter: Option<LegacyTableFilter>,
}
impl From<LegacyTableV18> for WorksheetTable {
    fn from(value: LegacyTableV18) -> Self {
        Self {
            id: value.id,
            name: value.name,
            display_name: value.display_name,
            first: value.first,
            last: value.last,
            header_row: value.header_row,
            totals_row: value.totals_row,
            insert_row: value.insert_row,
            columns: value.columns,
            style: value.style,
            auto_filter: value.auto_filter.map(Into::into),
        }
    }
}
#[cfg(test)]
impl From<WorksheetTable> for LegacyTableV18 {
    fn from(value: WorksheetTable) -> Self {
        Self {
            id: value.id,
            name: value.name,
            display_name: value.display_name,
            first: value.first,
            last: value.last,
            header_row: value.header_row,
            totals_row: value.totals_row,
            insert_row: value.insert_row,
            columns: value.columns,
            style: value.style,
            auto_filter: value.auto_filter.map(Into::into),
        }
    }
}
