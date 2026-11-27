//! Dynamic-array metadata for the canonical workbook package.

/// SpreadsheetML cell metadata shared by all saved spill anchors.
/// Structure follows MS-XLSX CT_DynamicArrayProperties and SpreadsheetML
/// CT_Metadata; <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/>
/// and <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.metadata>.
/// Original implementation; no upstream code or fixtures reused. All spill anchors
/// refer to the same reusable metadata record.
pub(super) const XML: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xlrd="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata"><metadataTypes count="1"><metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1" cellMeta="1"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}"><xda:dynamicArrayProperties xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray" fDynamic="1" fCollapsed="0"/></ext></extLst></bk></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#;
