//! SpreadsheetML workbook metadata and builtin number formats.
use super::xml::{attr, children, ns_text, spreadsheet_reader, xml};
use crate::data::{SheetSink, SheetSource, WorkbookSink};
use crate::{
    DateSystem, ImportDiagnostic, ImportDiagnosticKind, IoError, NamedRange, SheetVisibility,
    WorkbookReadError,
};
use quick_xml::{NsReader, events::BytesStart};
/// Map a supported builtin number-format ID to its format spelling.
pub(super) fn builtin(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "m/d/yy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yy h:mm",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}
/// Import the workbook date system, defined names and worksheet visibility.
pub(crate) fn apply_workbook_metadata(
    bytes: &[u8],
    plan: &crate::opc::OpcReadPlan,
    workbook: &mut impl WorkbookSink<Sheet: SheetSink>,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<(), IoError> {
    let mut reader = spreadsheet_reader(bytes, "workbook")?;
    let mut date_system = DateSystem::Excel1900;
    children(&mut reader, |reader, entry| {
        match entry.local_name().as_ref() {
            "workbookPr" => {
                let setting = attr(&entry, "date1904")?;
                date_system = match setting.as_deref().map(str::trim) {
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
            "sheets" => children(reader, |reader, sheet| {
                if sheet.local_name().as_ref() == "sheet" {
                    apply_sheet_visibility(&sheet, workbook)?;
                }
                reader.read_to_end(sheet.name()).map_err(xml)?;
                Ok(())
            })?,
            "definedNames" => children(reader, |reader, name| {
                if name.local_name().as_ref() == "definedName" {
                    read_defined_name(reader, &name, plan, workbook, warnings)?;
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
    workbook.set_date_system(date_system);
    Ok(())
}

fn apply_sheet_visibility(
    entry: &BytesStart<'_>,
    workbook: &mut impl WorkbookSink<Sheet: SheetSink>,
) -> Result<(), IoError> {
    let Some(name) = attr(entry, "name")? else {
        return Ok(());
    };
    let visibility = match attr(entry, "state")?.as_deref() {
        None | Some("visible") => SheetVisibility::Visible,
        Some("hidden") => SheetVisibility::Hidden,
        Some("veryHidden") => SheetVisibility::VeryHidden,
        Some(_) => return Err(IoError::Read(WorkbookReadError::InvalidWorksheetVisibility)),
    };
    if let Some(sheet) = workbook.sheet_by_name_mut(&name) {
        let mut presentation = sheet.presentation();
        presentation.visibility = visibility;
        sheet.set_presentation(presentation);
    }
    Ok(())
}

fn read_defined_name(
    reader: &mut NsReader<&[u8]>,
    entry: &BytesStart<'_>,
    plan: &crate::opc::OpcReadPlan,
    workbook: &mut impl WorkbookSink<Sheet: SheetSink>,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<(), IoError> {
    let name =
        attr(entry, "name")?.ok_or(IoError::Read(WorkbookReadError::DefinedNameWithoutName))?;
    let scope = attr(entry, "localSheetId")?
        .map(|n| n.parse::<usize>().map_err(xml))
        .transpose()?;
    let formula = ns_text(reader, entry.name())?;
    if matches!(
        name.as_str(),
        "_xlnm.Print_Area" | "_xlnm.Print_Titles" | "_xlnm._FilterDatabase"
    ) {
        return Ok(());
    }
    let scope = if let Some(source_index) = scope {
        let Some(identity) = plan.sheets.get(source_index) else {
            warnings.push(ImportDiagnostic {
                kind: ImportDiagnosticKind::RepresentationLoss,
                detail: format!("defined name {name}: invalid local sheet scope omitted"),
            });
            return Ok(());
        };
        if !identity.supported {
            warnings.push(ImportDiagnostic {
                kind: ImportDiagnosticKind::RepresentationLoss,
                detail: format!(
                    "defined name {name} scoped to omitted sheet {} is omitted",
                    identity.name
                ),
            });
            return Ok(());
        }
        Some(
            workbook
                .sheets()
                .iter()
                .position(|sheet| sheet.name() == identity.name)
                .ok_or_else(|| {
                    IoError::Opc(crate::opc::OpcError::MissingSheet {
                        name: identity.name.clone(),
                    })
                })?,
        )
    } else {
        None
    };
    workbook.named_ranges_mut().push(NamedRange {
        name,
        formula: formula.trim_start_matches('=').into(),
        sheet_scope: scope,
    });
    Ok(())
}
