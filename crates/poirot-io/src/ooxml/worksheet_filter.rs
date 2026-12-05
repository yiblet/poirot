//! Worksheet-level AutoFilter import, sharing SpreadsheetML criteria with table filters.

use super::table_import::read_filter;
use super::xml::{attr, xml};
use crate::{ImportDiagnostic, ImportDiagnosticKind, IoError, ModelError, WorksheetAutoFilter};
use quick_xml::{NsReader, events::Event, name::ResolveResult};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Recover a worksheet's own AutoFilter without scanning its cells.
pub(crate) fn read(
    bytes: &[u8],
    path: &str,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<Option<WorksheetAutoFilter>, IoError> {
    let mut reader = NsReader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut inside = false;
    let mut result = None;
    loop {
        match reader.read_event().map_err(xml)? {
            Event::Start(element) if !inside && element.local_name().as_ref() == "worksheet" => {
                inside = true;
            }
            Event::Start(element) if inside => {
                let in_main = matches!(
                    reader.resolver().resolve_element(element.name()).0,
                    ResolveResult::Bound(namespace) if namespace.as_ref() == MAIN
                );
                if !in_main || element.local_name().as_ref() != "autoFilter" {
                    reader.read_to_end(element.name()).map_err(xml)?;
                    continue;
                }
                if result.is_some() || attr(&element, "ref")?.is_none() {
                    return Err(ModelError::InvalidWorksheetAutoFilter.into());
                }
                let mut omitted = false;
                let parsed =
                    read_filter(&mut reader, &element, path, &mut omitted).map_err(|error| {
                        match error {
                            IoError::Model(ModelError::InvalidWorksheetTable { .. }) => {
                                ModelError::InvalidWorksheetAutoFilter.into()
                            }
                            other => other,
                        }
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
                        detail: format!(
                            "unmodeled worksheet AutoFilter metadata in {path:?} was omitted"
                        ),
                    });
                }
                result = Some(filter);
            }
            Event::End(_) if inside => break,
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(result)
}
