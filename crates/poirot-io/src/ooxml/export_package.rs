//! Author the parts of a fresh XLSX package under the caller's output budgets.
use super::budget::{SizeCounter, next_total};
use super::entry_writer::EntryWriter;
use super::styles::{StyleExport, validate_theme};
use super::table_export;
use super::workbook::{sheet_relationship, write_workbook};
use super::worksheet_export::WorksheetExport;
use super::xml::{OFFICE_REL_NS, empty, write_event, xml, xml_writer};
use crate::WriteOptions;
use crate::data::{SheetSource, WorkbookSource};
use crate::{ExportLimitError, IoError, ModelError, SheetVisibility, WorkbookFeatureError};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, Event},
};
use std::{
    collections::BTreeSet,
    io::{Cursor, Write},
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const CONTENT_TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const PACKAGE_REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const WORKBOOK_PATH: &str = "xl/workbook.xml";
const STYLES_PATH: &str = "xl/styles.xml";
const THEME_PATH: &str = "xl/theme/poirot.xml";
const METADATA_PATH: &str = "xl/metadata.xml";
const CORE_PATH: &str = "docProps/core.xml";
const CORE_XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties"/>"#;

/// ZIP writer that checks each part's expanded size before compression.
struct ExportPackage {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    options: WriteOptions,
    total: u64,
}

impl ExportPackage {
    fn new(options: WriteOptions, count: usize) -> Result<Self, IoError> {
        if count > options.max_zip_entries {
            return Err(IoError::Limit(ExportLimitError::EntryCount {
                requested: count,
                limit: options.max_zip_entries,
            }));
        }
        Ok(Self {
            zip: ZipWriter::new(Cursor::new(Vec::new())),
            options,
            total: 0,
        })
    }

    fn start_part(&mut self, path: &str) -> Result<(), IoError> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.zip.start_file(path, options).map_err(xml)
    }

    fn add_bytes(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.total =
            next_total(bytes.len() as u64, self.total, self.options).map_err(IoError::Limit)?;
        self.start_part(path)?;
        self.zip.write_all(bytes)?;
        Ok(())
    }

    fn add_xml(
        &mut self,
        path: &str,
        write: impl Fn(&mut dyn Write) -> Result<(), IoError>,
    ) -> Result<(), IoError> {
        let mut size = SizeCounter::default();
        write(&mut size)?;
        next_total(size.0, self.total, self.options).map_err(IoError::Limit)?;
        self.start_part(path)?;
        let mut writer = EntryWriter::new(&mut self.zip, self.options, self.total);
        let result = write(&mut writer);
        self.total = writer.finish(result)?;
        Ok(())
    }

    fn finish(self) -> Result<Vec<u8>, IoError> {
        let output = self.zip.finish().map_err(xml)?.into_inner();
        if output.len() as u64 > self.options.max_output_bytes {
            return Err(IoError::Limit(ExportLimitError::OutputBytes {
                requested: output.len() as u64,
                limit: self.options.max_output_bytes,
            }));
        }
        Ok(output)
    }
}

/// Author the final package directly using SpreadsheetML parts and OPC relationships.
/// References describe the format. No upstream implementation or examples are copied.
/// <https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/structure-of-a-spreadsheetml-document>
/// <https://ecma-international.org/publications-and-standards/standards/ecma-376/>
pub(crate) fn write_package(
    workbook: &impl WorkbookSource,
    options: WriteOptions,
) -> Result<Vec<u8>, IoError> {
    let sheet_count = workbook.sheets().len();
    let active = workbook
        .sheets()
        .position(|s| s.presentation().visibility == SheetVisibility::Visible)
        .ok_or(IoError::Unsupported(
            WorkbookFeatureError::MissingVisibleWorksheet,
        ))?;

    let default_styles = crate::StyleContext::default();
    let context = workbook.style_context().unwrap_or(&default_styles);
    let theme = context.theme();
    let metadata = workbook.sheets().any(|sheet| {
        sheet
            .spill_extents()
            .any(|(anchor, _)| sheet.saved_array_kind(anchor) != Some(crate::SavedArrayKind::Fixed))
            || sheet.cells().any(|(address, _)| {
                sheet.spill_owner(address).is_some_and(|anchor| {
                    sheet.saved_array_kind(anchor) != Some(crate::SavedArrayKind::Fixed)
                })
            })
    });
    // Content types, two relationship parts, core properties, workbook, and styles.
    let parts = 6 + usize::from(theme.is_some()) + usize::from(metadata);
    let count = workbook.sheets().try_fold(parts, |count, sheet| {
        let tables = sheet.tables();
        count
            .checked_add(1)
            .and_then(|count| count.checked_add(tables.len()))
            .and_then(|count| count.checked_add(usize::from(!tables.is_empty())))
            .ok_or(IoError::Limit(ExportLimitError::ExportPackageSizeOverflow))
    })?;
    let mut package = ExportPackage::new(options, count)?;

    let mut names = BTreeSet::new();
    let mut styles = StyleExport::new(context)?;
    for sheet in workbook.sheets() {
        validate_sheet_name(sheet.name())?;
        if !names.insert(sheet.name().to_lowercase()) {
            return Err(ModelError::DuplicateWorksheetName {
                name: sheet.name().into(),
            }
            .into());
        }
        for (_, cell) in sheet.cells() {
            if let Some(style) = cell.style {
                styles.register(style)?;
            }
        }
    }

    package.add_xml("[Content_Types].xml", |out| {
        write_content_types(out, workbook, sheet_count, theme.is_some(), metadata)
    })?;
    package.add_xml("_rels/.rels", write_root_relationships)?;
    package.add_bytes(CORE_PATH, CORE_XML)?;
    package.add_xml(WORKBOOK_PATH, |out| write_workbook(out, workbook, active))?;
    package.add_xml("xl/_rels/workbook.xml.rels", |out| {
        write_workbook_relationships(out, sheet_count, theme.is_some(), metadata)
    })?;
    package.add_xml(STYLES_PATH, |out| styles.execute(out, context).map(|_| ()))?;
    if let Some(theme) = theme {
        validate_theme(theme)?;
        package.add_bytes(THEME_PATH, theme)?;
    }
    if metadata {
        package.add_bytes(METADATA_PATH, super::dynamic::XML)?;
    }
    for (index, sheet) in workbook.sheets().enumerate() {
        // SAFETY: The index is strictly less than the length of the sheet iterator.
        let target = sheet_target(index + 1);
        let path = format!("xl/{target}");
        let encoded = WorksheetExport::new(sheet, index == active)?;
        package.add_xml(&path, |out| encoded.write(out, &styles))?;
        if !sheet.tables().is_empty() {
            package.add_xml(&crate::opc::relationship_part(&path), |out| {
                table_export::write_relationships(out, sheet.tables())
            })?;
            for table in sheet.tables() {
                package.add_xml(&format!("xl/{}", table_export::target(table)), |out| {
                    table_export::write_table(out, table)
                })?;
            }
        }
    }
    package.finish()
}

