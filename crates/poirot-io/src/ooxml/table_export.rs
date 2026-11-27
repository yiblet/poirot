//! Write worksheet table definitions and their package relationships.

use super::xml::{OFFICE_REL_NS, empty, write_event, xml_writer};
use crate::{IoError, WorksheetTable};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, Event},
};
use std::io::Write;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const TABLE_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
pub(super) const TABLE_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";

/// Return the table part name relative to the workbook directory.
pub(super) fn target(table: &WorksheetTable) -> String {
    format!("tables/table{}.xml", table.id)
}

/// Write relationships from one worksheet to its table parts.
pub(super) fn write_relationships(
    output: impl Write,
    tables: &[WorksheetTable],
) -> Result<(), IoError> {
    let mut writer = super::export_package::start_relationships(output)?;
    for table in tables {
        let id = format!("poirotTable{}", table.id);
        let target = format!("../{}", target(table));
        super::export_package::write_relationship(&mut writer, &id, TABLE_RELATIONSHIP, &target)?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("Relationships")))
}

/// Write the owning worksheet's list of table relationship IDs.
pub(super) fn write_parts(
    writer: &mut Writer<impl Write>,
    tables: &[WorksheetTable],
) -> Result<(), IoError> {
    if tables.is_empty() {
        return Ok(());
    }
    let count = tables.len().to_string();
    let mut root = BytesStart::new("tableParts");
    root.push_attribute(("count", count.as_str()));
    root.push_attribute(("xmlns:r", OFFICE_REL_NS));
    write_event(writer, Event::Start(root))?;
    for table in tables {
        let id = format!("poirotTable{}", table.id);
        empty(writer, "tablePart", &[("r:id", &id)])?;
    }
    write_event(writer, Event::End(BytesEnd::new("tableParts")))
}

/// Encode the persisted table and column identities without changing saved cell data.
pub(super) fn write_table(output: impl Write, table: &WorksheetTable) -> Result<(), IoError> {
    let mut writer = xml_writer(output)?;
    let id = table.id.to_string();
    let address = format!("{}:{}", table.first, table.last);
    let mut root = BytesStart::new("table");
    if let Some(name) = &table.name {
        root.push_attribute(("name", name.as_str()));
    }
    for attribute in [
        ("xmlns", MAIN),
        ("id", id.as_str()),
        ("displayName", table.display_name.as_str()),
        ("ref", address.as_str()),
        ("headerRowCount", if table.header_row { "1" } else { "0" }),
        ("totalsRowCount", if table.totals_row { "1" } else { "0" }),
    ] {
        root.push_attribute(attribute);
    }
    if table.insert_row {
        root.push_attribute(("insertRow", "1"));
    }
    write_event(&mut writer, Event::Start(root))?;
    let mut columns = BytesStart::new("tableColumns");
    let count = table.columns.len().to_string();
    columns.push_attribute(("count", count.as_str()));
    write_event(&mut writer, Event::Start(columns))?;
    for column in &table.columns {
        let mut node = BytesStart::new("tableColumn");
        let id = column.id.to_string();
        node.push_attribute(("id", id.as_str()));
        node.push_attribute(("name", column.name.as_str()));
        write_event(&mut writer, Event::Empty(node))?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("tableColumns")))?;
    write_event(&mut writer, Event::End(BytesEnd::new("table")))
}
