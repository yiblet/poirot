//! Read XLSX and BIFF8 XLS into caller-selected storage, and write fresh XLSX
//! packages from borrowed records. The [`delimited`] module reads and writes
//! single-sheet UTF-8 CSV and TSV. Most applications should use
//! [poirot](https://docs.rs/poirot), which provides these operations with an editable
//! workbook, calculation and scenarios. This crate supplies file records and codecs;
//! it does not calculate formulas.
//!
//! Implement `data::WorkbookSink` to receive owned records from a file into your
//! storage or processing pipeline. The decoder resolves shared formulas and saved
//! array ownership with worksheet-local scratch storage. Supply your sink to
//! `read_workbook_into` or `read_workbook_bytes_into`.
//!
//! Implement `data::WorkbookSource` and its `data::SheetSource` for export. Iterate
//! saved rows and cells in coordinate order, using `data::CellRef` to borrow text,
//! formula source and presentation from your own layout. The encoder can visit
//! the source more than once. Poirot's sparse workbook implements both contracts
//! and accepts import records into an empty workbook.
//!
//! ```rust
//! use poirot_io::{ReadIntoError, ReadOptions, read_workbook_bytes_into};
//! use poirot_io::data::{WorkbookRecord, WorkbookSink};
//! use std::convert::Infallible;
//!
//! struct CountCells(usize);
//!
//! impl WorkbookSink for CountCells {
//!     type Error = Infallible;
//!
//!     fn record(&mut self, record: WorkbookRecord) -> Result<(), Self::Error> {
//!         if matches!(record, WorkbookRecord::Cell { .. } | WorkbookRecord::ArrayCell { .. }) {
//!             self.0 += 1;
//!         }
//!         Ok(())
//!     }
//! }
//!
//! fn count(bytes: &[u8]) -> Result<usize, ReadIntoError<Infallible>> {
//!     let mut count = CountCells(0);
//!     read_workbook_bytes_into(bytes, ReadOptions::default(), &mut count)?;
//!     Ok(count.0)
//! }
//! ```
//!
//! | Task | Entry point |
//! | --- | --- |
//! | Detect and import a file or byte buffer | [`read_workbook`], [`read_workbook_bytes`] |
//! | Configure admission, external relationships and quotas | [`ReadOptions`], [`opc::OpcImportPolicy`], [`ResourceBudget`]; [`read_workbook_with_options`], [`read_workbook_bytes_with_options`] |
//! | Export XLSX to a file or byte buffer | [`write_xlsx`], [`write_xlsx_to_buffer`] |
//! | Exchange single-sheet text | [`delimited`] |
//! | Configure output quotas or inspect an export before execution | [`WriteOptions`], [`plan_xlsx_export`] |
//! | Inspect fidelity and resource failures | [`IoError`], [`ImportDiagnostic`], [`IoQuotaError`] |
//! | Supply file records and presentation | [`data`], [`cell`], [`styles`], [`file_metadata`] |
//!
//! ## Preservation and limits
//!
//! Excel imports retain saved formula values. Workbook metadata reports detected
//! losses. Imported shared formulas become independent complete strings. Import
//! skips separate validation of malformed shared ranges and duplicate masters.
//! Export validates any shared provenance supplied by the caller and writes stored
//! results to a fresh XLSX package without recalculating.
//!
//! XLSX supports exact Excel UTF-16 text, names, date systems, saved cache kinds,
//! fixed array and dynamic spill ownership, sparse rows and ordinary cell presentation.
//! Supported cell styles include number formats, fonts, pattern fills, four-sided
//! borders and common alignment. Blank cells can carry styles. Immutable
//! `VisualStyle` payloads share presentation; `StyleContext`
//! retains default style, theme bytes and the indexed palette. Colors preserve source
//! identity rather than promising resolved RGB values.
//!
//! XLSX retains frozen panes in the primary view, explicit row heights and
//! column widths, row and column default styles, and merged ranges. Sinks receive these as
//! `WorkbookRecord::Layout`. Sources return them from `SheetSource::layout`.
//! Worksheet-level filters are represented by `WorkbookRecord::AutoFilter` and
//! `SheetSource::auto_filter`.
//! Worksheet validation and supported conditional rules use `WorkbookRecord::Rules`
//! and `SheetSource::rules`.
//!
//! Charts, drawings, macros, unsupported conditional formatting, gradient fills, diagonal borders,
//! and unknown formula attributes are not preserved.
//! Layout rendering is outside this crate's scope. BIFF8 XLS import supports
//! sparse records, names, formula tokens and exact strings, but does not recover number
//! formats or visual styles; unsupported formula token families retain saved values
//! and add warnings. BIFF5 and earlier and encrypted workbooks are refused. XLS is
//! input-only. See the
//! [compatibility guide](https://github.com/yiblet/poirot/blob/master/docs/compatibility.md)
//! for the full preservation contract.
//!
//! Input byte quotas default to unlimited. Format validation still applies. All
//! writers default to 32 MiB of output. XLSX also defaults to 32 MiB per expanded
//! ZIP entry, 128 MiB total expanded bytes and 10,000 entries. The XLSX source-payload
//! quota defaults to unlimited. Serialization completes before opening an output
//! file. A filesystem error can still leave a partial file.
//!
//! Poirot decodes XLSX worksheet records directly from their package parts and
//! reads BIFF8 XLS. See the package's `LICENSES` directory for upstream notices
//! and provenance.

