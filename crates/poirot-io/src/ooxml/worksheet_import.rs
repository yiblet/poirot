//! Sparse decoding of SpreadsheetML worksheet records into caller-owned storage.
use super::shared_import::SharedImport;
use super::text::{decode, rich};
use super::worksheet_layout::{read_column, read_merge, read_views};
use super::xml::{attr, children, ns_text, spreadsheet_reader, xml};
use crate::cell::normalize_formula;
use crate::decoded_sheet::DecodedSheet;
use crate::{
    Cell, CellAddress, CellError, CellStyle, CellValue, ExcelText, ImportDiagnostic,
    ImportDiagnosticKind, IoError, ModelError, RowHeight, WorkbookFeatureError, WorkbookReadError,
    XmlCodecError,
};
use quick_xml::{NsReader, events::BytesStart};

/// Decode worksheet-local records and resolve shared formulas before delivery.
pub(crate) fn decode_worksheet(
    bytes: &[u8],
    shared: &[ExcelText],
    mut presentation: crate::SheetPresentation,
    styles: &[CellStyle],
    array_metadata: &[bool],
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<DecodedSheet, IoError> {
    let mut reader = spreadsheet_reader(bytes, "worksheet")?;
    let mut formulas = SharedImport::default();
    let mut sheet = DecodedSheet::default();
    let mut range_styles = false;
    let mut omitted_panes = false;
    let mut omitted_column_settings = false;
    let mut next_row = 0;
    children(&mut reader, |reader, e| {
        match e.local_name().as_ref() {
            "sheetPr" => {
                if let Some(color) = read_tab_color(reader)? {
                    presentation.tab_color = Some(color);
                }
            }
            "sheetViews" => read_views(reader, &mut sheet.layout.frozen_panes, &mut omitted_panes)?,
            "cols" => children(reader, |reader, column| {
                if column.local_name().as_ref() == "col" {
                    range_styles |= attr(&column, "style")?.is_some();
                    for flag in ["hidden", "bestFit", "collapsed"] {
                        omitted_column_settings |=
                            matches!(attr(&column, flag)?.as_deref(), Some("1" | "true"));
                    }
                    omitted_column_settings |=
                        attr(&column, "outlineLevel")?.is_some_and(|level| level != "0");
                    if let Some(width) = read_column(&column)? {
                        sheet.layout.column_widths.push(width);
                    }
                }
                reader.read_to_end(column.name()).map_err(xml)?;
                Ok(())
            })?,
            "mergeCells" => children(reader, |reader, merge| {
                if merge.local_name().as_ref() == "mergeCell" {
                    sheet.layout.merged_ranges.push(read_merge(&merge)?);
                }
                reader.read_to_end(merge.name()).map_err(xml)?;
                Ok(())
            })?,
            "tableParts" => {
                if sheet.table_ids.is_some() {
                    return Err(ModelError::InvalidWorksheetTable {
                        name: "tableParts".into(),
                    }
                    .into());
                }
                sheet.table_ids = Some(super::table_import::read_table_ids(reader, &e)?);
            }
            "sheetData" => children(reader, |reader, entry| {
                if entry.local_name().as_ref() != "row" {
                    reader.read_to_end(entry.name()).map_err(xml)?;
                    return Ok(());
                }
                let row = row_address(&entry, next_row)?;
                range_styles |= attr(&entry, "s")?.is_some();
                if let Some(height) = attr(&entry, "ht")? {
                    let height = RowHeight::new(
                        height.parse().map_err(XmlCodecError::Number).map_err(xml)?,
                    )?;
                    sheet.layout.row_heights.insert(row.row, height);
                }
                let manually_hidden =
                    matches!(attr(&entry, "hidden")?.as_deref(), Some("1" | "true"));
                let visibility = sheet.rows.entry(row.row).or_default();
                visibility.manually_hidden |= manually_hidden;
                next_row = row.row.saturating_add(1);
                let mut next_col = 0;
                children(reader, |reader, entry| {
                    if entry.local_name().as_ref() != "c" {
                        reader.read_to_end(entry.name()).map_err(xml)?;
                        return Ok(());
                    }
                    let address = match attr(&entry, "r")? {
                        Some(reference) => reference.parse::<CellAddress>()?,
                        None => CellAddress::new(row.row, next_col)?,
                    };
                    next_col = address.col.saturating_add(1);
                    let cell = read_cell(reader, &entry, shared, styles, |formula, source| {
                        match attr(formula, "t")?.as_deref() {
                            Some("shared") => return formulas.read(address, formula, source),
                            Some("array") => {
                                if let Some(range) = attr(formula, "ref")? {
                                    let last = array_end(address, &range)?;
                                    let kind = super::dynamic::kind(&entry, array_metadata)?;
                                    sheet.arrays.push((address, last, kind));
                                }
                            }
                            _ => {}
                        }
                        Ok(Some(normalize_formula(source)?))
                    })?;
                    sheet.cells.insert(address, cell);
                    Ok(())
                })
            })?,
            _ => {
                reader.read_to_end(e.name()).map_err(xml)?;
            }
        }
        Ok(())
    })?;
    formulas.finish(&mut sheet.cells)?;
    let mut ranges: Vec<_> = sheet
        .arrays
        .iter()
        .map(|&(anchor, last, _)| (anchor, last))
        .collect();
    super::spill::validate_disjoint_ranges(&mut ranges)?;
    sheet.layout.validate()?;
    sheet.presentation = presentation;
    if omitted_panes {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "XLSX movable splits and panes outside the primary worksheet view are omitted"
                .into(),
        });
    }
    if omitted_column_settings {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "XLSX column hiding, grouping and best-fit settings are omitted".into(),
        });
    }
    if range_styles {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "XLSX row/column style inheritance is omitted".into(),
        });
    }
    Ok(sheet)
}

