/// Typed conditions reported by WorkbookFeature operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkbookFeatureError {
    /// Input is neither an XLSX ZIP nor an XLS compound file.
    #[error("input is neither an XLSX ZIP nor an XLS compound file")]
    UnsupportedFileSignature,
    /// Cannot export workbook without worksheets.
    #[error("cannot export workbook without worksheets")]
    MissingWorksheets,
    /// The worksheet filter database name is reserved for generated Excel metadata.
    #[error("_xlnm._FilterDatabase is reserved for worksheet AutoFilter metadata")]
    ReservedWorksheetFilterName,
    /// Cannot export workbook without a visible worksheet.
    #[error("cannot export workbook without a visible worksheet")]
    MissingVisibleWorksheet,
    /// Spill formula export size overflow.
    #[error("spill formula export size overflow")]
    SpillFormulaExportSizeOverflow,
    /// Invalid spill cache anchor geometry.
    #[error("invalid spill cache anchor geometry")]
    InvalidSpillCacheAnchorGeometry,
    /// Spill child lies outside declared extent.
    #[error("spill child lies outside declared extent")]
    SpillChildLiesOutsideDeclaredExtent,
    /// ISO date has no exact typed model representation.
    #[error("ISO date has no exact typed model representation")]
    IsoDate,
    /// Nonfinite formula cache.
    #[error("nonfinite formula cache")]
    NonfiniteFormulaCache,
    /// Row index overflow.
    #[error("row index overflow")]
    RowIndexOverflow,
    /// Style string contains invalid XML character.
    #[error("style string contains invalid XML character")]
    StyleStringContainsInvalidXmlCharacter,
    /// A table display name and a defined name must be unique across the XLSX workbook.
    #[error(
        "table display name {table:?} conflicts with defined name {name:?} (sheet scope {sheet_scope:?})"
    )]
    TableDisplayNameConflictsWithDefinedName {
        /// Table display name.
        table: String,
        /// Conflicting defined-name caption.
        name: String,
        /// Zero-based sheet scope when the defined name is local.
        sheet_scope: Option<usize>,
    },
    /// A cell formula has a character forbidden in XML text.
    #[error("formula at {sheet}!{address} contains invalid XML character {character:?}")]
    InvalidCellFormulaXmlCharacter {
        /// Worksheet containing the formula.
        sheet: String,
        /// Formula cell coordinate.
        address: crate::CellAddress,
        /// First character forbidden by XML.
        character: char,
    },
    /// A defined-name caption has a character forbidden in XML attributes.
    #[error("defined name {name:?} contains invalid XML character {character:?}")]
    InvalidDefinedNameCaptionXmlCharacter {
        /// Defined-name caption.
        name: String,
        /// First character forbidden by XML.
        character: char,
    },
    /// A defined-name formula has a character forbidden in XML text.
    #[error("formula for defined name {name:?} contains invalid XML character {character:?}")]
    InvalidDefinedNameFormulaXmlCharacter {
        /// Defined-name caption.
        name: String,
        /// First character forbidden by XML.
        character: char,
    },
    /// Source package repeats an entry identity.
    #[error("duplicate ZIP entry {name:?}")]
    DuplicateZipEntry {
        /// Conflicting entry path.
        name: String,
    },
    /// Spill cache would overwrite authored content.
    #[error("spill cache rectangle contains authored content at {sheet}!{address}")]
    AuthoredSpillContent {
        /// Worksheet name.
        sheet: String,
        /// Authored cell coordinate.
        address: crate::CellAddress,
    },
}