mod column_style;
mod column_width;
mod conditional_format;
mod conditional_rule;
mod data_validation;
mod differential_fill;
mod frozen_pane_state;
mod frozen_panes;
mod merged_range;
mod rectangles;
mod row_height;
mod validation_error_style;
mod validation_kind;
mod validation_operator;
mod worksheet_layout;
mod worksheet_range;
mod worksheet_rules;

pub mod delimited;

mod allocation_error;
mod biff_representation_error;
mod biff_resource;
mod biff_structure_error;
mod export_limit_error;
mod identifier_error;
mod io_error;
mod io_operation;
mod io_quota_error;
mod io_resource;
mod model_error;
mod numeric_fidelity_error;
mod opc_error;
mod spreadsheet_string;
mod style_decode_error;
mod workbook_feature_error;
mod workbook_read_error;
mod xml_character;
mod xml_codec_error;
mod xml_epilog;

mod saved_array_kind;
/// Formula kind retained for saved array ranges.
pub use saved_array_kind::SavedArrayKind;

mod ooxml;
/// XLSX package identity, relationship, and external-link policy validation.
pub mod opc;

mod contract;
mod decoded_cells;
mod decoded_sheet;
mod export_execution;
mod export_plan;
mod import_conversion;
mod numeric_representation;
mod read_into_error;
mod validated_sheet;
mod xls;

// XLS admission limits and structural/resource diagnostics.
pub use xls::{PreflightError, ResourceBudget};
// Import errors and read/write options.
pub use contract::{ReadOptions, WriteOptions};
// XLSX serialization to a complete byte buffer before file publication.
pub use export_execution::{
    write_xlsx, write_xlsx_to_buffer, write_xlsx_to_buffer_with_options, write_xlsx_with_options,
};
// Checked immutable XLSX export plans and selected feature/cache contracts.
pub use export_plan::{
    ExportFeatures, ExportFormat, ExportPlan, TypedCachePolicy, plan_xlsx_export,
};
// Signature-aware file and byte import with retained fidelity diagnostics.
pub use import_conversion::{
    read_workbook, read_workbook_bytes, read_workbook_bytes_into, read_workbook_bytes_with_options,
    read_workbook_into, read_workbook_with_options,
};