fn validate_sheet_name(name: &str) -> Result<(), ModelError> {
    // A custom source can bypass the model's worksheet creation checks.
    if name.is_empty()
        || name.encode_utf16().count() > 31
        || name.contains([':', '\\', '/', '?', '*', '[', ']'])
        || name.chars().any(|c| {
            matches!(
                c,
                '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}'
            )
        })
        || name.starts_with('\'')
        || name.ends_with('\'')
    {
        return Err(ModelError::InvalidWorksheetName { name: name.into() });
    }
    Ok(())
}

fn sheet_target(number: usize) -> String {
    format!("worksheets/sheet{number}.xml")
}

fn write_content_types(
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

pub(super) fn start_relationships(output: impl Write) -> Result<Writer<impl Write>, IoError> {
    let mut writer = xml_writer(output)?;
    let mut root = BytesStart::new("Relationships");
    root.push_attribute(("xmlns", PACKAGE_REL_NS));
    write_event(&mut writer, Event::Start(root))?;
    Ok(writer)
}

pub(super) fn write_relationship(
    writer: &mut Writer<impl Write>,
    id: &str,
    kind: &str,
    target: &str,
) -> Result<(), IoError> {
    empty(
        writer,
        "Relationship",
        &[("Id", id), ("Type", kind), ("Target", target)],
    )
}

fn write_root_relationships(output: &mut dyn Write) -> Result<(), IoError> {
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

fn write_workbook_relationships(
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

#[cfg(test)]
mod tests {
    use super::ExportPackage;
    use crate::test_support::Workbook;
    use crate::{ExportLimitError, IoError, ModelError, WriteOptions, write_xlsx_to_buffer};
    use std::cell::Cell;

    #[test]
    fn zip_entry_budget_checks_actual_bytes_after_the_sizing_pass() {
        let mut package = ExportPackage::new(
            WriteOptions {
                max_zip_entry_bytes: 3,
                ..WriteOptions::default()
            },
            1,
        )
        .unwrap();
        let measured = Cell::new(false);
        let result = package.add_xml("test.xml", |out| {
            let bytes: &[u8] = if measured.replace(true) {
                b"long"
            } else {
                b"a"
            };
            out.write_all(bytes)?;
            Ok(())
        });
        assert!(matches!(
            result,
            Err(IoError::Limit(ExportLimitError::PackageBytes {
                entry_bytes: 4,
                entry_limit: 3,
                ..
            }))
        ));
    }

    #[test]
    fn custom_workbook_sources_cannot_export_invalid_or_duplicate_sheet_names() {
        for name in ["", "'leading", "trailing'", "wrong/name", "bad\u{1}xml"] {
            let mut workbook = Workbook::new();
            workbook.add_sheet(name).unwrap();
            assert!(
                matches!(write_xlsx_to_buffer(&workbook), Err(IoError::Model(
                    ModelError::InvalidWorksheetName { name: rejected },
                )) if rejected == name),
                "{name:?}"
            );
        }

        let mut workbook = Workbook::new();
        workbook.add_sheet("Étage").unwrap();
        workbook.add_sheet("étage").unwrap();
        assert!(
            matches!(write_xlsx_to_buffer(&workbook), Err(IoError::Model(
                ModelError::DuplicateWorksheetName { name },
            )) if name == "étage")
        );
    }
}
