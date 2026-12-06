//! SpreadsheetML shared strings and rich-text elements.

use super::xml::{children, ns_text, spreadsheet_reader, xml};
use crate::spreadsheet_string::decode;
use crate::{ExcelText, IoError};
use quick_xml::NsReader;

/// Read a shared or inline string's plain text and rich runs in one traversal.
pub(super) fn rich(reader: &mut NsReader<&[u8]>) -> Result<ExcelText, IoError> {
    let mut units = Vec::new();
    children(reader, |reader, entry| {
        match entry.local_name().as_ref() {
            "t" => units.extend_from_slice(decode(&ns_text(reader, entry.name())?).units()),
            "r" => children(reader, |reader, run| {
                if run.local_name().as_ref() == "t" {
                    units.extend_from_slice(decode(&ns_text(reader, run.name())?).units());
                } else {
                    reader.read_to_end(run.name()).map_err(xml)?;
                }
                Ok(())
            })?,
            _ => {
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
        }
        Ok(())
    })?;
    Ok(ExcelText::from_units(units))
}

/// Decode the workbook-wide shared string table once.
pub(crate) fn shared_strings(bytes: Option<&[u8]>) -> Result<Vec<ExcelText>, IoError> {
    let mut shared = Vec::new();
    if let Some(bytes) = bytes {
        let mut reader = spreadsheet_reader(bytes, "sst")?;
        children(&mut reader, |reader, entry| {
            if entry.local_name().as_ref() == "si" {
                shared.push(rich(reader)?);
            } else {
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
            Ok(())
        })?;
    }
    Ok(shared)
}

#[cfg(test)]
mod tests {
    use super::shared_strings;
    use crate::test_support::Workbook;
    use crate::{CellAddress, CellValue, ExcelText};

    #[test]
    fn original_xml_shared_inline_rich_and_true_formula_cache_units() {
        let strings = br#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><r><t>_xD83D_</t></r><rPh><t>ignored</t></rPh><r><t>_xDE00_</t></r></si><si><t>_x005F_xD83D_</t></si></sst>"#;
        let sheet = br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>_xD83D_</t></is></c><c r="C1" t="str"><f>RIGHT(A1,1)</f><v>_xDE00_</v></c><c r="D1" t="s"><v>1</v></c><c r="E1" t="str"><v></v></c><c r="F1" t="str"><f>1</f></c></row></sheetData></worksheet>"#;
        let mut workbook = Workbook::new();
        let shared = shared_strings(Some(strings)).unwrap();
        let sheet = crate::ooxml::worksheet::decode_worksheet(
            sheet,
            "sheet.xml",
            &shared,
            crate::SheetPresentation::default(),
            &crate::ooxml::styles::ImportedStyles::default(),
            &[],
            &mut vec![],
        )
        .unwrap();
        crate::validated_sheet::ValidatedSheet::validate(sheet)
            .unwrap()
            .emit("Data".into(), &mut workbook)
            .unwrap();
        for (col, expected) in [
            (0, vec![0xd83d, 0xde00]),
            (1, vec![0xd83d]),
            (2, vec![0xde00]),
            (3, "_xD83D_".encode_utf16().collect()),
            (4, vec![]),
        ] {
            let cell = workbook
                .sheet(0)
                .unwrap()
                .get(CellAddress::new(0, col).unwrap())
                .unwrap();
            assert_eq!(cell.value, CellValue::from(ExcelText::from_units(expected)));
        }
        let missing_cache = workbook
            .sheet(0)
            .unwrap()
            .get(CellAddress::new(0, 5).unwrap())
            .unwrap();
        assert_eq!(missing_cache.value, CellValue::Blank);
        assert_eq!(missing_cache.formula.as_deref(), Some("1"));
    }
}
