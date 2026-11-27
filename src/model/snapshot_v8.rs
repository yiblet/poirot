//! Source schema 8 migration for snapshots written before array kinds were stored.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use crate::model::{CellAddress, SavedArrayKind, SavedSpillExtent};
use serde::Deserialize;

/// Decode source schema 8 without reading array kinds or worksheet layout.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV8(LegacySnapshot<SpillExtentV8>);

/// Schema 8 treated every saved array footprint as dynamic.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct SpillExtentV8 {
    last: CellAddress,
    formula: String,
}

impl From<SpillExtentV8> for SavedSpillExtent {
    fn from(extent: SpillExtentV8) -> Self {
        Self {
            last: extent.last,
            formula: extent.formula,
            kind: SavedArrayKind::Dynamic,
        }
    }
}

impl SnapshotV8 {
    /// Convert schema 8 source and preserve its dynamic spill behavior.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::snapshot::Value;
    use crate::model::snapshot::legacy_sheet::LegacySheet;
    use crate::model::{CellStyle, DateSystem, SheetPresentation, StyleContext};
    use std::borrow::Cow;

    #[test]
    fn saved_schema_eight_array_geometry_migrates_as_dynamic() {
        let anchor: CellAddress = "A1".parse().unwrap();
        let child: CellAddress = "A2".parse().unwrap();
        let legacy = SnapshotV8(LegacySnapshot {
            sheets: vec![LegacySheet {
                name: "Data".into(),
                presentation: SheetPresentation::default(),
                tables: (),
                layout: (),
                rows: vec![anchor.row, child.row],
                visibility: Vec::new(),
                cells: vec![
                    (
                        anchor,
                        Value::Number(1_f64.to_bits()),
                        Some(Cow::Borrowed("{1;2}")),
                        0,
                        None,
                    ),
                    (child, Value::Number(2_f64.to_bits()), None, 0, None),
                ],
                spill_cache: vec![(child, anchor, None)],
                spill_extents: vec![(
                    anchor,
                    SpillExtentV8 {
                        last: child,
                        formula: "{1;2}".into(),
                    },
                )],
            }],
            date_system: DateSystem::Excel1900,
            names: Vec::new(),
            file_metadata: None,
            styles: vec![CellStyle::default()],
            style_context: StyleContext::default(),
        });
        let bytes = postcard::to_allocvec(&legacy).unwrap();
        let decoded: SnapshotV8 = postcard::from_bytes(&bytes).unwrap();
        let restored = decoded.upgrade().restore().unwrap();
        let sheet = restored.sheet(0).unwrap();
        assert_eq!(
            sheet.saved_array_kind(anchor),
            Some(SavedArrayKind::Dynamic)
        );
        assert_eq!(sheet.spill_extent(anchor), Some(child));
        assert_eq!(sheet.spill_owner(child), Some(anchor));
    }
}
