//! Source schema 13 migration for upstream snapshots with extended worksheet tables.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::snapshot_v8::SpillExtentV8;
use crate::model::WorksheetTable;
use serde::Deserialize;

/// Decode source schema 13 with extended tables and implicit dynamic array kinds.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV13(LegacySnapshot<SpillExtentV8, Vec<WorksheetTable>>);

impl SnapshotV13 {
    /// Keep all table fields and upgrade the array extents.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade_with(|tables| tables, |()| None)
    }
}

#[cfg(test)]
mod tests {
    use super::SnapshotV13;
    use crate::model::snapshot::legacy_table::LegacyTable;
    use crate::model::snapshot::snapshot_v12::tests::{restore_legacy, table_source};
    use crate::model::{CalculatedColumnFormula, TableAutoFilter, TableStyleInfo, WorksheetTable};

    #[test]
    fn restores_extended_table_fields_from_upstream() {
        let mut table = WorksheetTable::from(LegacyTable::example());
        table.columns[0].calculated_formula = Some(CalculatedColumnFormula {
            text: "2+2".into(),
            array: Some(false),
        });
        table.style = Some(TableStyleInfo {
            name: Some("TableStyleMedium2".into()),
            show_row_stripes: Some(true),
            ..Default::default()
        });
        table.auto_filter = Some(TableAutoFilter {
            range: Some((table.first, table.last)),
            ..Default::default()
        });
        let source = SnapshotV13(table_source(table.clone(), ()));
        let restored = restore_legacy(13, &source);
        let sheet = restored.sheet(0).unwrap();
        assert_eq!(sheet.tables(), [table]);
        assert!(sheet.layout().is_none());
    }
}
