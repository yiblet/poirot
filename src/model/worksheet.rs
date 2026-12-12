//! Sparse worksheets, presentation, and saved spill ownership.
use crate::model::cell::normalize_formula;
use crate::model::{
    Cell, CellAddress, CellStyle, CellValue, RowVisibility, WorksheetCells, cell_pages,
};
use poirot_io::{
    ArrayFormulaKind, ModelError, SheetPresentation, WorksheetAutoFilter, WorksheetLayout,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Validate sheet-name spelling before storing it in the workbook.
pub(super) fn validate_sheet_name(name: &str) -> Result<(), ModelError> {
    if name.is_empty()
        || name.encode_utf16().count() > 31
        || name
            .chars()
            .any(|c| matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']' | '\0' | '\u{3}'))
        || name.starts_with('\'')
        || name.ends_with('\'')
    {
        Err(ModelError::InvalidWorksheetName { name: name.into() })
    } else {
        Ok(())
    }
}
/// A named worksheet with stored cells and explicit row records.
///
/// Valid missing coordinates allocate no cell; [`Worksheet::get`] returns `Ok(None)` for them.
/// Setting a value clears its formula. Setting a formula starts with a blank saved
/// result; use [`Worksheet::set_formula_with_cached_value`] to supply one explicitly.
///
/// ```rust
/// use poirot::model::{CellValue, SheetPresentation, SheetVisibility, Worksheet};
///
/// let mut sheet = Worksheet::new("Inputs")?;
/// sheet.set_value("A1", CellValue::Blank)?;
/// sheet.set_formula("B1", "A1+1")?;
/// sheet.set_presentation(SheetPresentation {
///     visibility: SheetVisibility::Hidden,
///     tab_color: Some([30, 120, 200]),
/// });
/// assert!(sheet.get("A1")?.is_some());
/// assert!(sheet.get("A2")?.is_none());
/// assert_eq!(sheet.get("B1")?.ok_or("missing formula")?.value, CellValue::Blank);
/// assert_eq!(sheet.presentation().visibility, SheetVisibility::Hidden);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Worksheet {
    pub(super) name: String,
    pub(super) presentation: SheetPresentation,
    pub(super) auto_filter: Option<WorksheetAutoFilter>,
    pub(crate) tables: Vec<super::WorksheetTable>,
    pub(super) layout: Option<Arc<WorksheetLayout>>,
    pub(super) rules: Option<Arc<poirot_io::WorksheetRules>>,
    pub(super) cells: cell_pages::CellStore,
    pub(super) rows: std::collections::BTreeSet<u32>,
    pub(super) visibility: BTreeMap<u32, RowVisibility>,
    pub(super) spill_cache: BTreeMap<CellAddress, SpillCell>,
    spill_extents: BTreeMap<CellAddress, SavedSpillExtent>,
    // Index only fixed anchors so uncached edits on dynamic sheets skip geometry lookup.
    fixed_spill_anchors: BTreeSet<CellAddress>,
}
impl Worksheet {
    /// Create an empty sparse sheet after validating its name.
    pub fn new(name: impl Into<String>) -> Result<Self, ModelError> {
        let name = name.into();
        validate_sheet_name(&name)?;
        Ok(Self::with_name(name))
    }

    /// Construct empty storage without applying authored sheet-name validation.
    pub(super) fn with_name(name: String) -> Self {
        Self {
            name,
            presentation: SheetPresentation::default(),
            auto_filter: None,
            tables: Vec::new(),
            layout: None,
            rules: None,
            cells: cell_pages::CellStore::default(),
            rows: std::collections::BTreeSet::new(),
            visibility: BTreeMap::new(),
            spill_cache: BTreeMap::new(),
            spill_extents: BTreeMap::new(),
            fixed_spill_anchors: BTreeSet::new(),
        }
    }
    /// Borrow the validated worksheet name.
    pub fn name(&self) -> &str {
        &self.name
    }
    /// Borrow the merged rectangles stored in the worksheet.
    pub fn merged_ranges(&self) -> &[super::MergedRange] {
        self.layout().map_or(&[], |layout| &layout.merged_ranges)
    }

