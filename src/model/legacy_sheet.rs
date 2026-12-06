use super::SnapshotCell;
use crate::model::{Cell, CellAddress, RowVisibility, SheetPresentation};
use serde::Deserialize;
use std::borrow::Cow;

/// Historical worksheet payload, parameterized by the saved-extent wire format.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
pub(super) struct LegacySheet<Extent, Tables, Layout> {
    pub(super) name: String,
    pub(super) presentation: SheetPresentation,
    pub(super) tables: Tables,
    pub(super) layout: Layout,
    pub(super) rows: Vec<u32>,
    pub(super) visibility: Vec<(u32, RowVisibility)>,
    pub(super) cells: Vec<SnapshotCell<'static>>,
    pub(super) spill_cache: Vec<(CellAddress, CellAddress, Option<Cow<'static, Cell>>)>,
    pub(super) spill_extents: Vec<(CellAddress, Extent)>,
}
