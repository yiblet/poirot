//! Bounded OOXML import and export coordination.
mod budget;
mod dynamic;
mod entry_writer;
mod export_package;
mod metadata;
mod styles;
pub(crate) use styles::read_styles;
mod package;
pub(crate) use metadata::apply_workbook_metadata;
mod shared;
mod shared_import;
mod shared_translation;
mod spill;
mod table_export;
mod table_import;
pub(crate) use table_import::read_sheet_tables;
mod text;
mod workbook;
mod worksheet_export;
mod worksheet_import;
pub(crate) use spill::{apply_sheet_spills, validate_spills};
mod xml;
pub(crate) use package::ImportPackage;
pub(crate) use text::shared_strings;
pub(crate) use worksheet_import::decode_worksheet;

pub(crate) use export_package::write_package;

// Stored spellings for modern reference syntax.
pub(crate) mod formula;
