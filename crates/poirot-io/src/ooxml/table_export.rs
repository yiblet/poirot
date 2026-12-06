//! Write worksheet table definitions and their package relationships.

use super::formula::stored_formula;
use super::xml::{OFFICE_REL_NS, empty, write_event, xml_writer};
use crate::spreadsheet_string::encode_attribute;
use crate::{CellAddress, IoError, TableFilterColumn, TotalsRowFunction, WorksheetTable};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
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
    let mut writer = super::relationships::start_relationships(output)?;
    for table in tables {
        let id = format!("poirotTable{}", table.id);
        let target = format!("../{}", target(table));
        super::relationships::write_relationship(&mut writer, &id, TABLE_RELATIONSHIP, &target)?;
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
        push_escaped_attr(&mut root, "name", name);
    }
    let display_name = encode_attribute(&table.display_name);
    for attribute in [
        ("xmlns", MAIN),
        ("id", id.as_str()),
        ("displayName", display_name.as_ref()),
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
    if let Some(filter) = &table.auto_filter {
        write_filter(&mut writer, filter.range, &filter.columns)?;
    }
    let mut columns = BytesStart::new("tableColumns");
    let count = table.columns.len().to_string();
    columns.push_attribute(("count", count.as_str()));
    write_event(&mut writer, Event::Start(columns))?;
    for column in &table.columns {
        let mut node = BytesStart::new("tableColumn");
        let id = column.id.to_string();
        node.push_attribute(("id", id.as_str()));
        push_escaped_attr(&mut node, "name", &column.name);
        if let Some(function) = column.totals_function {
            node.push_attribute(("totalsRowFunction", totals_function_name(function)));
        }
        if let Some(label) = &column.totals_label {
            push_escaped_attr(&mut node, "totalsRowLabel", label);
        }
        if column.calculated_formula.is_none() && column.totals_formula.is_none() {
            write_event(&mut writer, Event::Empty(node))?;
            continue;
        }
        write_event(&mut writer, Event::Start(node))?;
        if let Some(formula) = &column.calculated_formula {
            write_formula(
                &mut writer,
                "calculatedColumnFormula",
                formula.array,
                super::formula::stored_formula(&formula.text)?.as_ref(),
            )?;
        }
        if let Some(formula) = &column.totals_formula {
            write_formula(
                &mut writer,
                "totalsRowFormula",
                formula.array,
                &formula.text,
            )?;
        }
        write_event(&mut writer, Event::End(BytesEnd::new("tableColumn")))?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("tableColumns")))?;
    if let Some(style) = &table.style {
        let mut node = BytesStart::new("tableStyleInfo");
        if let Some(name) = &style.name {
            push_escaped_attr(&mut node, "name", name);
        }
        push_flag(&mut node, "showFirstColumn", style.show_first_column);
        push_flag(&mut node, "showLastColumn", style.show_last_column);
        push_flag(&mut node, "showRowStripes", style.show_row_stripes);
        push_flag(&mut node, "showColumnStripes", style.show_column_stripes);
        write_event(&mut writer, Event::Empty(node))?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("table")))
}

/// Write a table formula definition in the schema's text-only format.
fn write_formula(
    writer: &mut Writer<impl Write>,
    name: &str,
    array: Option<bool>,
    text: &str,
) -> Result<(), IoError> {
    let formula = stored_formula(text)?;
    let mut definition = BytesStart::new(name);
    push_flag(&mut definition, "array", array);
    write_event(writer, Event::Start(definition))?;
    write_event(writer, Event::Text(BytesText::new(&formula)))?;
    write_event(writer, Event::End(BytesEnd::new(name)))
}

/// Return the SpreadsheetML spelling for a configured total.
fn totals_function_name(function: TotalsRowFunction) -> &'static str {
    match function {
        TotalsRowFunction::None => "none",
        TotalsRowFunction::Average => "average",
        TotalsRowFunction::Count => "count",
        TotalsRowFunction::CountNumbers => "countNums",
        TotalsRowFunction::Max => "max",
        TotalsRowFunction::Min => "min",
        TotalsRowFunction::Sum => "sum",
        TotalsRowFunction::StandardDeviation => "stdDev",
        TotalsRowFunction::Variance => "var",
        TotalsRowFunction::Custom => "custom",
    }
}

/// Write an ST_Xstring attribute with both Excel and XML escaping.
fn push_escaped_attr(element: &mut BytesStart<'_>, key: &str, value: &str) {
    element.push_attribute((key, encode_attribute(value)));
}

/// Write an explicitly stored boolean without introducing missing attributes.
fn push_flag(element: &mut BytesStart<'_>, name: &str, value: Option<bool>) {
    if let Some(value) = value {
        element.push_attribute((name, if value { "1" } else { "0" }));
    }
}

/// Write AutoFilter controls and retained value criteria in schema order.
pub(super) fn write_filter<W: Write>(
    writer: &mut Writer<W>,
    range: Option<(CellAddress, CellAddress)>,
    columns: &[TableFilterColumn],
) -> Result<(), IoError> {
    let mut root = BytesStart::new("autoFilter");
    if let Some((first, last)) = range {
        let range = format!("{first}:{last}");
        root.push_attribute(("ref", range.as_str()));
    }
    if columns.is_empty() {
        return write_event(writer, Event::Empty(root));
    }
    write_event(writer, Event::Start(root))?;
    for column in columns {
        let mut node = BytesStart::new("filterColumn");
        let index = column.index.to_string();
        node.push_attribute(("colId", index.as_str()));
        push_flag(&mut node, "hiddenButton", column.hidden_button);
        push_flag(&mut node, "showButton", column.show_button);
        if let Some(filters) = &column.filters {
            write_event(writer, Event::Start(node))?;
            let mut values = BytesStart::new("filters");
            push_flag(&mut values, "blank", filters.blank);
            write_event(writer, Event::Start(values))?;
            for value in &filters.values {
                let mut selected = BytesStart::new("filter");
                selected.push_attribute(("val", encode_attribute(value)));
                write_event(writer, Event::Empty(selected))?;
            }
            write_event(writer, Event::End(BytesEnd::new("filters")))?;
            write_event(writer, Event::End(BytesEnd::new("filterColumn")))?;
        } else {
            write_event(writer, Event::Empty(node))?;
        }
    }
    write_event(writer, Event::End(BytesEnd::new("autoFilter")))
}
