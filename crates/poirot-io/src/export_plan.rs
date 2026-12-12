//! Immutable source inspection and borrowed XLSX export plans.
use crate::TextRef;
use crate::data::{CellValueRef, SheetSource, WorkbookSource};
use crate::ooxml::{WorkbookTables, charge_filter_columns, charge_table, write_xlsx};
use crate::xml_character::first_forbidden;
use crate::{IoError, WorkbookFeatureError, WriteOptions};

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
/// Source bytes count UTF-8 scalar text, two bytes per raw UTF-16 unit, eight
/// bytes per other scalar and 24 bytes per written row. Layout adds eight bytes
/// per row height, 16 per column-width span or merge, and 17 for frozen panes.
/// Execution checks the exact ZIP expansion and output sizes separately.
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
    /// Return the number of rows to encode, including rows implied by cells or heights.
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
        write_xlsx(self.workbook, self.options)
    }
}
/// Validate source features and resource claims before XLSX serialization.
pub fn plan_xlsx_export<W: WorkbookSource>(
    workbook: &W,
    options: WriteOptions,
) -> Result<ExportPlan<'_, W>, IoError> {
    let sheet_count = workbook.sheets().len();
    if sheet_count == 0 {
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
    if let Some(context) = workbook.style_context() {
        charge(context.retained_bytes().ok_or(IoError::Limit(
            crate::ExportLimitError::StyleContextSizeOverflow,
        ))?)?;
    }
    let mut table_identities = WorkbookTables::default();
    for sheet in workbook.sheets() {
        if let Some(rules) = sheet.rules() {
            rules.validate()?;
            for format in &rules.conditional_formats {
                charge(std::mem::size_of::<crate::ConditionalFormat>())?;
                charge(
                    format
                        .ranges
                        .len()
                        .checked_mul(std::mem::size_of::<crate::WorksheetRange>())
                        .ok_or(IoError::Limit(
                            crate::ExportLimitError::ExportSourceSizeOverflow,
                        ))?,
                )?;
                for rule in &format.rules {
                    charge(std::mem::size_of::<crate::ConditionalRule>())?;
                    charge(rule.formula.len())?;
                    crate::ooxml::formula::stored_formula(&rule.formula)?;
                }
            }
            for rule in &rules.validations {
                charge(std::mem::size_of::<crate::DataValidation>())?;
                charge(
                    rule.ranges
                        .len()
                        .checked_mul(std::mem::size_of::<crate::WorksheetRange>())
                        .ok_or(IoError::Limit(
                            crate::ExportLimitError::ExportSourceSizeOverflow,
                        ))?,
                )?;
                for text in [
                    &rule.prompt_title,
                    &rule.prompt,
                    &rule.error_title,
                    &rule.error,
                    &rule.formula1,
                    &rule.formula2,
                ]
                .into_iter()
                .flatten()
                {
                    charge(text.len())?;
                }
                for formula in [&rule.formula1, &rule.formula2].into_iter().flatten() {
                    crate::ooxml::formula::stored_formula(formula)?;
                }
            }
        }
        if let Some(filter) = sheet.auto_filter() {
            charge(std::mem::size_of::<crate::WorksheetAutoFilter>())?;
            charge_filter_columns(&filter.columns, &mut charge)?;
            filter.validate()?;
        }
        let tables = sheet.tables();
        for (index, table) in tables.iter().enumerate() {
            table_identities.register_source(table, tables.iter().take(index))?;
            charge_table(table, &mut charge)?;
        }
        let mut sheet_text_bytes = 0u64;
        charge(sheet.name().len())?;
        if let Some(layout) = sheet.layout() {
            layout.validate()?;
            if layout.frozen_panes.is_some() {
                charge(17)?;
            }
            for _ in &layout.column_widths {
                charge(16)?;
            }
            for _ in &layout.merged_ranges {
                charge(16)?;
            }
            for style in layout
                .row_styles
                .values()
                .chain(layout.column_styles.iter().map(|span| &span.style))
            {
                charge(std::mem::size_of::<crate::CellStyle>())?;
                charge(
                    style
                        .text_bytes()
                        .ok_or(IoError::Limit(crate::ExportLimitError::StyleSizeOverflow))?,
                )?;
            }
            for origin in layout.cell_style_origins.values() {
                charge(
                    std::mem::size_of::<crate::CellAddress>()
                        + std::mem::size_of::<crate::CellStyleOrigin>(),
                )?;
                if let crate::CellStyleOrigin::Inherited(style) = origin {
                    charge(
                        style
                            .text_bytes()
                            .ok_or(IoError::Limit(crate::ExportLimitError::StyleSizeOverflow))?,
                    )?;
                }
            }
        }
        let mut rows = crate::data::explicit_rows(sheet).peekable();
        let mut last_row = None;
        let mut count_row = |row| {
            crate::CellAddress::new(row, 0)?;
            row_count = row_count.checked_add(1).ok_or(IoError::Limit(
                crate::ExportLimitError::ExportRowCountOverflow,
            ))?;
            Ok::<(), IoError>(())
        };
        for (address, cell) in sheet.cells() {
            while let Some((row, _, height)) = rows.next_if(|(row, _, _)| *row <= address.row) {
                count_row(row)?;
                charge(24 + 8 * usize::from(height.is_some()))?;
                last_row = Some(row);
            }
            if last_row != Some(address.row) {
                count_row(address.row)?;
                charge(24)?;
                last_row = Some(address.row);
            }
            address.validate()?;
            cell_count = cell_count.checked_add(1).ok_or(IoError::Limit(
                crate::ExportLimitError::ExportCellCountOverflow,
            ))?;
            if let CellValueRef::Text(text) = cell.value {
                let storage_bytes = match text {
                    TextRef::Utf8(text) => text.len(),
                    TextRef::Utf16(units) => units.len().checked_mul(2).ok_or(IoError::Limit(
                        crate::ExportLimitError::Utf16SourceSizeOverflow,
                    ))?,
                };
                charge(storage_bytes)?;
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
            } else {
                charge(8)?;
            }
            if let Some(formula) = cell.formula {
                charge(formula.len())?;
                if let Some(character) = first_forbidden(formula) {
                    return Err(IoError::Unsupported(
                        WorkbookFeatureError::InvalidCellFormulaXmlCharacter {
                            sheet: sheet.name().into(),
                            address,
                            character,
                        },
                    ));
                }
                crate::cell::formula_text(formula.trim_start_matches('='))?;
            }
            if let Some(style) = cell.style {
                charge(
                    style
                        .text_bytes()
                        .ok_or(IoError::Limit(crate::ExportLimitError::StyleSizeOverflow))?,
                )?;
            }
            crate::numeric_representation::check(sheet.name(), address, cell)?;
        }
        for (row, _, height) in rows {
            count_row(row)?;
            charge(24 + 8 * usize::from(height.is_some()))?;
        }
    }
    for name in workbook.named_ranges() {
        if let Some(index) = name.sheet_scope
            && index >= sheet_count
        {
            return Err(crate::ModelError::InvalidWorksheetIndex { index }.into());
        }
        if name.name.eq_ignore_ascii_case("_xlnm._FilterDatabase") {
            return Err(IoError::Unsupported(
                crate::WorkbookFeatureError::ReservedWorksheetFilterName,
            ));
        }
        charge(name.name.len())?;
        charge(name.formula.len())?;
        table_identities.validate_defined_name(name)?;
        if let Some(character) = first_forbidden(&name.name) {
            return Err(IoError::Unsupported(
                WorkbookFeatureError::InvalidDefinedNameCaptionXmlCharacter {
                    name: name.name.clone(),
                    character,
                },
            ));
        }
        if let Some(character) = first_forbidden(&name.formula) {
            return Err(IoError::Unsupported(
                WorkbookFeatureError::InvalidDefinedNameFormulaXmlCharacter {
                    name: name.name.clone(),
                    character,
                },
            ));
        }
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
        sheet
            .layout
            .get_or_insert_with(Default::default)
            .merged_ranges
            .push(crate::MergedRange::new("B2".parse().unwrap(), "C2".parse().unwrap()).unwrap());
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
        sheet
            .layout
            .get_or_insert_with(Default::default)
            .merged_ranges
            .push(crate::MergedRange::new("C2".parse().unwrap(), "D2".parse().unwrap()).unwrap());
        assert!(matches!(
            plan_xlsx_export(&source, WriteOptions::default()),
            Err(IoError::Model(crate::ModelError::OverlappingMergedRanges))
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
