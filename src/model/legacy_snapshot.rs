//! Source snapshot wire records from historical worksheet formats.

use super::legacy_sheet::LegacySheet;
use super::{Sheet, Snapshot};
use crate::model::{
    CellStyle, DateSystem, FileMetadata, NamedRange, SavedSpillExtent, StyleContext,
};
use serde::Deserialize;
use std::borrow::Cow;

/// Workbook source payload shared by schemas 8, 9, 10, 12, 13 and 14.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacySnapshot<Extent, Tables = (), Layout = ()> {
    pub(super) sheets: Vec<LegacySheet<Extent, Tables, Layout>>,
    pub(super) date_system: DateSystem,
    pub(super) names: Vec<NamedRange>,
    pub(super) file_metadata: Option<FileMetadata>,
    pub(super) styles: Vec<CellStyle>,
    pub(super) style_context: StyleContext,
}

impl<Extent: Into<SavedSpillExtent>> LegacySnapshot<Extent> {
    /// Convert historical source records into a snapshot without worksheet layout.
    pub(super) fn upgrade(self) -> Snapshot<'static> {
        self.upgrade_with(|()| Vec::new(), |()| None)
    }
}

impl<Extent: Into<SavedSpillExtent>, Tables, Layout> LegacySnapshot<Extent, Tables, Layout> {
    /// Convert historical source records, mapping their table and layout payloads.
    pub(super) fn upgrade_with(
        self,
        tables: impl Fn(Tables) -> Vec<crate::model::WorksheetTable>,
        layout: impl Fn(Layout) -> Option<crate::model::WorksheetLayout>,
    ) -> Snapshot<'static> {
        Snapshot {
            sheets: self
                .sheets
                .into_iter()
                .map(|sheet| Sheet {
                    name: Cow::Owned(sheet.name),
                    presentation: sheet.presentation,
                    auto_filter: None,
                    tables: Cow::Owned(tables(sheet.tables)),
                    layout: layout(sheet.layout).map(Cow::Owned),
                    rules: None,
                    rows: sheet.rows,
                    visibility: sheet.visibility,
                    cells: sheet.cells,
                    spill_cache: sheet.spill_cache,
                    spill_extents: sheet
                        .spill_extents
                        .into_iter()
                        .map(|(anchor, extent)| (anchor, extent.into()))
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
