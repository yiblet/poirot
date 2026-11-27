//! Shared XML primitives for reading and writing OOXML parts.
#[cfg(test)]
use super::package::Package;
use crate::IoError;
use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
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
/// Construct a streaming reader that always expands empty elements into Start/End pairs.
/// Consumers handle both `<row/>` and `<row></row>` through their Start/End arms.
pub(super) fn events(bytes: &[u8]) -> Reader<&[u8]> {
    let mut r = Reader::from_reader(bytes);
    r.config_mut().expand_empty_elements = true;
    r
}
/// Borrow a required package part or report its absence.
#[cfg(test)]
pub(super) fn part<'a>(p: &'a Package, name: &str) -> Result<&'a [u8], IoError> {
    p.get(name)
        .map(Vec::as_slice)
        .ok_or_else(|| IoError::Opc(crate::opc::OpcError::MissingPart { path: name.into() }))
}
/// Read element text and decode XML entities.
pub(super) fn text(
    reader: &mut Reader<&[u8]>,
    name: quick_xml::name::QName<'_>,
) -> Result<String, IoError> {
    let raw = reader.read_text(name).map_err(xml)?;
    Ok(quick_xml::escape::unescape(&raw.xml10_content())
        .map_err(xml)?
        .into_owned())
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
