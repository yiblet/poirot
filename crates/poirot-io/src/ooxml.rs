//! Bounded OOXML import and export coordination.
mod budget;
mod dynamic;
pub(crate) use dynamic::read_metadata as read_array_metadata;
mod entry_writer;
mod export_package;
mod metadata;
mod styles;
pub(crate) use styles::read_styles;
mod package;
pub(crate) use metadata::read_workbook_metadata;
mod shared;
mod shared_import;
mod shared_translation;
mod spill;
mod table_export;
mod table_import;
pub(crate) use table_import::read_sheet_tables;
mod text;
mod workbook;
mod workbook_metadata;
mod worksheet_export;
mod worksheet_import;
mod worksheet_layout;
pub(crate) use spill::validate_spills;
mod xml;
pub(crate) use package::ImportPackage;
pub(crate) use text::shared_strings;
pub(crate) use worksheet_import::decode_worksheet;

pub(crate) use export_package::write_package;

// Stored spellings for modern reference syntax.
pub(crate) mod formula;
