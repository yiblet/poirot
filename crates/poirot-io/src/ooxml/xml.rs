//! Shared XML primitives for reading and writing OOXML parts.
use crate::{IoError, XmlCodecError};
use quick_xml::{
    NsReader, Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
    name::{QName, ResolveResult},
};
use std::io::Write;

/// Convert an XML codec failure to the I/O diagnostic channel.
pub(super) fn xml(e: impl Into<crate::XmlCodecError>) -> IoError {
    IoError::Xml(e.into())
}
/// Read and decode one optional attribute by its exact XML name.
pub(super) fn attr(e: &BytesStart<'_>, name: &str) -> Result<Option<String>, IoError> {
    for a in e.attributes().with_checks(false) {
        let a = a.map_err(xml)?;
        if a.key.as_ref() == name {
            return Ok(Some(
                a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                    .map_err(xml)?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}
/// Open a part positioned just after its SpreadsheetML root.
pub(super) fn spreadsheet_reader<'a>(
    bytes: &'a [u8],
    root: &str,
) -> Result<NsReader<&'a [u8]>, IoError> {
    let mut reader = NsReader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    loop {
        match reader.read_resolved_event().map_err(xml)? {
            (ResolveResult::Bound(ns), Event::Start(event))
                if ns.as_ref() == MAIN_NS && event.local_name().as_ref() == root =>
            {
                return Ok(reader);
            }
            (_, Event::Start(_) | Event::Eof) => {
                return Err(IoError::Read(
                    crate::WorkbookReadError::InvalidSpreadsheetRoot,
                ));
            }
            _ => {}
        }
    }
}

/// Read the current element's immediate SpreadsheetML children in order.
/// The visitor consumes each selected child's content and closing tag.
pub(super) fn children<'a>(
    reader: &mut NsReader<&'a [u8]>,
    mut visit: impl FnMut(&mut NsReader<&'a [u8]>, BytesStart<'a>) -> Result<(), IoError>,
) -> Result<(), IoError> {
    loop {
        match reader.read_resolved_event().map_err(xml)? {
            (ResolveResult::Bound(ns), Event::Start(event)) if ns.as_ref() == MAIN_NS => {
                visit(reader, event)?;
            }
            (_, Event::Start(event)) => {
                reader.read_to_end(event.name()).map_err(xml)?;
            }
            (_, Event::End(_)) => return Ok(()),
            (_, Event::Eof) => return Err(xml(crate::XmlCodecError::TruncatedSpreadsheetElement)),
            _ => {}
        }
    }
}

/// Read simple element content, resolving XML references and preserving literal CDATA.
pub(super) fn ns_text(reader: &mut NsReader<&[u8]>, name: QName<'_>) -> Result<String, IoError> {
    let mut text = String::new();
    loop {
        match reader.read_event().map_err(xml)? {
            Event::Text(value) => text.push_str(&value.xml10_content()),
            Event::CData(value) => text.push_str(&value.xml10_content()),
            Event::GeneralRef(reference) => {
                if let Some(value) = reference.resolve_char_ref().map_err(xml)? {
                    text.push(value);
                } else {
                    let value = quick_xml::escape::resolve_predefined_entity(reference.as_ref())
                        .ok_or_else(|| {
                            xml(XmlCodecError::UnknownSpreadsheetTextEntity {
                                name: reference.as_ref().to_owned(),
                            })
                        })?;
                    text.push_str(value);
                }
            }
            Event::Comment(_) | Event::PI(_) => {}
            Event::End(end) if end.name() == name => return Ok(text),
            Event::Eof => return Err(xml(XmlCodecError::TruncatedSpreadsheetElement)),
            _ => {
                return Err(xml(XmlCodecError::UnexpectedSpreadsheetTextContent {
                    element: name.as_ref().to_owned(),
                }));
            }
        }
    }
}

/// Write one XML event using the shared I/O diagnostic conversion.
pub(super) fn write_event<W: Write>(
    writer: &mut Writer<W>,
    event: Event<'_>,
) -> Result<(), IoError> {
    writer.write_event(event).map_err(xml)
}
/// Write an escaped text-only XML element.
pub(super) fn element<W: Write>(
    writer: &mut Writer<W>,
    name: &str,
    value: &str,
) -> Result<(), IoError> {
    write_event(writer, Event::Start(BytesStart::new(name)))?;
    write_event(writer, Event::Text(BytesText::new(value)))?;
    write_event(writer, Event::End(BytesEnd::new(name)))
}

/// Transitional SpreadsheetML element namespace.
pub(super) const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Transitional office document relationship namespace.
pub(super) const OFFICE_REL_NS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Open an XML part with a UTF-8 declaration.
pub(super) fn xml_writer<W: Write>(output: W) -> Result<Writer<W>, IoError> {
    let mut writer = Writer::new(output);
    write_event(
        &mut writer,
        Event::Decl(quick_xml::events::BytesDecl::new(
            "1.0",
            Some("UTF-8"),
            Some("yes"),
        )),
    )?;
    Ok(writer)
}

/// Write an empty element whose attributes are escaped by quick-xml.
pub(super) fn empty(
    writer: &mut Writer<impl Write>,
    tag: &str,
    attributes: &[(&str, &str)],
) -> Result<(), IoError> {
    let mut element = BytesStart::new(tag);
    for &attribute in attributes {
        element.push_attribute(attribute);
    }
    write_event(writer, Event::Empty(element))
}
