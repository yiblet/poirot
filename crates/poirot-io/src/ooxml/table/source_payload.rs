//! Source bytes retained by modeled table records and filter criteria.

use crate::{IoError, WorksheetTable};

/// Charge one worksheet table, including its variable-length source metadata.
pub(crate) fn charge_table(
    table: &WorksheetTable,
    charge: &mut impl FnMut(usize) -> Result<(), IoError>,
) -> Result<(), IoError> {
    if let Some(name) = &table.name {
        charge(name.len())?;
    }
    charge(table.display_name.len())?;
    charge(std::mem::size_of::<crate::WorksheetTable>())?;
    for column in &table.columns {
        charge(column.name.len())?;
        charge(std::mem::size_of::<crate::TableColumn>())?;
        if let Some(formula) = &column.calculated_formula {
            charge(formula.text.len())?;
        }
        if let Some(label) = &column.totals_label {
            charge(label.len())?;
        }
        if let Some(formula) = &column.totals_formula {
            charge(formula.text.len())?;
        }
    }
    if let Some(name) = table.style.as_ref().and_then(|style| style.name.as_deref()) {
        charge(name.len())?;
    }
    if let Some(filter) = &table.auto_filter {
        charge_filter_columns(&filter.columns, charge)?;
    }
    Ok(())
}

/// Charge each filter control and any owned value-list storage.
pub(crate) fn charge_filter_columns(
    columns: &[crate::TableFilterColumn],
    charge: &mut impl FnMut(usize) -> Result<(), IoError>,
) -> Result<(), IoError> {
    for column in columns {
        charge(std::mem::size_of::<crate::TableFilterColumn>())?;
        if let Some(custom) = &column.custom_filters {
            for filter in &custom.filters {
                charge(std::mem::size_of::<crate::TableCustomFilter>())?;
                charge(filter.value.len())?;
            }
        }
        if let Some(criteria) = &column.filters {
            for value in &criteria.values {
                charge(std::mem::size_of::<String>())?;
                charge(value.len())?;
            }
        }
    }
    Ok(())
}
