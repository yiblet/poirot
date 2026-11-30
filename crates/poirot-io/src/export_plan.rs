//! Immutable source inspection and borrowed XLSX export plans.
use crate::CellValue;
use crate::data::{SheetSource, WorkbookSource};
use crate::export_execution::serialize_xlsx;
use crate::{IoError, WriteOptions};

/// Container produced by the XLSX export adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// OOXML spreadsheet package export.
    Xlsx,
}
/// How export treats saved formula results. `Preserve` writes their existing types
/// and values without recalculation or validation of their freshness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedCachePolicy {
    /// Preserve saved formula result types rather than recalculating them.
    Preserve,
}
/// Summary of source features covered by the XLSX exporter's modeled representation.
/// It reports the supported export surface without claiming preservation of opaque workbook content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportFeatures {
    /// Whether the source contains formula cells.
    pub formulas: bool,
    /// Whether saved formula results require typed cache encoding.
    pub typed_caches: bool,
    /// Whether the source contains defined names.
    pub names: bool,
    /// Whether source cells contain custom number formats.
    pub number_formats: bool,
    /// Whether ordinary typed cell visuals and workbook color context are serialized.
    pub visual_styles: bool,
}
/// Pure inspection of an immutable source. Its borrow prevents stale snapshots.
/// Source bytes count UTF-8 payloads for scalar text and two bytes per unit for raw UTF16 text, eight bytes per scalar and 24 bytes per
/// present row (a bounded row-record charge), not XML size or
/// peak memory. Exact ZIP expansion/output budgets are checked during execution.
///
/// ```rust
/// use poirot_io::{IoError, WriteOptions, plan_xlsx_export};
/// use poirot_io::data::WorkbookSource;
///
/// fn export<W: WorkbookSource>(book: &W) -> Result<Vec<u8>, IoError> {
///     let plan = plan_xlsx_export(book, WriteOptions::default())?;
///     // Planning borrows the original source, preventing stale snapshots.
///     assert!(std::ptr::eq(plan.source(), book));
///     plan.execute()
/// }
/// ```
#[derive(Debug)]
pub struct ExportPlan<'a, W: WorkbookSource> {
    workbook: &'a W,
    options: WriteOptions,
    source_bytes: u64,
    cell_count: usize,
    row_count: usize,
}
impl<'a, W: WorkbookSource> ExportPlan<'a, W> {
    /// Return output resource settings captured during planning.
    pub fn options(&self) -> WriteOptions {
        self.options
    }
    /// Borrow the immutable workbook validated by this plan.
    pub fn source(&self) -> &'a W {
        self.workbook
    }
    /// Return the planned source-size accounting.
    pub fn source_bytes(&self) -> u64 {
        self.source_bytes
    }
    /// Return the number of stored source cells to encode.
    pub fn cell_count(&self) -> usize {
        self.cell_count
    }
    /// Return the number of explicit source rows to encode.
    pub fn row_count(&self) -> usize {
        self.row_count
    }
    /// Return the selected file representation.
    pub fn format(&self) -> ExportFormat {
        ExportFormat::Xlsx
    }
    /// Return the numeric fidelity contract checked during planning.
    pub fn numeric_representation_policy(&self) -> crate::FiniteNumericRepresentationPolicy {
        crate::numeric_representation::POLICY
    }
    /// Return how saved formula values will be encoded.
    pub fn typed_cache_policy(&self) -> TypedCachePolicy {
        TypedCachePolicy::Preserve
    }
    /// Inspect supported source features selected for export.
    pub fn features(&self) -> ExportFeatures {
        ExportFeatures {
            formulas: true,
            typed_caches: true,
            names: true,
            number_formats: true,
            visual_styles: true,
        }
    }
    /// Serialize the validated source without mutating or recalculating it.
    pub fn execute(&self) -> Result<Vec<u8>, IoError> {
        serialize_xlsx(self.workbook, self.options)
    }
}
/// Charge each filter control and any owned value-list storage.
fn charge_filter_columns(
    columns: &[crate::TableFilterColumn],
    charge: &mut impl FnMut(usize) -> Result<(), IoError>,
) -> Result<(), IoError> {
    for column in columns {
        charge(std::mem::size_of::<crate::TableFilterColumn>())?;
        if let Some(criteria) = &column.filters {
            for value in &criteria.values {
                charge(std::mem::size_of::<String>())?;
                charge(value.len())?;
            }
        }
    }
    Ok(())
}

