use crate::model::{TableFilterColumn, TableFilterValues};
use serde::Deserialize;

/// Filter column before custom comparisons.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacyFilterColumn {
    index: u32,
    hidden_button: Option<bool>,
    show_button: Option<bool>,
    filters: Option<TableFilterValues>,
}
impl From<LegacyFilterColumn> for TableFilterColumn {
    fn from(value: LegacyFilterColumn) -> Self {
        Self {
            index: value.index,
            hidden_button: value.hidden_button,
            show_button: value.show_button,
            filters: value.filters,
            custom_filters: None,
        }
    }
}

#[cfg(test)]
impl From<TableFilterColumn> for LegacyFilterColumn {
    fn from(value: TableFilterColumn) -> Self {
        Self {
            index: value.index,
            hidden_button: value.hidden_button,
            show_button: value.show_button,
            filters: value.filters,
        }
    }
}
