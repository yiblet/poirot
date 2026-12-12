//! Bounded ZIP entry expansion.
use crate::ooxml::xml::xml;
use crate::{IoError, ReadOptions};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use zip::ZipArchive;

/// Import ZIP catalog with bounded, on-demand expansion of input parts.
pub(in crate::ooxml) struct ImportPackage<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    entries: BTreeMap<String, usize>,
    max_entry_bytes: u64,
}

impl<'a> ImportPackage<'a> {
    /// Admit all entry claims and identities without allocating expanded parts.
    pub(in crate::ooxml) fn new(bytes: &'a [u8], options: ReadOptions) -> Result<Self, IoError> {
        if bytes.len() as u64 > options.max_input_bytes {
            return Err(IoError::quota(
                crate::IoResource::InputBytes,
                options.max_input_bytes,
                0,
                bytes.len() as u64,
                crate::IoOperation::XlsxPackage,
            ));
        }
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(xml)?;
        if zip.len() > options.max_zip_entries {
            return Err(IoError::quota(
                crate::IoResource::ZipEntries,
                options.max_zip_entries as u64,
                0,
                zip.len() as u64,
                crate::IoOperation::XlsxCatalog,
            ));
        }
        let mut total = 0u64;
        let mut entries = BTreeMap::new();
        for index in 0..zip.len() {
            let mut file = zip.by_index_raw(index).map_err(xml)?;
            // Raw access checks the local entry bounds without allocating a reader.
            // Let the normal reader enforce admission for nonstandard metadata.
            if file.encrypted()
                || !matches!(
                    file.compression(),
                    zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
                )
                || file.extra_data_fields().next().is_some()
            {
                drop(file);
                file = zip.by_index(index).map_err(xml)?;
            }
            total = total
                .checked_add(file.size())
                .ok_or(IoError::SizeOverflow)?;
            if file.size() > options.max_zip_entry_bytes {
                return Err(IoError::quota(
                    crate::IoResource::ZipEntryBytes,
                    options.max_zip_entry_bytes,
                    0,
                    file.size(),
                    crate::IoOperation::Entry {
                        path: file.name().map_err(xml)?.into_owned(),
                    },
                ));
            }
            if total > options.max_zip_total_bytes {
                return Err(IoError::quota(
                    crate::IoResource::ZipTotalBytes,
                    options.max_zip_total_bytes,
                    total.saturating_sub(file.size()),
                    file.size(),
                    crate::IoOperation::XlsxCatalog,
                ));
            }
            if file.is_dir() {
                continue;
            }
            let name = file.name().map_err(xml)?.into_owned();
            if entries.insert(name.clone(), index).is_some() {
                return Err(IoError::Unsupported(
                    crate::WorkbookFeatureError::DuplicateZipEntry { name: name.clone() },
                ));
            }
        }
        Ok(Self {
            zip,
            entries,
            max_entry_bytes: options.max_zip_entry_bytes,
        })
    }

    /// Expand one admitted original part under the configured per-entry limit.
    pub(in crate::ooxml) fn read(&mut self, name: &str) -> Result<Vec<u8>, IoError> {
        let index =
            self.entries.get(name).copied().ok_or_else(|| {
                IoError::Opc(crate::opc::OpcError::MissingPart { path: name.into() })
            })?;
        let mut file = self.zip.by_index(index).map_err(xml)?;
        let mut contents = Vec::new();
        file.by_ref()
            .take(self.max_entry_bytes.saturating_add(1))
            .read_to_end(&mut contents)?;
        if contents.len() as u64 > self.max_entry_bytes {
            return Err(IoError::quota(
                crate::IoResource::ZipEntryBytes,
                self.max_entry_bytes,
                0,
                contents.len() as u64,
                crate::IoOperation::Entry { path: name.into() },
            ));
        }
        Ok(contents)
    }

    /// Resolve relationships from one original part using the package catalog.
    pub(in crate::ooxml) fn relationships(
        &mut self,
        owner: &str,
        warnings: &mut Vec<crate::ImportDiagnostic>,
        policy: crate::opc::OpcImportPolicy,
        selected: impl Fn(&str) -> bool,
    ) -> Result<BTreeMap<String, crate::opc::Relationship>, IoError> {
        let path = crate::opc::relationship_part(owner);
        let bytes = self.read(&path)?;
        crate::opc::parse_relationships(owner, &bytes, warnings, policy, selected, |target| {
            if self.entries.contains_key(target) {
                Ok(())
            } else {
                Err(IoError::Opc(crate::opc::OpcError::MissingPart {
                    path: target.into(),
                }))
            }
        })
    }

