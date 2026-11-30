//! Source schema 14 migration for native reader snapshots with basic tables.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::legacy_table::LegacyTable;
use crate::model::{SavedSpillExtent, WorksheetLayout};
use serde::Deserialize;

/// Decode source schema 14 with basic tables, layout and explicit array kinds.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV14(
    LegacySnapshot<SavedSpillExtent, Vec<LegacyTable>, Option<WorksheetLayout>>,
);

impl SnapshotV14 {
    /// Preserve worksheet layout and populate the missing table fields.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade_with(
            |tables| tables.into_iter().map(Into::into).collect(),
            |layout| layout,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{LegacyTable, SnapshotV14};
    use crate::model::snapshot::snapshot_v12::tests::{restore_legacy, table_source};
    use crate::model::{RowHeight, WorksheetLayout, WorksheetTable};

    #[test]
    fn restores_layout_and_basic_tables_from_the_native_reader() {
        let mut layout = WorksheetLayout::default();
        layout.row_heights.insert(0, RowHeight::new(17.).unwrap());
        let source = SnapshotV14(table_source(LegacyTable::example(), Some(layout.clone())));
        let restored = restore_legacy(14, &source);
        let sheet = restored.sheet(0).unwrap();
        assert_eq!(
            sheet.tables(),
            [WorksheetTable::from(LegacyTable::example())]
        );
        assert_eq!(sheet.layout(), Some(&layout));
    }
}
