//! Bounded file ingress and XLSX or BIFF8 decoding.
use crate::DateSystem;
use crate::data::{WorkbookRecord, WorkbookSink};
use crate::decoded_cells::{fidelity_warnings, identifier_warnings};
use crate::xls::XlsWorkbook;
use crate::{FileFormat, FileMetadata, ImportDiagnostic, ImportDiagnosticKind};
use crate::{IoError, ModelError, PreflightError, ReadIntoError, ReadOptions, StyleContext, ooxml};
use std::{fs, path::Path};

/// Read file bytes under the selected input limit.
pub(crate) fn read_bytes(path: &Path, options: ReadOptions) -> Result<Vec<u8>, IoError> {
    use std::io::Read;
    let claimed = fs::metadata(path)?.len();
    if claimed > options.max_input_bytes {
        return Err(IoError::quota(
            crate::IoResource::InputBytes,
            options.max_input_bytes,
            0,
            claimed,
            crate::IoOperation::File {
                path: path.to_owned(),
            },
        ));
    }
    let mut contents = Vec::new();
    fs::File::open(path)?
        .take(options.max_input_bytes.saturating_add(1))
        .read_to_end(&mut contents)?;
    if contents.len() as u64 > options.max_input_bytes {
        return Err(IoError::quota(
            crate::IoResource::InputBytes,
            options.max_input_bytes,
            0,
            contents.len() as u64,
            crate::IoOperation::File {
                path: path.to_owned(),
            },
        ));
    }
    Ok(contents)
}

/// Read an XLS or XLSX file, retaining import warnings in its file metadata.
pub fn read_workbook<W: WorkbookSink<Error = ModelError> + Default>(
    path: impl AsRef<Path>,
) -> Result<W, IoError> {
    read_workbook_with_options::<W>(path, ReadOptions::default())
}
/// Read a file by signature using the supplied import policies and limits.
pub fn read_workbook_with_options<W: WorkbookSink<Error = ModelError> + Default>(
    path: impl AsRef<Path>,
    options: ReadOptions,
) -> Result<W, IoError> {
    let mut workbook = W::default();
    read_workbook_into(path, options, &mut workbook)?;
    Ok(workbook)
}
/// Decode XLS or XLSX bytes, retaining import warnings in its file metadata.
pub fn read_workbook_bytes<W: WorkbookSink<Error = ModelError> + Default>(
    bytes: &[u8],
) -> Result<W, IoError> {
    read_workbook_bytes_with_options::<W>(bytes, ReadOptions::default())
}
/// Decode bytes by signature using the supplied import policies and limits.
pub fn read_workbook_bytes_with_options<W: WorkbookSink<Error = ModelError> + Default>(
    bytes: &[u8],
    options: ReadOptions,
) -> Result<W, IoError> {
    let mut workbook = W::default();
    read_workbook_bytes_into(bytes, options, &mut workbook)?;
    Ok(workbook)
}

/// Decode a file by signature and deliver its records to a caller-provided sink.
pub fn read_workbook_into<S: WorkbookSink>(
    path: impl AsRef<Path>,
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    read_workbook_bytes_into(&read_bytes(path.as_ref(), options)?, options, sink)
}

/// Decode XLS or XLSX bytes and deliver records to a caller-provided sink.
/// Earlier records may have been delivered when the codec or sink returns an error.
pub fn read_workbook_bytes_into<S: WorkbookSink>(
    bytes: &[u8],
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    admit_input_buffer(bytes, options)?;
    if bytes.starts_with(b"PK\x03\x04") {
        read_xlsx(bytes, options, sink)
    } else if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]) {
        read_xls(bytes, options, sink)
    } else {
        Err(IoError::Unsupported(crate::WorkbookFeatureError::UnsupportedFileSignature).into())
    }
}

/// Check the input byte limit before any codec reads a caller-provided buffer.
pub(crate) fn admit_input_buffer(bytes: &[u8], options: ReadOptions) -> Result<(), IoError> {
    if bytes.len() as u64 > options.max_input_bytes {
        return Err(IoError::quota(
            crate::IoResource::InputBytes,
            options.max_input_bytes,
            0,
            bytes.len() as u64,
            crate::IoOperation::InputBuffer,
        ));
    }
    Ok(())
}

