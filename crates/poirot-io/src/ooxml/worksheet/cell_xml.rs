//! Emit sparse SpreadsheetML rows and projected cell records.

use super::cell_cache::CellCache;
use super::cell_encoding::CellEncoding;
use super::cell_formula::CellFormula;
use crate::data::{CellRef, SheetSource, explicit_rows};
use crate::ooxml::styles::StyleExport;
use crate::ooxml::xml::{element, write_event};
use crate::{CellAddress, IoError};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};
use std::io::Write;

/// Emit worksheet rows in coordinate order, projecting one cell at a time.
pub(super) fn write_cells<'a>(
    writer: &mut Writer<impl Write>,
    sheet: &'a impl SheetSource,
    styles: &StyleExport<'_>,
    project: impl Fn(CellAddress, CellRef<'a>) -> Result<CellEncoding<'a>, IoError>,
) -> Result<(), IoError> {
    let mut rows = explicit_rows(sheet).peekable();
    let mut cells = sheet.cells().peekable();
    while let Some(index) = match (rows.peek(), cells.peek()) {
        (Some((row, _, _)), Some((at, _))) => Some((*row).min(at.row)),
        (Some((row, _, _)), None) => Some(*row),
        (None, Some((at, _))) => Some(at.row),
        (None, None) => None,
    } {
        CellAddress::new(index, 0)?;
        let mut start = BytesStart::new("row");
        let number = index
            .checked_add(1)
            .ok_or(IoError::Unsupported(
                crate::WorkbookFeatureError::RowIndexOverflow,
            ))?
            .to_string();
        start.push_attribute(("r", number.as_str()));
        // OOXML has one row-hiding flag; the reader maps it back to `manually_hidden`.
        let (_, visibility, height) = rows
            .next_if(|(row, _, _)| *row == index)
            .unwrap_or_default();
        let height = height.map(|height| height.points().to_string());
        if let Some(height) = &height {
            start.push_attribute(("ht", height.as_str()));
            start.push_attribute(("customHeight", "1"));
        }
        let row_style = sheet
            .layout()
            .and_then(|layout| layout.row_styles.get(&index))
            .map(|style| styles.explicit_id(style))
            .transpose()?
            .map(|id| id.to_string());
        if let Some(style) = &row_style {
            start.push_attribute(("s", style.as_str()));
            start.push_attribute(("customFormat", "1"));
        }
        if visibility.manually_hidden || visibility.filtered_out {
            start.push_attribute(("hidden", "1"));
        }
        write_event(writer, Event::Start(start))?;
        while let Some((address, cell)) = cells.next_if(|(at, _)| at.row == index) {
            write_cell(writer, project(address, cell)?)?;
        }
        write_event(writer, Event::End(BytesEnd::new("row")))?;
    }
    Ok(())
}

/// Write one projected cell, including any formula and saved value.
fn write_cell(writer: &mut Writer<impl Write>, cell: CellEncoding<'_>) -> Result<(), IoError> {
    let mut start = BytesStart::new("c");
    let reference = cell.address.to_string();
    start.push_attribute(("r", reference.as_str()));
    if let Some(style) = cell.style_id {
        let style = style.to_string();
        start.push_attribute(("s", style.as_str()));
    }
    if cell.dynamic_metadata {
        start.push_attribute(("cm", "1"));
    }
    if let Some(kind) = cell.cache.xml_type() {
        start.push_attribute(("t", kind));
    }
    write_event(writer, Event::Start(start))?;
    if let Some(formula) = cell.formula {
        write_formula(writer, cell.address, formula)?;
    }
    write_cache(writer, cell.cache)?;
    write_event(writer, Event::End(BytesEnd::new("c")))
}

/// Serialize the projected formula element and its shape-specific attributes.
fn write_formula(
    writer: &mut Writer<impl Write>,
    address: CellAddress,
    formula: CellFormula<'_>,
) -> Result<(), IoError> {
    let mut start = BytesStart::new("f");
    let text = match formula {
        CellFormula::Ordinary(text) => text,
        CellFormula::SharedMaster {
            index,
            first,
            last,
            text,
        } => {
            start.push_attribute(("t", "shared"));
            start.push_attribute(("si", index.to_string().as_str()));
            start.push_attribute(("ref", format!("{first}:{last}").as_str()));
            text
        }
        CellFormula::SharedFollower { index } => {
            start.push_attribute(("t", "shared"));
            start.push_attribute(("si", index.to_string().as_str()));
            return write_event(writer, Event::Empty(start));
        }
        CellFormula::Array { last, text } => {
            start.push_attribute(("t", "array"));
            start.push_attribute(("ref", format!("{address}:{last}").as_str()));
            text
        }
    };
    write_event(writer, Event::Start(start))?;
    write_event(writer, Event::Text(BytesText::new(text)))?;
    write_event(writer, Event::End(BytesEnd::new("f")))
}

/// Emit the cache payload without reclassifying the source value.
fn write_cache(writer: &mut Writer<impl Write>, cache: CellCache<'_>) -> Result<(), IoError> {
    match cache {
        CellCache::Blank => Ok(()),
        CellCache::Number(n) => element(writer, "v", &n.to_string()),
        CellCache::Boolean(value) => element(writer, "v", if value { "1" } else { "0" }),
        CellCache::Error(error) => element(writer, "v", &error.to_string()),
        CellCache::FormulaText(text) => element(writer, "v", &text),
        CellCache::InlineText(text) => {
            write_event(writer, Event::Start(BytesStart::new("is")))?;
            let mut t = BytesStart::new("t");
            t.push_attribute(("xml:space", "preserve"));
            write_event(writer, Event::Start(t))?;
            write_event(writer, Event::Text(BytesText::new(&text)))?;
            write_event(writer, Event::End(BytesEnd::new("t")))?;
            write_event(writer, Event::End(BytesEnd::new("is")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IoError, Writer, write_cells};
    use crate::ooxml::styles::StyleExport;
    use crate::test_support::Worksheet;

    #[test]
    fn worksheet_encoder_rejects_invalid_custom_rows_without_a_plan() {
        for row in [crate::MAX_ROWS, u32::MAX] {
            let mut source = Worksheet::new("Data").unwrap();
            source.rows.insert(row);
            let mut writer = Writer::new(Vec::new());
            let context = crate::StyleContext::default();
            let styles = StyleExport::new(&context).unwrap();
            let result = write_cells(&mut writer, &source, &styles, |_, _| {
                panic!("no valid cells")
            });
            assert!(matches!(result, Err(IoError::Model(_))), "row={row}");
            assert!(writer.into_inner().is_empty());
        }
    }
}
