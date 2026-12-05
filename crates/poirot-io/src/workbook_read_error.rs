/// Typed conditions reported by WorkbookRead operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkbookReadError {
    /// A frozen split must count whole rows or columns.
    #[error("invalid frozen pane count {value:?} for {attribute}")]
    InvalidFrozenPaneCount {
        /// SpreadsheetML split attribute.
        attribute: &'static str,
        /// Rejected numeric spelling.
        value: String,
    },
    /// A required SpreadsheetML part has an unexpected root.
    #[error("invalid SpreadsheetML root element")]
    InvalidSpreadsheetRoot,
    /// A SpreadsheetML worksheet has no sheetData element.
    #[error("worksheet is missing its sheetData element")]
    MissingWorksheetData,
    /// Shared formula has no worksheet-local group index.
    #[error("shared formula is missing its group index")]
    MissingSharedFormulaIndex,
    /// Shared formula has no master.
    #[error("shared formula has no master")]
    SharedFormulaHasNoMaster,
    /// Multiple master cells declare the same worksheet-local shared formula group.
    #[error("shared formula group {index} has multiple masters")]
    DuplicateSharedFormulaMaster {
        /// Shared formula group index from the worksheet.
        index: u32,
    },
    /// Missing shared follower.
    #[error("missing shared follower")]
    MissingSharedFollower,
    /// Overlapping array formula cache ranges.
    #[error("overlapping array formula cache ranges")]
    OverlappingArrayFormulaCacheRanges,
    /// Zero row index.
    #[error("zero row index")]
    ZeroRowIndex,
    /// A saved array references invalid cell metadata.
    #[error("invalid saved array cell metadata reference or properties")]
    InvalidArrayCellMetadata,
    /// Invalid array formula cache range.
    #[error("invalid array formula cache range")]
    InvalidArrayFormulaCacheRange,
    /// Array cache has no formula anchor.
    #[error("array cache has no formula anchor")]
    ArrayCacheHasNoFormulaAnchor,
    /// Array cache overlaps an authored formula.
    #[error("array cache overlaps an authored formula")]
    ArrayCacheOverlapsAnAuthoredFormula,
    /// Shared string index out of range.
    #[error("shared string index out of range")]
    SharedStringIndexOutOfRange,
    /// Boolean cell value is outside the SpreadsheetML lexical forms.
    #[error("invalid SpreadsheetML Boolean {input:?}")]
    InvalidCellBoolean {
        /// Original value text.
        input: String,
    },
    /// Cell declares an unrecognized SpreadsheetML type.
    #[error("unknown SpreadsheetML cell type {kind:?}")]
    UnknownCellType {
        /// Original cell type spelling.
        kind: String,
    },
    /// Workbook date-system attribute is not a valid XML Boolean.
    #[error("invalid workbook date1904 value {input:?}")]
    InvalidDateSystem {
        /// Original attribute value.
        input: String,
    },
    /// Cell style index out of range.
    #[error("cell style index out of range")]
    CellStyleIndexOutOfRange,
    /// Invalid worksheet visibility.
    #[error("invalid worksheet visibility")]
    InvalidWorksheetVisibility,
    /// Defined name without name.
    #[error("defined name without name")]
    DefinedNameWithoutName,
    /// The defined name's SpreadsheetML escapes decode to invalid UTF-16.
    #[error("invalid SpreadsheetML escape encoding for defined name {name:?}")]
    InvalidDefinedNameEncoding {
        /// Original name attribute after XML normalization.
        name: String,
    },
    /// Unregistered export style.
    #[error("unregistered export style")]
    UnregisteredExportStyle,
}
