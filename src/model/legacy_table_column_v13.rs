use crate::model::{CalculatedColumnFormula, TableColumn};
use serde::Deserialize;

/// Table column wire shape before source schema 14 added totals definitions.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyTableColumnV13 {
    pub(super) id: u32,
    pub(super) name: String,
    pub(super) calculated_formula: Option<CalculatedColumnFormula>,
}

impl From<LegacyTableColumnV13> for TableColumn {
    fn from(column: LegacyTableColumnV13) -> Self {
        Self {
            id: column.id,
            name: column.name,
            calculated_formula: column.calculated_formula,
            totals_function: None,
            totals_label: None,
            totals_formula: None,
        }
    }
}
