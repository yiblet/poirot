//! Source schema 13 migration for upstream snapshots with extended worksheet tables.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::legacy_table_v13::LegacyTableV13;
use super::snapshot_v8::SpillExtentV8;
use serde::Deserialize;

/// Decode source schema 13 with extended tables and implicit dynamic array kinds.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV13(LegacySnapshot<SpillExtentV8, Vec<LegacyTableV13>>);

impl SnapshotV13 {
    /// Keep all table fields and upgrade the array extents.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade_with(
            |tables| tables.into_iter().map(Into::into).collect(),
            |()| None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{LegacyTableV13, SnapshotV13};
    use crate::model::snapshot::legacy_table_column_v13::LegacyTableColumnV13;
    use crate::model::snapshot::snapshot_v12::tests::{restore_legacy, table_source};
    use crate::model::{CalculatedColumnFormula, TableAutoFilter, TableStyleInfo};

    #[test]
    fn restores_extended_table_fields_from_upstream() {
        let first = "A1".parse().unwrap();
        let last = "A2".parse().unwrap();
        let formula = CalculatedColumnFormula {
            text: "2+2".into(),
            array: Some(false),
        };
        let style = TableStyleInfo {
            name: Some("TableStyleMedium2".into()),
            show_row_stripes: Some(true),
            ..Default::default()
        };
        let auto_filter = TableAutoFilter {
            range: Some((first, last)),
            ..Default::default()
        };
        let table = LegacyTableV13 {
            id: 1,
            name: Some("Sales".into()),
            display_name: "Sales".into(),
            first,
            last,
            header_row: true,
            totals_row: false,
            insert_row: false,
            columns: vec![LegacyTableColumnV13 {
                id: 1,
                name: "Amount".into(),
                calculated_formula: Some(formula.clone()),
            }],
            style: Some(style.clone()),
            auto_filter: Some(auto_filter.clone().into()),
        };
        let source = SnapshotV13(table_source(table, ()));
        let restored = restore_legacy(13, &source);
        let sheet = restored.sheet(0).unwrap();
        let table = &sheet.tables()[0];
        assert_eq!((table.first, table.last), (first, last));
        assert_eq!(table.style, Some(style));
        assert_eq!(table.auto_filter, Some(auto_filter));
        assert_eq!(table.columns[0].calculated_formula, Some(formula));
        assert_eq!(table.columns[0].totals_function, None);
        assert_eq!(table.columns[0].totals_label, None);
        assert_eq!(table.columns[0].totals_formula, None);
        assert!(sheet.layout().is_none());
    }
}
