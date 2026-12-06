use super::sheet_source::SheetSource;
use crate::{DateSystem, NamedRange, StyleContext};

/// Workbook records borrowed for export. Traversals return the same data each time
/// for validation and writing.
pub trait WorkbookSource {
    /// Sheet storage exposed by the workbook.
    type Sheet: SheetSource;
    /// Iterate sheets in persisted order.
    fn sheets(&self) -> impl ExactSizeIterator<Item = &Self::Sheet>;
    /// Read the workbook's calendar for saved date serials.
    fn date_system(&self) -> DateSystem {
        DateSystem::Excel1900
    }
    /// Iterate defined names in persisted order.
    fn named_ranges(&self) -> impl Iterator<Item = &NamedRange> {
        std::iter::empty::<&NamedRange>()
    }
    /// Borrow the workbook's theme, indexed palette and default cell style.
    fn style_context(&self) -> Option<&StyleContext> {
        None
    }
}
