use super::legacy_table_column::LegacyTableColumn;
use crate::model::{CellAddress, WorksheetTable};
use serde::Deserialize;

/// Table wire shape used by source schemas 12 and 14.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyTable {
    id: u32,
    name: Option<String>,
    display_name: String,
    first: CellAddress,
    last: CellAddress,
    header_row: bool,
    totals_row: bool,
    insert_row: bool,
    columns: Vec<LegacyTableColumn>,
}

impl From<LegacyTable> for WorksheetTable {
    fn from(table: LegacyTable) -> Self {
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
            style: None,
            auto_filter: None,
        }
    }
}

#[cfg(test)]
impl LegacyTable {
    /// Build a narrow table record using the older wire fields.
    pub(super) fn example() -> Self {
        Self {
            id: 1,
            name: Some("Sales".into()),
            display_name: "Sales".into(),
            first: "A1".parse().unwrap(),
            last: "A2".parse().unwrap(),
            header_row: true,
            totals_row: false,
            insert_row: false,
            columns: vec![LegacyTableColumn {
                id: 1,
                name: "Amount".into(),
            }],
        }
    }
}
