//! Source schema 9 migration for snapshots that lack worksheet layout.

use super::Snapshot;
use super::legacy_snapshot::LegacySnapshot;
use crate::model::SavedSpillExtent;
use serde::Deserialize;

/// Decode source schema 9 without reading worksheet layout fields.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(transparent)]
pub(crate) struct SnapshotV9(LegacySnapshot<SavedSpillExtent>);

impl SnapshotV9 {
    /// Convert schema 9 source records and retain their saved array kinds.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        self.0.upgrade()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::snapshot::Value;
    use crate::model::snapshot::legacy_sheet::LegacySheet;
    use crate::model::{
        CellAddress, CellStyle, DateSystem, SavedArrayKind, SheetPresentation, StyleContext,
    };
    use std::borrow::Cow;

    #[test]
    fn schema_nine_source_keeps_fixed_arrays_and_starts_without_layout() {
        let anchor: CellAddress = "A1".parse().unwrap();
        let last: CellAddress = "B1".parse().unwrap();
        let legacy = SnapshotV9(LegacySnapshot {
            sheets: vec![LegacySheet {
                name: "Data".into(),
                presentation: SheetPresentation::default(),
                tables: (),
                layout: (),
                rows: vec![0],
                visibility: Vec::new(),
                cells: vec![(
                    anchor,
                    Value::Number(1_f64.to_bits()),
                    Some(Cow::Borrowed("{1,2}")),
                    0,
                    None,
                )],
                spill_cache: Vec::new(),
                spill_extents: vec![(
                    anchor,
                    SavedSpillExtent {
                        last,
                        formula: "{1,2}".into(),
                        kind: SavedArrayKind::Fixed,
                    },
                )],
            }],
            date_system: DateSystem::Excel1900,
            names: Vec::new(),
            file_metadata: None,
            styles: vec![CellStyle::default()],
            style_context: StyleContext::default(),
        });
        let payload = postcard::to_allocvec(&legacy).unwrap();
        let mut bytes = b"ROISNAP\0\x01\x00\x09\x00\0\0\0\0".to_vec();
        bytes.extend_from_slice(&0_u64.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&0_u64.to_le_bytes());
        bytes.extend_from_slice(&payload);

        let restored = crate::eval::artifact::decode(
            &bytes,
            Default::default(),
            crate::eval::artifact::PreparedPolicy::SourceOnly,
        )
        .unwrap();
        let sheet = restored.workbook().sheet(0).unwrap();
        assert!(sheet.layout().is_none());
        assert_eq!(sheet.saved_array_kind(anchor), Some(SavedArrayKind::Fixed));
        assert_eq!(sheet.spill_extent(anchor), Some(last));
    }
}
