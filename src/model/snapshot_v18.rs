//! Restore source schema 18 before numeric custom filters were added.

use super::legacy_table_v18::LegacyTableV18;
use super::legacy_worksheet_filter::LegacyWorksheetFilter;
use super::legacy_worksheet_layout::LegacyWorksheetLayout;
use super::{Sheet, Snapshot, SnapshotCell};
use crate::model::{
    Cell, CellAddress, CellStyle, DateSystem, FileMetadata, NamedRange, RowVisibility,
    SavedSpillExtent, SheetPresentation, StyleContext,
};
use serde::Deserialize;
use std::borrow::Cow;

/// Schema 18 workbook source.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(crate) struct SnapshotV18 {
    sheets: Vec<SheetV18>,
    date_system: DateSystem,
    names: Vec<NamedRange>,
    file_metadata: Option<FileMetadata>,
    styles: Vec<CellStyle>,
    style_context: StyleContext,
}
/// Schema 18 worksheet source.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct SheetV18 {
    name: String,
    presentation: SheetPresentation,
    auto_filter: Option<LegacyWorksheetFilter>,
    tables: Vec<LegacyTableV18>,
    layout: Option<LegacyWorksheetLayout>,
    rows: Vec<u32>,
    visibility: Vec<(u32, RowVisibility)>,
    cells: Vec<SnapshotCell<'static>>,
    spill_cache: Vec<(CellAddress, CellAddress, Option<Cow<'static, Cell>>)>,
    spill_extents: Vec<(CellAddress, SavedSpillExtent)>,
}
impl SnapshotV18 {
    /// Upgrade legacy filters to the current source model.
    pub(crate) fn upgrade(self) -> Snapshot<'static> {
        Snapshot {
            sheets: self
                .sheets
                .into_iter()
                .map(|sheet| Sheet {
                    name: Cow::Owned(sheet.name),
                    presentation: sheet.presentation,
                    auto_filter: sheet.auto_filter.map(|filter| Cow::Owned(filter.into())),
                    tables: Cow::Owned(sheet.tables.into_iter().map(Into::into).collect()),
                    layout: sheet.layout.map(|layout| Cow::Owned(layout.into())),
                    rules: None,
                    rows: sheet.rows,
                    visibility: sheet.visibility,
                    cells: sheet.cells,
                    spill_cache: sheet.spill_cache,
                    spill_extents: sheet.spill_extents,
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
    use super::{LegacyTableV18, SheetV18, SnapshotV18};
    use crate::model::snapshot::legacy_table::LegacyTable;
    use crate::model::snapshot::snapshot_v12::tests::restore_legacy;
    use crate::model::{
        CellStyle, DateSystem, TableAutoFilter, TableFilterColumn, TableFilterValues,
        WorksheetAutoFilter, WorksheetTable,
    };

    #[test]
    fn restores_table_and_worksheet_value_filters() {
        let column = TableFilterColumn {
            index: 0,
            hidden_button: Some(true),
            show_button: None,
            filters: Some(TableFilterValues {
                blank: Some(true),
                values: vec!["7".into()],
            }),
            custom_filters: None,
        };
        let first = "A1".parse().unwrap();
        let last = "A2".parse().unwrap();
        let worksheet_filter = WorksheetAutoFilter {
            first,
            last,
            columns: vec![column.clone()],
        };
        let mut table = WorksheetTable::from(LegacyTable::example());
        table.auto_filter = Some(TableAutoFilter {
            range: Some((first, last)),
            columns: vec![column],
        });
        let source = SnapshotV18 {
            sheets: vec![SheetV18 {
                name: "Data".into(),
                presentation: Default::default(),
                auto_filter: Some(worksheet_filter.clone().into()),
                tables: vec![LegacyTableV18::from(table.clone())],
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
        let restored = restore_legacy(18, &source);
        let sheet = restored.sheet(0).unwrap();
        assert_eq!(sheet.auto_filter(), Some(&worksheet_filter));
        assert_eq!(sheet.tables(), [table]);
    }
}
