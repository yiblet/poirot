//! Dynamic-array cell metadata used to distinguish spills from fixed arrays.
use super::{
    package::Package,
    xml::{attr, events, write_event, xml},
};
use crate::IoError;
use quick_xml::{
    NsReader, Writer,
    events::{BytesStart, Event},
    name::ResolveResult,
};

/// Add the dynamic-array cell metadata and its package declarations.
/// Structure follows MS-XLSX CT_DynamicArrayProperties and SpreadsheetML
/// CT_Metadata; <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/>
/// and <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.metadata>.
/// Original implementation; no upstream code or fixtures reused. All spill anchors
/// refer to the same reusable metadata record.
pub(super) fn add_metadata(package: &mut Package) -> Result<(), IoError> {
    package.insert("xl/metadata.xml".into(), br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xlrd="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata"><metadataTypes count="1"><metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray" fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#.to_vec());
    for (path, root, tag, attributes) in [
        (
            "[Content_Types].xml",
            "Types",
            "Override",
            vec![
                ("PartName", "/xl/metadata.xml"),
                (
                    "ContentType",
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml",
                ),
            ],
        ),
        (
            "xl/_rels/workbook.xml.rels",
            "Relationships",
            "Relationship",
            vec![
                ("Id", "poirotDynamicMetadata"),
                (
                    "Type",
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata",
                ),
                ("Target", "metadata.xml"),
            ],
        ),
    ] {
        let source = package.get(path).ok_or_else(|| {
            IoError::Xml(crate::XmlCodecError::MissingGeneratedPart { path: path.into() })
        })?;
        let mut reader = events(source);
        let mut writer = Writer::new(Vec::new());
        loop {
            let event = reader.read_event().map_err(xml)?;
            if let Event::End(end) = &event
                && end.local_name().as_ref() == root
            {
                let mut start = BytesStart::new(tag);
                for attribute in &attributes {
                    start.push_attribute(*attribute);
                }
                write_event(&mut writer, Event::Empty(start))?;
            }
            if matches!(event, Event::Eof) {
                break;
            }
            write_event(&mut writer, event.into_owned())?;
        }
        package.insert(path.into(), writer.into_inner());
    }
    Ok(())
}

/// Read the one-based cell metadata slots whose XLDAPR payload marks a dynamic array.
/// See MS-XLSX sections 2.2.4.4 and 2.6.208 for the metadata type and payload.
pub(crate) fn dynamic_cell_slots(bytes: &[u8]) -> Result<Vec<bool>, IoError> {
    let mut reader = NsReader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0usize;
    let mut types = Vec::new();
    let mut properties = Vec::new();
    let mut slots = Vec::new();
    let mut dynamic_properties = false;
    let mut cell_records = false;
    let append = |states: &mut Vec<bool>, value| -> Result<(), IoError> {
        states
            .try_reserve(1)
            .map_err(|source| IoError::Allocation(crate::AllocationError::ArrayMetadata(source)))?;
        // SAFETY: The successful reservation above provides one slot.
        states.push(value);
        Ok(())
    };
    loop {
        match reader.read_event().map_err(xml)? {
            Event::Start(start) => {
                match (depth, start.local_name().as_ref()) {
                    (2, "metadataType") => {
                        append(
                            &mut types,
                            attr(&start, "name")?.as_deref() == Some("XLDAPR"),
                        )?;
                    }
                    (1, "futureMetadata") => {
                        dynamic_properties = attr(&start, "name")?.as_deref() == Some("XLDAPR");
                    }
                    (2, "bk") if dynamic_properties => append(&mut properties, false)?,
                    (5, "dynamicArrayProperties")
                        if dynamic_properties
                            && matches!(
                                reader.resolver().resolve_element(start.name()).0,
                                ResolveResult::Bound(ns)
                                    if ns.as_ref() == "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray"
                            ) =>
                    {
                        if let Some(property) = properties.last_mut() {
                            *property =
                                matches!(attr(&start, "fDynamic")?.as_deref(), Some("1" | "true"));
                        }
                    }
                    (1, "cellMetadata") => cell_records = true,
                    (2, "bk") if cell_records => append(&mut slots, false)?,
                    (3, "rc") if cell_records => {
                        let kind = attr(&start, "t")?
                            .and_then(|text| text.parse::<usize>().ok())
                            .and_then(|index| index.checked_sub(1));
                        let payload =
                            attr(&start, "v")?.and_then(|text| text.parse::<usize>().ok());
                        if let Some(slot) = slots.last_mut() {
                            *slot |= kind.and_then(|index| types.get(index)) == Some(&true)
                                && payload.and_then(|index| properties.get(index)) == Some(&true);
                        }
                    }
                    _ => {}
                }
                depth = depth.saturating_add(1);
            }
            Event::End(end) => {
                depth = depth.saturating_sub(1);
                match (depth, end.local_name().as_ref()) {
                    (1, "futureMetadata") => dynamic_properties = false,
                    (1, "cellMetadata") => cell_records = false,
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(slots)
}

#[cfg(test)]
mod tests {
    use super::dynamic_cell_slots;

    #[test]
    fn dynamic_cells_require_an_active_xldapr_payload() {
        let bytes = br#"<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
            xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray">
          <metadataTypes><metadataType name="other"/><metadataType name="XLDAPR"/></metadataTypes>
          <futureMetadata name="other"><bk/></futureMetadata>
          <futureMetadata name="XLDAPR">
            <bk><extLst><ext><xda:dynamicArrayProperties fDynamic="0"/></ext></extLst></bk>
            <bk><extLst><ext><xda:dynamicArrayProperties fDynamic="true"/></ext></extLst></bk>
          </futureMetadata>
          <cellMetadata>
            <bk><rc t="1" v="1"/></bk>
            <bk><rc t="2" v="0"/></bk>
            <bk><rc t="2" v="1"/></bk>
            <bk><rc t="2" v="99"/></bk>
          </cellMetadata>
        </metadata>"#;
        assert_eq!(
            dynamic_cell_slots(bytes).unwrap(),
            [false, false, true, false]
        );
    }
}
