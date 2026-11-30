//! Read worksheet-owned filter and merge records independently of the cell grid.

use super::table_import::read_filter;
use super::xml::{attr, xml};
use crate::{
    ImportDiagnostic, ImportDiagnosticKind, IoError, MergedRange, ModelError, WorksheetAutoFilter,
};
use quick_xml::{NsReader, events::BytesStart, events::Event, name::ResolveResult};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Worksheet-level features represented outside the sheet's cell collection.
#[derive(Default)]
pub(crate) struct WorksheetFeatures {
    /// Worksheet AutoFilter, when present.
    pub(crate) auto_filter: Option<WorksheetAutoFilter>,
    /// Merged worksheet rectangles, in source order.
    pub(crate) merged_ranges: Vec<MergedRange>,
}

impl WorksheetFeatures {
    /// Read and validate supported worksheet features without decoding cell values.
    pub(crate) fn read(
        bytes: &[u8],
        path: &str,
        warnings: &mut Vec<ImportDiagnostic>,
    ) -> Result<Self, IoError> {
        let mut reader = NsReader::from_reader(bytes);
        reader.config_mut().expand_empty_elements = true;
        let mut inside = false;
        let mut seen_merges = false;
        let mut result = Self::default();
        loop {
            match reader.read_event().map_err(xml)? {
                Event::Start(element) if !inside && is_main(&reader, &element, "worksheet") => {
                    inside = true;
                }
                Event::Start(element) if inside => {
                    if is_main(&reader, &element, "autoFilter") {
                        if result.auto_filter.is_some() {
                            return Err(ModelError::InvalidWorksheetAutoFilter.into());
                        }
                        result.auto_filter = Some(read_worksheet_filter(
                            &mut reader,
                            &element,
                            path,
                            warnings,
                        )?);
                    } else if is_main(&reader, &element, "mergeCells") {
                        if seen_merges {
                            return Err(ModelError::InvalidMergedRanges.into());
                        }
                        seen_merges = true;
                        result.merged_ranges = read_merges(&mut reader, &element)?;
                    } else {
                        reader.read_to_end(element.name()).map_err(xml)?;
                    }
                }
                Event::End(_) if inside => break,
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(result)
    }
}

/// Recognize records in the main SpreadsheetML namespace.
fn is_main(reader: &NsReader<&[u8]>, element: &BytesStart<'_>, name: &str) -> bool {
    element.local_name().as_ref() == name
        && matches!(
            reader.resolver().resolve_element(element.name()).0,
            ResolveResult::Bound(namespace) if namespace.as_ref() == MAIN
        )
}

/// Decode and check a worksheet filter with a mandatory range.
fn read_worksheet_filter(
    reader: &mut NsReader<&[u8]>,
    root: &BytesStart<'_>,
    path: &str,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<WorksheetAutoFilter, IoError> {
    let mut omitted = false;
    let parsed = read_filter(reader, root, path, &mut omitted).map_err(|error| match error {
        IoError::Model(ModelError::InvalidWorksheetTable { .. }) => {
            ModelError::InvalidWorksheetAutoFilter.into()
        }
        other => other,
    })?;
    let (first, last) = parsed.range.ok_or(ModelError::InvalidWorksheetAutoFilter)?;
    let filter = WorksheetAutoFilter {
        first,
        last,
        columns: parsed.columns,
    };
    filter.validate()?;
    if omitted {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: format!("unmodeled worksheet AutoFilter metadata in {path:?} was omitted"),
        });
    }
    Ok(filter)
}

/// Parse inclusive merge rectangles and check their disjoint geometry.
fn read_merges(
    reader: &mut NsReader<&[u8]>,
    root: &BytesStart<'_>,
) -> Result<Vec<MergedRange>, IoError> {
    let count = attr(root, "count")?
        .map(|count| {
            count
                .parse::<usize>()
                .map_err(|_| ModelError::InvalidMergedRanges)
        })
        .transpose()?;
    let mut ranges = Vec::new();
    loop {
        match reader.read_event().map_err(xml)? {
            Event::Start(element) if is_main(reader, &element, "mergeCell") => {
                let text = attr(&element, "ref")?.ok_or(ModelError::InvalidMergedRanges)?;
                let (first, last) = text
                    .split_once(':')
                    .ok_or(ModelError::InvalidMergedRanges)?;
                ranges.push(MergedRange {
                    first: first.parse()?,
                    last: last.parse()?,
                });
                reader.read_to_end(element.name()).map_err(xml)?;
            }
            Event::End(_) => break,
            Event::Eof | Event::Start(_) => return Err(ModelError::InvalidMergedRanges.into()),
            _ => {}
        }
    }
    if count.is_some_and(|count| count != ranges.len()) {
        return Err(ModelError::InvalidMergedRanges.into());
    }
    MergedRange::validate_all(&ranges)?;
    Ok(ranges)
}
