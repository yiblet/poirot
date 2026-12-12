//! PIVOTBY connects workbook reads to independent grouping and reduction kernels.
//! Supports multiple value columns and single-measure reducer vectors.
//! Reducer names come from the shared BuiltinAggregator::from_name mapping;
//! unrecognized names retain the shared resolver's #NAME? outcome.
//! Contract: <https://support.microsoft.com/en-us/excel/functions/pivotby-function>
use super::grouping::{
    aggregate_group, append, callback_column, callback_scalar, generated_text, normalized, option,
    ordinal_label, ratio, reserve,
};
use super::pivot_axis::PivotAxis;
use super::selection::compare;
use crate::eval::adapters::elementwise::{WholeCollection, controls::IntegerControl, matrices};
use crate::eval::host::{
    Aggregators, ArgumentCoercion, CallHost, GroupReducer, OperandKind, OperandReader,
    ScalarOperand,
};
use crate::eval::limits::{CapabilityId, EvalResult};
use crate::eval::session::Session;
use crate::eval::values::function_value;
use crate::eval::values::{FunctionResult, Value, err};
use crate::eval::vm::ArgumentsRef;
use crate::model::{CellAddress, CellError, CellValue};
use poirot_functions::matrix::{Budget, FieldRelationship, Matrix};
use poirot_functions::statistics::{BuiltinAggregator, PivotMembers, PivotRelativeTo};

/// Builds a two-axis summary from workbook values within the evaluation budget.
struct PivotExecutor<'h, 'call, 'workbook> {
    host: &'h mut CallHost<'call, 'workbook>,
}

impl<'h, 'call, 'workbook> PivotExecutor<'h, 'call, 'workbook> {
    /// Borrow the host that reads arguments, tracks dependencies and checks budgets.
    fn new(host: &'h mut CallHost<'call, 'workbook>) -> Self {
        Self { host }
    }

    /// Decide whether the input starts with headers.
    fn header_mode(&mut self, rows: usize) -> FunctionResult<(bool, bool)> {
        match option(self.host, 4)? {
            Some(0) => Ok((false, false)),
            Some(1) => Ok((true, false)),
            Some(2) => Ok((false, true)),
            Some(3) => Ok((true, true)),
            None => {
                // Automatic mode consumes detected headers, but only publishes the axis keys.
                let first = OperandReader::new(self.host).read_cell(2, 0, 0)?.value;
                Ok((
                    rows > 1
                        && first.text_ref().is_some()
                        && matches!(
                            OperandReader::new(self.host).read_cell(2, 1, 0)?.value,
                            CellValue::Number(_)
                        ),
                    false,
                ))
            }
            _ => Err(CellError::Value.into()),
        }
    }

