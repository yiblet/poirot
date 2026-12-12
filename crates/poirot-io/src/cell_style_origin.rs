/// Whether a stored cell selects its own style or inherits a range default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CellStyleOrigin {
    /// The cell has an explicit style, including the workbook default.
    Explicit,
    /// The cell inherits a row or column default style.
    Inherited,
}
