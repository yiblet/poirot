//! Workbook records and storage-independent codec contracts.
//! Depends on: format-neutral file records.

mod cell_ref;
mod cell_value_ref;
mod sheet_source;
mod workbook_record;
mod workbook_sink;
mod workbook_source;

pub use cell_ref::CellRef;
pub use cell_value_ref::CellValueRef;
pub use sheet_source::SheetSource;
pub use workbook_record::WorkbookRecord;
pub use workbook_sink::WorkbookSink;
pub use workbook_source::WorkbookSource;
