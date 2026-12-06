//! Write sparse rows, cells and cached values as SpreadsheetML.

use super::shared::{SharedCell, SharedExport};
use crate::data::{CellValueRef, SheetSource, explicit_rows};
use crate::ooxml::styles::StyleExport;
use crate::ooxml::xml::{element, write_event};
use crate::{CellAddress, IoError};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};
use std::{borrow::Cow, collections::BTreeMap, io::Write};

/// Emit the worksheet rows and cells in coordinate order.
pub(super) fn write_cells(
    writer: &mut Writer<impl Write>,
    sheet: &impl SheetSource,
    styles: &StyleExport<'_>,
    shared: &SharedExport,
    spills: &BTreeMap<CellAddress, CellAddress>,
    stored_formulas: &BTreeMap<CellAddress, String>,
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
        if visibility.manually_hidden || visibility.filtered_out {
            start.push_attribute(("hidden", "1"));
        }
        write_event(writer, Event::Start(start))?;
        while let Some((address, cell)) = cells.next_if(|(at, _)| at.row == index) {
            let mut start = BytesStart::new("c");
            address.validate()?;
            let reference = address.to_string();
            start.push_attribute(("r", reference.as_str()));
            let style = cell.style.map_or(Ok(0), |style| styles.id(style))?;
            if style != 0 {
                let style = style.to_string();
                start.push_attribute(("s", style.as_str()));
            }
            if spills.contains_key(&address)
                && sheet.saved_array_kind(address) != Some(crate::SavedArrayKind::Fixed)
            {
                start.push_attribute(("cm", "1"));
            }
            let CellEncoding { kind, value } =
                CellEncoding::new(cell.value, cell.formula.is_some())?;
            if let Some(kind) = kind {
                start.push_attribute(("t", kind));
            }
            write_event(writer, Event::Start(start))?;
            if let Some(formula) = cell.formula {
                let formula = stored_formulas
                    .get(&address)
                    .map_or_else(|| formula.trim_start_matches('='), String::as_str);
                if let Some(last) = spills.get(&address) {
                    let mut start = BytesStart::new("f");
                    start.push_attribute(("t", "array"));
                    let range = format!("{address}:{last}");
                    start.push_attribute(("ref", range.as_str()));
                    write_event(writer, Event::Start(start))?;
                    write_event(
                        writer,
                        Event::Text(BytesText::new(formula.trim_start_matches('='))),
                    )?;
                    write_event(writer, Event::End(BytesEnd::new("f")))?;
                } else if let Some(role) = shared.get(address) {
                    let mut start = BytesStart::new("f");
                    start.push_attribute(("t", "shared"));
                    let index = match role {
                        SharedCell::Master { index, .. } | SharedCell::Follower { index } => {
                            index.to_string()
                        }
                    };
                    start.push_attribute(("si", index.as_str()));
                    if let SharedCell::Master { first, last, .. } = role {
                        let range = format!("{first}:{last}");
                        start.push_attribute(("ref", range.as_str()));
                        write_event(writer, Event::Start(start))?;
                        write_event(
                            writer,
                            Event::Text(BytesText::new(formula.trim_start_matches('='))),
                        )?;
                        write_event(writer, Event::End(BytesEnd::new("f")))?;
                    } else {
                        write_event(writer, Event::Empty(start))?;
                    }
                } else {
                    element(writer, "f", formula.trim_start_matches('='))?;
                }
            }
            if let Some(value) = value {
                if kind == Some("inlineStr") {
                    write_event(writer, Event::Start(BytesStart::new("is")))?;
                    let mut t = BytesStart::new("t");
                    t.push_attribute(("xml:space", "preserve"));
                    write_event(writer, Event::Start(t))?;
                    write_event(writer, Event::Text(BytesText::new(&value)))?;
                    write_event(writer, Event::End(BytesEnd::new("t")))?;
                    write_event(writer, Event::End(BytesEnd::new("is")))?;
                } else {
                    element(writer, "v", &value)?;
                }
            }
            write_event(writer, Event::End(BytesEnd::new("c")))?;
        }
        write_event(writer, Event::End(BytesEnd::new("row")))?;
    }
    Ok(())
}

/// Resolved OOXML type and payload for one canonical source cell.
struct CellEncoding<'a> {
    kind: Option<&'static str>,
    value: Option<Cow<'a, str>>,
}

impl<'a> CellEncoding<'a> {
    fn new(value: CellValueRef<'a>, has_formula: bool) -> Result<Self, IoError> {
        let (kind, value) = match value {
            CellValueRef::Blank => (None, None),
            CellValueRef::Number(n) => {
                if !n.is_finite() {
                    return Err(IoError::Unsupported(
                        crate::WorkbookFeatureError::NonfiniteFormulaCache,
                    ));
                }
                (None, Some(Cow::Owned(n.to_string())))
            }
            CellValueRef::Text(text) => (
                Some(if has_formula { "str" } else { "inlineStr" }),
                Some(crate::spreadsheet_string::encode(text)),
            ),
            CellValueRef::Boolean(b) => (Some("b"), Some(Cow::Borrowed(if b { "1" } else { "0" }))),
            CellValueRef::Error(e) => (Some("e"), Some(Cow::Owned(e.to_string()))),
        };
        Ok(Self { kind, value })
    }
}

#[cfg(test)]
mod custom_row_tests {
    use super::{BTreeMap, IoError, SharedExport, StyleExport, Writer, write_cells};
    use crate::test_support::Worksheet;

    #[test]
    fn worksheet_encoder_rejects_invalid_custom_rows_without_a_plan() {
        for row in [crate::MAX_ROWS, u32::MAX] {
            let mut source = Worksheet::new("Data").unwrap();
            source.rows.insert(row);
            let context = crate::StyleContext::default();
            let styles = StyleExport::new(&context).unwrap();
            let shared = SharedExport::default();
            let mut writer = Writer::new(Vec::new());
            let result = write_cells(
                &mut writer,
                &source,
                &styles,
                &shared,
                &BTreeMap::new(),
                &BTreeMap::new(),
            );
            assert!(matches!(result, Err(IoError::Model(_))), "row={row}");
            assert!(writer.into_inner().is_empty());
        }
    }
}
