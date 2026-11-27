//! SpreadsheetML escape codec. XML entity decoding precedes this codec.
//! Work with UTF16 units; decoding is one pass, never recursive.
use super::xml::{children, ns_text, spreadsheet_reader, xml};
use crate::{ExcelText, IoError};
use quick_xml::NsReader;

fn escape_at(units: &[u16], at: usize) -> Option<u16> {
    let s = units.get(at..at.checked_add(7)?)?;
    // SAFETY: The preceding get selects exactly seven units; indices zero/one/six and the 2..6 subrange fit that slice.
    if s[0] != 95 || s[1] != 120 || s[6] != 95 {
        return None;
    }
    let mut value = 0u16;
    // SAFETY: The preceding get selects exactly seven units; indices zero/one/six and the 2..6 subrange fit that slice.
    for &unit in &s[2..6] {
        let digit = match unit {
            48..=57 => unit - 48,
            65..=70 => unit - 65 + 10,
            97..=102 => unit - 97 + 10,
            _ => return None,
        };
        value = value * 16 + digit;
    }
    Some(value)
}

/// Decode OOXML text escapes while retaining exact Excel UTF-16 units.
pub(super) fn decode(text: &str) -> ExcelText {
    let input: Vec<_> = text.encode_utf16().collect();
    let mut output = Vec::with_capacity(input.len());
    let mut at = 0;
    while at < input.len() {
        if let Some(unit) = escape_at(&input, at) {
            output.push(unit);
            at += 7;
        } else {
            // SAFETY: The enclosing loop checks at < input.len() before this unit access.
            output.push(input[at]);
            at += 1;
        }
    }
    ExcelText::from_units(output)
}

/// Produces legal XML text, before XML entity escaping. Escape literal escape
/// prefixes, disallowed XML units, and lone surrogates; preserve valid pairs.
pub(super) fn encode(text: &ExcelText) -> String {
    encode_in(text, TextContext::Element)
}

/// Encode a SpreadsheetML escaped-string attribute before XML entity escaping.
pub(super) fn encode_attribute(text: &str) -> String {
    encode_in(&ExcelText::from(text), TextContext::Attribute)
}

/// Location of an escaped string within an XML document.
#[derive(Clone, Copy)]
enum TextContext {
    Element,
    Attribute,
}

fn encode_in(text: &ExcelText, context: TextContext) -> String {
    use std::fmt::Write;
    let units = text.units();
    let mut output = String::new();
    let mut at = 0;
    while at < units.len() {
        // SAFETY: The loop bounds at; the pair branch checks the next low surrogate and computes U+10000..=U+10FFFF. The BMP branch excludes surrogate code points; formatting numeric units into String cannot return fmt::Error.
        let unit = units[at];
        if (0xd800..=0xdbff).contains(&unit)
            && units
                .get(at + 1)
                .is_some_and(|u| (0xdc00..=0xdfff).contains(u))
        {
            // SAFETY: The loop bounds at; the pair branch checks the next low surrogate and computes U+10000..=U+10FFFF. The BMP branch excludes surrogate code points; formatting numeric units into String cannot return fmt::Error.
            let low = units[at + 1];
            let scalar = 0x10000 + ((unit as u32 - 0xd800) << 10) + low as u32 - 0xdc00;
            // SAFETY: The loop bounds at; the pair branch checks the next low surrogate and computes U+10000..=U+10FFFF. The BMP branch excludes surrogate code points; formatting numeric units into String cannot return fmt::Error.
            output.push(char::from_u32(scalar).expect("surrogate pair scalar"));
            at += 2;
            continue;
        }
        // Excel also escapes CR everywhere and LF and TAB in attributes.
        // https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/d34ae755-c53f-4a44-a363-c6dd3ee018a4
        if escape_at(units, at).is_some()
            || unit == 13
            || (matches!(context, TextContext::Attribute) && matches!(unit, 9 | 10))
            || (0xd800..=0xdfff).contains(&unit)
            || !matches!(unit, 9 | 10 | 13 | 0x20..=0xd7ff | 0xe000..=0xfffd)
        {
            // SAFETY: The loop bounds at; the pair branch checks the next low surrogate and computes U+10000..=U+10FFFF. The BMP branch excludes surrogate code points; formatting numeric units into String cannot return fmt::Error.
            write!(&mut output, "_x{unit:04X}_").expect("String write");
        } else {
            // SAFETY: The loop bounds at; the pair branch checks the next low surrogate and computes U+10000..=U+10FFFF. The BMP branch excludes surrogate code points; formatting numeric units into String cannot return fmt::Error.
            output.push(char::from_u32(unit as u32).expect("BMP scalar"));
        }
        at += 1;
    }
    output
}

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
    use super::*;
    #[test]
    fn true_escapes_literal_collisions_and_lone_units_roundtrip() {
        for units in [
            vec![0xd83d, 0xde00],
            vec![0xd83d],
            vec![0xde00],
            vec![0, 9, 10, 13, 0xffff],
            "_xD83D_".encode_utf16().collect(),
            "_x005F_xD83D_".encode_utf16().collect(),
        ] {
            let text = ExcelText::from_units(units);
            assert_eq!(decode(&encode(&text)), text);
        }
        assert_eq!(decode("_xD83D__xDE00_").units(), &[0xd83d, 0xde00]);
        assert_eq!(decode("_x005F_xD83D_").to_utf8().unwrap(), "_xD83D_");
        assert_eq!(encode(&ExcelText::from("_xD83D_")), "_x005F_xD83D_");
        assert_eq!(
            decode("_XD83D_ _xzzzz_").to_utf8().unwrap(),
            "_XD83D_ _xzzzz_"
        );
    }

    use crate::data::{SheetSource, WorkbookSink};
    use crate::test_support::Workbook;
    use crate::{CellAddress, CellValue};

    #[test]
    fn original_xml_shared_inline_rich_and_true_formula_cache_units() {
        let strings = br#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><r><t>_xD83D_</t></r><rPh><t>ignored</t></rPh><r><t>_xDE00_</t></r></si><si><t>_x005F_xD83D_</t></si></sst>"#;
        let sheet = br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>_xD83D_</t></is></c><c r="C1" t="str"><f>RIGHT(A1,1)</f><v>_xDE00_</v></c><c r="D1" t="s"><v>1</v></c><c r="E1" t="str"><v></v></c><c r="F1" t="str"><f>1</f></c></row></sheetData></worksheet>"#;
        let mut workbook = Workbook::new();
        workbook.add_sheet("Data").unwrap();
        let shared = shared_strings(Some(strings)).unwrap();
        crate::ooxml::decode_worksheet(
            sheet,
            &shared,
            workbook.sheet_mut(0).unwrap(),
            &[],
            &mut vec![],
        )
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
