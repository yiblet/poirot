//! Source schema 14 migration for upstream snapshots with worksheet table totals.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::legacy_table_v18::LegacyTableV18;
use super::snapshot_v8::SpillExtentV8;
use serde::Deserialize;

/// Decode source schema 14 with table totals and implicit dynamic array kinds.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV14(LegacySnapshot<SpillExtentV8, Vec<LegacyTableV18>>);

impl SnapshotV14 {
    /// Preserve table definitions and upgrade the array extents.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade_with(
            |tables| tables.into_iter().map(Into::into).collect(),
            |()| None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::SnapshotV14;
    use crate::model::snapshot::legacy_table::LegacyTable;
    use crate::model::snapshot::snapshot_v12::tests::{restore_legacy, table_source};
    use crate::model::{TotalsRowFormula, TotalsRowFunction, WorksheetTable};

    #[test]
    fn restores_totals_definitions_from_the_upstream_source_schema() {
        let mut table = WorksheetTable::from(LegacyTable::example());
        table.totals_row = true;
        table.last = "A3".parse().unwrap();
        let column = &mut table.columns[0];
        column.totals_function = Some(TotalsRowFunction::Custom);
        column.totals_label = Some("Total & tax".into());
        column.totals_formula = Some(TotalsRowFormula {
            text: "SUM(Sales[Amount])".into(),
            array: Some(false),
        });
        let source = SnapshotV14(table_source(table.clone().into(), ()));
        let restored = restore_legacy(14, &source);
        let sheet = restored.sheet(0).unwrap();
        assert_eq!(sheet.tables(), [table]);
        assert!(sheet.layout().is_none());
    }
}