/// Validate source features and resource claims before XLSX serialization.
pub fn plan_xlsx_export<W: WorkbookSource>(
    workbook: &W,
    options: WriteOptions,
) -> Result<ExportPlan<'_, W>, IoError> {
    if workbook.sheets().is_empty() {
        return Err(IoError::Unsupported(
            crate::WorkbookFeatureError::MissingWorksheets,
        ));
    }
    crate::ooxml::validate_spills(workbook)?;
    let mut source_bytes = 0u64;
    let mut cell_count = 0usize;
    let mut row_count = 0usize;
    let mut charge = |bytes: usize| -> Result<(), IoError> {
        source_bytes = source_bytes
            .checked_add(bytes as u64)
            .ok_or(IoError::Limit(
                crate::ExportLimitError::ExportSourceSizeOverflow,
            ))?;
        if source_bytes > options.max_source_bytes {
            return Err(IoError::Limit(crate::ExportLimitError::SourceBytes {
                requested: source_bytes,
                limit: options.max_source_bytes,
            }));
        }
        Ok(())
    };
    charge(
        workbook
            .style_context()
            .retained_bytes()
            .ok_or(IoError::Limit(
                crate::ExportLimitError::StyleContextSizeOverflow,
            ))?,
    )?;
    let mut previous_tables = Vec::new();
    for sheet in workbook.sheets() {
        let merges = sheet.merged_ranges();
        charge(std::mem::size_of_val(merges))?;
        crate::MergedRange::validate_all(merges)?;
        if let Some(filter) = sheet.auto_filter() {
            charge(std::mem::size_of::<crate::WorksheetAutoFilter>())?;
            charge_filter_columns(&filter.columns, &mut charge)?;
            filter.validate()?;
        }
        let mut previous_in_sheet = Vec::new();
        for table in sheet.tables() {
            table.validate(
                previous_tables.iter().copied(),
                previous_in_sheet.iter().copied(),
            )?;
            previous_tables.push(table);
            previous_in_sheet.push(table);
            if let Some(name) = &table.name {
                charge(name.len())?;
            }
            charge(table.display_name.len())?;
            charge(std::mem::size_of::<crate::WorksheetTable>())?;
            for column in &table.columns {
                charge(column.name.len())?;
                charge(std::mem::size_of::<crate::TableColumn>())?;
                if let Some(formula) = &column.calculated_formula {
                    charge(formula.text.len())?;
                }
                if let Some(label) = &column.totals_label {
                    charge(label.len())?;
                }
                if let Some(formula) = &column.totals_formula {
                    charge(formula.text.len())?;
                }
            }
            if let Some(name) = table.style.as_ref().and_then(|style| style.name.as_deref()) {
                charge(name.len())?;
            }
            if let Some(filter) = &table.auto_filter {
                charge_filter_columns(&filter.columns, &mut charge)?;
            }
        }
        let mut sheet_text_bytes = 0u64;
        charge(sheet.name().len())?;
        for row in sheet.row_indices() {
            crate::CellAddress::new(row, 0)?;
            row_count = row_count.checked_add(1).ok_or(IoError::Limit(
                crate::ExportLimitError::ExportRowCountOverflow,
            ))?;
            charge(24)?;
        }
        for (address, cell) in sheet.cells() {
            address.validate()?;
            cell_count = cell_count.checked_add(1).ok_or(IoError::Limit(
                crate::ExportLimitError::ExportCellCountOverflow,
            ))?;
            charge(match &cell.value {
                CellValue::Text(s) => s.len(),
                CellValue::TextUtf16(s) => {
                    s.units().len().checked_mul(2).ok_or({
                        IoError::Limit(crate::ExportLimitError::Utf16SourceSizeOverflow)
                    })?
                }
                _ => 8,
            })?;
            if cell.value.text_ref().is_some() {
                let storage_bytes = match &cell.value {
                    CellValue::Text(s) => s.len(),
                    CellValue::TextUtf16(s) => s.units().len().checked_mul(2).ok_or({
                        IoError::Limit(crate::ExportLimitError::Utf16SourceSizeOverflow)
                    })?,
                    _ => {
                        return Err(IoError::Unsupported(
                            crate::WorkbookFeatureError::InvalidTextRepresentation,
                        ));
                    }
                };
                sheet_text_bytes = sheet_text_bytes.checked_add(storage_bytes as u64).ok_or({
                    IoError::Limit(crate::ExportLimitError::ExportWorksheetPayloadOverflow)
                })?;
                if sheet_text_bytes > options.max_zip_entry_bytes {
                    return Err(IoError::Limit(
                        crate::ExportLimitError::WorksheetTextBytes {
                            sheet: sheet.name().into(),
                            requested: sheet_text_bytes,
                            limit: options.max_zip_entry_bytes,
                        },
                    ));
                }
            }
            if let Some(formula) = &cell.formula {
                charge(formula.len())?;
            }
            charge(
                cell.style
                    .text_bytes()
                    .ok_or(IoError::Limit(crate::ExportLimitError::StyleSizeOverflow))?,
            )?;
            crate::numeric_representation::check(sheet.name(), *address, cell)?;
        }
    }
    for name in workbook.named_ranges() {
        if name.name.eq_ignore_ascii_case("_xlnm._FilterDatabase") {
            return Err(IoError::Unsupported(
                crate::WorkbookFeatureError::ReservedWorksheetFilterName,
            ));
        }
        charge(name.name.len())?;
        charge(name.formula.len())?;
    }
    Ok(ExportPlan {
        workbook,
        options,
        source_bytes,
        cell_count,
        row_count,
    })
}