    /// Borrow the worksheet-level AutoFilter and its saved selections.
    pub fn auto_filter(&self) -> Option<&WorksheetAutoFilter> {
        self.auto_filter.as_ref()
    }

    /// Set or remove worksheet-level filter metadata without changing row visibility.
    pub fn set_auto_filter(
        &mut self,
        filter: Option<WorksheetAutoFilter>,
    ) -> Result<(), ModelError> {
        if let Some(filter) = &filter {
            filter.validate()?;
        }
        self.auto_filter = filter;
        Ok(())
    }

    /// Borrow the Excel tables attached to this worksheet.
    pub fn tables(&self) -> &[super::WorksheetTable] {
        &self.tables
    }

    /// Append data rows to an imported table and fill its calculated columns.
    ///
    /// Destinations may be absent or styled blanks. An insert placeholder becomes
    /// the first new data row. A filter must end at the table bottom or just above
    /// the insert placeholder. Totals move below the new rows; formulas with
    /// cell references and array-style column definitions are rejected. Address-based
    /// references elsewhere continue to refer to their original coordinates.
    /// Zero additional rows leave the worksheet unchanged.
    /// Create a new evaluation after editing the worksheet's table layout.
    pub fn grow_table_rows(
        &mut self,
        display_name: &str,
        additional_rows: u32,
    ) -> Result<(), super::TableGrowthError> {
        if additional_rows == 0 {
            return Ok(());
        }
        let growth =
            super::table_growth::TableGrowth::prepare(self, display_name, additional_rows)?;
        let table = self.tables.get_mut(growth.index).ok_or_else(|| {
            super::TableGrowthError::UnknownTable {
                name: display_name.into(),
            }
        })?;
        *table = growth.table;
        for (address, cell) in growth.cells {
            self.store_validated(address, cell);
        }
        Ok(())
    }

    /// Read durable sheet metadata.
    pub fn presentation(&self) -> SheetPresentation {
        self.presentation
    }
    /// Replace durable metadata. Importers may preserve all-hidden workbooks.
    pub fn set_presentation(&mut self, presentation: SheetPresentation) {
        self.presentation = presentation;
    }
    /// Borrow frozen panes, explicit dimensions and merged ranges when present.
    pub fn layout(&self) -> Option<&WorksheetLayout> {
        self.layout.as_deref()
    }

    /// Borrow saved worksheet validation and conditional-format rules.
    pub fn rules(&self) -> Option<&poirot_io::WorksheetRules> {
        self.rules.as_deref()
    }

    /// Replace saved worksheet rules after validating their targets.
    pub fn set_rules(&mut self, rules: poirot_io::WorksheetRules) -> Result<(), ModelError> {
        rules.validate()?;
        self.rules = (!rules.validations.is_empty() || !rules.conditional_formats.is_empty())
            .then(|| Arc::new(rules));
        Ok(())
    }

    /// Replace sparse layout. Rows with explicit heights acquire row presence.
    pub fn set_layout(&mut self, mut layout: WorksheetLayout) -> Result<(), ModelError> {
        layout.validate()?;
        // Retain known explicit assignments and classify previously unmarked cells.
        if let Some(previous) = &self.layout {
            for (&address, origin) in &previous.cell_style_origins {
                layout
                    .cell_style_origins
                    .entry(address)
                    .or_insert_with(|| origin.clone());
            }
        }
        for (&address, cell) in self.cells() {
            if layout.range_style(address).is_some() {
                layout.cell_style_origins.entry(address).or_insert_with(|| {
                    if cell.style == CellStyle::default() {
                        crate::model::CellStyleOrigin::Inherited(cell.style.clone())
                    } else {
                        crate::model::CellStyleOrigin::Explicit
                    }
                });
            }
        }
        self.rows.extend(layout.row_heights.keys().copied());
        self.rows.extend(layout.row_styles.keys().copied());
        self.layout = (!layout.is_empty()).then(|| Arc::new(layout));
        Ok(())
    }