/// Checked worksheet addresses and Excel dimensions.
pub mod address;
mod calculated_column_formula;
/// File cell records and formula normalization.
pub mod cell;
mod cell_style_origin;
/// File provenance and import diagnostics.
pub mod file_metadata;
/// Checked workbook identifier comparison.
pub mod identifiers;
/// Exact binary64 identities for transport and diagnostics.
pub mod numeric_bits;
/// File numeric fidelity policies.
pub mod numeric_fidelity;
mod rows_records;
/// Stored presentation records.
pub mod styles;
mod table_auto_filter;
mod table_column;
mod table_custom_filter;
mod table_custom_filters;
mod table_filter_column;
mod table_filter_operator;
mod table_filter_values;
mod table_style_info;
mod totals_row_formula;
mod totals_row_function;
/// Lossless saved scalar serialization.
pub mod value_wire;
mod workbook_records;
mod worksheet_auto_filter;
mod worksheet_records;
mod worksheet_table;
pub use address::{CellAddress, MAX_COLUMNS, MAX_ROWS};
pub use calculated_column_formula::CalculatedColumnFormula;
pub use cell::{Cell, CellStyle, SharedFormula, SharedFormulaId};
pub use cell_style_origin::CellStyleOrigin;
pub use file_metadata::{FileFormat, FileMetadata, ImportDiagnostic, ImportDiagnosticKind};
pub use numeric_bits::{IeeeNumberBits, IeeeNumberClass};
pub use numeric_fidelity::{
    FiniteNumericRepresentationPolicy, NumericFidelityReason, NumericFileFormat, NumericLocation,
};
pub use poirot_functions::scalar::{
    CellError, CellValue, DateSystem, ExcelText, TextRef, TextUnits, TextUnitsError,
};
pub use rows_records::RowVisibility;
pub use styles::{
    Alignment, BorderLine, BorderSide, Borders, ColorSource, FontFamily, FontScheme, FontSize,
    FontStyle, HorizontalAlignment, IndexedColor, PatternFill, PatternType, ReadingOrder,
    RotationDegrees, StyleColor, StyleContext, TextRotation, ThemeColor, Tint, Underline,
    VerticalAlignment, VisualStyle,
};
pub use table_auto_filter::TableAutoFilter;
pub use table_column::TableColumn;
pub use table_custom_filter::TableCustomFilter;
pub use table_custom_filters::TableCustomFilters;
pub use table_filter_column::TableFilterColumn;
pub use table_filter_operator::TableFilterOperator;
pub use table_filter_values::TableFilterValues;
pub use table_style_info::TableStyleInfo;
pub use totals_row_formula::TotalsRowFormula;
pub use totals_row_function::TotalsRowFunction;
pub use workbook_records::NamedRange;
pub use worksheet_auto_filter::WorksheetAutoFilter;
pub use worksheet_records::{SheetPresentation, SheetVisibility};
pub use worksheet_table::WorksheetTable;

pub use column_style::ColumnStyle;
pub use column_width::ColumnWidth;
pub use conditional_format::ConditionalFormat;
pub use conditional_rule::ConditionalRule;
pub use data_validation::DataValidation;
pub use differential_fill::DifferentialFill;
pub use frozen_pane_state::FrozenPaneState;
pub use frozen_panes::FrozenPanes;
pub use merged_range::MergedRange;
pub use row_height::RowHeight;
pub use validation_error_style::ValidationErrorStyle;
pub use validation_kind::ValidationKind;
pub use validation_operator::ValidationOperator;
pub use worksheet_layout::WorksheetLayout;
pub use worksheet_range::WorksheetRange;
pub use worksheet_rules::WorksheetRules;

/// Borrowed export and direct streaming import contracts.
pub mod data;

#[cfg(test)]
mod test_support;

pub use allocation_error::AllocationError;
pub use biff_representation_error::BiffRepresentationError;
pub use biff_resource::BiffResource;
pub use biff_structure_error::BiffStructureError;
pub use export_limit_error::ExportLimitError;
pub use io_error::IoError;
pub use io_operation::IoOperation;
pub use io_quota_error::IoQuotaError;
pub use io_resource::IoResource;
pub use model_error::ModelError;
pub use numeric_fidelity_error::NumericFidelityError;
pub use read_into_error::ReadIntoError;
pub use saved_array_kind::SavedArrayKind as ArrayFormulaKind;
pub use style_decode_error::StyleDecodeError;
pub use workbook_feature_error::WorkbookFeatureError;
pub use workbook_read_error::WorkbookReadError;
pub use xml_codec_error::XmlCodecError;
