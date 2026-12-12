use crate::TableCustomFilter;

/// One or two numeric comparisons combined by AND or OR.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableCustomFilters {
    /// Explicit AND flag; absent or false means OR.
    pub and: Option<bool>,
    /// Comparisons in source order.
    pub filters: Vec<TableCustomFilter>,
}
