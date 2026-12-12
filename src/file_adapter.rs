//! File records over Poirot's sparse workbook storage.
use crate::model::{
    CellAddress, CellStyle, DateSystem, NamedRange, RowVisibility, SheetPresentation, StyleContext,
    Workbook, Worksheet, WorksheetLayout,
};
use poirot_io::ModelError;
use poirot_io::data::{CellRef, SheetSource, WorkbookRecord, WorkbookSink, WorkbookSource};

impl SheetSource for Worksheet {
    fn name(&self) -> &str {
        self.name()
    }

    fn cells(&self) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
        self.cells()
            .iter()
            .map(|(address, cell)| (*address, cell.into()))
    }

    fn get(&self, address: CellAddress) -> Option<CellRef<'_>> {
        self.get_validated(address).map(Into::into)
    }

    fn rows(&self) -> impl Iterator<Item = (u32, RowVisibility)> {
        self.row_indices()
            .map(|row| (row, self.row_visibility(row)))
    }

    fn presentation(&self) -> SheetPresentation {
        self.presentation()
    }

    fn layout(&self) -> Option<&WorksheetLayout> {
        self.layout()
    }

    fn rules(&self) -> Option<&poirot_io::WorksheetRules> {
        self.rules()
    }

    fn auto_filter(&self) -> Option<&poirot_io::WorksheetAutoFilter> {
        self.auto_filter()
    }

    fn tables(&self) -> &[poirot_io::WorksheetTable] {
        self.tables()
    }

    fn spill_extents(&self) -> impl Iterator<Item = (CellAddress, CellAddress)> {
        self.spill_extents()
    }

    fn spill_extent(&self, anchor: CellAddress) -> Option<CellAddress> {
        self.spill_extent(anchor)
    }

    fn saved_array_kind(&self, anchor: CellAddress) -> Option<crate::model::SavedArrayKind> {
        self.saved_array_kind(anchor)
    }

    fn spill_owner(&self, address: CellAddress) -> Option<CellAddress> {
        self.spill_owner(address)
    }

    fn stored_range(
        &self,
        first: CellAddress,
        last: CellAddress,
    ) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
        self.cells()
            .range(first..=last)
            .filter(move |(at, _)| at.col >= first.col && at.col <= last.col)
            .map(|(address, cell)| (*address, cell.into()))
    }
}

impl WorkbookSource for Workbook {
    type Sheet = Worksheet;

    fn sheets(&self) -> impl ExactSizeIterator<Item = &Worksheet> {
        self.sheets().iter()
    }

    fn date_system(&self) -> DateSystem {
        self.date_system
    }

    fn named_ranges(&self) -> impl Iterator<Item = &NamedRange> {
        self.named_ranges.iter()
    }

    fn style_context(&self) -> Option<&StyleContext> {
        Some(&self.style_context)
    }
}

impl WorkbookSink for Workbook {
    type Error = ModelError;

    fn record(&mut self, record: WorkbookRecord) -> Result<(), ModelError> {
        match record {
            WorkbookRecord::Workbook {
                date_system,
                styles,
            } => {
                if !self.sheets().is_empty()
                    || !self.named_ranges.is_empty()
                    || self.file_metadata.is_some()
                {
                    return Err(ModelError::ImportTargetNotEmpty);
                }
                self.date_system = date_system;
                self.style_context = styles;
            }
            WorkbookRecord::DefinedName(name) => self.named_ranges.push(name),
            WorkbookRecord::Sheet { name, presentation } => {
                self.import_sheet(name)?.set_presentation(presentation);
            }
            WorkbookRecord::Layout(layout) => imported_sheet(self)?.set_layout(layout)?,
            WorkbookRecord::Rules(rules) => imported_sheet(self)?.set_rules(rules)?,
            WorkbookRecord::AutoFilter(filter) => {
                imported_sheet(self)?.set_auto_filter(Some(filter))?
            }
            WorkbookRecord::Table(table) => imported_sheet(self)?.tables.push(table),
            WorkbookRecord::Row { index, visibility } => {
                let sheet = imported_sheet(self)?;
                if visibility == RowVisibility::default() {
                    sheet.create_row(index)?;
                } else {
                    sheet.set_row_visibility(index, visibility)?;
                }
            }
            WorkbookRecord::Cell { address, cell } => {
                imported_sheet(self)?.set_imported(address, cell)?;
            }
            WorkbookRecord::Array { anchor, last, kind } => {
                let sheet = imported_sheet(self)?;
                let formula = sheet
                    .get_validated(anchor)
                    .and_then(|cell| cell.formula.clone())
                    .ok_or(ModelError::InvalidSpillExtent { anchor, last })?;
                sheet.set_array_formula_extent(anchor, last, &formula, kind)?;
            }
            WorkbookRecord::ArrayCell {
                address,
                anchor,
                cell,
            } => {
                // General can override a formatted workbook default.
                let keep_presentation = cell.style != CellStyle::default()
                    || &cell.style != self.style_context.default_style();
                imported_sheet(self)?.import_spill_cell(
                    address,
                    anchor,
                    cell,
                    keep_presentation,
                )?;
            }
            WorkbookRecord::FileMetadata(metadata) => self.file_metadata = Some(metadata),
        }
        Ok(())
    }
}

fn imported_sheet(workbook: &mut Workbook) -> Result<&mut Worksheet, ModelError> {
    workbook
        .sheets_mut()
        .last_mut()
        .ok_or(ModelError::ImportSheetMissing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use poirot_io::data::CellValueRef;

    #[test]
    fn rectangular_source_view_skips_neighbor_columns_and_keeps_stored_blanks() {
        let mut book = Workbook::new();
        let sheet = book.add_sheet("Data").unwrap();
        for address in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"] {
            sheet.set_value(address, crate::CellValue::Blank).unwrap();
        }
        let selected =
            SheetSource::stored_range(sheet, "B1".parse().unwrap(), "B3".parse().unwrap())
                .map(|(at, cell)| (at.to_string(), cell.value))
                .collect::<Vec<_>>();
        assert_eq!(
            selected,
            [
                ("B1".into(), CellValueRef::Blank),
                ("B2".into(), CellValueRef::Blank),
                ("B3".into(), CellValueRef::Blank),
            ]
        );
    }
}
