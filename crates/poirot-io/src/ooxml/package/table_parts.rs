//! Worksheet references and package transport for table parts.

use super::import_package::ImportPackage;
use crate::ooxml::relationships;
use crate::ooxml::table::decode_table;
use crate::ooxml::xml::{OFFICE_REL_NS, attr, children, empty, write_event, xml};
use crate::opc::{OpcError, OpcImportPolicy};
use crate::{ImportDiagnostic, IoError, ModelError, WorksheetTable};
use quick_xml::{
    NsReader, Writer,
    events::{BytesEnd, BytesStart, Event},
    name::ResolveResult,
};
use std::{collections::HashSet, io::Write};

const TABLE_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
pub(super) const TABLE_CONTENT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";

/// Return the table part name relative to the workbook directory.
pub(in crate::ooxml) fn table_target(id: u32) -> String {
    format!("tables/table{id}.xml")
}

fn relationship_id(id: u32) -> String {
    format!("poirotTable{id}")
}

/// Write relationships from one worksheet to its table parts.
pub(in crate::ooxml) fn write_table_relationships(
    output: impl Write,
    tables: &[WorksheetTable],
) -> Result<(), IoError> {
    let mut writer = relationships::start_relationships(output)?;
    for table in tables {
        let id = relationship_id(table.id);
        let target = format!("../{}", table_target(table.id));
        relationships::write_relationship(&mut writer, &id, TABLE_RELATIONSHIP, &target)?;
    }
    write_event(&mut writer, Event::End(BytesEnd::new("Relationships")))
}

/// Write the owning worksheet's list of table relationship IDs.
pub(in crate::ooxml) fn write_table_parts(
    writer: &mut Writer<impl Write>,
    tables: &[WorksheetTable],
) -> Result<(), IoError> {
    if tables.is_empty() {
        return Ok(());
    }
    let count = tables.len().to_string();
    let mut root = BytesStart::new("tableParts");
    root.push_attribute(("count", count.as_str()));
    root.push_attribute(("xmlns:r", OFFICE_REL_NS));
    write_event(writer, Event::Start(root))?;
    for table in tables {
        let id = relationship_id(table.id);
        empty(writer, "tablePart", &[("r:id", &id)])?;
    }
    write_event(writer, Event::End(BytesEnd::new("tableParts")))
}

/// Read the relationship IDs in the worksheet's tableParts element.
pub(in crate::ooxml) fn read_table_ids(
    reader: &mut NsReader<&[u8]>,
    element: &BytesStart<'_>,
) -> Result<Vec<String>, IoError> {
    let count = attr(element, "count")?
        .map(|value| value.parse::<usize>().map_err(|_| invalid("tableParts")))
        .transpose()?;
    let mut ids = Vec::new();
    let mut unique = HashSet::new();
    children(reader, |reader, part| {
        if part.local_name().as_ref() == "tablePart" {
            let mut id = None;
            for entry in part.attributes() {
                let entry = entry.map_err(xml)?;
                let (namespace, local) = reader.resolver().resolve_attribute(entry.key);
                if local.as_ref() == "id"
                    && matches!(namespace, ResolveResult::Bound(n) if n.as_ref() == OFFICE_REL_NS)
                {
                    id = Some(
                        entry
                            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                            .map_err(xml)?
                            .into_owned(),
                    );
                }
            }
            let id = id
                .filter(|id| !id.is_empty())
                .ok_or_else(|| invalid("tablePart"))?;
            if !unique.insert(id.clone()) {
                return Err(IoError::Opc(OpcError::DuplicateIdentity { identity: id }));
            }
            ids.push(id);
        }
        reader.read_to_end(part.name()).map_err(xml)?;
        Ok(())
    })?;
    if count.is_some_and(|count| count != ids.len()) {
        return Err(invalid("tableParts").into());
    }
    Ok(ids)
}

/// Follow worksheet-local relationships and hand each bounded part to the table codec.
pub(in crate::ooxml) fn read_sheet_tables(
    package: &mut ImportPackage<'_>,
    owner: &str,
    ids: Vec<String>,
    policy: OpcImportPolicy,
    warnings: &mut Vec<ImportDiagnostic>,
) -> Result<Vec<WorksheetTable>, IoError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique: HashSet<_> = ids.iter().map(String::as_str).collect();
    let relationships = package.relationships(owner, warnings, policy, |id| unique.contains(id))?;
    ids.into_iter()
        .map(|id| {
            let selected = relationships
                .get(&id)
                .ok_or_else(|| IoError::Opc(OpcError::MissingRelationship { id: id.clone() }))?;
            if selected.kind != TABLE_RELATIONSHIP {
                return Err(invalid(&id).into());
            }
            let path = selected.target.as_deref().ok_or_else(|| {
                IoError::Opc(OpcError::ExternalRelationship {
                    owner: Some(owner.into()),
                    id,
                })
            })?;
            decode_table(&package.read(path)?, path, warnings)
        })
        .collect()
}

fn invalid(name: &str) -> ModelError {
    ModelError::InvalidWorksheetTable { name: name.into() }
}
