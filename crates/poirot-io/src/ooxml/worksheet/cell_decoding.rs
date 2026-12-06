//! Decode a worksheet cell's typed value, style and formula text.

use crate::ooxml::text::rich;
use crate::ooxml::xml::{attr, children, ns_text, xml};
use crate::spreadsheet_string::decode;
use crate::{
    Cell, CellError, CellStyle, CellValue, ExcelText, IoError, ModelError, WorkbookFeatureError,
    WorkbookReadError, XmlCodecError,
};
use quick_xml::{NsReader, events::BytesStart};

/// Read the typed payload described by CT_Cell and ST_CellType.
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.cell>
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.cellvalues>
pub(super) fn read_cell(
    reader: &mut NsReader<&[u8]>,
    entry: &BytesStart<'_>,
    shared: &[ExcelText],
    styles: &[CellStyle],
    mut read_formula: impl FnMut(&BytesStart<'_>, String) -> Result<Option<String>, IoError>,
) -> Result<Cell, IoError> {
    let style = attr(entry, "s")?
        .map(|index| index.parse::<usize>().map_err(xml))
        .transpose()?
        .unwrap_or(0);
    let kind = attr(entry, "t")?;
    if kind.as_deref() == Some("d") {
        return Err(IoError::Unsupported(WorkbookFeatureError::IsoDate));
    }
    let mut cell = Cell {
        style: if styles.is_empty() && style == 0 {
            CellStyle::default()
        } else {
            styles
                .get(style)
                .cloned()
                .ok_or(IoError::Read(WorkbookReadError::CellStyleIndexOutOfRange))?
        },
        ..Cell::default()
    };
    children(reader, |reader, entry| {
        match entry.local_name().as_ref() {
            "f" => cell.formula = read_formula(&entry, ns_text(reader, entry.name())?)?,
            "is" => cell.value = CellValue::TextUtf16(rich(reader)?),
            "v" => {
                cell.value = cell_value(kind.as_deref(), ns_text(reader, entry.name())?, shared)?
            }
            _ => {
                reader.read_to_end(entry.name()).map_err(xml)?;
            }
        }
        Ok(())
    })?;
    Ok(cell)
}

fn cell_value(kind: Option<&str>, raw: String, shared: &[ExcelText]) -> Result<CellValue, IoError> {
    // Compatibility behavior from Calamine 0.38.0, used by the previous reader.
    // Untyped nonnumeric values retain their text. Boolean words ignore ASCII case
    // and an empty Boolean value is blank. The implementation is Poirot's own.
    // https://github.com/tafia/calamine/blob/a4dba3b5309d81b2774018a13be39e68d938c3c7/src/xlsx/cells_reader.rs
    Ok(match kind {
        None if raw.is_empty() => CellValue::Blank,
        None => match raw.parse() {
            Ok(number) => CellValue::Number(number),
            Err(_) => CellValue::Text(raw),
        },
        Some("n") if raw.trim().is_empty() => CellValue::Blank,
        Some("n") => CellValue::Number(
            raw.trim()
                .parse()
                .map_err(XmlCodecError::Number)
                .map_err(xml)?,
        ),
        Some("s") => {
            let index = raw.trim().parse::<usize>().map_err(xml)?;
            let value = shared.get(index).ok_or(IoError::Read(
                WorkbookReadError::SharedStringIndexOutOfRange,
            ))?;
            CellValue::TextUtf16(value.clone())
        }
        Some("str" | "inlineStr") => CellValue::TextUtf16(decode(&raw)),
        Some("e") => CellValue::Error(raw.trim().parse::<CellError>().map_err(ModelError::from)?),
        Some("b") => match raw.trim() {
            "" => CellValue::Blank,
            "0" => CellValue::Boolean(false),
            "1" => CellValue::Boolean(true),
            word if word.eq_ignore_ascii_case("false") => CellValue::Boolean(false),
            word if word.eq_ignore_ascii_case("true") => CellValue::Boolean(true),
            _ => {
                return Err(IoError::Read(WorkbookReadError::InvalidCellBoolean {
                    input: raw,
                }));
            }
        },
        Some(kind) => {
            return Err(IoError::Read(WorkbookReadError::UnknownCellType {
                kind: kind.into(),
            }));
        }
    })
}
