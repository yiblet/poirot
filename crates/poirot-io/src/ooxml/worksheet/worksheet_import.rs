//! Sparse decoding of SpreadsheetML worksheet records into caller-owned storage.
use super::cell_decoding::read_cell;
use super::shared_import::SharedImport;
use super::worksheet_layout::{read_column, read_merge, read_views};
use crate::cell::normalize_formula;
use crate::decoded_sheet::DecodedSheet;
use crate::ooxml::xml::{attr, children, spreadsheet_reader, xml};
use crate::{
    CellAddress, CellStyle, ExcelText, ImportDiagnostic, ImportDiagnosticKind, IoError, ModelError,
    RowHeight, WorkbookReadError, XmlCodecError,
};
use quick_xml::{NsReader, events::BytesStart};

/// Decode worksheet-local records and resolve shared formulas before delivery.
/// Cell coordinates come from sheetData. The optional dimension hint is ignored.
pub(in crate::ooxml) fn decode_worksheet(
    bytes: &[u8],
    path: &str,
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
    let mut saw_sheet_data = false;
    let mut saw_merge_cells = false;
    children(&mut reader, |reader, e| {
        let name = e.local_name();
        saw_sheet_data |= name.as_ref() == "sheetData";
        match name.as_ref() {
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
            "mergeCells" => {
                if saw_merge_cells {
                    return Err(ModelError::InvalidMergedRanges.into());
                }
                saw_merge_cells = true;
                let count = attr(&e, "count")?
                    .map(|count| {
                        count
                            .parse::<usize>()
                            .map_err(|_| ModelError::InvalidMergedRanges)
                    })
                    .transpose()?;
                children(reader, |reader, merge| {
                    if merge.local_name().as_ref() != "mergeCell" {
                        return Err(ModelError::InvalidMergedRanges.into());
                    }
                    sheet.layout.merged_ranges.push(read_merge(&merge)?);
                    reader.read_to_end(merge.name()).map_err(xml)?;
                    Ok(())
                })?;
                if count.is_some_and(|count| count != sheet.layout.merged_ranges.len()) {
                    return Err(ModelError::InvalidMergedRanges.into());
                }
            }
            "autoFilter" => {
                if sheet.auto_filter.is_some() {
                    return Err(ModelError::InvalidWorksheetAutoFilter.into());
                }
                sheet.auto_filter = Some(crate::ooxml::worksheet_filter::read_worksheet_filter(
                    reader, &e, path, warnings,
                )?);
            }
            "tableParts" => {
                if sheet.table_ids.is_some() {
                    return Err(ModelError::InvalidWorksheetTable {
                        name: "tableParts".into(),
                    }
                    .into());
                }
                sheet.table_ids = Some(crate::ooxml::table_import::read_table_ids(reader, &e)?);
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
                                    let kind = crate::ooxml::dynamic::kind(&entry, array_metadata)?;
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
    if !saw_sheet_data {
        return Err(IoError::Read(WorkbookReadError::MissingWorksheetData));
    }
    crate::xml_epilog::validate(&mut reader, XmlCodecError::UnexpectedWorksheetDocumentTail)?;
    formulas.finish(&mut sheet.cells)?;
    let mut ranges: Vec<_> = sheet
        .arrays
        .iter()
        .map(|&(anchor, last, _)| (anchor, last))
        .collect();
    crate::ooxml::spill::validate_disjoint_ranges(&mut ranges)?;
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
