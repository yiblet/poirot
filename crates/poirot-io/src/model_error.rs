/// Invalid file-model values that cannot be represented faithfully.
#[derive(Clone, Debug, thiserror::Error)]
pub enum ModelError {
    /// A table header cannot be edited independently of its column and references.
    #[error("cannot edit table header {address} in {table:?}; column renaming is not supported")]
    TableHeaderEdit {
        /// Header coordinate.
        address: crate::CellAddress,
        /// Owning table name.
        table: String,
    },

    /// Worksheet rule targets or settings are invalid.
    #[error("invalid worksheet validation or conditional format")]
    InvalidWorksheetRule,
    /// Invalid table identity or geometry.
    #[error("invalid or conflicting worksheet table {name:?}")]
    InvalidWorksheetTable {
        /// Table display name.
        name: String,
    },
    /// Worksheet filter rectangle or column offsets are invalid.
    #[error("invalid worksheet AutoFilter")]
    InvalidWorksheetAutoFilter,
    /// A worksheet's merge records have an invalid structure or count.
    #[error("invalid worksheet merge records")]
    InvalidMergedRanges,
    /// Invalid scalar input.
    #[error("invalid scalar value")]
    Value(#[from] poirot_functions::scalar::ValueError),
    /// Shared formula has no source spelling.
    #[error("shared formula requires formula source")]
    SharedFormulaRequiresSource,
    /// Formula spelling is empty.
    #[error("formula must not be empty")]
    EmptyFormula,
    /// Font point size is invalid.
    #[error("invalid font size {value}")]
    InvalidFontSize {
        /// Rejected point size.
        value: f64,
    },
    /// Color tint is invalid.
    #[error("invalid tint {value}")]
    InvalidTint {
        /// Rejected tint.
        value: f64,
    },
    /// Indexed palette reference is invalid.
    #[error("invalid indexed color {value}")]
    InvalidIndexedColor {
        /// Rejected palette index.
        value: u8,
    },
    /// Text rotation angle is invalid.
    #[error("invalid rotation {value}")]
    InvalidRotation {
        /// Rejected angle.
        value: i16,
    },
    /// Palette contains more than the supported entries.
    #[error("style context palette exceeds 64 entries")]
    StyleContextLimit,
    /// Coordinates exceed worksheet dimensions.
    #[error("cell coordinates ({row}, {column}) exceed worksheet dimensions")]
    InvalidCellCoordinates {
        /// Zero-based row.
        row: u32,
        /// Zero-based column.
        column: u32,
    },
    /// A1 spelling cannot denote a worksheet cell.
    #[error("invalid A1 cell address {input:?}")]
    InvalidCellAddress {
        /// Rejected source spelling.
        input: String,
    },
    /// Generic integer row cannot fit the coordinate representation.
    #[error("invalid zero-based row coordinate")]
    InvalidZeroBasedRow,
    /// Generic integer column cannot fit the coordinate representation.
    #[error("invalid zero-based column coordinate")]
    InvalidZeroBasedColumn,
    /// Test fixture lacks the requested worksheet.
    #[error("missing fixture worksheet")]
    MissingFixtureSheet,
    /// Explicit row exceeds worksheet dimensions.
    #[error("row {row} exceeds worksheet dimensions")]
    InvalidRow {
        /// Rejected zero-based row.
        row: u32,
    },
    /// Cell inserted into storage cannot be recovered.
    #[error("inserted cell {address} is missing")]
    CellInsertionMissing {
        /// Requested cell coordinate.
        address: crate::CellAddress,
    },
    /// Frozen pane counts or the scrollable pane location are invalid.
    #[error("invalid freeze of {rows} rows and {columns} columns with viewport {top_left}")]
    InvalidFrozenPanes {
        /// Number of requested frozen leading rows.
        rows: u32,
        /// Number of requested frozen leading columns.
        columns: u32,
        /// Requested top-left visible cell.
        top_left: crate::CellAddress,
    },
    /// Row height cannot be represented in points.
    #[error("invalid row height {points} points")]
    InvalidRowHeight {
        /// Requested row height.
        points: f64,
    },
    /// Column span or width falls outside the worksheet format.
    #[error("invalid column width {width} for columns {first} through {last}")]
    InvalidColumnWidth {
        /// Requested zero-based first column.
        first: u32,
        /// Requested zero-based last column.
        last: u32,
        /// Requested width in character-width units.
        width: f64,
    },
    /// Column style ranges overlap or are out of order.
    #[error("column styles must be ordered without overlap")]
    UnorderedColumnStyles,
    /// Column-width ranges overlap or are out of order.
    #[error("column widths must be ordered without overlap")]
    UnorderedColumnWidths,
    /// A merged range is inverted or covers only one cell.
    #[error("invalid merged range {first}:{last}")]
    InvalidMergedRange {
        /// Requested top-left cell.
        first: crate::CellAddress,
        /// Requested bottom-right cell.
        last: crate::CellAddress,
    },
    /// More than one merge covers a cell.
    #[error("merged ranges overlap")]
    OverlappingMergedRanges,
    /// Saved spill rectangle is inverted or lacks its anchor.
    #[error("invalid spill extent {anchor}:{last}")]
    InvalidSpillExtent {
        /// Saved formula anchor.
        anchor: crate::CellAddress,
        /// Inclusive saved rectangle end.
        last: crate::CellAddress,
    },
    /// Saved spill child cannot belong to the specified anchor.
    #[error("invalid spill cache anchor {owner} for {address}")]
    InvalidSpillCacheAnchor {
        /// Saved child coordinate.
        address: crate::CellAddress,
        /// Claimed formula anchor.
        owner: crate::CellAddress,
    },
    /// Saved spill child overlaps authored content.
    #[error("spill cache overlaps authored cell {address}")]
    SpillCacheAuthoredCell {
        /// Conflicting authored coordinate.
        address: crate::CellAddress,
    },
    /// Saved spill child is already owned by another anchor.
    #[error("spill cache ownership conflict at {address}")]
    SpillCacheOwnershipConflict {
        /// Conflicting child coordinate.
        address: crate::CellAddress,
    },
    /// Worksheet name violates the creation contract.
    #[error("invalid worksheet name {name:?}")]
    InvalidWorksheetName {
        /// Rejected source name.
        name: String,
    },
    /// A Poirot workbook sink already contains workbook records.
    #[error("import into an empty workbook")]
    ImportTargetNotEmpty,
    /// A worksheet record arrived before its sheet.
    #[error("worksheet record needs a sheet")]
    ImportSheetMissing,
    /// Worksheet name already exists under the identifier policy.
    #[error("duplicate worksheet name {name:?}")]
    DuplicateWorksheetName {
        /// Conflicting source name.
        name: String,
    },
    /// Worksheet position does not exist.
    #[error("worksheet index {index} is out of bounds")]
    InvalidWorksheetIndex {
        /// Rejected zero-based sheet position.
        index: usize,
    },
}

impl From<std::convert::Infallible> for ModelError {
    fn from(error: std::convert::Infallible) -> Self {
        match error {}
    }
}

#[cfg(test)]
mod tests {
    use super::ModelError;
    use crate::CellAddress;

    #[test]
    fn typed_addresses_support_fallible_generic_model_apis() {
        fn checked<T: TryInto<CellAddress>>(input: T) -> Result<CellAddress, ModelError>
        where
            ModelError: From<T::Error>,
        {
            Ok(input.try_into()?)
        }
        let address = CellAddress::new(1, 2).unwrap();
        assert_eq!(checked(address).unwrap(), address);
        assert_eq!(checked::<&CellAddress>(&address).unwrap(), address);
        assert_eq!(checked("C2").unwrap(), address);
    }
}
