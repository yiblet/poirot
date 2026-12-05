/// Distinguishes an authored fixed XLSX array from a resizable dynamic spill.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum ArrayFormulaKind {
    /// A dynamic formula may resize the output on recalculation.
    Dynamic,
    /// A legacy Ctrl+Shift+Enter formula keeps the authored rectangle.
    Fixed,
}