    /// Resolve OPC identities and return the expanded workbook XML for metadata decoding.
    pub(in crate::ooxml) fn plan(
        &mut self,
        policy: crate::opc::OpcImportPolicy,
    ) -> Result<(crate::opc::OpcReadPlan, Vec<u8>), IoError> {
        // Empty nonmetadata entries are catalog existence markers only. The
        // planner reads XML exclusively from the three expanded metadata parts.
        let mut inventory = crate::opc::PackageInventory {
            parts: self
                .entries
                .keys()
                .map(|name| (name.clone(), Vec::new()))
                .collect(),
        };
        let root = crate::opc::relationship_part("");
        inventory.parts.insert(root.clone(), self.read(&root)?);
        let mut warnings = Vec::new();
        let workbook = inventory.workbook_part(policy, &mut warnings)?;
        let relationships = crate::opc::relationship_part(&workbook);
        inventory
            .parts
            .insert(workbook.clone(), self.read(&workbook)?);
        inventory
            .parts
            .insert(relationships.clone(), self.read(&relationships)?);
        let plan = inventory.plan_from_workbook(policy, workbook.clone(), warnings)?;
        let workbook_xml = inventory.parts.remove(&workbook).ok_or(IoError::Opc(
            crate::opc::OpcError::MissingPart { path: workbook },
        ))?;
        Ok((plan, workbook_xml))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    /// Build an original test package with nonstandard worksheet part names.
    fn fixture() -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="book" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="meta/book.xml"/><Relationship Id="external" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink" TargetMode="External" Target="https://example.invalid/book.xlsx"/></Relationships>"#,
            ),
            (
                "meta/book.xml",
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="data"/></sheets></workbook>"#,
            ),
            (
                "meta/_rels/book.xml.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="data" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="../cells/data.xml"/></Relationships>"#,
            ),
            ("cells/data.xml", "original worksheet payload"),
            (
                "unused.bin",
                "unneeded payload with deliberately invalid CRC",
            ),
        ] {
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn planning_uses_catalog_without_expanding_nonmetadata_parts() {
        let mut bytes = fixture();
        let payload = b"unneeded payload with deliberately invalid CRC";
        let offset = bytes
            .windows(payload.len())
            .position(|chunk| chunk == payload)
            .unwrap();
        bytes[offset] ^= 1;
        let mut package = ImportPackage::new(&bytes, ReadOptions::default()).unwrap();
        let (plan, workbook_xml) = package
            .plan(crate::opc::OpcImportPolicy::default())
            .unwrap();
        assert_eq!(plan.workbook_part, "meta/book.xml");
        assert_eq!(plan.warnings.len(), 1);
        assert_eq!(
            plan.warnings[0].kind,
            crate::ImportDiagnosticKind::ExternalLink
        );
        assert!(plan.warnings[0].detail.contains("#external"));
        assert!(!workbook_xml.is_empty());
        assert_eq!(plan.sheets[0].part, "cells/data.xml");
        assert_eq!(
            package.read(&plan.sheets[0].part).unwrap(),
            b"original worksheet payload"
        );
        assert!(package.read("unused.bin").is_err());
    }

    #[test]
    fn catalog_rejects_an_encrypted_entry_before_planning() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("unused.bin", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"unused").unwrap();
        let mut bytes = zip.finish().unwrap().into_inner();
        // Set the ZIP encryption flag on both headers of the one unused part.
        for (signature, flag_offset) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
            let offset = bytes.windows(4).position(|word| word == signature).unwrap();
            bytes[offset + flag_offset] |= 1;
        }
        assert!(matches!(
            ImportPackage::new(&bytes, ReadOptions::default()),
            Err(IoError::Xml(crate::XmlCodecError::Zip(
                zip::result::ZipError::UnsupportedArchive(zip::result::ZipError::PASSWORD_REQUIRED,)
            ))),
        ));
    }

    #[test]
    fn catalog_still_rejects_claims_for_parts_that_would_not_be_read() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("unused.bin", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&[0; 4096]).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        assert!(matches!(
            ImportPackage::new(
                &bytes,
                ReadOptions {
                    max_zip_entry_bytes: 1024,
                    ..ReadOptions::default()
                }
            ),
            Err(IoError::Quota(_))
        ));
        assert!(matches!(
            ImportPackage::new(
                &fixture(),
                ReadOptions {
                    max_zip_entries: 4,
                    ..ReadOptions::default()
                }
            ),
            Err(IoError::Quota(_))
        ));
    }

    #[test]
    fn planning_retains_missing_relationship_target_errors() {
        let bytes = fixture();
        let mut package = ImportPackage::new(&bytes, ReadOptions::default()).unwrap();
        package.entries.remove("cells/data.xml");
        assert!(
            matches!(package.plan(crate::opc::OpcImportPolicy::default()), Err(IoError::Opc(crate::opc::OpcError::MissingPart {path:part})) if part == "cells/data.xml")
        );
    }
}
