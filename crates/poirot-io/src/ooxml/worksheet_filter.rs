//! Decode worksheet AutoFilter metadata using the shared filter codec.

use super::table::read_filter;
use crate::{ImportDiagnostic, ImportDiagnosticKind, IoError, ModelError, WorksheetAutoFilter};
use quick_xml::{NsReader, events::BytesStart};

/// Decode and check a worksheet filter with a mandatory range.
pub(super) fn read_worksheet_filter(
    reader: &mut NsReader<&[u8]>,
    root: &BytesStart<'_>,
    path: &str,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<WorksheetAutoFilter, IoError> {
    let projected = read_filter(reader, root, path).map_err(|error| match error {
        IoError::Model(ModelError::InvalidWorksheetTable { .. }) => {
            ModelError::InvalidWorksheetAutoFilter.into()
        }
        other => other,
    })?;
    let omitted = projected.has_omissions();
    let parsed = projected.into_filter();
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
