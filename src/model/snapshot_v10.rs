//! Source schema 10 migration for snapshots with layout and array kinds.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use super::legacy_worksheet_layout::LegacyWorksheetLayout;
use crate::model::SavedSpillExtent;
use serde::Deserialize;

/// Decode source schema 10, which stored layout and array kinds without tables.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV10(LegacySnapshot<SavedSpillExtent, (), Option<LegacyWorksheetLayout>>);

impl SnapshotV10 {
    /// Preserve the layout and array kinds in the combined source schema.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0
            .upgrade_with(|()| Vec::new(), |layout| layout.map(Into::into))
    }
}

#[cfg(test)]
mod tests {
    use super::SnapshotV10;
    use crate::model::snapshot::{legacy_sheet::LegacySheet, legacy_snapshot::LegacySnapshot};
    use crate::model::{DateSystem, RowHeight, WorksheetLayout};

    #[test]
    fn restores_layout_from_the_previous_io_branch_schema() {
        let mut layout = WorksheetLayout::default();
        layout.row_heights.insert(0, RowHeight::new(18.).unwrap());
        let source = SnapshotV10(LegacySnapshot {
            sheets: vec![LegacySheet {
                name: "Data".into(),
                presentation: Default::default(),
                tables: (),
                layout: Some(layout.clone().into()),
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
            style_context: Default::default(),
        });
        let bytes = postcard::to_allocvec(&source).unwrap();
        let decoded: SnapshotV10 = postcard::from_bytes(&bytes).unwrap();
        let restored = decoded.upgrade().restore().unwrap();
        assert_eq!(restored.sheet(0).unwrap().layout(), Some(&layout));
    }
}
