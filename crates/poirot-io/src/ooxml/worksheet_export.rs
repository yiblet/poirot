//! Write sparse worksheet records and typed saved values to SpreadsheetML.
use super::xml::{MAIN_NS, element, empty, write_event, xml_writer};
use crate::CellAddress;
use crate::IoError;
use crate::data::{CellValueRef, SheetSource};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};
use std::{borrow::Cow, collections::BTreeMap, io::Write};

/// A worksheet and its prepared formula and range metadata for XML authoring.
pub(super) struct WorksheetExport<'a, S: SheetSource> {
    sheet: &'a S,
    shared: super::shared::SharedExport,
    spills: BTreeMap<CellAddress, CellAddress>,
    stored_formulas: BTreeMap<CellAddress, String>,
    dimension: String,
    active: bool,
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
                Some(super::text::encode(text)),
            ),
            CellValueRef::Boolean(b) => (Some("b"), Some(Cow::Borrowed(if b { "1" } else { "0" }))),
            CellValueRef::Error(e) => (Some("e"), Some(Cow::Owned(e.to_string()))),
        };
        Ok(Self { kind, value })
    }
}

fn write_cells(
    writer: &mut Writer<impl Write>,
    sheet: &impl SheetSource,
    styles: &super::styles::StyleExport<'_>,
    shared: &super::shared::SharedExport,
    spills: &BTreeMap<CellAddress, CellAddress>,
    stored_formulas: &BTreeMap<CellAddress, String>,
) -> Result<(), IoError> {
    let mut rows = sheet.rows().peekable();
    let mut cells = sheet.cells().peekable();
    while let Some(index) = match (rows.peek(), cells.peek()) {
        (Some((row, _)), Some((at, _))) => Some((*row).min(at.row)),
        (Some((row, _)), None) => Some(*row),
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
        let visibility = rows
            .next_if(|(row, _)| *row == index)
            .map(|(_, visibility)| visibility)
            .unwrap_or_default();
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
                        super::shared::SharedCell::Master { index, .. }
                        | super::shared::SharedCell::Follower { index } => index.to_string(),
                    };
                    start.push_attribute(("si", index.as_str()));
                    if let super::shared::SharedCell::Master { first, last, .. } = role {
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
impl<'a, S: SheetSource> WorksheetExport<'a, S> {
    /// Prepare checked range and formula metadata for both XML passes.
    pub(super) fn new(sheet: &'a S, active: bool) -> Result<Self, IoError> {
        let mut bounds: Option<(CellAddress, CellAddress)> = None;
        let mut stored_formulas = BTreeMap::new();
        for (address, cell) in sheet.cells() {
            address.validate()?;
            if let Some(formula) = cell.formula
                && let Cow::Owned(rewritten) = super::formula::stored_formula(formula)?
            {
                stored_formulas.insert(address, rewritten);
            }
            bounds = Some(bounds.map_or((address, address), |(first, last)| {
                (
                    CellAddress {
                        row: first.row.min(address.row),
                        col: first.col.min(address.col),
                    },
                    CellAddress {
                        row: last.row.max(address.row),
                        col: last.col.max(address.col),
                    },
                )
            }));
        }
        let dimension = match bounds {
            Some((first, last)) if first != last => format!("{first}:{last}"),
            Some((first, _)) => first.to_string(),
            None => "A1".into(),
        };
        Ok(Self {
            sheet,
            shared: super::shared::SharedExport::new(sheet)?,
            spills: super::spill::bounds(sheet)?,
            stored_formulas,
            dimension,
            active,
        })
    }

    /// Emit the worksheet and its canonical saved cells.
    pub(super) fn write(
        &self,
        output: impl Write,
        styles: &super::styles::StyleExport<'_>,
    ) -> Result<(), IoError> {
        let mut writer = xml_writer(output)?;
        let mut root = BytesStart::new("worksheet");
        root.push_attribute(("xmlns", MAIN_NS));
        write_event(&mut writer, Event::Start(root))?;

        if let Some([r, g, b]) = self.sheet.presentation().tab_color {
            write_event(&mut writer, Event::Start(BytesStart::new("sheetPr")))?;
            let color = format!("FF{r:02X}{g:02X}{b:02X}");
            empty(&mut writer, "tabColor", &[("rgb", &color)])?;
            write_event(&mut writer, Event::End(BytesEnd::new("sheetPr")))?;
        }
        empty(&mut writer, "dimension", &[("ref", &self.dimension)])?;
        write_event(&mut writer, Event::Start(BytesStart::new("sheetViews")))?;
        let mut view = BytesStart::new("sheetView");
        view.push_attribute(("workbookViewId", "0"));
        if self.active {
            view.push_attribute(("tabSelected", "1"));
        }
        write_event(&mut writer, Event::Empty(view))?;
        write_event(&mut writer, Event::End(BytesEnd::new("sheetViews")))?;
        empty(&mut writer, "sheetFormatPr", &[("defaultRowHeight", "15")])?;
        write_event(&mut writer, Event::Start(BytesStart::new("sheetData")))?;
        write_cells(
            &mut writer,
            self.sheet,
            styles,
            &self.shared,
            &self.spills,
            &self.stored_formulas,
        )?;
        write_event(&mut writer, Event::End(BytesEnd::new("sheetData")))?;
        write_event(&mut writer, Event::End(BytesEnd::new("worksheet")))
    }
}

#[cfg(test)]
mod custom_row_tests {
    use super::*;
    use crate::test_support::Worksheet;

    #[test]
    fn worksheet_encoder_rejects_invalid_custom_rows_without_a_plan() {
        for row in [crate::MAX_ROWS, u32::MAX] {
            let mut source = Worksheet::new("Data").unwrap();
            source.rows.insert(row);
            let context = crate::StyleContext::default();
            let styles = super::super::styles::StyleExport::new(&context).unwrap();
            let shared = super::super::shared::SharedExport::new(&source).unwrap();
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
