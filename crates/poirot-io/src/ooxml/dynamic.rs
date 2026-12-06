//! Dynamic-array metadata for the canonical workbook package.

/// SpreadsheetML cell metadata shared by all saved spill anchors.
/// Structure follows MS-XLSX CT_DynamicArrayProperties and SpreadsheetML
/// CT_Metadata; <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/>
/// and <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.metadata>.
/// Original implementation; no upstream code or fixtures reused. All spill anchors
/// refer to the same reusable metadata record.
pub(super) const XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xlrd="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata"><metadataTypes count="1"><metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray" fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#;

use super::xml::{attr, children, spreadsheet_reader, xml};
use crate::{IoError, SavedArrayKind, WorkbookReadError};
use quick_xml::{
    NsReader,
    events::{BytesStart, Event},
    name::ResolveResult,
};

const DYNAMIC_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray";
const DYNAMIC_EXTENSION: &str = "{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}";

/// Resolve Excel's one-based cell metadata references for array formula anchors.
/// Excel's cm indexing, SpreadsheetML rc records and the XLDAPR extension are
/// documented by Microsoft. The decoder is original and uses no upstream code.
/// <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/2fd4e47f-0965-4c60-95bd-cff980b6c325>
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.metadatarecord>
/// <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/3dd44d53-847b-402f-a8c7-41a85024caf7>
pub(crate) fn read_metadata(bytes: Option<&[u8]>) -> Result<Vec<bool>, IoError> {
    let Some(bytes) = bytes else {
        return Ok(Vec::new());
    };
    let mut reader = spreadsheet_reader(bytes, "metadata")?;
    let mut types = Vec::new();
    let mut future = Vec::new();
    let mut cells = Vec::new();
    children(&mut reader, |reader, entry| {
        match entry.local_name().as_ref() {
            "metadataTypes" => children(reader, |reader, kind| {
                if kind.local_name().as_ref() == "metadataType" {
                    types.push(attr(&kind, "name")?);
                }
                reader.read_to_end(kind.name()).map_err(xml)?;
                Ok(())
            }),
            "futureMetadata" if attr(&entry, "name")?.as_deref() == Some("XLDAPR") => {
                children(reader, |reader, block| {
                    if block.local_name().as_ref() == "bk" {
                        future.push(read_dynamic_block(reader)?);
                    } else {
                        reader.read_to_end(block.name()).map_err(xml)?;
                    }
                    Ok(())
                })
            }
            "cellMetadata" => children(reader, |reader, block| {
                if block.local_name().as_ref() != "bk" {
                    reader.read_to_end(block.name()).map_err(xml)?;
                    return Ok(());
                }
                let mut records = Vec::new();
                children(reader, |reader, record| {
                    if record.local_name().as_ref() == "rc" {
                        records.push((index(&record, "t")?, index(&record, "v")?));
                    }
                    reader.read_to_end(record.name()).map_err(xml)?;
                    Ok(())
                })?;
                cells.push(records);
                Ok(())
            }),
            _ => {
                reader.read_to_end(entry.name()).map_err(xml)?;
                Ok(())
            }
        }
    })?;
    cells
        .into_iter()
        .map(|records| {
            let mut dynamic = false;
            for (kind, value) in records {
                let kind = kind
                    .checked_sub(1)
                    .and_then(|index| types.get(index))
                    .ok_or(IoError::Read(WorkbookReadError::InvalidArrayCellMetadata))?;
                if kind.as_deref() == Some("XLDAPR") {
                    dynamic |= future
                        .get(value)
                        .copied()
                        .ok_or(IoError::Read(WorkbookReadError::InvalidArrayCellMetadata))?;
                }
            }
            Ok(dynamic)
        })
        .collect()
}

/// Classify an array anchor using its cell metadata index.
pub(super) fn kind(cell: &BytesStart<'_>, metadata: &[bool]) -> Result<SavedArrayKind, IoError> {
    let Some(raw) = attr(cell, "cm")? else {
        return Ok(SavedArrayKind::Fixed);
    };
    let index = raw.trim().parse::<usize>().map_err(xml)?;
    let Some(index) = index.checked_sub(1) else {
        return Ok(SavedArrayKind::Fixed);
    };
    match metadata.get(index) {
        Some(true) => Ok(SavedArrayKind::Dynamic),
        Some(false) => Ok(SavedArrayKind::Fixed),
        None => Err(IoError::Read(WorkbookReadError::InvalidArrayCellMetadata)),
    }
}

fn index(record: &BytesStart<'_>, name: &str) -> Result<usize, IoError> {
    attr(record, name)?
        .ok_or(IoError::Read(WorkbookReadError::InvalidArrayCellMetadata))?
        .trim()
        .parse::<usize>()
        .map_err(xml)
}

fn read_dynamic_block(reader: &mut NsReader<&[u8]>) -> Result<bool, IoError> {
    let mut dynamic = false;
    children(reader, |reader, entry| {
        if entry.local_name().as_ref() == "extLst" {
            children(reader, |reader, extension| {
                if extension.local_name().as_ref() == "ext"
                    && attr(&extension, "uri")?
                        .is_some_and(|uri| uri.eq_ignore_ascii_case(DYNAMIC_EXTENSION))
                {
                    dynamic |= read_dynamic_extension(reader)?;
                } else {
                    reader.read_to_end(extension.name()).map_err(xml)?;
                }
                Ok(())
            })?;
        } else {
            reader.read_to_end(entry.name()).map_err(xml)?;
        }
        Ok(())
    })?;
    Ok(dynamic)
}

fn read_dynamic_extension(reader: &mut NsReader<&[u8]>) -> Result<bool, IoError> {
    let mut dynamic = false;
    loop {
        match reader.read_resolved_event().map_err(xml)? {
            (namespace, Event::Start(entry)) => {
                if matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == DYNAMIC_NS)
                    && entry.local_name().as_ref() == "dynamicArrayProperties"
                {
                    dynamic |= match attr(&entry, "fDynamic")?.as_deref() {
                        Some("true" | "1") => true,
                        None | Some("false" | "0") => false,
                        _ => {
                            return Err(IoError::Read(WorkbookReadError::InvalidArrayCellMetadata));
                        }
                    };
                }
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
            (_, Event::End(_)) => return Ok(dynamic),
            (_, Event::Eof) => return Err(xml(crate::XmlCodecError::TruncatedSpreadsheetElement)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::read_metadata;

    #[test]
    fn dynamic_cells_require_an_active_xldapr_payload() {
        let bytes = br#"<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
            xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray">
          <metadataTypes><metadataType name="other"/><metadataType name="XLDAPR"/></metadataTypes>
          <futureMetadata name="other"><bk/></futureMetadata>
          <futureMetadata name="XLDAPR">
            <bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties fDynamic="0"/></ext></extLst></bk>
            <bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties fDynamic="true"/></ext></extLst></bk>
          </futureMetadata>
          <cellMetadata>
            <bk><rc t="1" v="1"/></bk>
            <bk><rc t="2" v="0"/></bk>
            <bk><rc t="2" v="1"/></bk>
          </cellMetadata>
        </metadata>"#;
        assert_eq!(read_metadata(Some(bytes)).unwrap(), [false, false, true]);
    }
}
