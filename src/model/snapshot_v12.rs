//! Source schema 12 migration for upstream snapshots with basic worksheet tables.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::legacy_table::LegacyTable;
use super::snapshot_v8::SpillExtentV8;
use serde::Deserialize;

/// Decode source schema 12 with basic tables and implicit dynamic array kinds.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV12(LegacySnapshot<SpillExtentV8, Vec<LegacyTable>>);

impl SnapshotV12 {
    /// Preserve table definitions and upgrade the array extents.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade_with(
            |tables| tables.into_iter().map(Into::into).collect(),
            |()| None,
        )
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::SnapshotV12;
    use crate::eval::artifact::{PreparedPolicy, decode};
    use crate::model::snapshot::{legacy_sheet::LegacySheet, legacy_snapshot::LegacySnapshot};
    use crate::model::{DateSystem, StyleContext, Workbook, WorksheetTable};

    /// Encode a historical source payload in the standard workbook envelope and restore it.
    pub(in crate::model::snapshot) fn restore_legacy(
        schema: u16,
        source: &impl serde::Serialize,
    ) -> Workbook {
        let payload = postcard::to_allocvec(source).unwrap();
        let mut file = b"ROISNAP\0\x01\x00".to_vec();
        file.extend_from_slice(&schema.to_le_bytes());
        file.extend_from_slice(&0_u32.to_le_bytes());
        file.extend_from_slice(&0_u64.to_le_bytes());
        file.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        file.extend_from_slice(&0_u64.to_le_bytes());
        file.extend_from_slice(&payload);
        let restored = decode(&file, Default::default(), PreparedPolicy::SourceOnly).unwrap();
        restored.workbook().clone()
    }

    /// Make a historical source with one table and configurable legacy layout.
    pub(in crate::model::snapshot) fn table_source<Extent, Table, Layout>(
        table: Table,
        layout: Layout,
    ) -> LegacySnapshot<Extent, Vec<Table>, Layout> {
        LegacySnapshot {
            sheets: vec![LegacySheet {
                name: "Data".into(),
                presentation: Default::default(),
                tables: vec![table],
                layout,
                rows: Vec::new(),
                visibility: Vec::new(),
                cells: Vec::new(),
                spill_cache: Vec::new(),
                spill_extents: Vec::new(),
            }],
            date_system: DateSystem::Excel1900,
            names: Vec::new(),
            file_metadata: None,
            styles: Vec::new(),
            style_context: StyleContext::default(),
        }
    }

    #[test]
    fn restores_tables_from_the_upstream_source_schema() {
        let source = SnapshotV12(table_source(super::LegacyTable::example(), ()));
        let expected = WorksheetTable::from(super::LegacyTable::example());
        let restored = restore_legacy(12, &source);
        assert_eq!(restored.sheet(0).unwrap().tables(), [expected]);
    }
}
