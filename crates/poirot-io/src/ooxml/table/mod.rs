//! Table records and their SpreadsheetML storage mappings.
//! Depends on: table model, decoded worksheet records, formula storage and XML codecs.

mod auto_filter_projection;
mod decode;
mod encode;
mod filtered_rows;
mod source_payload;
mod workbook_tables;

pub(super) use decode::{decode_table, read_filter};
pub(super) use encode::{write_filter, write_table};
pub(super) use filtered_rows::recover_table_filtered_rows;
pub(crate) use source_payload::{charge_filter_columns, charge_table};
pub(crate) use workbook_tables::WorkbookTables;
