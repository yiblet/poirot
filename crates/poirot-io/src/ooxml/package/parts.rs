//! Content types and package relationships for a fresh XLSX archive.

use crate::IoError;
use crate::data::{SheetSource, WorkbookSource};
use crate::ooxml::relationships::{PACKAGE_REL_NS, start_relationships, write_relationship};
use crate::ooxml::table_export;
use crate::ooxml::workbook::sheet_relationship;
use crate::ooxml::xml::{OFFICE_REL_NS, empty, write_event, xml_writer};
use quick_xml::events::{BytesEnd, BytesStart, Event};
use std::io::Write;

const CONTENT_TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
pub(in crate::ooxml) const WORKBOOK_PATH: &str = "xl/workbook.xml";
pub(in crate::ooxml) const STYLES_PATH: &str = "xl/styles.xml";
pub(in crate::ooxml) const THEME_PATH: &str = "xl/theme/poirot.xml";
pub(in crate::ooxml) const METADATA_PATH: &str = "xl/metadata.xml";
pub(in crate::ooxml) const CORE_PATH: &str = "docProps/core.xml";
pub(in crate::ooxml) const CORE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"/>"#;

/// Return the worksheet part path relative to the workbook.
pub(in crate::ooxml) fn sheet_target(number: usize) -> String {
    format!("worksheets/sheet{number}.xml")
}

/// Declare the content types for all parts in the generated archive.
pub(in crate::ooxml) fn write_content_types(
    output: impl Write,
    workbook: &impl WorkbookSource,
    sheets: usize,
    theme: bool,
    metadata: bool,
) -> Result<(), IoError> {
    let mut writer = xml_writer(output)?;
    let mut root = BytesStart::new("Types");
    root.push_attribute(("xmlns", CONTENT_TYPES_NS));
    write_event(&mut writer, Event::Start(root))?;
    for (extension, content_type) in [
        (
            "rels",
            "application/vnd.openxmlformats-package.relationships+xml",
        ),
        ("xml", "application/xml"),
    ] {
        empty(
            &mut writer,
            "Default",
            &[("Extension", extension), ("ContentType", content_type)],
        )?;
    }
    let mut override_type = |path: &str, content_type: &str| {
        let path = format!("/{path}");
        empty(
            &mut writer,
            "Override",
            &[("PartName", &path), ("ContentType", content_type)],
        )
    };
    override_type(
        WORKBOOK_PATH,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    )?;
    override_type(
        CORE_PATH,
        "application/vnd.openxmlformats-package.core-properties+xml",
    )?;
    override_type(
        STYLES_PATH,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml",
    )?;
    for number in 1..=sheets {
        override_type(
            &format!("xl/{}", sheet_target(number)),
            "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml",
        )?;
    }
    for table in workbook.sheets().flat_map(SheetSource::tables) {
        override_type(
            &format!("xl/{}", table_export::target(table)),
            table_export::TABLE_CONTENT,
        )?;
    }
    if theme {
        override_type(
            THEME_PATH,
            "application/vnd.openxmlformats-officedocument.theme+xml",
        )?;
    }
    if metadata {
        override_type(
            METADATA_PATH,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml",
        )?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("Types")))
}

/// Link the package root to the workbook and core properties.
pub(in crate::ooxml) fn write_root_relationships(output: &mut dyn Write) -> Result<(), IoError> {
    let mut writer = start_relationships(output)?;
    write_relationship(
        &mut writer,
        "rIdWorkbook",
        &format!("{OFFICE_REL_NS}/officeDocument"),
        WORKBOOK_PATH,
    )?;
    write_relationship(
        &mut writer,
        "rIdCore",
        &format!("{PACKAGE_REL_NS}/metadata/core-properties"),
        CORE_PATH,
    )?;
    write_event(&mut writer, Event::End(BytesEnd::new("Relationships")))
}

/// Link the workbook to its sheets and supporting parts.
pub(in crate::ooxml) fn write_workbook_relationships(
    output: impl Write,
    sheets: usize,
    theme: bool,
    metadata: bool,
) -> Result<(), IoError> {
    let mut writer = start_relationships(output)?;
    for number in 1..=sheets {
        write_relationship(
            &mut writer,
            &sheet_relationship(number),
            &format!("{OFFICE_REL_NS}/worksheet"),
            &sheet_target(number),
        )?;
    }
    write_relationship(
        &mut writer,
        "rIdStyles",
        &format!("{OFFICE_REL_NS}/styles"),
        "styles.xml",
    )?;
    if theme {
        write_relationship(
            &mut writer,
            "poirotTheme",
            &format!("{OFFICE_REL_NS}/theme"),
            &format!("/{THEME_PATH}"),
        )?;
    }
    if metadata {
        write_relationship(
            &mut writer,
            "poirotDynamicMetadata",
            &format!("{OFFICE_REL_NS}/sheetMetadata"),
            "metadata.xml",
        )?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("Relationships")))
}