    /// Collect grouping keys and check the budget before building an axis hierarchy.
    fn axis(
        &mut self,
        index: usize,
        included: &[usize],
        fields: usize,
    ) -> FunctionResult<PivotAxis> {
        let keys = matrices::collect(
            self.host,
            index,
            included.iter().copied(),
            fields,
            |_, operand| Ok(operand.value),
        )?;
        let count = included
            .len()
            .checked_mul(fields)
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| self.host.size_overflow())?;
        let work = poirot_functions::matrix::selection_work(count, included.len(), fields)
            .ok_or_else(|| self.host.size_overflow())?;
        // Each record appears once at every hierarchy level and in the grand total.
        let members = included
            .len()
            .checked_mul(fields.saturating_add(1))
            .ok_or_else(|| self.host.size_overflow())?;
        self.host
            .check_values(count.saturating_mul(4).saturating_add(members))?;
        self.host
            .charge_work(work.saturating_mul(3).saturating_add(
                members.saturating_mul(included.len().checked_ilog2().unwrap_or(0) as usize + 1),
            ) as u64)?;
        PivotAxis::new(
            keys,
            Budget {
                max_cells: count.max(members),
                max_work: work.saturating_mul(3).saturating_add(count),
            },
        )
        .map_err(|error| matrices::failure(self.host, error))
    }

    /// Read the requested sort fields and total depth for one pivot axis.
    fn layout_controls(
        &mut self,
        axis: &PivotAxis,
        total_index: usize,
        sort_index: usize,
        measures: usize,
    ) -> FunctionResult<(i64, Vec<i64>)> {
        let fields = axis.keys.cols();
        let depth = option(self.host, total_index)?;
        if depth.is_some_and(|depth| depth.unsigned_abs() > fields as u64) {
            return Err(CellError::Value.into());
        }
        let mut sorts = reserve(self.host, fields)?;
        if self.host.len() > sort_index && self.host.kind(sort_index)? != OperandKind::Missing {
            let shape = OperandReader::new(self.host).describe(sort_index)?;
            if shape.sheets != 1 || (shape.rows != 1 && shape.columns != 1) {
                return Err(CellError::Value.into());
            }
            let selectors = WholeCollection::at(sort_index).integers(
                self.host,
                IntegerControl::Exact,
                |n, count| {
                    if n == 0
                        || n.unsigned_abs() > fields.saturating_add(measures) as u64
                        || count > 1 && n.unsigned_abs() > fields as u64
                    {
                        return Err(CellError::Value.into());
                    }
                    Ok(())
                },
            )?;
            for selector in selectors.into_values() {
                append(&mut sorts, selector)?;
            }
        } else {
            for field in 1..=fields {
                append(&mut sorts, field as i64)?;
            }
        }
        // Excel's default uses grand totals and adds subtotals for aggregate sorting.
        let depth = depth.unwrap_or_else(|| {
            if sorts.iter().any(|sort| sort.unsigned_abs() > fields as u64) {
                fields as i64
            } else {
                1
            }
        });
        Ok((depth, sorts))
    }

    /// Apply field or aggregate sorting within the hierarchy and position its totals.
    fn layout(
        &mut self,
        axis: &PivotAxis,
        (depth, sorts): (i64, Vec<i64>),
        totals: Option<&[CellValue]>,
    ) -> FunctionResult<Vec<usize>> {
        let fields = axis.keys.cols();
        let comparison = |left: usize, right: usize| {
            for &sort in &sorts {
                let Some(index) = usize::try_from(sort.unsigned_abs())
                    .ok()
                    .and_then(|ordinal| ordinal.checked_sub(1))
                else {
                    continue;
                };
                let pair = if index < fields {
                    axis.groups
                        .get(left)
                        .zip(axis.groups.get(right))
                        .and_then(|(a, b)| {
                            if index >= a.depth || index >= b.depth {
                                return None;
                            }
                            let a = *axis.partition.order.get(a.members.start)?;
                            let b = *axis.partition.order.get(b.members.start)?;
                            axis.keys
                                .get(a, index)
                                .ok()
                                .zip(axis.keys.get(b, index).ok())
                        })
                } else {
                    totals.and_then(|totals| totals.get(left).zip(totals.get(right)))
                };
                if let Some((a, b)) = pair {
                    let order = compare(a, b);
                    let order = if sort < 0 { order.reverse() } else { order };
                    if !order.is_eq() {
                        return order;
                    }
                }
            }
            std::cmp::Ordering::Equal
        };
        let cells = axis.groups.len().saturating_mul(2);
        let work =
            poirot_functions::matrix::selection_work(axis.groups.len(), axis.groups.len(), 1)
                .ok_or_else(|| self.host.size_overflow())?;
        self.host.check_values(cells)?;
        self.host
            .charge_work(work.saturating_mul(sorts.len().max(1)) as u64)?;
        poirot_functions::matrix::group_layout(
            &axis.groups,
            fields,
            FieldRelationship::Hierarchy,
            depth,
            comparison,
            Budget {
                max_cells: cells,
                max_work: work,
            },
        )
        .map_err(|error| matrices::failure(self.host, error))
    }

    /// Reduce selected records with GROUPBY's budget checks and error handling.
    fn reduce(
        &mut self,
        values: &Matrix<ScalarOperand>,
        members: &[usize],
        measure: usize,
        operation: &GroupReducer,
    ) -> FunctionResult<CellValue> {
        let operands = self.operands(values, members, measure)?;
        aggregate_group(self.host, operation, &operands)
    }

    /// Collect the already admitted source cells for an ordered intersection.
    fn operands<'v>(
        &mut self,
        values: &'v Matrix<ScalarOperand>,
        members: &[usize],
        measure: usize,
    ) -> FunctionResult<Vec<&'v ScalarOperand>> {
        let mut operands = reserve(self.host, members.len())?;
        for &row in members {
            append(
                &mut operands,
                values
                    .get(row, measure)
                    .map_err(|error| matrices::failure(self.host, error))?,
            )?;
        }
        Ok(operands)
    }

    /// Find records shared by both groups after checking work and result-size budgets.
    fn intersection(
        &mut self,
        left: &PivotMembers,
        right: &PivotMembers,
    ) -> FunctionResult<Vec<usize>> {
        let work = left
            .ordinals()
            .len()
            .checked_add(right.ordinals().len())
            .ok_or_else(|| self.host.size_overflow())?;
        let cells = left.ordinals().len().min(right.ordinals().len());
        self.host.charge_work(work as u64)?;
        self.host.check_values(cells)?;
        left.intersection(
            right,
            Budget {
                max_cells: cells,
                max_work: work,
            },
        )
        .map_err(|error| matrices::failure(self.host, error))
    }

    /// Copy one grouping label with host text accounting or generate a total marker.
    fn label(
        &mut self,
        axis: &PivotAxis,
        index: usize,
        field: usize,
        has_subtotals: bool,
    ) -> FunctionResult<CellValue> {
        let group = axis.groups.get(index).ok_or(CellError::Value)?;
        if field < group.depth {
            let row = *axis
                .partition
                .order
                .get(group.members.start)
                .ok_or(CellError::Value)?;
            let value = axis
                .keys
                .get(row, field)
                .map_err(|error| matrices::failure(self.host, error))?;
            Ok(normalized(self.host.copy_cell_value(value)?))
        } else if group.depth == 0 && field == 0 {
            let label = if has_subtotals {
                "Grand Total"
            } else {
                "Total"
            };
            generated_text(self.host, &[crate::model::TextRef::Utf8(label)])
        } else {
            generated_text(self.host, &[])
        }
    }

    /// Reduce an intersection and, for PERCENTOF, independently reduce its denominator.
    fn cell(
        &mut self,
        axes: (&PivotAxis, &PivotAxis),
        values: &Matrix<ScalarOperand>,
        position: (usize, usize),
        measure: usize,
        operation: &GroupReducer,
        relative: PivotRelativeTo,
    ) -> FunctionResult<CellValue> {
        let (rows, columns) = axes;
        let (row, column) = position;
        let members = self.intersection(
            rows.members.get(row).ok_or(CellError::Value)?,
            columns.members.get(column).ok_or(CellError::Value)?,
        )?;
        if members.is_empty() {
            // An absent intersection does not invoke the reducer, including PERCENTOF.
            return generated_text(self.host, &[]);
        }
        match operation {
            GroupReducer::RelativeCallback(callback) => {
                let denominator = self.relative_members(axes, position, relative)?;
                let subset = self.operands(values, &members, measure)?;
                let total = self.operands(values, &denominator, measure)?;
                let subset = callback_column(self.host, &subset)?;
                let total = callback_column(self.host, &total)?;
                callback_scalar(
                    self.host,
                    &Value::Callable(callback.clone()),
                    [subset, total].into_iter(),
                )
            }
            GroupReducer::Builtin(BuiltinAggregator::PercentOf) => {
                let value = self.reduce(values, &members, measure, operation)?;
                let denominator = self.relative_members(axes, position, relative)?;
                Ok(ratio(
                    value,
                    self.reduce(
                        values,
                        &denominator,
                        measure,
                        &GroupReducer::Builtin(BuiltinAggregator::Sum),
                    )?,
                ))
            }
            _ => self.reduce(values, &members, measure, operation),
        }
    }

    /// Select the denominator membership used by PERCENTOF and relative callbacks.
    fn relative_members(
        &mut self,
        axes: (&PivotAxis, &PivotAxis),
        position: (usize, usize),
        relative: PivotRelativeTo,
    ) -> FunctionResult<Vec<usize>> {
        let (rows, columns) = axes;
        let (row, column) = position;
        let (r, c) = match relative {
            PivotRelativeTo::Column => (0, column),
            PivotRelativeTo::Row => (row, 0),
            PivotRelativeTo::Grand => (0, 0),
            PivotRelativeTo::ParentColumn => (
                row,
                columns
                    .groups
                    .get(column)
                    .and_then(|g| g.parent)
                    .unwrap_or(0),
            ),
            PivotRelativeTo::ParentRow => (
                rows.groups.get(row).and_then(|g| g.parent).unwrap_or(0),
                column,
            ),
        };
        self.intersection(
            rows.members.get(r).ok_or(CellError::Value)?,
            columns.members.get(c).ok_or(CellError::Value)?,
        )
    }

    /// Read a source field name or generate its role-specific ordinal label.
    fn field_label(
        &mut self,
        argument: usize,
        field: usize,
        consume: bool,
        prefix: &str,
    ) -> FunctionResult<CellValue> {
        if consume {
            Ok(normalized(
                OperandReader::new(self.host)
                    .read_cell(argument, 0, field)?
                    .value,
            ))
        } else {
            ordinal_label(self.host, prefix, field.saturating_add(1))
        }
    }

    /// Join column field names for the top header row.
    fn column_field_label(&mut self, fields: usize, consume: bool) -> FunctionResult<CellValue> {
        let mut labels = reserve(self.host, fields)?;
        for field in 0..fields {
            let label = self.field_label(1, field, consume, "Column Field")?;
            let units = ArgumentCoercion::new(self.host).coerce_text_units(&label)?;
            append(&mut labels, units)?;
        }
        let mut parts = reserve(self.host, fields.saturating_mul(2))?;
        for (index, label) in labels.iter().enumerate() {
            if index > 0 {
                append(&mut parts, crate::model::TextRef::Utf8(", "))?;
            }
            append(&mut parts, crate::model::TextRef::Utf16(label))?;
        }
        generated_text(self.host, &parts)
    }

    /// Calculate publication dimensions from the visible groups and axis labels.
    fn output_shape(
        &mut self,
        rows: &PivotAxis,
        columns: &PivotAxis,
        visible: (usize, usize),
        measures: usize,
        show_headers: bool,
        aggregators: &Aggregators,
    ) -> FunctionResult<(usize, usize, usize)> {
        let vertical = aggregators.rows > 1;
        let horizontal = aggregators.columns > 1;
        let output_rows = visible
            .0
            .checked_mul(aggregators.rows)
            .and_then(|n| n.checked_add(columns.keys.cols()))
            .and_then(|n| n.checked_add(usize::from(horizontal)))
            .and_then(|n| n.checked_add(if show_headers { 2 } else { 0 }))
            .ok_or_else(|| self.host.size_overflow())?;
        let output_columns = visible
            .1
            .checked_mul(measures)
            .and_then(|n| n.checked_mul(aggregators.columns))
            .and_then(|n| n.checked_add(rows.keys.cols()))
            .and_then(|n| n.checked_add(usize::from(vertical)))
            .ok_or_else(|| self.host.size_overflow())?;
        if output_rows > crate::model::MAX_ROWS as usize
            || output_columns > crate::model::MAX_COLUMNS as usize
        {
            return Err(CellError::Num.into());
        }
        let count = output_rows
            .checked_mul(output_columns)
            .ok_or_else(|| self.host.size_overflow())?;
        Ok((output_rows, output_columns, count))
    }

    /// Build the cross-tab values and labels, then check the final spill dimensions.
    fn execute(&mut self, address: CellAddress) -> FunctionResult<Value> {
        let row_shape = OperandReader::new(self.host).describe(0)?;
        let col_shape = OperandReader::new(self.host).describe(1)?;
        let value_shape = OperandReader::new(self.host).describe(2)?;
        if row_shape.sheets != 1
            || col_shape.sheets != 1
            || value_shape.sheets != 1
            || row_shape.rows != col_shape.rows
            || row_shape.rows != value_shape.rows
        {
            return Err(CellError::Value.into());
        }
        let aggregators = Aggregators::resolve(self.host, 3, true)?;
        if aggregators.members.len() > 1 && value_shape.columns != 1 {
            return Err(self.host.unsupported(
                CapabilityId::FunctionAdapter,
                crate::eval::limits::EvaluationReasonError::PivotMultipleMeasuresAndReducers,
            ));
        }
        let vertical = aggregators.rows > 1;
        let horizontal = aggregators.columns > 1;
        let prefix_columns = row_shape
            .columns
            .checked_add(usize::from(vertical))
            .ok_or_else(|| self.host.size_overflow())?;
        let measures_per_group = value_shape
            .columns
            .checked_mul(aggregators.columns)
            .ok_or_else(|| self.host.size_overflow())?;
        let operation = aggregators.members.first().ok_or(CellError::Value)?;
        let relative = match option(self.host, 10)?.unwrap_or(0) {
            0 => PivotRelativeTo::Column,
            1 => PivotRelativeTo::Row,
            2 => PivotRelativeTo::Grand,
            3 => PivotRelativeTo::ParentColumn,
            4 => PivotRelativeTo::ParentRow,
            _ => return Err(CellError::Value.into()),
        };
        let (consume, show_headers) = self.header_mode(row_shape.rows)?;
        let included = WholeCollection::at(9).selected_rows(
            self.host,
            row_shape.rows,
            usize::from(consume),
        )?;
        if included.is_empty() {
            return Err(CellError::Calc.into());
        }
        let rows = self.axis(0, &included, row_shape.columns)?;
        let columns = self.axis(1, &included, col_shape.columns)?;
        let measures = value_shape.columns;
        let values = matrices::collect(
            self.host,
            2,
            included.iter().copied(),
            measures,
            |_, operand| Ok(operand),
        )?;

        let row_controls = self.layout_controls(&rows, 5, 6, measures)?;
        let col_controls = self.layout_controls(&columns, 7, 8, measures)?;
        // Sorting changes only group order. Admit the output before invoking any reducer.
        let visible = |axis: &PivotAxis, depth| {
            axis.groups
                .iter()
                .filter(|group| group.visible(axis.keys.cols(), depth))
                .count()
        };
        let (output_rows, output_cols, count) = self.output_shape(
            &rows,
            &columns,
            (
                visible(&rows, row_controls.0),
                visible(&columns, col_controls.0),
            ),
            measures,
            show_headers,
            &aggregators,
        )?;
        self.host.check_values_capacity(count)?;

        let mut sort_values = |axis: &PivotAxis,
                               sorts: &[i64],
                               position: fn(usize) -> (usize, usize)|
         -> FunctionResult<Option<(usize, Vec<CellValue>)>> {
            // An aggregate sort is always the only selector on its axis.
            let measure = sorts.first().and_then(|sort| {
                (sort.unsigned_abs() as usize).checked_sub(axis.keys.cols().saturating_add(1))
            });
            let Some(measure) = measure else {
                return Ok(None);
            };
            let mut totals = reserve(self.host, axis.groups.len())?;
            // The grand total is never a sibling sort key.
            append(&mut totals, CellValue::Blank)?;
            for index in 1..axis.groups.len() {
                append(
                    &mut totals,
                    self.cell(
                        (&rows, &columns),
                        &values,
                        position(index),
                        measure,
                        operation,
                        relative,
                    )?,
                )?;
            }
            Ok(Some((measure, totals)))
        };
        let row_sort_values = sort_values(&rows, &row_controls.1, |row| (row, 0))?;
        let col_sort_values = sort_values(&columns, &col_controls.1, |column| (0, column))?;
        let row_layout = self.layout(
            &rows,
            row_controls,
            row_sort_values
                .as_ref()
                .map(|(_, values)| values.as_slice()),
        )?;
        let col_layout = self.layout(
            &columns,
            col_controls,
            col_sort_values
                .as_ref()
                .map(|(_, values)| values.as_slice()),
        )?;
        let subtotals_in = |axis: &PivotAxis, layout: &[usize]| {
            layout.iter().any(|&index| {
                axis.groups
                    .get(index)
                    .is_some_and(|group| group.depth > 0 && group.depth < axis.keys.cols())
            })
        };
        let row_subtotals = subtotals_in(&rows, &row_layout);
        let col_subtotals = subtotals_in(&columns, &col_layout);

        let mut output = reserve(self.host, count)?;
        if show_headers {
            for _ in 0..prefix_columns {
                append(&mut output, generated_text(self.host, &[])?)?;
            }
            append(
                &mut output,
                self.column_field_label(columns.keys.cols(), consume)?,
            )?;
            for _ in prefix_columns.saturating_add(1)..output_cols {
                append(&mut output, generated_text(self.host, &[])?)?;
            }
        }
        for field in 0..columns.keys.cols() {
            for _ in 0..prefix_columns {
                append(&mut output, generated_text(self.host, &[])?)?;
            }
            for &column in &col_layout {
                for _ in 0..measures_per_group {
                    append(
                        &mut output,
                        self.label(&columns, column, field, col_subtotals)?,
                    )?;
                }
            }
        }
        if horizontal {
            for _ in 0..prefix_columns {
                append(&mut output, generated_text(self.host, &[])?)?;
            }
            for _ in &col_layout {
                for reducer in &aggregators.members {
                    append(
                        &mut output,
                        generated_text(self.host, &[crate::model::TextRef::Utf8(reducer.name())])?,
                    )?;
                }
            }
        }
        if show_headers {
            for field in 0..rows.keys.cols() {
                append(
                    &mut output,
                    self.field_label(0, field, consume, "Row Field")?,
                )?;
            }
            if vertical {
                append(&mut output, generated_text(self.host, &[])?)?;
            }
            for _ in &col_layout {
                for field in 0..measures_per_group {
                    append(
                        &mut output,
                        self.field_label(2, if horizontal { 0 } else { field }, consume, "Value")?,
                    )?;
                }
            }
        }
        for &row in &row_layout {
            for reducer_row in 0..aggregators.rows {
                for field in 0..rows.keys.cols() {
                    append(&mut output, self.label(&rows, row, field, row_subtotals)?)?;
                }
                if vertical {
                    let reducer = aggregators
                        .members
                        .get(reducer_row)
                        .ok_or(CellError::Value)?;
                    append(
                        &mut output,
                        generated_text(self.host, &[crate::model::TextRef::Utf8(reducer.name())])?,
                    )?;
                }
                for &column in &col_layout {
                    let column_group = columns.groups.get(column).ok_or(CellError::Value)?;
                    for measure in 0..measures {
                        for reducer_index in if horizontal {
                            0..aggregators.members.len()
                        } else {
                            reducer_row..reducer_row.saturating_add(1)
                        } {
                            let reducer = aggregators
                                .members
                                .get(reducer_index)
                                .ok_or(CellError::Value)?;
                            let value = if measures > 1 && column_group.depth < columns.keys.cols()
                            {
                                generated_text(self.host, &[])?
                            } else {
                                let cached = if reducer_index == 0 {
                                    match (row, column) {
                                        (row, 0) if row != 0 => {
                                            row_sort_values.as_ref().and_then(|(sorted, values)| {
                                                (measure == *sorted)
                                                    .then(|| values.get(row))
                                                    .flatten()
                                            })
                                        }
                                        (0, column) if column != 0 => {
                                            col_sort_values.as_ref().and_then(|(sorted, values)| {
                                                (measure == *sorted)
                                                    .then(|| values.get(column))
                                                    .flatten()
                                            })
                                        }
                                        _ => None,
                                    }
                                } else {
                                    None
                                };
                                if let Some(cached) = cached {
                                    self.host.copy_cell_value(cached)?
                                } else {
                                    self.cell(
                                        (&rows, &columns),
                                        &values,
                                        (row, column),
                                        measure,
                                        reducer,
                                        relative,
                                    )?
                                }
                            };
                            append(&mut output, value)?;
                        }
                    }
                }
            }
        }
        matrices::array(
            self.host,
            output_rows,
            output_cols,
            output.into_iter(),
            address,
        )
    }
}

/// Execute PIVOTBY as a spill array and report unsupported modes as operational failures.
pub(super) fn execute(
    session: &mut Session<'_>,
    sheet: usize,
    address: CellAddress,
    args: ArgumentsRef<'_>,
) -> EvalResult<Value> {
    if !(4..=11).contains(&args.len()) {
        return Ok(err(CellError::Value));
    }
    let mut host = CallHost::new_array_slots(session, sheet, address, args, &[0, 1, 2, 6, 8, 9]);
    function_value(PivotExecutor::new(&mut host).execute(address))
}
