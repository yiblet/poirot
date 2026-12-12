use crate::CellStyle;

/// Whether a stored cell selects its own style or inherits a range default.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CellStyleOrigin {
    /// The cell has an explicit style, including the workbook default.
    Explicit,
    /// The original cell style, used to detect changes through mutable access.
    Inherited(CellStyle),
}
