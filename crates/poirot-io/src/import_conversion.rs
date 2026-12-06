//! Bounded file ingress and XLSX or BIFF8 decoding.
use crate::DateSystem;
use crate::data::{WorkbookRecord, WorkbookSink};
use crate::decoded_cells::fidelity_warnings;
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
        ooxml::read_xlsx(bytes, options, sink)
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

#[cfg(test)]
mod tests {
    use super::read_workbook_bytes;
    use crate::data::SheetSource;
    use crate::test_support::Workbook;

    #[test]
    fn import_delivers_merges_as_sparse_layout() {
        let bytes = include_bytes!("../../../tests/assets/XlsxWriter/merge_range03.xlsx");
        let book: Workbook = read_workbook_bytes(bytes).unwrap();
        let layout = book.sheet(0).unwrap().layout().unwrap();
        assert_eq!(layout.merged_ranges.len(), 3);
        let merged = layout.merged_ranges[0];
        assert_eq!(merged.first().to_string(), "B2");
        assert_eq!(merged.last().to_string(), "C2");
    }

    #[test]
    fn import_delivers_worksheet_auto_filter() {
        let bytes = include_bytes!("../../../tests/assets/XlsxWriter/autofilter02.xlsx");
        let book: Workbook = read_workbook_bytes(bytes).unwrap();
        let filter = book.sheet(0).unwrap().auto_filter().unwrap();
        assert_eq!(filter.first.to_string(), "A1");
        assert_eq!(filter.last.to_string(), "D51");
    }
}
