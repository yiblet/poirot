//! Resolve XLSX parts and deliver each worksheet's decoded records to the sink.

use super::dynamic::read_metadata;
use super::metadata::read_workbook_metadata;
use super::package::ImportPackage;
use super::styles::read_styles;
use super::table_import::read_sheet_tables;
use super::text::shared_strings;
use super::worksheet::decode_worksheet;
use crate::data::{WorkbookRecord, WorkbookSink};
use crate::decoded_cells::{fidelity_warnings, identifier_warnings};
use crate::validated_sheet::ValidatedSheet;
use crate::{FileFormat, FileMetadata, IoError, ReadIntoError, ReadOptions};

/// Decode a ZIP workbook and publish its records to caller-owned storage.
pub(crate) fn read_xlsx<S: WorkbookSink>(
    bytes: &[u8],
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    let mut package = ImportPackage::new(bytes, options)?;
    let (plan, workbook_xml) = package.plan(options.xlsx_policy)?;
    let mut warnings = fidelity_warnings(FileFormat::Xlsx);
    warnings.extend(plan.warnings.iter().cloned());
    let styles = plan
        .styles_part
        .as_ref()
        .map(|p| package.read(p))
        .transpose()?;
    let theme = plan
        .theme_part
        .as_ref()
        .map(|p| package.read(p))
        .transpose()?;
    let (styles, style_context) = read_styles(styles.as_deref(), theme, &mut warnings)?;
    let metadata = read_workbook_metadata(&workbook_xml, &plan, &mut warnings)?;
    let shared = {
        let bytes = plan
            .shared_strings_part
            .as_ref()
            .map(|path| package.read(path))
            .transpose()?;
        shared_strings(bytes.as_deref())?
    };
    let array_metadata = plan
        .sheet_metadata_part
        .as_ref()
        .map(|path| package.read(path))
        .transpose()?;
    let array_metadata = read_metadata(array_metadata.as_deref())?;
    let mut identifiers = Vec::new();
    identifier_warnings(
        plan.sheets
            .iter()
            .filter(|sheet| sheet.supported)
            .map(|sheet| sheet.name.as_str()),
        &metadata.names,
        &mut identifiers,
    );
    sink.record(WorkbookRecord::Workbook {
        date_system: metadata.date_system,
        styles: style_context,
    })
    .map_err(ReadIntoError::Sink)?;
    for name in metadata.names {
        sink.record(WorkbookRecord::DefinedName(name))
            .map_err(ReadIntoError::Sink)?;
    }
    let mut previous_tables = Vec::new();
    for (identity, presentation) in plan.sheets.into_iter().zip(metadata.sheets) {
        if identity.supported {
            let bytes = package.read(&identity.part)?;
            let mut sheet = decode_worksheet(
                &bytes,
                &identity.part,
                &shared,
                presentation,
                &styles,
                &array_metadata,
                &mut warnings,
            )?;
            let tables = read_sheet_tables(
                &mut package,
                &identity.part,
                sheet.table_ids.take().unwrap_or_default(),
                options.xlsx_policy,
                &mut warnings,
            )?;
            for (index, table) in tables.iter().enumerate() {
                let previous_in_sheet = tables.iter().take(index);
                table
                    .validate(
                        previous_tables.iter().chain(previous_in_sheet.clone()),
                        previous_in_sheet,
                    )
                    .map_err(IoError::from)?;
            }
            previous_tables.extend(tables.iter().cloned());
            sheet.tables = tables;
            super::table_filter_rows::recover_table_filtered_rows(&mut sheet);
            ValidatedSheet::validate(sheet)?
                .emit(identity.name, sink)
                .map_err(ReadIntoError::Sink)?;
        }
    }
    warnings.extend(identifiers);
    sink.record(WorkbookRecord::FileMetadata(FileMetadata {
        format: FileFormat::Xlsx,
        import_warnings: warnings,
    }))
    .map_err(ReadIntoError::Sink)
}