#[cfg(test)]
mod custom_source_tests {
    use super::*;
    use crate::data::WorkbookSink;
    use crate::test_support::Workbook;
    use std::io::Read;

    #[test]
    fn custom_source_rows_outside_excel_grid_are_rejected_before_encoding() {
        for row in [crate::MAX_ROWS, u32::MAX] {
            let mut source = Workbook::new();
            source.add_sheet("Data").unwrap().rows.insert(row);
            assert!(
                matches!(
                    plan_xlsx_export(&source, WriteOptions::default()),
                    Err(IoError::Model(_))
                ),
                "row={row}"
            );
            assert!(
                matches!(crate::write_xlsx_to_buffer(&source), Err(IoError::Model(_))),
                "row={row}"
            );
        }
    }

    #[test]
    fn custom_source_merge_geometry_obeys_plan_validation_and_source_limits() {
        let mut source = Workbook::new();
        let sheet = source.add_sheet("Data").unwrap();
        sheet.merged_ranges.push(crate::MergedRange {
            first: "B2".parse().unwrap(),
            last: "C2".parse().unwrap(),
        });
        let baseline = plan_xlsx_export(&source, WriteOptions::default()).unwrap();
        let options = WriteOptions {
            max_source_bytes: baseline.source_bytes() - 1,
            ..Default::default()
        };
        assert!(matches!(
            plan_xlsx_export(&source, options),
            Err(IoError::Limit(crate::ExportLimitError::SourceBytes { .. }))
        ));

        let sheet = source.sheet_mut(0).unwrap();
        sheet.merged_ranges.push(crate::MergedRange {
            first: "C2".parse().unwrap(),
            last: "D2".parse().unwrap(),
        });
        assert!(matches!(
            plan_xlsx_export(&source, WriteOptions::default()),
            Err(IoError::Model(crate::ModelError::InvalidMergedRanges))
        ));
    }

    #[test]
    fn custom_source_last_excel_row_remains_a_sparse_explicit_record() {
        let mut source = Workbook::new();
        source
            .add_sheet("Data")
            .unwrap()
            .rows
            .insert(crate::MAX_ROWS - 1);
        let plan = plan_xlsx_export(&source, WriteOptions::default()).unwrap();
        assert_eq!(plan.row_count(), 1);
        assert_eq!(plan.cell_count(), 0);
        let bytes = plan.execute().unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut worksheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut worksheet)
            .unwrap();
        // Excel's final row has one-based number1048576; source coordinates are zero-based.
        assert!(worksheet.contains("<row r=\"1048576\">"));
        assert_eq!(source.sheet_mut(0).unwrap().rows.len(), 1);
    }
}
