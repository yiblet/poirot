//! SpreadsheetML workbook metadata.
use super::workbook_metadata::WorkbookMetadata;
use super::xml::{attr, children, ns_text, spreadsheet_reader, xml};
use crate::spreadsheet_string::decode_attribute;
use crate::{
    DateSystem, ImportDiagnostic, ImportDiagnosticKind, IoError, NamedRange, SheetVisibility,
    WorkbookReadError,
};
use quick_xml::{NsReader, events::BytesStart};
/// Import the workbook date system, defined names and worksheet visibility.
pub(crate) fn read_workbook_metadata(
    bytes: &[u8],
    plan: &crate::opc::OpcReadPlan,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<WorkbookMetadata, IoError> {
    let mut reader = spreadsheet_reader(bytes, "workbook")?;
    let mut metadata = WorkbookMetadata {
        sheets: vec![crate::SheetPresentation::default(); plan.sheets.len()],
        ..WorkbookMetadata::default()
    };
    // OPC planning retains the ordinal of every declared sheet, including omitted sheets.
    let mut sheet_index = 0usize;
    children(&mut reader, |reader, entry| {
        match entry.local_name().as_ref() {
            "workbookPr" => {
                let setting = attr(&entry, "date1904")?;
                metadata.date_system = match setting.as_deref().map(str::trim) {
                    None | Some("0" | "false") => DateSystem::Excel1900,
                    Some("1" | "true") => DateSystem::Excel1904,
                    Some(input) => {
                        return Err(IoError::Read(WorkbookReadError::InvalidDateSystem {
                            input: input.into(),
                        }));
                    }
                };
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
            "calcPr" => {
                if matches!(
                    attr(&entry, "iterate")?.as_deref().map(str::trim),
                    Some("1" | "true")
                ) {
                    warnings.push(ImportDiagnostic {
                        kind: ImportDiagnosticKind::RepresentationLoss,
                        detail: "XLSX iterative calculation is enabled; Poirot does not preserve or perform iterative calculation".into(),
                    });
                }
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
            "sheets" => children(reader, |reader, sheet| {
                if sheet.local_name().as_ref() == "sheet" {
                    let visibility = sheet_visibility(&sheet)?;
                    if let Some(presentation) = metadata.sheets.get_mut(sheet_index) {
                        presentation.visibility = visibility;
                    }
                    sheet_index = sheet_index.saturating_add(1);
                }
                reader.read_to_end(sheet.name()).map_err(xml)?;
                Ok(())
            })?,
            "definedNames" => children(reader, |reader, name| {
                if name.local_name().as_ref() == "definedName" {
                    if let Some(name) = read_defined_name(reader, &name, plan, warnings)? {
                        metadata.names.push(name);
                    }
                } else {
                    reader.read_to_end(name.name()).map_err(xml)?;
                }
                Ok(())
            })?,
            _ => {
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
        }
        Ok(())
    })?;
    Ok(metadata)
}

fn sheet_visibility(entry: &BytesStart<'_>) -> Result<SheetVisibility, IoError> {
    Ok(match attr(entry, "state")?.as_deref() {
        None | Some("visible") => SheetVisibility::Visible,
        Some("hidden") => SheetVisibility::Hidden,
        Some("veryHidden") => SheetVisibility::VeryHidden,
        Some(_) => return Err(IoError::Read(WorkbookReadError::InvalidWorksheetVisibility)),
    })
}

fn read_defined_name(
    reader: &mut NsReader<&[u8]>,
    entry: &BytesStart<'_>,
    plan: &crate::opc::OpcReadPlan,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<Option<NamedRange>, IoError> {
    let name =
        attr(entry, "name")?.ok_or(IoError::Read(WorkbookReadError::DefinedNameWithoutName))?;
    let name = decode_attribute(name, |name| {
        IoError::Read(WorkbookReadError::InvalidDefinedNameEncoding { name })
    })?;
    let scope = attr(entry, "localSheetId")?
        .map(|n| n.parse::<usize>().map_err(xml))
        .transpose()?;
    let formula = ns_text(reader, entry.name())?;
    if name.eq_ignore_ascii_case("_xlnm._FilterDatabase") {
        return Ok(None);
    }
    let scope = if let Some(source_index) = scope {
        let Some(identity) = plan.sheets.get(source_index) else {
            warnings.push(ImportDiagnostic {
                kind: ImportDiagnosticKind::RepresentationLoss,
                detail: format!("defined name {name}: invalid local sheet scope omitted"),
            });
            return Ok(None);
        };
        if !identity.supported {
            warnings.push(ImportDiagnostic {
                kind: ImportDiagnosticKind::RepresentationLoss,
                detail: format!(
                    "defined name {name} scoped to omitted sheet {} is omitted",
                    identity.name
                ),
            });
            return Ok(None);
        }
        Some(
            plan.sheets
                .iter()
                .take(source_index)
                .filter(|sheet| sheet.supported)
                .count(),
        )
    } else {
        None
    };
    Ok(Some(NamedRange {
        name,
        formula: formula.trim_start_matches('=').into(),
        sheet_scope: scope,
    }))
}
