use crate::data::{WorkbookRecord, WorkbookSink};
use crate::decoded_sheet::DecodedSheet;
use crate::{AllocationError, Cell, CellAddress, IoError, WorkbookReadError};

/// Worksheet ready for sink delivery, with array results separated from authored cells.
pub(crate) struct ValidatedSheet {
    sheet: DecodedSheet,
    cached: Vec<CachedArrayCell>,
}

/// Stored child belonging to a validated array anchor.
struct CachedArrayCell {
    address: CellAddress,
    anchor: CellAddress,
    cell: Cell,
}

impl ValidatedSheet {
    /// Validate declared array ownership and move stored children out of the cell map.
    pub(crate) fn validate(mut sheet: DecodedSheet) -> Result<Self, IoError> {
        let allocation = |error| IoError::Allocation(AllocationError::ArrayCacheOwnership(error));
        let mut ranges = Vec::new();
        ranges
            .try_reserve_exact(sheet.arrays.len())
            .map_err(allocation)?;
        for &(anchor, last, _) in &sheet.arrays {
            anchor.validate()?;
            last.validate()?;
            if last.row < anchor.row || last.col < anchor.col {
                return Err(IoError::Read(
                    WorkbookReadError::InvalidArrayFormulaCacheRange,
                ));
            }
            if sheet
                .cells
                .get(&anchor)
                .is_none_or(|cell| cell.formula.is_none())
            {
                return Err(IoError::Read(
                    WorkbookReadError::ArrayCacheHasNoFormulaAnchor,
                ));
            }
            // SAFETY: The reservation covers one entry for each declared array.
            ranges.push((anchor, last));
        }
        if crate::rectangles::overlap(&mut ranges) {
            return Err(IoError::Read(
                WorkbookReadError::OverlappingArrayFormulaCacheRanges,
            ));
        }

        let mut cached = Vec::new();
        for (anchor, last) in ranges {
            // SAFETY: Both axes were checked above before the range was added.
            for (&address, cell) in sheet.cells.range_mut(anchor..=last) {
                if address == anchor || address.col < anchor.col || address.col > last.col {
                    continue;
                }
                if cell.formula.is_some() {
                    return Err(IoError::Read(
                        WorkbookReadError::ArrayCacheOverlapsAnAuthoredFormula,
                    ));
                }
                cached.try_reserve(1).map_err(allocation)?;
                // SAFETY: The successful reservation covers this additional child.
                cached.push(CachedArrayCell {
                    address,
                    anchor,
                    cell: std::mem::take(cell),
                });
            }
        }
        // Remove the empty entries left by taking children out of their disjoint ranges.
        for child in &cached {
            sheet.cells.remove(&child.address);
        }
        // SAFETY: CellAddress has a total order over its integral coordinates.
        cached.sort_unstable_by_key(|child| child.address);
        Ok(Self { sheet, cached })
    }

    /// Publish validated records in workbook order and stop on the first sink error.
    pub(crate) fn emit<S: WorkbookSink>(self, name: String, sink: &mut S) -> Result<(), S::Error> {
        let Self { sheet, cached } = self;
        sink.record(WorkbookRecord::Sheet {
            name,
            presentation: sheet.presentation,
        })?;
        if !sheet.layout.is_empty() {
            sink.record(WorkbookRecord::Layout(sheet.layout))?;
        }
        if !sheet.rules.validations.is_empty() || !sheet.rules.conditional_formats.is_empty() {
            sink.record(WorkbookRecord::Rules(sheet.rules))?;
        }
        if let Some(filter) = sheet.auto_filter {
            sink.record(WorkbookRecord::AutoFilter(filter))?;
        }
        for table in sheet.tables {
            sink.record(WorkbookRecord::Table(table))?;
        }
        for (index, visibility) in sheet.rows {
            sink.record(WorkbookRecord::Row { index, visibility })?;
        }
        for (address, cell) in sheet.cells {
            sink.record(WorkbookRecord::Cell { address, cell })?;
        }
        for (anchor, last, kind) in sheet.arrays {
            sink.record(WorkbookRecord::Array { anchor, last, kind })?;
        }
        for CachedArrayCell {
            address,
            anchor,
            cell,
        } in cached
        {
            sink.record(WorkbookRecord::ArrayCell {
                address,
                anchor,
                cell,
            })?;
        }
        Ok(())
    }
}
