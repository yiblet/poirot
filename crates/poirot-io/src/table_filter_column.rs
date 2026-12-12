use crate::{TableCustomFilters, TableFilterValues};

/// Stored filter controls and criteria for one AutoFilter column.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableFilterColumn {
    /// Zero-based index inside the AutoFilter rectangle.
    pub index: u32,
    /// Explicit hidden-button flag.
    pub hidden_button: Option<bool>,
    /// Explicit show-button flag.
    pub show_button: Option<bool>,
    /// The modeled choice of value and blank criteria, when present.
    pub filters: Option<TableFilterValues>,
    /// Numeric custom comparisons, mutually exclusive with value selections.
    #[serde(default)]
    pub custom_filters: Option<TableCustomFilters>,
}

impl TableFilterColumn {
    /// Check that every filter applies to a distinct column inside the range.
    pub(crate) fn valid_indices(columns: &[Self], width: u32) -> bool {
        let mut indices = std::collections::HashSet::new();
        columns.iter().all(|column| {
            column.index < width
                && indices.insert(column.index)
                && !(column.filters.is_some() && column.custom_filters.is_some())
                && column.custom_filters.as_ref().is_none_or(|custom| {
                    (1..=2).contains(&custom.filters.len())
                        && custom
                            .filters
                            .iter()
                            .all(|filter| filter.value.parse::<f64>().is_ok_and(f64::is_finite))
                })
        })
    }
}
