use crate::{CellStyle, IoError, WorkbookReadError};

/// Resolved cell styles indexed by their worksheet XF references.
#[derive(Default)]
pub(crate) struct ImportedStyles {
    cells: Vec<CellStyle>,
    differentials: Vec<Option<crate::DifferentialFill>>,
}

impl ImportedStyles {
    /// Keep the decoded styles in the original XF order.
    pub(super) fn new(cells: Vec<CellStyle>) -> Self {
        Self {
            cells,
            differentials: Vec::new(),
        }
    }

    /// Retain differential-style identities in source order.
    pub(super) fn with_differentials(
        mut self,
        values: Vec<Option<crate::DifferentialFill>>,
    ) -> Self {
        self.differentials = values;
        self
    }

    /// Resolve a supported fill-only differential record.
    pub(crate) fn differential(&self, index: usize) -> Option<&crate::DifferentialFill> {
        self.differentials.get(index).and_then(Option::as_ref)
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
