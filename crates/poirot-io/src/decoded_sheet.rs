use crate::data::{WorkbookRecord, WorkbookSink};
use crate::{
    Cell, CellAddress, IoError, ReadIntoError, RowVisibility, SavedArrayKind, SheetPresentation,
    WorkbookReadError, WorksheetAutoFilter, WorksheetLayout, WorksheetTable,
};
use std::collections::BTreeMap;

/// Worksheet-local recovery for shared formulas and saved arrays.
#[derive(Default)]
pub(crate) struct DecodedSheet {
    pub(crate) presentation: SheetPresentation,
    pub(crate) layout: WorksheetLayout,
    pub(crate) auto_filter: Option<WorksheetAutoFilter>,
    pub(crate) table_ids: Option<Vec<String>>,
    pub(crate) tables: Vec<WorksheetTable>,
    pub(crate) rows: BTreeMap<u32, RowVisibility>,
    pub(crate) cells: BTreeMap<CellAddress, Cell>,
    pub(crate) arrays: Vec<(CellAddress, CellAddress, SavedArrayKind)>,
}

impl DecodedSheet {
    /// Emit owned records after resolving array cache ownership.
    pub(crate) fn emit<S: WorkbookSink>(
        self,
        name: String,
        sink: &mut S,
    ) -> Result<(), ReadIntoError<S::Error>> {
        let mut owners = BTreeMap::new();
        for &(anchor, last, _) in &self.arrays {
            if last.row < anchor.row || last.col < anchor.col {
                return Err(IoError::Read(WorkbookReadError::InvalidArrayFormulaCacheRange).into());
            }
            if self
                .cells
                .get(&anchor)
                .is_none_or(|cell| cell.formula.is_none())
            {
                return Err(IoError::Read(WorkbookReadError::ArrayCacheHasNoFormulaAnchor).into());
            }
            // SAFETY: The preceding bounds check ensures the range end follows the start.
            for (&address, cell) in self.cells.range(anchor..=last) {
                if address == anchor || address.col < anchor.col || address.col > last.col {
                    continue;
                }
                if cell.formula.is_some() {
                    return Err(IoError::Read(
                        WorkbookReadError::ArrayCacheOverlapsAnAuthoredFormula,
                    )
                    .into());
                }
                owners.insert(address, anchor);
            }
        }
        sink.record(WorkbookRecord::Sheet {
            name,
            presentation: self.presentation,
        })
        .map_err(ReadIntoError::Sink)?;
        if !self.layout.is_empty() {
            sink.record(WorkbookRecord::Layout(self.layout))
                .map_err(ReadIntoError::Sink)?;
        }
        if let Some(filter) = self.auto_filter {
            sink.record(WorkbookRecord::AutoFilter(filter))
                .map_err(ReadIntoError::Sink)?;
        }
        for table in self.tables {
            sink.record(WorkbookRecord::Table(table))
                .map_err(ReadIntoError::Sink)?;
        }
        for (index, visibility) in self.rows {
            sink.record(WorkbookRecord::Row { index, visibility })
                .map_err(ReadIntoError::Sink)?;
        }
        let mut cached = Vec::new();
        for (address, cell) in self.cells {
            if let Some(anchor) = owners.get(&address) {
                cached.push(WorkbookRecord::ArrayCell {
                    address,
                    anchor: *anchor,
                    cell,
                });
            } else {
                sink.record(WorkbookRecord::Cell { address, cell })
                    .map_err(ReadIntoError::Sink)?;
            }
        }
        for (anchor, last, kind) in self.arrays {
            sink.record(WorkbookRecord::Array { anchor, last, kind })
                .map_err(ReadIntoError::Sink)?;
        }
        for record in cached {
            sink.record(record).map_err(ReadIntoError::Sink)?;
        }
        Ok(())
    }
}
