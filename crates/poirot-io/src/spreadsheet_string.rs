//! Pure SpreadsheetML ST_Xstring encoding and decoding of exact UTF-16 units.
//! XML entity decoding precedes SpreadsheetML escape decoding.

use crate::{ExcelText, TextRef};
use std::borrow::Cow;

fn escaped_unit(mut units: impl Iterator<Item = u16>) -> Option<u16> {
    if units.next()? != 95 || units.next()? != 120 {
        return None;
    }
    let mut value = 0u16;
    for _ in 0..4 {
        let digit = char::from_u32(u32::from(units.next()?))?.to_digit(16)?;
        // SAFETY: Four hex digits fit in u16 and every intermediate is no larger.
        value = value * 16 + digit as u16;
    }
    (units.next()? == 95).then_some(value)
}

/// Decode OOXML text escapes while retaining exact Excel UTF-16 units.
pub(crate) fn decode(text: &str) -> ExcelText {
    let mut output = Vec::new();
    let mut units = text.encode_utf16().peekable();
    while let Some(&unit) = units.peek() {
        if unit == 95
            && let Some(escaped) = escaped_unit(units.clone())
        {
            output.push(escaped);
            for _ in 0..7 {
                units.next();
            }
        } else {
            output.push(unit);
            units.next();
        }
    }
    ExcelText::from_units(output)
}

/// Decode an XML-normalized ST_Xstring attribute used by the Unicode model.
/// Use the original spelling to construct a diagnostic for a lone surrogate.
pub(crate) fn decode_attribute<E>(
    value: String,
    invalid: impl FnOnce(String) -> E,
) -> Result<String, E> {
    if value.contains("_x") {
        decode(&value).to_utf8().map_err(|_| invalid(value))
    } else {
        Ok(value)
    }
}

/// Produce legal XML text, borrowing plain UTF-8 and escaping exact UTF-16 units.
pub(crate) fn encode(text: TextRef<'_>) -> Cow<'_, str> {
    encode_in(text, TextContext::Element)
}

/// Encode a SpreadsheetML escaped-string attribute before XML entity escaping.
pub(crate) fn encode_attribute(text: &str) -> Cow<'_, str> {
    encode_in(TextRef::Utf8(text), TextContext::Attribute)
}

/// Location of a SpreadsheetML escaped string within an XML document.
#[derive(Clone, Copy)]
enum TextContext {
    Element,
    Attribute,
}

fn encode_in(text: TextRef<'_>, context: TextContext) -> Cow<'_, str> {
    use std::fmt::Write;
    if let TextRef::Utf8(input) = text
        && !input.match_indices("_x").any(|(start, _)| {
            input.get(start..).and_then(|suffix| escaped_unit(suffix.encode_utf16())).is_some()
        })
        && (!matches!(context, TextContext::Attribute) || !input.contains(['\t', '\n']))
        && input.chars().all(|c| matches!(c, '\t' | '\n' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'))
    {
        return Cow::Borrowed(input);
    }
    let mut units = text.units().peekable();
    let mut output = String::new();
    while let Some(&unit) = units.peek() {
        let literal_escape = unit == 95 && escaped_unit(units.clone()).is_some();
        units.next();
        if (0xd800..=0xdbff).contains(&unit)
            && let Some(low) = units.next_if(|u| (0xdc00..=0xdfff).contains(u))
        {
            // SAFETY: Valid high and low surrogate ranges make the arithmetic fit u32.
            let scalar = 0x10000 + ((u32::from(unit) - 0xd800) << 10) + u32::from(low) - 0xdc00;
            // SAFETY: Valid surrogate pairs encode Unicode scalars U+10000 through U+10FFFF.
            output.push(char::from_u32(scalar).expect("surrogate pair scalar"));
        } else if literal_escape
            || (matches!(context, TextContext::Attribute) && matches!(unit, 9 | 10))
            || !matches!(unit, 9 | 10 | 0x20..=0xd7ff | 0xe000..=0xfffd)
        {
            // SAFETY: Formatting numeric units into String cannot return fmt::Error.
            write!(&mut output, "_x{unit:04X}_").expect("String write");
        } else {
            // SAFETY: The preceding branch excludes surrogate code points.
            output.push(char::from_u32(u32::from(unit)).expect("BMP scalar"));
        }
    }
    Cow::Owned(output)
}

#[cfg(test)]
mod tests {
    use super::{ExcelText, TextRef, decode, encode};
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
            assert_eq!(decode(&encode(TextRef::Utf16(text.units()))), text);
        }
        assert_eq!(decode("_xD83D__xDE00_").units(), &[0xd83d, 0xde00]);
        assert_eq!(decode("_x005F_xD83D_").to_utf8().unwrap(), "_xD83D_");
        assert_eq!(encode(TextRef::Utf8("_xD83D_")), "_x005F_xD83D_");
        assert_eq!(
            decode("_XD83D_ _xzzzz_").to_utf8().unwrap(),
            "_XD83D_ _xzzzz_"
        );
    }
}
