//! XML primitives for package relationship parts.

use super::xml::{empty, write_event, xml_writer};
use crate::IoError;
use quick_xml::{
    Writer,
    events::{BytesStart, Event},
};
use std::io::Write;

pub(super) const PACKAGE_REL_NS: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships";

/// Start a package relationship document.
pub(super) fn start_relationships(output: impl Write) -> Result<Writer<impl Write>, IoError> {
    let mut writer = xml_writer(output)?;
    let mut root = BytesStart::new("Relationships");
    root.push_attribute(("xmlns", PACKAGE_REL_NS));
    write_event(&mut writer, Event::Start(root))?;
    Ok(writer)
}

/// Write one relationship to an open document.
pub(super) fn write_relationship(
    writer: &mut Writer<impl Write>,
    id: &str,
    kind: &str,
    target: &str,
) -> Result<(), IoError> {
    empty(
        writer,
        "Relationship",
        &[("Id", id), ("Type", kind), ("Target", target)],
    )
}
