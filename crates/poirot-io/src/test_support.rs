//! Small in-memory file-record sink used only to test codecs independently of Poirot.
use crate::data::{CellRef, SheetSource, WorkbookRecord, WorkbookSink, WorkbookSource};
use crate::{
    Cell, CellAddress, CellValue, DateSystem, FileMetadata, ModelError, NamedRange, RowVisibility,
    SavedArrayKind, SheetPresentation, StyleContext, WorksheetLayout,
};
use std::collections::{BTreeMap, BTreeSet};

/// Sparse worksheet fixture for file codecs, with explicit saved array ownership.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Worksheet {
    name: String,
    cells: BTreeMap<CellAddress, Cell>,
    // Deliberately accessible so codec tests can supply invalid custom-source rows.
    pub(super) rows: BTreeSet<u32>,
    pub(super) auto_filter: Option<crate::WorksheetAutoFilter>,
    visibility: BTreeMap<u32, RowVisibility>,
    presentation: SheetPresentation,
    pub(super) layout: Option<WorksheetLayout>,
    rules: Option<crate::WorksheetRules>,
    tables: Vec<crate::WorksheetTable>,
    extents: BTreeMap<CellAddress, (CellAddress, String, SavedArrayKind)>,
    children: BTreeMap<CellAddress, (CellAddress, Option<Cell>)>,
}
impl Worksheet {
    /// Create empty file-record fixture storage.
    pub fn new(name: impl Into<String>) -> Result<Self, ModelError> {
        Ok(Self {
            name: name.into(),
            ..Self::default()
        })
    }
    /// Get one stored cell for assertions.
    pub fn get(&self, at: CellAddress) -> Option<&Cell> {
        self.cells.get(&at)
    }
    /// Iterate stored worksheet rows in coordinate order.
    pub fn row_indices(&self) -> impl ExactSizeIterator<Item = u32> {
        self.rows.iter().copied()
    }
    /// Iterate stored cells for assertions.
    pub fn cells(&self) -> impl ExactSizeIterator<Item = (&CellAddress, &Cell)> {
        self.cells.iter()
    }
    /// Borrow authored content underneath saved array caches.
    pub fn source_cell(&self, at: CellAddress) -> Option<&Cell> {
        self.children
            .get(&at)
            .map_or_else(|| self.cells.get(&at), |(_, cell)| cell.as_ref())
    }
    /// Identify a fully populated saved array rectangle.
    pub fn complete_spill_extent(&self, at: CellAddress) -> Option<CellAddress> {
        let last = self.spill_extent(at)?;
        let size = u64::from(last.row - at.row + 1) * u64::from(last.col - at.col + 1);
        (self
            .children
            .values()
            .filter(|(owner, _)| *owner == at)
            .count() as u64
            + 1
            == size)
            .then_some(last)
    }
}
impl SheetSource for Worksheet {
    fn name(&self) -> &str {
        &self.name
    }
    fn cells(&self) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
        self.cells.iter().map(|(at, cell)| (*at, cell.into()))
    }
    fn get(&self, at: CellAddress) -> Option<CellRef<'_>> {
        self.cells.get(&at).map(Into::into)
    }
    fn rows(&self) -> impl Iterator<Item = (u32, RowVisibility)> {
        self.rows
            .iter()
            .map(|&at| (at, self.visibility.get(&at).copied().unwrap_or_default()))
    }
    fn presentation(&self) -> SheetPresentation {
        self.presentation
    }
    fn layout(&self) -> Option<&WorksheetLayout> {
        self.layout.as_ref()
    }

    fn rules(&self) -> Option<&crate::WorksheetRules> {
        self.rules.as_ref()
    }

    fn auto_filter(&self) -> Option<&crate::WorksheetAutoFilter> {
        self.auto_filter.as_ref()
    }

    fn tables(&self) -> &[crate::WorksheetTable] {
        &self.tables
    }
    fn spill_extents(&self) -> impl Iterator<Item = (CellAddress, CellAddress)> {
        self.extents.iter().filter_map(|(at, (last, formula, _))| {
            (self.get(*at)?.formula.as_ref()? == formula).then_some((*at, *last))
        })
    }
    fn spill_extent(&self, at: CellAddress) -> Option<CellAddress> {
        self.spill_extents()
            .find_map(|(first, last)| (first == at).then_some(last))
    }
    fn saved_array_kind(&self, at: CellAddress) -> Option<SavedArrayKind> {
        self.spill_extent(at)?;
        self.extents.get(&at).map(|(_, _, kind)| *kind)
    }
    fn spill_owner(&self, at: CellAddress) -> Option<CellAddress> {
        self.children.get(&at).map(|(owner, _)| *owner)
    }
    fn stored_range(
        &self,
        first: CellAddress,
        last: CellAddress,
    ) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
        self.cells
            .range(first..=last)
            .filter(move |(at, _)| at.col >= first.col && at.col <= last.col)
            .map(|(at, cell)| (*at, cell.into()))
    }
}
impl Worksheet {
    fn set(&mut self, at: CellAddress, cell: Cell) -> Result<(), ModelError> {
        at.validate()?;
        cell.validate_shared_formula()?;
        self.extents.remove(&at);
        self.children.retain(|_, (owner, _)| *owner != at);
        self.rows.insert(at.row);
        self.cells.insert(at, cell);
        Ok(())
    }
    fn create_row(&mut self, row: u32) -> Result<(), ModelError> {
        CellAddress::new(row, 0)?;
        self.rows.insert(row);
        Ok(())
    }
    fn set_row_visibility(&mut self, row: u32, v: RowVisibility) -> Result<(), ModelError> {
        self.create_row(row)?;
        self.visibility.insert(row, v);
        Ok(())
    }
    fn set_spill_extent(
        &mut self,
        anchor: CellAddress,
        last: CellAddress,
        formula: &str,
        kind: SavedArrayKind,
    ) -> Result<(), ModelError> {
        anchor.validate()?;
        last.validate()?;
        self.extents.insert(anchor, (last, formula.into(), kind));
        Ok(())
    }
    fn set_spill_cached_value(
        &mut self,
        at: CellAddress,
        owner: CellAddress,
        _formula: &str,
        value: CellValue,
    ) -> Result<(), ModelError> {
        let source = self.cells.remove(&at);
        let style = source.as_ref().map(|c| c.style.clone()).unwrap_or_default();
        self.children.insert(at, (owner, source));
        self.rows.insert(at.row);
        self.cells.insert(
            at,
            Cell {
                value,
                style,
                ..Cell::default()
            },
        );
        Ok(())
    }
}
/// Minimal owned workbook fixture for testing direct file-record construction.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Workbook {
    pub date_system: DateSystem,
    pub named_ranges: Vec<NamedRange>,
    pub file_metadata: Option<FileMetadata>,
    pub style_context: StyleContext,
    sheets: Vec<Worksheet>,
}
impl Workbook {
    /// Create empty file-record fixture storage.
    pub fn new() -> Self {
        Self::default()
    }
    /// Append a named fixture sheet.
    pub fn add_sheet(&mut self, name: impl Into<String>) -> Result<&mut Worksheet, ModelError> {
        self.sheets.push(Worksheet::new(name)?);
        self.sheets
            .last_mut()
            .ok_or(ModelError::MissingFixtureSheet)
    }
    /// Borrow fixture sheets for assertions.
    pub fn sheets(&self) -> &[Worksheet] {
        &self.sheets
    }
    /// Mutably borrow one fixture sheet.
    pub fn sheet_mut(&mut self, index: usize) -> Option<&mut Worksheet> {
        self.sheets.get_mut(index)
    }
    /// Borrow a fixture sheet by persisted position.
    pub fn sheet(&self, index: usize) -> Option<&Worksheet> {
        self.sheets.get(index)
    }
}
impl WorkbookSource for Workbook {
    type Sheet = Worksheet;
    fn sheets(&self) -> impl ExactSizeIterator<Item = &Worksheet> {
        self.sheets.iter()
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
                self.date_system = date_system;
                self.style_context = styles;
            }
            WorkbookRecord::DefinedName(name) => self.named_ranges.push(name),
            WorkbookRecord::Sheet { name, presentation } => {
                self.add_sheet(name)?.presentation = presentation
            }
            WorkbookRecord::Layout(layout) => {
                self.current_sheet()?.layout = Some(layout);
            }
            WorkbookRecord::Rules(rules) => self.current_sheet()?.rules = Some(rules),
            WorkbookRecord::AutoFilter(filter) => {
                self.current_sheet()?.auto_filter = Some(filter);
            }
            WorkbookRecord::Table(table) => self.current_sheet()?.tables.push(table),
            WorkbookRecord::Row { index, visibility } => {
                self.current_sheet()?
                    .set_row_visibility(index, visibility)?;
            }
            WorkbookRecord::Cell { address, cell } => self.current_sheet()?.set(address, cell)?,
            WorkbookRecord::Array { anchor, last, kind } => {
                let sheet = self.current_sheet()?;
                let formula = sheet
                    .get(anchor)
                    .and_then(|cell| cell.formula.clone())
                    .ok_or(ModelError::InvalidSpillExtent { anchor, last })?;
                sheet.set_spill_extent(anchor, last, &formula, kind)?;
            }
            WorkbookRecord::ArrayCell {
                address,
                anchor,
                cell,
            } => {
                let sheet = self.current_sheet()?;
                if cell.style != crate::CellStyle::default() {
                    sheet.set(
                        address,
                        Cell {
                            style: cell.style,
                            ..Cell::default()
                        },
                    )?;
                }
                sheet.set_spill_cached_value(address, anchor, "", cell.value)?;
            }
            WorkbookRecord::FileMetadata(metadata) => self.file_metadata = Some(metadata),
        }
        Ok(())
    }
}

impl Workbook {
    fn current_sheet(&mut self) -> Result<&mut Worksheet, ModelError> {
        self.sheets
            .last_mut()
            .ok_or(ModelError::MissingFixtureSheet)
    }
}
