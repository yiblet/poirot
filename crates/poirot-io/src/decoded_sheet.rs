use crate::{
    Cell, CellAddress, RowVisibility, SavedArrayKind, SheetPresentation, WorksheetAutoFilter,
    WorksheetLayout, WorksheetTable,
};
use std::collections::BTreeMap;

/// Decoded worksheet records before saved array ownership has been checked.
#[derive(Default)]
pub(crate) struct DecodedSheet {
    pub(crate) presentation: SheetPresentation,
    pub(crate) layout: WorksheetLayout,
    pub(crate) rules: crate::WorksheetRules,
    pub(crate) auto_filter: Option<WorksheetAutoFilter>,
    pub(crate) table_ids: Option<Vec<String>>,
    pub(crate) tables: Vec<WorksheetTable>,
    pub(crate) rows: BTreeMap<u32, RowVisibility>,
    pub(crate) cells: BTreeMap<CellAddress, Cell>,
    pub(crate) arrays: Vec<(CellAddress, CellAddress, SavedArrayKind)>,
}
