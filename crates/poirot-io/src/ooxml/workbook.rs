//! Borrowed workbook metadata projection and XML execution.
use super::formula::stored_formula;
use super::xml::{events, write_event, xml};
use crate::DateSystem;
use crate::IoError;
use crate::data::{SheetSource, WorkbookSource};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};
use std::io::Write;

/// Borrowed backend workbook XML plus canonical source metadata to restore.
pub(super) struct WorkbookPatch<'a, B: WorkbookSource> {
    /// Original backend-generated workbook XML.
    pub(super) bytes: &'a [u8],
    /// Canonical source supplying names and workbook metadata.
    pub(super) workbook: &'a B,
}

fn write_names<W: Write>(
    writer: &mut Writer<W>,
    workbook: &impl WorkbookSource,
) -> Result<(), IoError> {
    if workbook.named_ranges().is_empty()
        && workbook
            .sheets()
            .iter()
            .all(|sheet| sheet.auto_filter().is_none())
    {
        return Ok(());
    }
    write_event(writer, Event::Start(BytesStart::new("definedNames")))?;
    for name in workbook.named_ranges() {
        let mut start = BytesStart::new("definedName");
        start.push_attribute(("name", name.name.as_str()));
        let scope = name.sheet_scope.map(|i| i.to_string());
        if let Some(scope) = &scope {
            start.push_attribute(("localSheetId", scope.as_str()));
        }
        write_event(writer, Event::Start(start))?;
        let formula = stored_formula(&name.formula)?;
        write_event(writer, Event::Text(BytesText::new(&formula)))?;
        write_event(writer, Event::End(BytesEnd::new("definedName")))?;
    }
    for (index, sheet) in workbook.sheets().iter().enumerate() {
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
        write_event(writer, Event::Start(start))?;
        write_event(writer, Event::Text(BytesText::new(&formula)))?;
        write_event(writer, Event::End(BytesEnd::new("definedName")))?;
    }
    write_event(writer, Event::End(BytesEnd::new("definedNames")))
}
impl<B: WorkbookSource> WorkbookPatch<'_, B> {
    /// Rewrite workbook XML with the canonical metadata selected for export.
    pub(super) fn execute<W: Write>(&self, output: W) -> Result<W, IoError> {
        let Self { bytes, workbook } = *self;
        let mut reader = events(bytes);
        let mut writer = Writer::new(output);
        let mut names = false;
        loop {
            let event = reader.read_event().map_err(xml)?;
            match &event {
                Event::Start(e) if e.local_name().as_ref() == "workbookPr" => {
                    let mut start = BytesStart::new(e.name().as_ref().to_owned());
                    for a in e.attributes() {
                        let a = a.map_err(xml)?;
                        if a.key.as_ref() != "date1904" {
                            start.push_attribute(a);
                        }
                    }
                    start.push_attribute((
                        "date1904",
                        if workbook.date_system() == DateSystem::Excel1904 {
                            "1"
                        } else {
                            "0"
                        },
                    ));
                    write_event(&mut writer, Event::Start(start))?;
                    continue;
                }
                Event::Start(e) if e.local_name().as_ref() == "calcPr" && !names => {
                    write_names(&mut writer, workbook)?;
                    names = true;
                }
                Event::End(e) if e.local_name().as_ref() == "workbook" && !names => {
                    write_names(&mut writer, workbook)?;
                    names = true;
                }
                Event::Eof => break,
                _ => {}
            }
            write_event(&mut writer, event.into_owned())?;
        }
        Ok(writer.into_inner())
    }
}
