//! Recover the reason for saved row hiding when a table selection establishes it.

use crate::decoded_sheet::DecodedSheet;
use crate::{CellAddress, CellValue, RowVisibility, TableCustomFilters, TableFilterOperator};
use std::collections::{BTreeSet, HashSet};

/// Mark saved hidden rows known to fail a supported table filter criterion.
pub(in crate::ooxml) fn recover_table_filtered_rows(sheet: &mut DecodedSheet) {
    let mut excluded = BTreeSet::new();
    let mut hidden = None;
    for table in &sheet.tables {
        let Some(filter) = &table.auto_filter else {
            continue;
        };
        let Some(first_data_row) = table.first.row.checked_add(u32::from(table.header_row)) else {
            continue;
        };
        let Some(last_data_row) = table
            .last
            .row
            .checked_sub(u32::from(table.totals_row) + u32::from(table.insert_row))
        else {
            continue;
        };
        let (first, last) = filter.range.unwrap_or((table.first, table.last));
        let first_row = first.row.max(first_data_row);
        let last_row = last.row.min(last_data_row);
        for column in &filter.columns {
            if column.filters.is_none() && column.custom_filters.is_none() {
                continue;
            }
            let Some(col) = first.col.checked_add(column.index) else {
                continue;
            };
            let values = column.filters.as_ref().and_then(|selection| {
                selection
                    .values
                    .iter()
                    .map(|value| value.is_ascii().then(|| value.to_ascii_lowercase()))
                    .collect::<Option<HashSet<_>>>()
            });
            let hidden = hidden.get_or_insert_with(|| {
                sheet
                    .rows
                    .iter()
                    .filter_map(|(&row, visibility)| visibility.manually_hidden.then_some(row))
                    .collect::<Vec<_>>()
            });
            let start = hidden.partition_point(|&row| row < first_row);
            let end = hidden.partition_point(|&row| row <= last_row);
            for &row in hidden.get(start..end).unwrap_or_default() {
                let address = CellAddress { row, col };
                let cell = sheet.cells.get(&address);
                // An empty formula cache can mean that the filter value was never saved.
                if cell.is_some_and(|cell| cell.formula.is_some() && cell.value == CellValue::Blank)
                {
                    continue;
                }
                let value = cell.map(|cell| &cell.value);
                let value_fails = column.filters.as_ref().zip(values.as_ref()).is_some_and(
                    |(selection, values)| {
                        fails_selection(value, values, selection.blank == Some(true))
                    },
                );
                let custom_fails = column
                    .custom_filters
                    .as_ref()
                    .is_some_and(|custom| fails_custom(value, custom));
                if value_fails || custom_fails {
                    excluded.insert(row);
                }
            }
        }
    }
    for row in excluded {
        sheet.rows.insert(
            row,
            RowVisibility {
                manually_hidden: false,
                filtered_out: true,
            },
        );
    }
}

/// Compare unformatted ASCII text and blanks with an ASCII selection.
fn fails_selection(
    value: Option<&CellValue>,
    values: &HashSet<String>,
    blank_selected: bool,
) -> bool {
    match value {
        None | Some(CellValue::Blank) => !blank_selected,
        Some(value) => value
            .text_ref()
            .and_then(|text| text.to_utf8().ok())
            .filter(|text| text.is_ascii())
            .is_some_and(|text| {
                !(values.contains(&text.to_ascii_lowercase())
                    || (text.is_empty() && blank_selected))
            }),
    }
}

/// Numeric cells provide an unambiguous comparison; other cell types remain unknown.
fn fails_custom(value: Option<&CellValue>, custom: &TableCustomFilters) -> bool {
    let Some(CellValue::Number(value)) = value else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    let mut results = custom.filters.iter().map(|filter| {
        let operand = filter
            .value
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())?;
        Some(
            match filter.operator.unwrap_or(TableFilterOperator::Equal) {
                TableFilterOperator::Equal => *value == operand,
                TableFilterOperator::NotEqual => *value != operand,
                TableFilterOperator::LessThan => *value < operand,
                TableFilterOperator::LessThanOrEqual => *value <= operand,
                TableFilterOperator::GreaterThan => *value > operand,
                TableFilterOperator::GreaterThanOrEqual => *value >= operand,
            },
        )
    });
    let Some(Some(first)) = results.next() else {
        return false;
    };
    let matched = match results.next() {
        Some(Some(second)) if custom.and == Some(true) => first && second,
        Some(Some(second)) => first || second,
        Some(None) => return false,
        None => first,
    };
    !matched
}