    /// Read the cell, row or column style at a coordinate; `None` selects the workbook default.
    /// Explicit cell styles take precedence over row defaults, then column defaults.
    pub fn effective_style<A>(&self, address: A) -> Result<Option<&CellStyle>, ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        let layout = self.layout();
        let cell = self.get_validated(address);
        let inherited = match (
            layout.and_then(|layout| layout.cell_style_origins.get(&address)),
            cell,
        ) {
            (Some(crate::model::CellStyleOrigin::Inherited(original)), Some(cell)) => {
                original == &cell.style
            }
            _ => false,
        };
        if !inherited && let Some(cell) = cell {
            return Ok(Some(&cell.style));
        }
        if let Some(style) = layout.and_then(|layout| layout.range_style(address)) {
            return Ok(Some(style));
        }
        Ok(cell.map(|cell| &cell.style))
    }

    /// Borrow the coordinate-ordered view of stored cells.
    pub fn cells(&self) -> WorksheetCells<'_> {
        self.cells.cells()
    }
    /// Read a stored cell, or return `Ok(None)` if the position has no cell.
    ///
    /// Accepts worksheet-local A1 text, a [`CellAddress`], or zero-based `(row, column)`
    /// integers. Invalid notation, negative indices and coordinates outside worksheet
    /// bounds return an error. Reads never allocate a missing cell.
    ///
    /// An explicitly stored blank returns `Ok(Some(_))`, just like any other cell.
    pub fn get<A>(&self, address: A) -> Result<Option<&Cell>, ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        Ok(self.get_validated(address))
    }
    /// Borrow storage using a typed coordinate, without conversion or bounds validation.
    pub(crate) fn get_validated(&self, address: CellAddress) -> Option<&Cell> {
        self.cells.get(&address)
    }
    /// Mutably borrow a stored cell, rejecting invalid coordinates.
    ///
    /// Direct edits bypass formula normalization, shared-provenance detachment,
    /// and spill cleanup. Use [`Self::set_value`] or [`Self::set_formula`] when replacing cell contents.
    /// Table headers cannot be mutably borrowed; use [`Self::set_style`] for their formatting.
    pub fn get_mut<A>(&mut self, address: A) -> Result<Option<&mut Cell>, ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        self.reject_table_header_edit(address)?;
        Ok(self.get_mut_validated(address))
    }
    /// Mutably borrow storage using a typed coordinate, without conversion or bounds validation.
    pub(crate) fn get_mut_validated(&mut self, address: CellAddress) -> Option<&mut Cell> {
        self.cells.get_mut(&address)
    }
    /// Replace a cell, returning the previous cell if one was stored.
    ///
    /// Validates the address and formula, then clears any conflicting spill results.
    /// Changing table header content is rejected because column renaming is unsupported.
    pub fn set<A>(&mut self, address: A, cell: Cell) -> Result<Option<Cell>, ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        self.validate_cell_replacement(address, Some(&cell))?;
        let origin = self.replacement_style_origin(address, &cell).or_else(|| {
            self.layout()
                .and_then(|layout| layout.cell_style_origins.get(&address))
                .cloned()
        });
        let previous = self.set_imported(address, cell)?;
        if let Some(origin) = origin {
            self.record_style_origin(address, origin);
        }
        Ok(previous)
    }

    /// Check authored replacement content before any cell or spill mutation.
    pub(super) fn validate_cell_replacement(
        &self,
        address: CellAddress,
        cell: Option<&Cell>,
    ) -> Result<(), ModelError> {
        if cell
            .zip(self.get_validated(address))
            .is_none_or(|(new, old)| {
                old.value != new.value
                    || old.formula != new.formula
                    || old.shared_formula != new.shared_formula
            })
        {
            self.reject_table_header_edit(address)?;
        }
        Ok(())
    }

    /// Store a file cell without imposing authored table-header restrictions.
    pub(crate) fn set_imported(
        &mut self,
        address: CellAddress,
        cell: Cell,
    ) -> Result<Option<Cell>, ModelError> {
        address.validate()?;
        let mut cell = cell;
        if let Some(f) = cell.formula.take() {
            cell.formula = Some(normalize_formula(f)?);
        }
        cell.validate_shared_formula()?;
        Ok(self.store_validated(address, cell))
    }

    /// Track whether an authored cell overrides an applicable range default.
    pub(super) fn record_style_origin(
        &mut self,
        address: CellAddress,
        origin: crate::model::CellStyleOrigin,
    ) {
        let keep = self
            .layout()
            .is_some_and(|layout| layout.range_style(address).is_some())
            || matches!(&origin, crate::model::CellStyleOrigin::Inherited(style) if *style != CellStyle::default())
            || matches!(origin, crate::model::CellStyleOrigin::Explicit)
                && self
                    .get_validated(address)
                    .is_some_and(|cell| cell.style == CellStyle::default());
        if !keep {
            self.clear_style_origin(address);
            return;
        }
        let layout = self
            .layout
            .get_or_insert_with(|| Arc::new(WorksheetLayout::default()));
        Arc::make_mut(layout)
            .cell_style_origins
            .insert(address, origin);
    }

    /// Classify changed styles while leaving content-only replacements unchanged.
    pub(super) fn replacement_style_origin(
        &self,
        address: CellAddress,
        cell: &Cell,
    ) -> Option<crate::model::CellStyleOrigin> {
        match self.get_validated(address) {
            Some(previous) if previous.style == cell.style => None,
            None if cell.style == CellStyle::default() => {
                Some(crate::model::CellStyleOrigin::Inherited(cell.style.clone()))
            }
            _ => Some(crate::model::CellStyleOrigin::Explicit),
        }
    }

    /// Drop provenance when a cell is removed.
    pub(super) fn clear_style_origin(&mut self, address: CellAddress) {
        if let Some(layout) = &mut self.layout {
            let layout = Arc::make_mut(layout);
            layout.cell_style_origins.remove(&address);
            if layout.is_empty() {
                self.layout = None;
            }
        }
    }

    /// Store an already validated authored cell through normal spill and row handling.
    fn store_validated(&mut self, address: CellAddress, cell: Cell) -> Option<Cell> {
        self.invalidate_cell_array(address);
        self.rows.insert(address.row);
        self.cells.insert(address, cell)
    }

    /// Reject content edits that would separate a table caption from its header.
    pub(super) fn reject_table_header_edit(&self, address: CellAddress) -> Result<(), ModelError> {
        if let Some(table) = self.tables.iter().find(|table| {
            table.header_row
                && address.row == table.first.row
                && address.col >= table.first.col
                && address.col <= table.last.col
        }) {
            return Err(ModelError::TableHeaderEdit {
                address,
                table: table.display_name.clone(),
            });
        }
        Ok(())
    }
    /// Change display style while preserving authored content and saved spill ownership.
    pub fn set_style<A>(&mut self, address: A, style: CellStyle) -> Result<(), ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        if let Some(child) = self.spill_cache.get_mut(&address) {
            child.source.get_or_insert_with(Cell::default).style = style.clone();
        }
        if let Some(cell) = self.cells.get_mut(&address) {
            cell.style = style;
        } else {
            self.cells.insert(
                address,
                Cell {
                    style,
                    ..Default::default()
                },
            );
        }
        self.rows.insert(address.row);
        self.record_style_origin(address, crate::model::CellStyleOrigin::Explicit);
        Ok(())
    }
    /// Store a literal value and clear any formula at this address, retaining its style.
    /// Changing a table header is rejected because column renaming is unsupported.
    pub fn set_value<A>(
        &mut self,
        address: A,
        value: impl Into<CellValue>,
    ) -> Result<(), ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        let value = value.into();
        if self.get_validated(address).is_none_or(|cell| {
            cell.value != value || cell.formula.is_some() || cell.shared_formula.is_some()
        }) && !self.header_matches_caption(address, &value)
        {
            self.reject_table_header_edit(address)?;
        }
        self.invalidate_cell_array(address);
        self.rows.insert(address.row);
        if self.get_validated(address).is_none() {
            self.record_style_origin(
                address,
                crate::model::CellStyleOrigin::Inherited(CellStyle::default()),
            );
            self.cells.insert(address, Cell::default());
        }
        let cell = self
            .cells
            .get_mut(&address)
            .ok_or(ModelError::CellInsertionMissing { address })?;
        cell.value = value;
        cell.formula = None;
        cell.shared_formula = None;
        Ok(())
    }
    /// Allow restoring the exact stored table caption to its header cell.
    fn header_matches_caption(&self, address: CellAddress, value: &CellValue) -> bool {
        self.tables
            .iter()
            .find_map(|table| {
                if !table.header_row || address.row != table.first.row {
                    return None;
                }
                let offset = address.col.checked_sub(table.first.col)?;
                let column = table.columns.get(offset as usize)?;
                Some(value == &CellValue::Text(column.name.clone()))
            })
            .unwrap_or(false)
    }
    /// Store a formula and clear its saved result, preserving the cell's style.
    /// A leading `=` is optional. This does not evaluate the formula.
    pub fn set_formula<A>(
        &mut self,
        address: A,
        formula: impl Into<String>,
    ) -> Result<(), ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        self.set_formula_with_cached_value(address, formula, CellValue::Blank)
    }
    /// Store a formula with an explicitly supplied saved result, preserving its style.
    /// The saved result is not checked against the formula or used to skip evaluation.
    /// Formulas cannot be assigned to table headers.
    pub fn set_formula_with_cached_value<A>(
        &mut self,
        address: A,
        formula: impl Into<String>,
        cached: CellValue,
    ) -> Result<(), ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        let formula = normalize_formula(formula.into())?;
        self.reject_table_header_edit(address)?;
        self.invalidate_cell_array(address);
        self.rows.insert(address.row);
        if self.get_validated(address).is_none() {
            self.record_style_origin(
                address,
                crate::model::CellStyleOrigin::Inherited(CellStyle::default()),
            );
            self.cells.insert(address, Cell::default());
        }
        let cell = self
            .cells
            .get_mut(&address)
            .ok_or(ModelError::CellInsertionMissing { address })?;
        cell.formula = Some(formula);
        cell.shared_formula = None;
        cell.value = cached;
        Ok(())
    }
    /// Remove a stored cell and its derived spill cache, rejecting invalid coordinates and table headers.
    pub fn remove<A>(&mut self, address: A) -> Result<Option<Cell>, ModelError>
    where
        A: TryInto<CellAddress>,
        A::Error: Into<ModelError>,
    {
        let address = address.try_into().map_err(Into::into)?;
        address.validate()?;
        self.reject_table_header_edit(address)?;
        self.invalidate_cell_array(address);
        self.clear_style_origin(address);
        Ok(self.cells.remove(&address))
    }
}
/// Saved spill rectangle tied to the anchor's exact formula text.
/// It preserves declared geometry even when cached child values are incomplete and
/// prevents that geometry from being reused for a different formula.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::model) struct SavedSpillExtent {
    pub(super) last: CellAddress,
    pub(super) formula: String,
    pub(super) kind: crate::model::SavedArrayKind,
}

