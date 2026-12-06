use crate::{CellStyle, IoError, WorkbookReadError};

/// Resolved cell styles indexed by their worksheet XF references.
#[derive(Default)]
pub(crate) struct ImportedStyles {
    cells: Vec<CellStyle>,
}

impl ImportedStyles {
    /// Keep the decoded styles in the original XF order.
    pub(super) fn new(cells: Vec<CellStyle>) -> Self {
        Self { cells }
    }

    /// Resolve a worksheet's optional style index, using XF zero by default.
    pub(crate) fn resolve(&self, index: Option<usize>) -> Result<CellStyle, IoError> {
        let index = index.unwrap_or(0);
        if index == 0 && self.cells.is_empty() {
            return Ok(CellStyle::default());
        }
        self.cells
            .get(index)
            .cloned()
            .ok_or(IoError::Read(WorkbookReadError::CellStyleIndexOutOfRange))
    }
}
