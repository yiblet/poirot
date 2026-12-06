use crate::{CellAddress, ModelError, TableAutoFilter, TableColumn, TableStyleInfo};

/// File metadata describing one fixed rectangular Excel worksheet table.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorksheetTable {
    /// Positive ID unique within the workbook.
    pub id: u32,
    /// Optional internal table name. When absent, the display name supplies it.
    pub name: Option<String>,
    /// Workbook-wide name used in formulas.
    pub display_name: String,
    /// Upper-left coordinate of the complete table.
    pub first: CellAddress,
    /// Lower-right coordinate of the complete table.
    pub last: CellAddress,
    /// Whether the first row is a header.
    pub header_row: bool,
    /// Whether the last row contains totals.
    pub totals_row: bool,
    /// Whether the table includes an entry placeholder before the optional totals row.
    pub insert_row: bool,
    /// Columns in worksheet order.
    pub columns: Vec<TableColumn>,
    /// Table appearance selection and flags, when present.
    pub style: Option<TableStyleInfo>,
    /// Table filter controls and criteria, when enabled in the source.
    pub auto_filter: Option<TableAutoFilter>,
}

impl WorksheetTable {
    /// Check geometry, identity and uniqueness against the supplied tables.
    pub fn validate<'a>(
        &self,
        workbook_tables: impl IntoIterator<Item = &'a Self>,
        sheet_tables: impl IntoIterator<Item = &'a Self>,
    ) -> Result<(), ModelError> {
        self.validate_on_sheet(sheet_tables, || {
            workbook_tables.into_iter().any(|other| {
                self.conflicts_with_identity(other.id, &other.display_name, other.name.as_deref())
            })
        })
    }

    /// Check one table identity against a workbook peer's ID and name aliases.
    pub(crate) fn conflicts_with_identity(
        &self,
        id: u32,
        display_name: &str,
        name: Option<&str>,
    ) -> bool {
        id == self.id
            || crate::identifiers::matches(display_name, &self.display_name)
            || crate::identifiers::matches(
                name.unwrap_or(display_name),
                self.name.as_deref().unwrap_or(&self.display_name),
            )
    }

    /// Check local records, rectangle overlap and the owning workbook's identities.
    pub(crate) fn validate_on_sheet<'a>(
        &self,
        sheet_tables: impl IntoIterator<Item = &'a Self>,
        identity_in_use: impl FnOnce() -> bool,
    ) -> Result<(), ModelError> {
        self.first.validate()?;
        self.last.validate()?;
        let invalid = || ModelError::InvalidWorksheetTable {
            name: self.display_name.clone(),
        };
        let width = self
            .last
            .col
            .checked_sub(self.first.col)
            .and_then(|delta| delta.checked_add(1))
            .ok_or_else(invalid)?;
        let height = self
            .last
            .row
            .checked_sub(self.first.row)
            .and_then(|delta| delta.checked_add(1))
            .ok_or_else(invalid)?;
        if self.id == 0
            || self.name.as_deref().is_some_and(str::is_empty)
            || self.display_name.is_empty()
            || (width as usize) != self.columns.len()
            || height
                < u32::from(self.header_row)
                    + u32::from(self.totals_row)
                    + u32::from(self.insert_row)
            || sheet_tables.into_iter().any(|other| {
                self.first.row <= other.last.row
                    && other.first.row <= self.last.row
                    && self.first.col <= other.last.col
                    && other.first.col <= self.last.col
            })
            || identity_in_use()
        {
            return Err(invalid());
        }
        let mut ids = std::collections::HashSet::new();
        let mut captions = std::collections::HashSet::new();
        for column in &self.columns {
            if column.id == 0
                || column.name.is_empty()
                || column.calculated_formula.as_ref().is_some_and(|formula| {
                    crate::xml_character::first_forbidden(&formula.text).is_some()
                })
                || column.totals_formula.as_ref().is_some_and(|formula| {
                    crate::xml_character::first_forbidden(&formula.text).is_some()
                })
                || !ids.insert(column.id)
                || !captions.insert(crate::identifiers::known_case_key(&column.name))
            {
                return Err(invalid());
            }
        }
        if let Some(filter) = &self.auto_filter {
            let filter_width = if let Some((first, last)) = filter.range {
                first.validate()?;
                last.validate()?;
                if first.row < self.first.row
                    || last.row > self.last.row
                    || first.row > last.row
                    || first.col < self.first.col
                    || last.col > self.last.col
                    || first.col > last.col
                {
                    return Err(invalid());
                }
                // SAFETY: Validated coordinates and the local ordering check bound the width.
                last.col - first.col + 1
            } else {
                width
            };
            if !crate::TableFilterColumn::valid_indices(&filter.columns, filter_width) {
                return Err(invalid());
            }
        }
        Ok(())
    }
}
