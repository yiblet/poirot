//! Validate the workbook and assemble its XLSX parts in archive order.

use super::package::{
    CORE_PATH, CORE_XML, ExportPackage, METADATA_PATH, STYLES_PATH, THEME_PATH, WORKBOOK_PATH,
    sheet_target, write_content_types, write_root_relationships, write_workbook_relationships,
};
use super::styles::{StyleExport, validate_theme};
use super::table_export;
use super::workbook::write_workbook;
use super::worksheet::WorksheetExport;
use crate::data::{SheetSource, WorkbookSource};
use crate::{
    ExportLimitError, IoError, ModelError, SheetVisibility, WorkbookFeatureError, WriteOptions,
};
use std::collections::BTreeSet;

/// Author the final package directly using SpreadsheetML parts and OPC relationships.
/// References describe the format. No upstream implementation or examples are copied.
/// <https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/structure-of-a-spreadsheetml-document>
/// <https://ecma-international.org/publications-and-standards/standards/ecma-376/>
pub(crate) fn write_xlsx(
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

#[cfg(test)]
mod tests {
    use crate::test_support::Workbook;
    use crate::{IoError, ModelError, write_xlsx_to_buffer};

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
