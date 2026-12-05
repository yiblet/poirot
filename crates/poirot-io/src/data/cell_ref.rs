use super::cell_value_ref::CellValueRef;
use crate::{Cell, CellStyle, SharedFormula};

/// Content and presentation borrowed from a source cell.
#[derive(Clone, Copy, Debug)]
pub struct CellRef<'a> {
    /// Literal value or saved formula result.
    pub value: CellValueRef<'a>,
    /// Formula source, if the cell has a formula.
    pub formula: Option<&'a str>,
    /// Optional shared-formula provenance used to compact XLSX formulas.
    pub shared_formula: Option<SharedFormula>,
    /// Cell presentation or the workbook's default style when absent.
    pub style: Option<&'a CellStyle>,
}

impl<'a> CellRef<'a> {
    /// Borrow a literal value that uses the default cell style.
    pub fn new(value: CellValueRef<'a>) -> Self {
        Self {
            value,
            formula: None,
            shared_formula: None,
            style: None,
        }
    }
}

impl<'a> From<&'a Cell> for CellRef<'a> {
    fn from(cell: &'a Cell) -> Self {
        Self {
            value: (&cell.value).into(),
            formula: cell.formula.as_deref(),
            shared_formula: cell.shared_formula,
            style: Some(&cell.style),
        }
    }
}
