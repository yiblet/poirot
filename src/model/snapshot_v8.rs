//! Source schema 8 migration for snapshots written before array kinds were stored.
use super::{Sheet, Snapshot, SnapshotCell};
use crate::model::{
    Cell, CellAddress, CellStyle, DateSystem, FileMetadata, NamedRange, RowVisibility,
    SavedArrayKind, SavedSpillExtent, SheetPresentation, StyleContext,
};
use serde::Deserialize;
use std::borrow::Cow;

/// Decode the previous source wire schema independently of the current source layout.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct SnapshotV8 {
    sheets: Vec<SheetV8>,
    date_system: DateSystem,
    names: Vec<NamedRange>,
    file_metadata: Option<FileMetadata>,
    styles: Vec<CellStyle>,
    style_context: StyleContext,
}

/// Previously serialized worksheet and its unclassified spill extents.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct SheetV8 {
    name: String,
    presentation: SheetPresentation,
    rows: Vec<u32>,
    visibility: Vec<(u32, RowVisibility)>,
    cells: Vec<SnapshotCell<'static>>,
    spill_cache: Vec<(CellAddress, CellAddress, Option<Cow<'static, Cell>>)>,
    spill_extents: Vec<(CellAddress, SpillExtentV8)>,
}

/// Schema 8 treated every saved array footprint as dynamic.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct SpillExtentV8 {
    last: CellAddress,
    formula: String,
}

impl SnapshotV8 {
    /// Convert the decoded source and preserve schema 8's dynamic spill behavior.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        Snapshot {
            sheets: self
                .sheets
                .into_iter()
                .map(|sheet| Sheet {
                    name: Cow::Owned(sheet.name),
                    presentation: sheet.presentation,
                    rows: sheet.rows,
                    visibility: sheet.visibility,
                    cells: sheet.cells,
                    spill_cache: sheet.spill_cache,
                    spill_extents: sheet
                        .spill_extents
                        .into_iter()
                        .map(|(anchor, extent)| {
                            (
                                anchor,
                                SavedSpillExtent {
                                    last: extent.last,
                                    formula: extent.formula,
                                    kind: SavedArrayKind::Dynamic,
                                },
                            )
                        })
                        .collect(),
                })
                .collect(),
            date_system: self.date_system,
            names: Cow::Owned(self.names),
            file_metadata: self.file_metadata,
            styles: self.styles.into_iter().map(Cow::Owned).collect(),
            style_context: self.style_context,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::snapshot::Value;

    #[test]
    fn saved_schema_eight_array_geometry_migrates_as_dynamic() {
        let anchor: CellAddress = "A1".parse().unwrap();
        let child: CellAddress = "A2".parse().unwrap();
        let legacy = SnapshotV8 {
            sheets: vec![SheetV8 {
                name: "Data".into(),
                presentation: SheetPresentation::default(),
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
        };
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
