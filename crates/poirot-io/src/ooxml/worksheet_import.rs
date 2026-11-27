//! Sparse decoding of SpreadsheetML worksheet records into caller-owned storage.
use super::shared_import::SharedImport;
use super::text::{decode, rich};
use super::xml::{attr, children, ns_text, spreadsheet_reader, xml};
use crate::cell::normalize_formula;
use crate::data::SheetSink;
use crate::{
    Cell, CellAddress, CellError, CellStyle, CellValue, ExcelText, ImportDiagnostic,
    ImportDiagnosticKind, IoError, ModelError, RowVisibility, WorkbookFeatureError,
    WorkbookReadError, XmlCodecError,
};
use quick_xml::{NsReader, events::BytesStart};

/// Read a worksheet's stored rows and cells, returning the array rectangles deferred
/// until all shared formulas and cached child cells are available.
pub(crate) fn decode_worksheet(
    bytes: &[u8],
    shared: &[ExcelText],
    sheet: &mut impl SheetSink,
    styles: &[CellStyle],
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<Vec<(CellAddress, CellAddress)>, IoError> {
    let mut reader = spreadsheet_reader(bytes, "worksheet")?;
    let mut formulas = SharedImport::default();
    let mut arrays = Vec::new();
    let mut range_styles = false;
    let mut next_row = 0;
    children(&mut reader, |reader, e| {
        match e.local_name().as_ref() {
            "sheetPr" => read_tab_color(reader, sheet)?,
            "cols" => children(reader, |reader, column| {
                if column.local_name().as_ref() == "col" {
                    range_styles |= attr(&column, "style")?.is_some();
                }
                reader.read_to_end(column.name()).map_err(xml)?;
                Ok(())
            })?,
            "sheetData" => children(reader, |reader, entry| {
                if entry.local_name().as_ref() != "row" {
                    reader.read_to_end(entry.name()).map_err(xml)?;
                    return Ok(());
                }
                let row = row_address(&entry, next_row)?;
                sheet.create_row(row.row)?;
                range_styles |= attr(&entry, "s")?.is_some();
                if matches!(attr(&entry, "hidden")?.as_deref(), Some("1" | "true")) {
                    sheet.set_row_visibility(
                        row.row,
                        RowVisibility {
                            manually_hidden: true,
                            filtered_out: false,
                        },
                    )?;
                }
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
                    let cell = read_cell(reader, &entry, shared, styles, |entry, source| {
                        match attr(entry, "t")?.as_deref() {
                            Some("shared") => return formulas.read(address, entry, source),
                            Some("array") => {
                                if let Some(range) = attr(entry, "ref")? {
                                    arrays.push((address, array_end(address, &range)?));
                                }
                            }
                            _ => {}
                        }
                        Ok(Some(normalize_formula(source)?))
                    })?;
                    sheet.set(address, cell)?;
                    Ok(())
                })
            })?,
            _ => {
                reader.read_to_end(e.name()).map_err(xml)?;
            }
        }
        Ok(())
    })?;
    formulas.finish(sheet)?;
    if range_styles {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "XLSX row/column style inheritance is omitted".into(),
        });
    }
    Ok(arrays)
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

fn read_tab_color(reader: &mut NsReader<&[u8]>, sheet: &mut impl SheetSink) -> Result<(), IoError> {
    children(reader, |reader, entry| {
        if entry.local_name().as_ref() == "tabColor"
            && let Some(rgb) = attr(&entry, "rgb")?
                .filter(|v| v.len() == 8)
                .and_then(|v| u32::from_str_radix(&v, 16).ok())
                .filter(|n| n >> 24 == 0xff)
        {
            let mut presentation = sheet.presentation();
            presentation.tab_color = Some([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
            sheet.set_presentation(presentation);
        }
        reader.read_to_end(entry.name()).map_err(xml)?;
        Ok(())
    })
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
