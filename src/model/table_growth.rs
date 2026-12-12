use crate::model::{Cell, CellAddress, CellValue, TableGrowthError, Worksheet, WorksheetTable};
use poirot_parsing::formula::{Expr, FormulaLocation, TranslationPlan, TranslationPolicy};

/// One validated row extension and its staged worksheet formula cells.
pub(super) struct TableGrowth {
    pub(super) index: usize,
    pub(super) table: WorksheetTable,
    pub(super) cells: Vec<(CellAddress, Cell)>,
}

impl TableGrowth {
    /// Validate all source changes before publishing any updated cells or table bounds.
    pub(super) fn prepare(
        sheet: &Worksheet,
        name: &str,
        additional_rows: u32,
    ) -> Result<Self, TableGrowthError> {
        let index = table_index(sheet, name)?;
        let existing = sheet
            .tables()
            .get(index)
            .ok_or_else(|| TableGrowthError::UnknownTable { name: name.into() })?;
        let mut table = existing.clone();
        let old_totals = table.totals_row.then_some(table.last.row);
        let first_row = table
            .last
            .row
            .checked_sub(u32::from(table.totals_row))
            .ok_or(TableGrowthError::RowBounds)?
            .checked_add(u32::from(!table.insert_row))
            .ok_or(TableGrowthError::RowBounds)?;
        let remaining_rows = additional_rows
            .checked_sub(1)
            .ok_or(TableGrowthError::RowBounds)?;
        let data_last = first_row
            .checked_add(remaining_rows)
            .filter(|last| *last < crate::model::MAX_ROWS)
            .ok_or(TableGrowthError::RowBounds)?;
        let last_row = data_last
            .checked_add(u32::from(table.totals_row))
            .filter(|last| *last < crate::model::MAX_ROWS)
            .ok_or(TableGrowthError::RowBounds)?;
        if let Some(filter) = &mut table.auto_filter
            && let Some((_, last)) = &mut filter.range
        {
            let previous_data_end = table
                .last
                .row
                .checked_sub(u32::from(table.totals_row) + u32::from(table.insert_row));
            if last.row != table.last.row && Some(last.row) != previous_data_end {
                return Err(TableGrowthError::FilterRange);
            }
            last.row = if table.totals_row && last.row == table.last.row {
                last_row
            } else {
                data_last
            };
        }
        table.last.row = last_row;
        table.insert_row = false;
        let peers = || {
            sheet
                .tables()
                .iter()
                .enumerate()
                .filter_map(|(peer, table)| (peer != index).then_some(table))
        };
        table.validate(peers(), peers())?;
        check_space(sheet, &table, first_row, old_totals)?;
        let mut cells = Vec::new();
        if let Some(row) = old_totals.filter(|row| *row != last_row) {
            let width = table
                .columns
                .len()
                .checked_mul(2)
                .ok_or(TableGrowthError::RowBounds)?;
            cells.try_reserve_exact(width)?;
            for column in table.first.col..=table.last.col {
                let source = CellAddress { row, col: column };
                if let Some(cell) = sheet.get_validated(source) {
                    let destination = CellAddress {
                        row: last_row,
                        col: column,
                    };
                    if let Some(formula) = &cell.formula {
                        let plan = TranslationPlan::new(
                            formula,
                            FormulaLocation { row, column },
                            FormulaLocation {
                                row: last_row,
                                column,
                            },
                            TranslationPolicy::default(),
                        )
                        .map_err(|error| TableGrowthError::Formula {
                            address: source,
                            error,
                        })?;
                        if has_address_reference(plan.original().expression()) {
                            return Err(TableGrowthError::TotalsFormula { address: source });
                        }
                    }
                    if cell.shared_formula.is_some() {
                        return Err(TableGrowthError::TotalsFormula { address: source });
                    }
                    let mut moved = cell.clone();
                    if moved.formula.is_some() {
                        moved.value = CellValue::Blank;
                    }
                    // SAFETY: The reservation covers two entries per table column.
                    cells.push((source, Cell::default()));
                    // SAFETY: The reservation covers two entries per table column.
                    cells.push((destination, moved));
                }
            }
        }
        cells.extend(fill(
            sheet,
            &table,
            first_row,
            data_last,
            additional_rows,
            old_totals,
        )?);
        Ok(Self {
            index,
            table,
            cells,
        })
    }
}

