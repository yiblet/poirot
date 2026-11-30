use crate::{CalculatedColumnFormula, TotalsRowFormula, TotalsRowFunction};

/// A column's stable file identity and ordered header caption.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableColumn {
    /// Positive column ID, local to the table.
    pub id: u32,
    /// Caption used to resolve structured references.
    pub name: String,
    /// Stored formula definition for the column, when present.
    pub calculated_formula: Option<CalculatedColumnFormula>,
    /// Configured totals-row function, when explicitly stored.
    pub totals_function: Option<TotalsRowFunction>,
    /// Caption optionally stored for the totals cell.
    pub totals_label: Option<String>,
    /// Custom totals-row definition, when explicitly stored.
    pub totals_formula: Option<TotalsRowFormula>,
}
