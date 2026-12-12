use super::legacy_table_column_v13::LegacyTableColumnV13;
use super::legacy_table_filter::LegacyTableFilter;
use crate::model::{CellAddress, TableStyleInfo, WorksheetTable};
use serde::Deserialize;

/// Table wire shape used by source schema 13.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyTableV13 {
    pub(super) id: u32,
    pub(super) name: Option<String>,
    pub(super) display_name: String,
    pub(super) first: CellAddress,
    pub(super) last: CellAddress,
    pub(super) header_row: bool,
    pub(super) totals_row: bool,
    pub(super) insert_row: bool,
    pub(super) columns: Vec<LegacyTableColumnV13>,
    pub(super) style: Option<TableStyleInfo>,
    pub(super) auto_filter: Option<LegacyTableFilter>,
}

impl From<LegacyTableV13> for WorksheetTable {
    fn from(table: LegacyTableV13) -> Self {
        Self {
            id: table.id,
            name: table.name,
            display_name: table.display_name,
            first: table.first,
            last: table.last,
            header_row: table.header_row,
            totals_row: table.totals_row,
            insert_row: table.insert_row,
            columns: table.columns.into_iter().map(Into::into).collect(),
            style: table.style,
            auto_filter: table.auto_filter.map(Into::into),
        }
    }
}