fn row_address(row: &BytesStart<'_>, next_row: u32) -> Result<CellAddress, IoError> {
    let index = match attr(row, "r")? {
        Some(one_based) => one_based
            .parse::<u32>()
            .map_err(xml)?
            .checked_sub(1)
            .ok_or(IoError::Read(WorkbookReadError::ZeroRowIndex))?,
        None => next_row,
    };
    Ok(CellAddress::new(index, 0)?)
}

fn read_tab_color(reader: &mut NsReader<&[u8]>) -> Result<Option<[u8; 3]>, IoError> {
    let mut tab_color = None;
    children(reader, |reader, entry| {
        if entry.local_name().as_ref() == "tabColor"
            && let Some(rgb) = attr(&entry, "rgb")?
                .filter(|v| v.len() == 8)
                .and_then(|v| u32::from_str_radix(&v, 16).ok())
                .filter(|n| n >> 24 == 0xff)
        {
            tab_color = Some([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
        }
        reader.read_to_end(entry.name()).map_err(xml)?;
        Ok(())
    })?;
    Ok(tab_color)
}

fn array_end(anchor: CellAddress, range: &str) -> Result<CellAddress, IoError> {
    let (first, last) = range.split_once(':').unwrap_or((range, range));
    let first = first.parse::<CellAddress>()?;
    let last = last.parse::<CellAddress>()?;
    if first != anchor || last.row < first.row || last.col < first.col {
        return Err(IoError::Read(
            WorkbookReadError::InvalidArrayFormulaCacheRange,
        ));
    }
    Ok(last)
}

/// Read the typed payload described by CT_Cell and ST_CellType.
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.cell>
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.cellvalues>
fn read_cell(
    reader: &mut NsReader<&[u8]>,
    entry: &BytesStart<'_>,
    shared: &[ExcelText],
    styles: &[CellStyle],
    mut read_formula: impl FnMut(&BytesStart<'_>, String) -> Result<Option<String>, IoError>,
) -> Result<Cell, IoError> {
    let style = attr(entry, "s")?
        .map(|index| index.parse::<usize>().map_err(xml))
        .transpose()?
        .unwrap_or(0);
    let kind = attr(entry, "t")?;
    if kind.as_deref() == Some("d") {
        return Err(IoError::Unsupported(WorkbookFeatureError::IsoDate));
    }
    let mut cell = Cell {
        style: if styles.is_empty() && style == 0 {
            CellStyle::default()
        } else {
            styles
                .get(style)
                .cloned()
                .ok_or(IoError::Read(WorkbookReadError::CellStyleIndexOutOfRange))?
        },
        ..Cell::default()
    };
    children(reader, |reader, entry| {
        match entry.local_name().as_ref() {
            "f" => cell.formula = read_formula(&entry, ns_text(reader, entry.name())?)?,
            "is" => cell.value = CellValue::TextUtf16(rich(reader)?),
            "v" => {
                cell.value = cell_value(kind.as_deref(), ns_text(reader, entry.name())?, shared)?
            }
            _ => {
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
        }
        Ok(())
    })?;
    Ok(cell)
}

fn cell_value(kind: Option<&str>, raw: String, shared: &[ExcelText]) -> Result<CellValue, IoError> {
    Ok(match kind {
        None | Some("n") if raw.trim().is_empty() => CellValue::Blank,
        None | Some("n") => CellValue::Number(
            raw.trim()
                .parse()
                .map_err(XmlCodecError::Number)
                .map_err(xml)?,
        ),
        Some("s") => {
            let index = raw.trim().parse::<usize>().map_err(xml)?;
            let value = shared.get(index).ok_or(IoError::Read(
                WorkbookReadError::SharedStringIndexOutOfRange,
            ))?;
            CellValue::TextUtf16(value.clone())
        }
        Some("str" | "inlineStr") => CellValue::TextUtf16(decode(&raw)),
        Some("e") => CellValue::Error(raw.trim().parse::<CellError>().map_err(ModelError::from)?),
        Some("b") => match raw.trim() {
            "0" | "false" => CellValue::Boolean(false),
            "1" | "true" => CellValue::Boolean(true),
            _ => {
                return Err(IoError::Read(WorkbookReadError::InvalidCellBoolean {
                    input: raw,
                }));
            }
        },
        Some(kind) => {
            return Err(IoError::Read(WorkbookReadError::UnknownCellType {
                kind: kind.into(),
            }));
        }
    })
}
