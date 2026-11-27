//! Source schema 12 migration for upstream snapshots with worksheet tables.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::snapshot_v8::SpillExtentV8;
use crate::model::WorksheetTable;
use serde::Deserialize;

/// Decode source schema 12 with tables and implicit dynamic array kinds.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV12(LegacySnapshot<SpillExtentV8, Vec<WorksheetTable>>);

impl SnapshotV12 {
    /// Preserve table definitions and upgrade the array extents.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade_with(|tables| tables, |()| None)
    }
}

#[cfg(test)]
mod tests {
    use super::SnapshotV12;
    use crate::eval::artifact::{PreparedPolicy, decode};
    use crate::model::snapshot::{legacy_sheet::LegacySheet, legacy_snapshot::LegacySnapshot};
    use crate::model::{StyleContext, Workbook};

    #[test]
    fn restores_tables_from_the_upstream_source_schema() {
        let book = Workbook::from_bytes(include_bytes!(
            "../../tests/assets/structured-references.xlsx"
        ))
        .unwrap();
        let tables = book.sheet(0).unwrap().tables().to_vec();
        assert!(!tables.is_empty());
        let source = SnapshotV12(LegacySnapshot {
            sheets: vec![LegacySheet {
                name: "Data".into(),
                presentation: Default::default(),
                tables: tables.clone(),
                layout: (),
                rows: Vec::new(),
                visibility: Vec::new(),
                cells: Vec::new(),
                spill_cache: Vec::new(),
                spill_extents: Vec::new(),
            }],
            date_system: book.date_system,
            names: Vec::new(),
            file_metadata: None,
            styles: Vec::new(),
            style_context: StyleContext::default(),
        });
        let payload = postcard::to_allocvec(&source).unwrap();
        let mut file = b"ROISNAP\0\x01\x00\x0c\x00\0\0\0\0".to_vec();
        file.extend_from_slice(&0_u64.to_le_bytes());
        file.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        file.extend_from_slice(&0_u64.to_le_bytes());
        file.extend_from_slice(&payload);
        let restored = decode(&file, Default::default(), PreparedPolicy::SourceOnly).unwrap();
        assert_eq!(restored.workbook().sheet(0).unwrap().tables(), tables);
    }
}