/// Derived child data retains the prior source cell so clearing a footprint never
/// deletes author-authored blank/style metadata or promotes cached data to input.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::model) struct SpillCell {
    /// Anchor coordinate that owns the derived child.
    pub owner: CellAddress,
    /// Original authored child cell restored when derived cache is cleared.
    pub source: Option<Cell>,
}
impl Worksheet {
    /// Borrow raw extent records for snapshot and payload accounting.
    pub(super) fn saved_spill_extents(&self) -> &BTreeMap<CellAddress, SavedSpillExtent> {
        &self.spill_extents
    }

    /// Iterate valid saved anchor extents, including incomplete or one-cell footprints.
    pub fn spill_extents(&self) -> impl Iterator<Item = (CellAddress, CellAddress)> + '_ {
        self.spill_extents.iter().filter_map(|(anchor, extent)| {
            (self
                .get_validated(*anchor)
                .and_then(|cell| cell.formula.as_deref())
                == Some(extent.formula.as_str()))
            .then_some((*anchor, extent.last))
        })
    }
    /// Read declared saved geometry only while its exact anchor formula still matches.
    pub fn spill_extent(&self, anchor: CellAddress) -> Option<CellAddress> {
        let extent = self.spill_extents.get(&anchor)?;
        (self.get_validated(anchor)?.formula.as_deref()? == extent.formula).then_some(extent.last)
    }
    /// Read the kind of the saved array while its exact anchor formula still matches.
    pub fn saved_array_kind(&self, anchor: CellAddress) -> Option<crate::model::SavedArrayKind> {
        let extent = self.spill_extents.get(&anchor)?;
        (self.get_validated(anchor)?.formula.as_deref()? == extent.formula).then_some(extent.kind)
    }

    /// Read the kind of the saved array while its exact anchor formula still matches.
    pub fn array_formula_kind(&self, anchor: CellAddress) -> Option<ArrayFormulaKind> {
        self.saved_array_kind(anchor)
    }

    /// Read the authored fixed extent for this exact anchor formula.
    pub(crate) fn fixed_array_extent(
        &self,
        anchor: CellAddress,
        formula: &str,
    ) -> Option<CellAddress> {
        let extent = self.spill_extents.get(&anchor)?;
        (extent.kind == crate::model::SavedArrayKind::Fixed && extent.formula == formula)
            .then_some(extent.last)
    }

    /// Iterate stored fixed rectangles in anchor order without visiting dynamic extents.
    /// Check effective formula identity before using a rectangle.
    pub(crate) fn fixed_spill_extents(
        &self,
    ) -> impl Iterator<Item = (CellAddress, CellAddress)> + '_ {
        self.fixed_spill_anchors
            .iter()
            .filter_map(|&anchor| Some((anchor, self.spill_extents.get(&anchor)?.last)))
    }

    /// Save dynamic array geometry without asserting that every cached child is present.
    pub fn set_spill_extent(
        &mut self,
        anchor: CellAddress,
        last: CellAddress,
        expected_formula: &str,
    ) -> Result<(), ModelError> {
        self.set_array_formula_extent(anchor, last, expected_formula, ArrayFormulaKind::Dynamic)
    }
    /// Associate an authored formula with a fixed or dynamic array rectangle.
    pub fn set_array_formula_extent(
        &mut self,
        anchor: CellAddress,
        last: CellAddress,
        expected_formula: &str,
        kind: ArrayFormulaKind,
    ) -> Result<(), ModelError> {
        anchor.validate()?;
        last.validate()?;
        if last.row < anchor.row
            || last.col < anchor.col
            || self
                .get_validated(anchor)
                .and_then(|cell| cell.formula.as_deref())
                != Some(expected_formula)
        {
            return Err(ModelError::InvalidSpillExtent { anchor, last });
        }
        if kind == ArrayFormulaKind::Fixed {
            // SAFETY: CellAddress ordering is total and the B-tree uses a representable node layout.
            self.fixed_spill_anchors.insert(anchor);
        } else {
            self.fixed_spill_anchors.remove(&anchor);
        }
        self.spill_extents.insert(
            anchor,
            SavedSpillExtent {
                last,
                formula: expected_formula.into(),
                kind,
            },
        );
        Ok(())
    }
    /// Verify saved children cover a declared rectangle exactly, without expanding sparse holes.
    pub fn complete_spill_extent(&self, anchor: CellAddress) -> Option<CellAddress> {
        if self.spill_cache.contains_key(&anchor) {
            return None;
        }
        let last = self.spill_extent(anchor)?;
        let count = u64::from(last.row.checked_sub(anchor.row)?.checked_add(1)?)
            .checked_mul(u64::from(last.col.checked_sub(anchor.col)?.checked_add(1)?))?;
        let mut children = 0u64;
        for (at, spill) in &self.spill_cache {
            if spill.owner != anchor {
                continue;
            }
            if *at == anchor
                || at.row < anchor.row
                || at.row > last.row
                || at.col < anchor.col
                || at.col > last.col
                || self
                    .get_validated(*at)
                    .is_none_or(|cell| cell.formula.is_some())
            {
                return None;
            }
            children = children.checked_add(1)?;
        }
        (children.checked_add(1)? == count).then_some(last)
    }
    /// Borrow authored content, excluding a derived child's saved spill value.
    pub fn source_cell(&self, address: CellAddress) -> Option<&Cell> {
        self.spill_cache.get(&address).map_or_else(
            || self.get_validated(address),
            |spill| spill.source.as_ref(),
        )
    }
    /// Read authored content with its saved spill flag, using cached base tiles.
    pub(crate) fn source_cell_cached<'a>(
        &'a self,
        address: CellAddress,
        cache: &crate::model::CellPageCache<'a>,
    ) -> (Option<&'a Cell>, bool) {
        match self.spill_cache.get(&address) {
            Some(spill) => (spill.source.as_ref(), true),
            None => (cache.get(&self.cells, address), false),
        }
    }
    /// Iterate derived cached children and their source anchors without visiting authored cells.
    pub fn spill_children(&self) -> impl Iterator<Item = (CellAddress, CellAddress)> + '_ {
        self.spill_cache
            .iter()
            .map(|(address, spill)| (*address, spill.owner))
    }
    /// Return the saved anchor owning a derived cached child, excluding anchors themselves.
    /// This source metadata does not inspect or evaluate current formula results.
    pub fn spill_owner(&self, address: CellAddress) -> Option<CellAddress> {
        self.spill_cache.get(&address).map(|s| s.owner)
    }
    /// Collect fixed anchors whose declared rectangles contain a replacement.
    pub(super) fn fixed_spill_anchors_touched<T>(
        &self,
        cells: &BTreeMap<CellAddress, T>,
    ) -> BTreeSet<CellAddress> {
        self.fixed_spill_extents()
            .filter_map(|(anchor, last)| {
                // SAFETY: An unbounded upper end cannot precede this start.
                cells
                    .range(anchor..)
                    .take_while(|(address, _)| address.row <= last.row)
                    .any(|(address, _)| anchor.col <= address.col && address.col <= last.col)
                    .then_some(anchor)
            })
            .collect()
    }

    /// Remove a saved extent and any fixed geometry indexed for the same anchor.
    pub(super) fn remove_spill_extent(&mut self, anchor: CellAddress) -> Option<SavedSpillExtent> {
        self.fixed_spill_anchors.remove(&anchor);
        self.spill_extents.remove(&anchor)
    }

    /// Remove array ownership invalidated by an authored cell replacement.
    fn invalidate_cell_array(&mut self, address: CellAddress) {
        self.remove_spill_extent(address);
        self.clear_spill_children(address);
        let cached_owner = self.spill_cache.get(&address).map(|child| child.owner);
        let owner = cached_owner.or_else(|| {
            // A declared fixed rectangle can own an address without a saved child.
            self.fixed_spill_anchors
                .range(..address)
                .find(|&anchor| {
                    self.spill_extents.get(anchor).is_some_and(|extent| {
                        address.row <= extent.last.row
                            && anchor.col <= address.col
                            && address.col <= extent.last.col
                    })
                })
                .copied()
        });
        if let Some(owner) = owner {
            if self
                .remove_spill_extent(owner)
                .is_some_and(|extent| extent.kind == ArrayFormulaKind::Fixed)
            {
                self.clear_spill_children(owner);
            } else {
                self.spill_cache.remove(&address);
            }
        }
    }
    /// Remove one anchor's derived values and dynamic extent, restoring authored cells.
    pub fn clear_spill_cache(&mut self, owner: CellAddress) {
        if self.array_formula_kind(owner) != Some(ArrayFormulaKind::Fixed) {
            self.remove_spill_extent(owner);
        }
        self.clear_spill_children(owner);
    }

    /// Restore authored cells under one anchor's cached result.
    fn clear_spill_children(&mut self, owner: CellAddress) {
        let children = self
            .spill_cache
            .iter()
            .filter(|(_, s)| s.owner == owner)
            .map(|(at, _)| *at)
            .collect::<Vec<_>>();
        for child in children {
            let Some(cached) = self.spill_cache.remove(&child) else {
                continue;
            };
            match cached.source {
                Some(source) => {
                    self.cells.insert(child, source);
                }
                None => {
                    self.cells.remove(&child);
                    self.clear_style_origin(child);
                }
            }
        }
    }
    /// Validate formula ownership and save a derived child without losing authored metadata.
    /// Table headers cannot receive a derived child.
    pub fn set_spill_cached_value(
        &mut self,
        address: CellAddress,
        owner: CellAddress,
        expected_formula: &str,
        value: CellValue,
    ) -> Result<(), ModelError> {
        address.validate()?;
        owner.validate()?;
        self.reject_table_header_edit(address)?;
        if address == owner
            || address.row < owner.row
            || address.col < owner.col
            || self.get_validated(owner).and_then(|c| c.formula.as_deref())
                != Some(expected_formula)
        {
            return Err(ModelError::InvalidSpillCacheAnchor { address, owner });
        }
        let source = self.source_cell(address);
        if source.is_some_and(|cell| cell.formula.is_some() || cell.value != CellValue::Blank) {
            return Err(ModelError::SpillCacheAuthoredCell { address });
        }
        if self
            .spill_cache
            .get(&address)
            .is_some_and(|s| s.owner != owner)
        {
            return Err(ModelError::SpillCacheOwnershipConflict { address });
        }
        let source = source.cloned();
        let style = source.as_ref().map(|c| c.style.clone()).unwrap_or_default();
        self.store_spill_cell(
            address,
            owner,
            Cell {
                value,
                style,
                ..Cell::default()
            },
            source,
        );
        Ok(())
    }

    /// Restore a checked file cache and retain its presentation as a blank when requested.
    pub(crate) fn import_spill_cell(
        &mut self,
        address: CellAddress,
        owner: CellAddress,
        cell: Cell,
        keep_presentation: bool,
    ) -> Result<(), ModelError> {
        address.validate()?;
        if address == owner
            || address.row < owner.row
            || address.col < owner.col
            || self
                .spill_extent(owner)
                .is_none_or(|last| address.row > last.row || address.col > last.col)
            || cell.formula.is_some()
            || cell.shared_formula.is_some()
        {
            return Err(ModelError::InvalidSpillCacheAnchor { address, owner });
        }
        if self.spill_cache.contains_key(&address) {
            return Err(ModelError::SpillCacheOwnershipConflict { address });
        }
        if self.cells.get(&address).is_some() {
            return Err(ModelError::SpillCacheAuthoredCell { address });
        }
        let source = keep_presentation.then(|| Cell {
            style: cell.style.clone(),
            ..Cell::default()
        });
        self.store_spill_cell(address, owner, cell, source);
        Ok(())
    }

    /// Publish a saved child and the authored cell to restore when its cache clears.
    fn store_spill_cell(
        &mut self,
        address: CellAddress,
        owner: CellAddress,
        cell: Cell,
        source: Option<Cell>,
    ) {
        if self.layout().is_some_and(|layout| {
            layout.range_style(address).is_some()
                && !layout.cell_style_origins.contains_key(&address)
        }) {
            self.record_style_origin(
                address,
                crate::model::CellStyleOrigin::Inherited(cell.style.clone()),
            );
        }
        self.rows.insert(address.row);
        self.cells.insert(address, cell);
        self.spill_cache
            .insert(address, SpillCell { owner, source });
    }
}
