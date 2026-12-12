use super::cell_ref::CellRef;
use crate::{
    CellAddress, RowVisibility, SavedArrayKind, SheetPresentation, WorksheetAutoFilter,
    WorksheetLayout, WorksheetTable,
};

/// Repeatable view of a sheet's saved records for export.
///
/// Cells and explicit rows each appear once, in increasing coordinate order.
/// An absent cell differs from a stored blank. Coordinates are zero-based.
pub trait SheetSource {
    /// Borrow the sheet name.
    fn name(&self) -> &str;
    /// Iterate stored cells, including saved array cache cells.
    fn cells(&self) -> impl Iterator<Item = (CellAddress, CellRef<'_>)>;
    /// Read a saved cell at one coordinate.
    fn get(&self, address: CellAddress) -> Option<CellRef<'_>> {
        self.stored_range(address, address)
            .next()
            .map(|(_, cell)| cell)
    }
    /// Iterate explicit row indices with their visibility. Cell rows are also written.
    fn rows(&self) -> impl Iterator<Item = (u32, RowVisibility)> {
        std::iter::empty::<(u32, RowVisibility)>()
    }
    /// Read persisted worksheet presentation.
    fn presentation(&self) -> SheetPresentation {
        SheetPresentation::default()
    }
    /// Borrow optional sparse view, dimension and merge records.
    fn layout(&self) -> Option<&WorksheetLayout> {
        None
    }
    /// Borrow worksheet validation and conditional-format rules.
    fn rules(&self) -> Option<&crate::WorksheetRules> {
        None
    }
    /// Borrow the worksheet-level filter settings.
    fn auto_filter(&self) -> Option<&WorksheetAutoFilter> {
        None
    }
    /// Borrow table definitions belonging to the sheet.
    fn tables(&self) -> &[WorksheetTable] {
        &[]
    }
    /// Iterate declared saved array extents without expanding their coordinates.
    fn spill_extents(&self) -> impl Iterator<Item = (CellAddress, CellAddress)> {
        std::iter::empty::<(CellAddress, CellAddress)>()
    }
    /// Read a saved array's final coordinate.
    fn spill_extent(&self, anchor: CellAddress) -> Option<CellAddress> {
        self.spill_extents()
            .find_map(|(first, last)| (first == anchor).then_some(last))
    }
    /// Report the kind of an array. Unspecified kinds export as dynamic arrays.
    fn saved_array_kind(&self, _anchor: CellAddress) -> Option<SavedArrayKind> {
        None
    }
    /// Read the saved array anchor owning this cell.
    fn spill_owner(&self, _address: CellAddress) -> Option<CellAddress> {
        None
    }
    /// Iterate stored cells within an ordered inclusive rectangle.
    fn stored_range(
        &self,
        first: CellAddress,
        last: CellAddress,
    ) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
        self.cells()
            .skip_while(move |(at, _)| *at < first)
            .take_while(move |(at, _)| *at <= last)
            .filter(move |(at, _)| at.col >= first.col && at.col <= last.col)
    }
}
