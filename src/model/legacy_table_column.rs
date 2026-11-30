use crate::model::TableColumn;
use serde::Deserialize;

/// Table column wire shape used by source schemas 12 and 14.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyTableColumn {
    pub(super) id: u32,
    pub(super) name: String,
}

impl From<LegacyTableColumn> for TableColumn {
    fn from(column: LegacyTableColumn) -> Self {
        Self {
            id: column.id,
            name: column.name,
            calculated_formula: None,
        }
    }
}
