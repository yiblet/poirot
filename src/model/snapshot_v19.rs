//! Restore source schema 19 before worksheet rules.

use super::legacy_worksheet_layout::LegacyWorksheetLayout;
use super::{Sheet, Snapshot, SnapshotCell};
use crate::model::{
    Cell, CellAddress, CellStyle, DateSystem, FileMetadata, NamedRange, RowVisibility,
    SavedSpillExtent, SheetPresentation, StyleContext, WorksheetAutoFilter, WorksheetTable,
};
use serde::Deserialize;
use std::borrow::Cow;

/// Schema 19 workbook source.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct SnapshotV19 {
    sheets: Vec<SheetV19>,
    date_system: DateSystem,
    names: Vec<NamedRange>,
    file_metadata: Option<FileMetadata>,
    styles: Vec<CellStyle>,
    style_context: StyleContext,
}

/// Schema 19 worksheet source.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct SheetV19 {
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
}

impl SnapshotV19 {
    /// Restore the old source with no worksheet rules.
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
                    rules: None,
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
    use super::{SheetV19, SnapshotV19};
    use crate::model::snapshot::snapshot_v12::tests::restore_legacy;
    use crate::model::{CellStyle, DateSystem};

    #[test]
    fn restores_source_without_rules() {
        let source = SnapshotV19 {
            sheets: vec![SheetV19 {
                name: "Data".into(),
                presentation: Default::default(),
                auto_filter: None,
                tables: vec![],
                layout: None,
                rows: vec![],
                visibility: vec![],
                cells: vec![],
                spill_cache: vec![],
                spill_extents: vec![],
            }],
            date_system: DateSystem::Excel1900,
            names: vec![],
            file_metadata: None,
            styles: vec![CellStyle::default()],
            style_context: Default::default(),
        };
        let restored = restore_legacy(19, &source);
        assert_eq!(restored.sheet(0).unwrap().name(), "Data");
        assert!(restored.sheet(0).unwrap().rules().is_none());
    }
}
