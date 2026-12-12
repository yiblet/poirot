use crate::{
    Cell, CellAddress, DateSystem, FileMetadata, NamedRange, RowVisibility, SavedArrayKind,
    SheetPresentation, StyleContext, WorksheetAutoFilter, WorksheetLayout, WorksheetTable,
};

/// An owned workbook record delivered by an import codec.
///
/// A workbook header precedes defined names and sheets. Each sheet record starts
/// a new sheet. A layout record, when present, precedes rows, cells and saved arrays. Array
/// anchors are ordinary cell records and precede their extents and cached children.
/// File metadata is delivered after the last sheet.
#[derive(Debug)]
pub enum WorkbookRecord {
    /// Workbook options shared across sheets.
    Workbook {
        /// Calendar for saved date serials.
        date_system: DateSystem,
        /// Workbook theme, indexed colors and default cell style.
        styles: StyleContext,
    },
    /// A global or sheet-local defined name.
    DefinedName(NamedRange),
    /// Beginning of a sheet.
    Sheet {
        /// Name in source spelling.
        name: String,
        /// Persisted appearance and visibility.
        presentation: SheetPresentation,
    },
    /// Nonempty sparse layout belonging to the current sheet.
    Layout(WorksheetLayout),
    /// Worksheet input validation and conditional-format rules.
    Rules(crate::WorksheetRules),
    /// Worksheet-level filter settings, delivered before rows and cells.
    AutoFilter(WorksheetAutoFilter),
    /// A worksheet table definition, delivered before rows and cells.
    Table(WorksheetTable),
    /// Presence and visibility of an explicit row.
    Row {
        /// Zero-based row index.
        index: u32,
        /// Saved row visibility flags.
        visibility: RowVisibility,
    },
    /// A literal or formula cell, including a styled blank.
    Cell {
        /// Zero-based worksheet coordinate.
        address: CellAddress,
        /// Cell data and presentation.
        cell: Cell,
    },
    /// Declared saved array geometry.
    Array {
        /// Formula cell at the top left.
        anchor: CellAddress,
        /// Inclusive bottom-right coordinate, including holes.
        last: CellAddress,
        /// The file's fixed or dynamic array semantics.
        kind: SavedArrayKind,
    },
    /// A stored result derived from a saved array anchor.
    ArrayCell {
        /// Zero-based worksheet coordinate.
        address: CellAddress,
        /// Formula cell owning the result.
        anchor: CellAddress,
        /// Saved value and cell presentation.
        cell: Cell,
    },
    /// Source format and import diagnostics.
    FileMetadata(FileMetadata),
}
