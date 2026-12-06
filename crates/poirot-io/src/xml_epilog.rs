//! Check trailing XML events after a workbook or worksheet root closes.

use crate::xml_character::first_forbidden;
use crate::{IoError, XmlCodecError};
use quick_xml::{NsReader, events::Event};

/// Read through EOF, allowing XML whitespace, comments and processing instructions.
pub(crate) fn validate(
    reader: &mut NsReader<&[u8]>,
    unexpected: XmlCodecError,
) -> Result<(), IoError> {
    reader.config_mut().check_comments = true;
    loop {
        match reader
            .read_event()
            .map_err(|error| IoError::Xml(error.into()))?
        {
            Event::Eof => return Ok(()),
            Event::Comment(comment) if first_forbidden(comment.as_ref()).is_none() => {}
            Event::PI(instruction)
                if valid_target(instruction.target())
                    && first_forbidden(instruction.content()).is_none() => {}
            Event::Text(text)
                if text
                    .as_ref()
                    .bytes()
                    .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n')) => {}
            _ => return Err(IoError::Xml(unexpected)),
        }
    }
}

/// Validate a processing-instruction target under XML 1.0 section 2.6.
/// <https://www.w3.org/TR/xml/#sec-pi>
fn valid_target(target: &str) -> bool {
    let mut characters = target.chars();
    characters.next().is_some_and(name_start)
        && !target.eq_ignore_ascii_case("xml")
        && characters.all(|character| {
            name_start(character)
                || matches!(character, '-' | '.' | '0'..='9' | '\u{b7}' | '\u{300}'..='\u{36f}' | '\u{203f}'..='\u{2040}')
        })
}

/// Recognize XML 1.0 NameStartChar from section 2.3.
/// <https://www.w3.org/TR/xml/#NT-NameStartChar>
fn name_start(character: char) -> bool {
    matches!(
        character,
        ':' | 'A'..='Z' | '_' | 'a'..='z'
            | '\u{c0}'..='\u{d6}'
            | '\u{d8}'..='\u{f6}'
            | '\u{f8}'..='\u{2ff}'
            | '\u{370}'..='\u{37d}'
            | '\u{37f}'..='\u{1fff}'
            | '\u{200c}'..='\u{200d}'
            | '\u{2070}'..='\u{218f}'
            | '\u{2c00}'..='\u{2fef}'
            | '\u{3001}'..='\u{d7ff}'
            | '\u{f900}'..='\u{fdcf}'
            | '\u{fdf0}'..='\u{fffd}'
            | '\u{10000}'..='\u{effff}'
    )
}
