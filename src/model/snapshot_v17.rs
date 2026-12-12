//! Source schema 17 migration from the filter and fixed-array support on master.

use super::legacy_table_v18::LegacyTableV18;
use super::legacy_worksheet_filter::LegacyWorksheetFilter;
use super::{Sheet, Snapshot, SnapshotCell};
use crate::model::{
    Cell, CellAddress, CellStyle, DateSystem, FileMetadata, MergedRange, NamedRange, RowVisibility,
    SavedArrayKind, SavedSpillExtent, SheetPresentation, StyleContext, WorksheetLayout,
};
use serde::Deserialize;
use std::borrow::Cow;

/// Workbook source before merged ranges became part of the worksheet layout.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct SnapshotV17 {
    sheets: Vec<SheetV17>,
    date_system: DateSystem,
    names: Vec<NamedRange>,
    file_metadata: Option<FileMetadata>,
    styles: Vec<CellStyle>,
    style_context: StyleContext,
}

/// Schema 17 sheet with merged ranges and filter metadata before table definitions.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct SheetV17 {
    name: String,
    presentation: SheetPresentation,
    merged_ranges: Vec<MergedRange>,
    auto_filter: Option<LegacyWorksheetFilter>,
    tables: Vec<LegacyTableV18>,
    rows: Vec<u32>,
    visibility: Vec<(u32, RowVisibility)>,
    cells: Vec<SnapshotCell<'static>>,
    spill_cache: Vec<(CellAddress, CellAddress, Option<Cow<'static, Cell>>)>,
    spill_extents: Vec<(CellAddress, ExtentV17)>,
}

/// Saved rectangle in the field and variant order used by schema 17.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct ExtentV17 {
    last: CellAddress,
    formula: String,
    kind: ArrayKindV17,
}

/// Schema 17 array discriminants, with dynamic stored before fixed.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
enum ArrayKindV17 {
    Dynamic,
    Fixed,
}

impl SnapshotV17 {
    /// Restore merges as sparse layout and translate the historical array discriminants.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        Snapshot {
            sheets: self
                .sheets
                .into_iter()
                .map(|sheet| Sheet {
                    name: Cow::Owned(sheet.name),
                    presentation: sheet.presentation,
                    layout: (!sheet.merged_ranges.is_empty()).then_some(Cow::Owned(
                        WorksheetLayout {
                            merged_ranges: sheet.merged_ranges,
                            ..WorksheetLayout::default()
                        },
                    )),
                    auto_filter: sheet.auto_filter.map(|filter| Cow::Owned(filter.into())),
                    rules: None,
                    tables: Cow::Owned(sheet.tables.into_iter().map(Into::into).collect()),
                    rows: sheet.rows,
                    visibility: sheet.visibility,
                    cells: sheet.cells,
                    spill_cache: sheet.spill_cache,
                    spill_extents: sheet
                        .spill_extents
                        .into_iter()
                        .map(|(anchor, extent)| {
                            let kind = match extent.kind {
                                ArrayKindV17::Dynamic => SavedArrayKind::Dynamic,
                                ArrayKindV17::Fixed => SavedArrayKind::Fixed,
                            };
                            (
                                anchor,
                                SavedSpillExtent {
                                    last: extent.last,
                                    formula: extent.formula,
                                    kind,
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
    use super::{ArrayKindV17, ExtentV17, SheetV17, SnapshotV17};
    use crate::model::snapshot::Value;
    use crate::model::snapshot::snapshot_v12::tests::restore_legacy;
    use crate::model::{CellStyle, DateSystem, MergedRange, SavedArrayKind, WorksheetAutoFilter};
    use std::borrow::Cow;

    #[test]
    fn restores_merge_filter_and_both_array_discriminants() {
        let anchor = "A2".parse().unwrap();
        let dynamic_anchor = "C2".parse().unwrap();
        let last = "A3".parse().unwrap();
        let merged = MergedRange::new("E1".parse().unwrap(), "F1".parse().unwrap()).unwrap();
        let filter = WorksheetAutoFilter {
            first: "A1".parse().unwrap(),
            last: "C3".parse().unwrap(),
            columns: vec![],
        };
        let formula = "SEQUENCE(2)";
        let source = SnapshotV17 {
            sheets: vec![SheetV17 {
                name: "Data".into(),
                presentation: Default::default(),
                merged_ranges: vec![merged],
                auto_filter: Some(filter.clone().into()),
                tables: vec![],
                rows: vec![1],
                visibility: vec![],
                cells: vec![
                    (anchor, Value::Blank, Some(Cow::Borrowed(formula)), 0, None),
                    (
                        dynamic_anchor,
                        Value::Blank,
                        Some(Cow::Borrowed(formula)),
                        0,
                        None,
                    ),
                ],
                spill_cache: vec![],
                spill_extents: vec![
                    (
                        anchor,
                        ExtentV17 {
                            last,
                            formula: formula.into(),
                            kind: ArrayKindV17::Fixed,
                        },
                    ),
                    (
                        dynamic_anchor,
                        ExtentV17 {
                            last: "C3".parse().unwrap(),
                            formula: formula.into(),
                            kind: ArrayKindV17::Dynamic,
                        },
                    ),
                ],
            }],
            date_system: DateSystem::Excel1900,
            names: vec![],
            file_metadata: None,
            styles: vec![CellStyle::default()],
            style_context: Default::default(),
        };
        let restored = restore_legacy(17, &source);
        let sheet = restored.sheet(0).unwrap();
        assert_eq!(sheet.merged_ranges(), [merged]);
        assert_eq!(sheet.auto_filter(), Some(&filter));
        assert_eq!(sheet.saved_array_kind(anchor), Some(SavedArrayKind::Fixed));
        assert_eq!(
            sheet.saved_array_kind(dynamic_anchor),
            Some(SavedArrayKind::Dynamic)
        );
        assert_eq!(sheet.spill_extent(anchor), Some(last));
    }
}
