//! Sparse decoding of SpreadsheetML worksheet records into caller-owned storage.
use super::cell_attributes::CellAttributes;
use super::cell_decoding::read_cell;
use super::row_attributes::RowAttributes;
use super::shared_import::SharedImport;
use super::worksheet_layout::{read_column, read_merge, read_views};
use crate::cell::normalize_formula;
use crate::decoded_sheet::DecodedSheet;
use crate::ooxml::styles::ImportedStyles;
use crate::ooxml::xml::{attr, children, spreadsheet_reader, xml};
use crate::{
    CellAddress, ExcelText, ImportDiagnostic, ImportDiagnosticKind, IoError, ModelError,
    WorkbookReadError, XmlCodecError,
};
use quick_xml::NsReader;

/// Decode worksheet-local records and resolve shared formulas before delivery.
/// Cell coordinates come from sheetData. The optional dimension hint is ignored.
pub(in crate::ooxml) fn decode_worksheet(
    bytes: &[u8],
    path: &str,
    shared: &[ExcelText],
    mut presentation: crate::SheetPresentation,
    styles: &ImportedStyles,
    array_metadata: &[bool],
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<DecodedSheet, IoError> {
    let mut reader = spreadsheet_reader(bytes, "worksheet")?;
    let mut formulas = SharedImport::default();
    let mut sheet = DecodedSheet::default();
    let mut omitted_panes = false;
    let mut omitted_column_settings = false;
    let mut omitted_validation = false;
    let mut omitted_conditional = false;
    let mut saw_validation = false;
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
                    if let Some(raw) = attr(&column, "style")? {
                        let first = attr(&column, "min")?
                            .and_then(|v| v.parse::<u32>().ok())
                            .and_then(|v| v.checked_sub(1))
                            .ok_or(ModelError::InvalidZeroBasedColumn)?;
                        let last = attr(&column, "max")?
                            .and_then(|v| v.parse::<u32>().ok())
                            .and_then(|v| v.checked_sub(1))
                            .ok_or(ModelError::InvalidZeroBasedColumn)?;
                        let index = raw.parse::<usize>().map_err(xml)?;
                        let style = styles.resolve(Some(index))?;
                        if let Some(previous) =
                            sheet.layout.column_styles.last_mut().filter(|previous| {
                                previous.last.checked_add(1) == Some(first)
                                    && previous.style == style
                            })
                        {
                            previous.last = last;
                        } else {
                            sheet.layout.column_styles.push(crate::ColumnStyle {
                                first,
                                last,
                                style,
                            });
                        }
                    }
                    for flag in ["hidden", "bestFit", "collapsed"] {
                        omitted_column_settings |=
                            matches!(attr(&column, flag)?.as_deref(), Some("1" | "true"));
                    }
                    omitted_column_settings |=
                        attr(&column, "outlineLevel")?.is_some_and(|level| level != "0");
                    if let Some(width) = read_column(&column)? {
                        if let Some(previous) =
                            sheet.layout.column_widths.last_mut().filter(|previous| {
                                previous.last().checked_add(1) == Some(width.first())
                                    && previous.width() == width.width()
                            })
                        {
                            *previous = crate::ColumnWidth::new(
                                previous.first(),
                                width.last(),
                                width.width(),
                            )?;
                        } else {
                            sheet.layout.column_widths.push(width);
                        }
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
            "dataValidations" => {
                if saw_validation {
                    return Err(ModelError::InvalidWorksheetRule.into());
                }
                saw_validation = true;
                sheet.rules.validations =
                    super::validation::read(reader, &e, &mut omitted_validation)?;
            }
            "conditionalFormatting" => {
                if let Some(format) = super::conditional::read(reader, &e, styles)? {
                    sheet
                        .rules
                        .conditional_formats
                        .try_reserve(1)
                        .map_err(|source| {
                            IoError::Allocation(crate::AllocationError::WorksheetRules(source))
                        })?;
                    // SAFETY: The successful reservation covers this format.
                    sheet.rules.conditional_formats.push(format);
                } else {
                    omitted_conditional = true;
                }
            }
            "tableParts" => {
                if sheet.table_ids.is_some() {
                    return Err(ModelError::InvalidWorksheetTable {
                        name: "tableParts".into(),
                    }
                    .into());
                }
                sheet.table_ids = Some(crate::ooxml::package::read_table_ids(reader, &e)?);
            }
            "sheetData" => children(reader, |reader, entry| {
                if entry.local_name().as_ref() != "row" {
                    reader.read_to_end(entry.name()).map_err(xml)?;
                    return Ok(());
                }
                let row = RowAttributes::read(&entry, next_row)?;
                if let Some(index) = row.style {
                    sheet
                        .layout
                        .row_styles
                        .insert(row.number, styles.resolve(Some(index))?);
                }
                if let Some(height) = row.height {
                    sheet.layout.row_heights.insert(row.number, height);
                }
                sheet.rows.entry(row.number).or_default().manually_hidden |= row.hidden;
                next_row = row.number.saturating_add(1);
                let mut next_col = 0;
                children(reader, |reader, entry| {
                    if entry.local_name().as_ref() != "c" {
                        reader.read_to_end(entry.name()).map_err(xml)?;
                        return Ok(());
                    }
                    let attributes = CellAttributes::read(&entry, row.number, next_col)?;
                    let address = attributes.address;
                    let style_index = attributes.style;
                    let explicit = style_index.is_some();
                    next_col = address.col.saturating_add(1);
                    let cell = read_cell(reader, attributes, shared, styles, |formula, source| {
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
                    if sheet.layout.range_style(address).is_some()
                        || explicit
                            && (style_index == Some(0) || cell.style == crate::CellStyle::default())
                        || !explicit && cell.style != crate::CellStyle::default()
                    {
                        let origin = if explicit {
                            crate::CellStyleOrigin::Explicit
                        } else {
                            crate::CellStyleOrigin::Inherited(cell.style.clone())
                        };
                        sheet.layout.cell_style_origins.insert(address, origin);
                    }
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
    sheet.layout.validate()?;
    sheet.rules.validate()?;
    sheet.presentation = presentation;
    if omitted_panes {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "XLSX movable splits and panes outside the primary worksheet view are omitted"
                .into(),
        });
    }
    if omitted_validation {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "Unsupported XLSX data validation is omitted".into(),
        });
    }
    if omitted_conditional {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "Unsupported XLSX conditional formatting is omitted".into(),
        });
    }
    if omitted_column_settings {
        warnings.push(ImportDiagnostic {
            kind: ImportDiagnosticKind::RepresentationLoss,
            detail: "XLSX column hiding, grouping and best-fit settings are omitted".into(),
        });
    }
    Ok(sheet)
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
