//! Bounded OOXML import and export coordination.
mod backend;
mod budget;
pub(crate) use backend::{backend_package, needs_backend_adapter};
mod dynamic;
mod entry_writer;
mod export_package;
mod metadata;
mod styles;
pub(crate) use styles::read_styles;
mod package;
pub(crate) use metadata::apply_workbook_metadata;
mod shared;
mod spill;
mod table_export;
mod table_import;
pub(crate) use table_import::read_sheet_tables;
mod text;
mod text_overlay;
mod workbook;
mod worksheet_export;
pub(crate) use spill::{apply_sheet_spills, validate_spills};
mod xml;
/// Checked OOXML package overlays used around backend conversion.
pub(crate) use text_overlay::{apply_sheet_text, shared_strings};

/// Checked OOXML package overlays used around backend conversion.
pub(crate) use package::ImportPackage;

pub(crate) use export_package::write_package;

// Stored spellings for modern reference syntax.
pub(crate) mod formula;
