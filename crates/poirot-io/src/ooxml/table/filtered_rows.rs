//! Recover the reason for saved row hiding when a table selection establishes it.

use crate::decoded_sheet::DecodedSheet;
use crate::{CellAddress, CellValue, RowVisibility};
use std::collections::{BTreeSet, HashSet};

/// Mark saved hidden rows known to fail a supported table value-list selection.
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
            let Some(selection) = &column.filters else {
                continue;
            };
            let Some(col) = first.col.checked_add(column.index) else {
                continue;
            };
            let values = selection
                .values
                .iter()
                .map(|value| value.is_ascii().then(|| value.to_ascii_lowercase()))
                .collect::<Option<HashSet<_>>>();
            let Some(values) = values else {
                continue;
            };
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
                if fails_selection(value, &values, selection.blank == Some(true)) {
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
