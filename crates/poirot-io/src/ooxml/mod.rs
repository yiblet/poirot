//! Native XLSX codec. Start with `read_xlsx` or `write_xlsx`.
//! Depends on: workbook records, OPC relationships, ZIP and XML.

mod read_xlsx;
mod write_xlsx;

mod package;
mod worksheet;

mod dynamic;
pub(crate) mod formula;
mod metadata;
mod relationships;
mod spill;
mod styles;
mod table;
mod text;
mod workbook;
mod workbook_metadata;
mod worksheet_filter;
mod xml;

pub(crate) use read_xlsx::read_xlsx;
pub(crate) use spill::validate_spills;
pub(crate) use table::{WorkbookTables, charge_filter_columns, charge_table};
pub(crate) use write_xlsx::write_xlsx;