/// Identify address references whose meaning may need insertion-aware rewriting.
fn has_address_reference(expression: &Expr) -> bool {
    match expression {
        Expr::Cell(_) | Expr::SheetSpan(_) | Expr::Row { .. } | Expr::Column { .. } => true,
        Expr::Unary { operand, .. } => has_address_reference(operand),
        Expr::Binary { left, right, .. } => {
            has_address_reference(left) || has_address_reference(right)
        }
        Expr::Function { args, .. } => args.iter().any(has_address_reference),
        Expr::Invoke { callee, args } => {
            has_address_reference(callee) || args.iter().any(has_address_reference)
        }
        Expr::Array(rows) => rows.iter().flatten().any(has_address_reference),
        Expr::Number(_)
        | Expr::String(_)
        | Expr::Bool(_)
        | Expr::Error(_)
        | Expr::Missing
        | Expr::Table(_)
        | Expr::Name(_)
        | Expr::QualifiedName { .. } => false,
    }
}

/// Resolve a local table name using the same identifier comparison as formulas.
fn table_index(sheet: &Worksheet, name: &str) -> Result<usize, TableGrowthError> {
    let mut diagnostic = None;
    for (index, table) in sheet.tables().iter().enumerate() {
        match crate::model::identifiers::checked_matches(&table.display_name, name) {
            Ok(true) => return Ok(index),
            Ok(false) => {}
            Err(error) => diagnostic = Some(error),
        }
    }
    Err(diagnostic.map_or_else(
        || TableGrowthError::UnknownTable { name: name.into() },
        Into::into,
    ))
}

/// Refuse source data, saved spill ownership and merges in the appended rectangle.
fn check_space(
    sheet: &Worksheet,
    table: &WorksheetTable,
    first_row: u32,
    old_totals: Option<u32>,
) -> Result<(), TableGrowthError> {
    if let Some(layout) = sheet.layout() {
        for &range in &layout.merged_ranges {
            let first = range.first();
            let last = range.last();
            if first.row <= table.last.row
                && last.row >= first_row
                && first.col <= table.last.col
                && last.col >= table.first.col
            {
                return Err(TableGrowthError::MergedRange { first, last });
            }
        }
    }
    for (anchor, last) in sheet.spill_extents() {
        if anchor.row <= table.last.row
            && last.row >= first_row
            && anchor.col <= table.last.col
            && last.col >= table.first.col
        {
            return Err(TableGrowthError::Spill { anchor });
        }
    }
    for (child, anchor) in sheet.spill_children() {
        if (first_row..=table.last.row).contains(&child.row)
            && (table.first.col..=table.last.col).contains(&child.col)
        {
            return Err(TableGrowthError::Spill { anchor });
        }
    }
    for column in table.first.col..=table.last.col {
        for (&address, cell) in sheet.cells().column(column, first_row, table.last.row) {
            if Some(address.row) == old_totals {
                continue;
            }
            if cell.formula.is_some()
                || cell.shared_formula.is_some()
                || cell.value != CellValue::Blank
            {
                return Err(TableGrowthError::Occupied { address });
            }
        }
    }
    Ok(())
}

/// Generate formulas relative to the table's first data row while retaining target styles.
fn fill(
    sheet: &Worksheet,
    table: &WorksheetTable,
    first_row: u32,
    last_row: u32,
    additional_rows: u32,
    old_totals: Option<u32>,
) -> Result<Vec<(CellAddress, Cell)>, TableGrowthError> {
    let mut formulas = 0usize;
    for (column, definition) in (table.first.col..=table.last.col).zip(&table.columns) {
        if let Some(formula) = &definition.calculated_formula {
            if formula.array == Some(true) {
                return Err(TableGrowthError::ArrayFormula { column });
            }
            formulas = formulas.checked_add(1).ok_or(TableGrowthError::RowBounds)?;
        }
    }
    let mut cells = Vec::new();
    let count = formulas
        .checked_mul(additional_rows as usize)
        .ok_or(TableGrowthError::RowBounds)?;
    cells.try_reserve_exact(count)?;
    let origin = table
        .first
        .row
        .checked_add(u32::from(table.header_row))
        .ok_or(TableGrowthError::RowBounds)?;
    for (column, definition) in (table.first.col..=table.last.col).zip(&table.columns) {
        let Some(definition) = &definition.calculated_formula else {
            continue;
        };
        for row in first_row..=last_row {
            let address = CellAddress { row, col: column };
            let translated = TranslationPlan::new(
                &definition.text,
                FormulaLocation {
                    row: origin,
                    column,
                },
                FormulaLocation { row, column },
                TranslationPolicy::default(),
            )
            .map_err(|error| TableGrowthError::Formula { address, error })?;
            let mut cell = Cell::with_formula(translated.replacement(), CellValue::Blank)?;
            if let Some(existing) = sheet
                .get_validated(address)
                .filter(|_| Some(row) != old_totals)
            {
                cell.style = existing.style.clone();
            }
            // SAFETY: The successful reservation covers one staged cell per formula column and new row.
            cells.push((address, cell));
        }
    }
    Ok(cells)
}
