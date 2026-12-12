//! Restore source schema 20 before row and column styles.

use super::legacy_worksheet_layout::LegacyWorksheetLayout;
use super::{Sheet, Snapshot, SnapshotCell};
use crate::model::{
    Cell, CellAddress, CellStyle, DateSystem, FileMetadata, NamedRange, RowVisibility,
    SavedSpillExtent, SheetPresentation, StyleContext, WorksheetAutoFilter, WorksheetTable,
};
use serde::Deserialize;
use std::borrow::Cow;

/// Schema 20 workbook source.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct SnapshotV20 {
    sheets: Vec<SheetV20>,
    date_system: DateSystem,
    names: Vec<NamedRange>,
    file_metadata: Option<FileMetadata>,
    styles: Vec<CellStyle>,
    style_context: StyleContext,
}

/// Schema 20 worksheet source.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct SheetV20 {
    name: String,
    presentation: SheetPresentation,
    auto_filter: Option<WorksheetAutoFilter>,
    tables: Vec<WorksheetTable>,
    layout: Option<LegacyWorksheetLayout>,
    rows: Vec<u32>,
    visibility: Vec<(u32, RowVisibility)>,
    cells: Vec<SnapshotCell<'static>>,
    spill_cache: Vec<(CellAddress, CellAddress, Option<Cow<'static, Cell>>)>,
    spill_extents: Vec<(CellAddress, SavedSpillExtent)>,
    rules: Option<poirot_io::WorksheetRules>,
}

impl SnapshotV20 {
    /// Restore the old source with empty row and column style metadata.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        Snapshot {
            sheets: self
                .sheets
                .into_iter()
                .map(|sheet| Sheet {
                    name: Cow::Owned(sheet.name),
                    presentation: sheet.presentation,
                    auto_filter: sheet.auto_filter.map(Cow::Owned),
                    tables: Cow::Owned(sheet.tables),
                    layout: sheet.layout.map(|layout| Cow::Owned(layout.into())),
                    rows: sheet.rows,
                    visibility: sheet.visibility,
                    cells: sheet.cells,
                    spill_cache: sheet.spill_cache,
                    spill_extents: sheet.spill_extents,
                    rules: sheet.rules.map(Cow::Owned),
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
    use super::{SheetV20, SnapshotV20};
    use crate::model::snapshot::snapshot_v12::tests::restore_legacy;
    use crate::model::{
        CellStyle, ColumnWidth, ConditionalFormat, ConditionalRule, DateSystem, RowHeight,
        WorksheetLayout, WorksheetRange, WorksheetRules,
    };

    #[test]
    fn restores_source_with_old_layout_and_rules() {
        let mut layout = WorksheetLayout::default();
        layout.row_heights.insert(2, RowHeight::new(18.).unwrap());
        layout
            .column_widths
            .push(ColumnWidth::new(1, 2, 12.).unwrap());
        let rules = WorksheetRules {
            validations: vec![],
            conditional_formats: vec![ConditionalFormat {
                ranges: vec![WorksheetRange {
                    first: "A1".parse().unwrap(),
                    last: "A2".parse().unwrap(),
                }],
                rules: vec![ConditionalRule {
                    formula: "A1>0".into(),
                    priority: 1,
                    stop_if_true: None,
                    fill: None,
                }],
            }],
        };
        let source = SnapshotV20 {
            sheets: vec![SheetV20 {
                name: "Data".into(),
                presentation: Default::default(),
                auto_filter: None,
                tables: vec![],
                layout: Some(layout.clone().into()),
                rows: vec![],
                visibility: vec![],
                cells: vec![],
                spill_cache: vec![],
                spill_extents: vec![],
                rules: Some(rules.clone()),
            }],
            date_system: DateSystem::Excel1900,
            names: vec![],
            file_metadata: None,
            styles: vec![CellStyle::default()],
            style_context: Default::default(),
        };
        let restored = restore_legacy(20, &source);
        assert_eq!(restored.sheet(0).unwrap().name(), "Data");
        assert_eq!(restored.sheet(0).unwrap().layout(), Some(&layout));
        assert_eq!(restored.sheet(0).unwrap().rules(), Some(&rules));
    }
}
