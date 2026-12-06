//! Authoring for the canonical SpreadsheetML workbook part.
use super::formula::stored_formula;
use super::xml::{MAIN_NS, OFFICE_REL_NS, empty, write_event, xml_writer};
use crate::data::{SheetSource, WorkbookSource};
use crate::spreadsheet_string::encode_attribute;
use crate::{DateSystem, IoError, SheetVisibility};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use std::io::Write;

/// Write the workbook's views, sheets, and defined names in SpreadsheetML order.
pub(super) fn write_workbook(
    output: impl Write,
    workbook: &impl WorkbookSource,
    active: usize,
) -> Result<(), IoError> {
    let mut writer = xml_writer(output)?;
    let mut root = BytesStart::new("workbook");
    root.push_attribute(("xmlns", MAIN_NS));
    root.push_attribute(("xmlns:r", OFFICE_REL_NS));
    write_event(&mut writer, Event::Start(root))?;

    let date_1904 = if workbook.date_system() == DateSystem::Excel1904 {
        "1"
    } else {
        "0"
    };
    empty(&mut writer, "workbookPr", &[("date1904", date_1904)])?;
    write_event(&mut writer, Event::Start(BytesStart::new("bookViews")))?;
    let active = active.to_string();
    empty(
        &mut writer,
        "workbookView",
        &[("firstSheet", &active), ("activeTab", &active)],
    )?;
    write_event(&mut writer, Event::End(BytesEnd::new("bookViews")))?;

    write_event(&mut writer, Event::Start(BytesStart::new("sheets")))?;
    for (index, sheet) in workbook.sheets().enumerate() {
        // SAFETY: The index is strictly less than the length of the sheet iterator.
        let number = index + 1;
        let mut start = BytesStart::new("sheet");
        start.push_attribute(("name", encode_attribute(sheet.name())));
        let sheet_id = number.to_string();
        start.push_attribute(("sheetId", sheet_id.as_str()));
        match sheet.presentation().visibility {
            SheetVisibility::Visible => {}
            SheetVisibility::Hidden => start.push_attribute(("state", "hidden")),
            SheetVisibility::VeryHidden => start.push_attribute(("state", "veryHidden")),
        }
        let relationship = sheet_relationship(number);
        start.push_attribute(("r:id", relationship.as_str()));
        write_event(&mut writer, Event::Empty(start))?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("sheets")))?;

    let mut names = workbook.named_ranges().peekable();
    if names.peek().is_some() || workbook.sheets().any(|sheet| sheet.auto_filter().is_some()) {
        write_event(&mut writer, Event::Start(BytesStart::new("definedNames")))?;
        for name in names {
            let mut start = BytesStart::new("definedName");
            start.push_attribute(("name", encode_attribute(&name.name)));
            let scope = name.sheet_scope.map(|i| i.to_string());
            if let Some(scope) = &scope {
                start.push_attribute(("localSheetId", scope.as_str()));
            }
            write_event(&mut writer, Event::Start(start))?;
            let formula = stored_formula(&name.formula)?;
            write_event(&mut writer, Event::Text(BytesText::new(&formula)))?;
            write_event(&mut writer, Event::End(BytesEnd::new("definedName")))?;
        }
        for (index, sheet) in workbook.sheets().enumerate() {
            let Some(filter) = sheet.auto_filter() else {
                continue;
            };
            let mut start = BytesStart::new("definedName");
            let scope = index.to_string();
            start.push_attribute(("name", "_xlnm._FilterDatabase"));
            start.push_attribute(("localSheetId", scope.as_str()));
            start.push_attribute(("hidden", "1"));
            let name = sheet.name().replace('\'', "''");
            let formula = format!("'{name}'!{:#}:{:#}", filter.first, filter.last);
            write_event(&mut writer, Event::Start(start))?;
            write_event(&mut writer, Event::Text(BytesText::new(&formula)))?;
            write_event(&mut writer, Event::End(BytesEnd::new("definedName")))?;
        }
        write_event(&mut writer, Event::End(BytesEnd::new("definedNames")))?;
    }
    empty(
        &mut writer,
        "calcPr",
        &[("calcId", "124519"), ("fullCalcOnLoad", "1")],
    )?;
    write_event(&mut writer, Event::End(BytesEnd::new("workbook")))
}

/// Workbook-local relationship ID for a one-based worksheet number.
pub(super) fn sheet_relationship(number: usize) -> String {
    format!("rId{number}")
}