fn read_xlsx<S: WorkbookSink>(
    bytes: &[u8],
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    let mut package = ooxml::ImportPackage::new(bytes, options)?;
    let plan = package.plan(options.xlsx_policy)?;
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
    let styles = ooxml::read_styles(styles.as_deref(), theme, &mut warnings)?;
    let metadata =
        ooxml::read_workbook_metadata(&package.read(&plan.workbook_part)?, &plan, &mut warnings)?;
    let shared = {
        let bytes = plan
            .shared_strings_part
            .as_ref()
            .map(|path| package.read(path))
            .transpose()?;
        ooxml::shared_strings(bytes.as_deref())?
    };
    let array_metadata = plan
        .sheet_metadata_part
        .as_ref()
        .map(|path| package.read(path))
        .transpose()?;
    let array_metadata = ooxml::read_array_metadata(array_metadata.as_deref())?;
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
        styles: styles.context,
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
            let mut sheet = ooxml::decode_worksheet(
                &bytes,
                &shared,
                presentation,
                &styles.cells,
                &array_metadata,
                &mut warnings,
            )?;
            let tables = ooxml::read_sheet_tables(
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
            sheet.emit(identity.name, sink)?;
        }
    }
    warnings.extend(identifiers);
    sink.record(WorkbookRecord::FileMetadata(FileMetadata {
        format: FileFormat::Xlsx,
        import_warnings: warnings,
    }))
    .map_err(ReadIntoError::Sink)
}

fn read_xls<S: WorkbookSink>(
    bytes: &[u8],
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    let budget = options.xls_budget;
    let mut xls = XlsWorkbook::read(bytes, budget).map_err(IoError::from)?;
    let date_system = if xls.date1904 {
        DateSystem::Excel1904
    } else {
        DateSystem::Excel1900
    };
    let mut identity_warnings = Vec::new();
    let mut identity_comparisons = 0u64;
    let mut compare =
        |previous: &str, current: &str, same_scope: bool, warnings: &mut Vec<ImportDiagnostic>| {
            identity_comparisons = identity_comparisons.saturating_add(1);
            if identity_comparisons > budget.max_records as u64 {
                return Err(IoError::from(PreflightError::Resource {
                    resource: crate::BiffResource::ImportIdentifierComparisons,
                    requested: identity_comparisons,
                    limit: budget.max_records as u64,
                }));
            }
            if same_scope && let Err(error) = crate::identifiers::checked_matches(previous, current)
            {
                warnings.push(ImportDiagnostic {
                    kind: ImportDiagnosticKind::IdentifierIdentity,
                    detail: error.to_string(),
                });
            }
            Ok(())
        };
    for (index, name) in xls.sheet_names.iter().enumerate() {
        for previous in xls.sheet_names.iter().take(index) {
            compare(previous, name, true, &mut identity_warnings)?;
        }
    }
    let mut warnings = fidelity_warnings(FileFormat::Xls);
    warnings.extend(identity_warnings);
    warnings.extend(
        std::mem::take(&mut xls.warnings)
            .into_iter()
            .map(|detail| ImportDiagnostic {
                kind: ImportDiagnosticKind::RepresentationLoss,
                detail,
            }),
    );
    warnings.push(ImportDiagnostic {
        kind: ImportDiagnosticKind::RepresentationLoss,
        detail: "XLS raw number formats are not retained; unsupported BIFF token families keep saved values without formula source"
            .into(),
    });
    for (index, name) in xls.names.iter().enumerate() {
        for previous in xls.names.iter().take(index) {
            compare(
                &previous.name,
                &name.name,
                previous.sheet_scope == name.sheet_scope,
                &mut warnings,
            )?;
        }
    }
    sink.record(WorkbookRecord::Workbook {
        date_system,
        styles: StyleContext::default(),
    })
    .map_err(ReadIntoError::Sink)?;
    xls.emit(sink)?;
    sink.record(WorkbookRecord::FileMetadata(FileMetadata {
        format: FileFormat::Xls,
        import_warnings: warnings,
    }))
    .map_err(ReadIntoError::Sink)
}
