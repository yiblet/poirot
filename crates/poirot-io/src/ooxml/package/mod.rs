//! Bounded ZIP access and package-level XLSX parts.
//! Depends on: OPC relationships, workbook records and shared XML primitives.

mod budget;
mod entry_writer;
mod export_package;
mod import_package;
mod parts;

pub(super) use export_package::ExportPackage;
pub(super) use import_package::ImportPackage;
pub(super) use parts::{
    CORE_PATH, CORE_XML, METADATA_PATH, STYLES_PATH, THEME_PATH, WORKBOOK_PATH, sheet_target,
    write_content_types, write_root_relationships, write_workbook_relationships,
};
