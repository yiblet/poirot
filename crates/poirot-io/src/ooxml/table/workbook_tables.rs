use crate::{AllocationError, IoError, NamedRange, WorkbookFeatureError, WorksheetTable};
use std::borrow::Cow;

/// Workbook-wide table identities retained between worksheets.
#[derive(Default)]
pub(crate) struct WorkbookTables<'a> {
    identities: Vec<TableIdentity<'a>>,
}

/// Identity fields shared between sheets, with no column or filter payload.
struct TableIdentity<'a> {
    id: u32,
    display_name: Cow<'a, str>,
    name: Option<Cow<'a, str>>,
}

impl<'a> WorkbookTables<'a> {
    /// Check source geometry and borrow the admitted table's workbook identity.
    pub(crate) fn register_source(
        &mut self,
        table: &'a WorksheetTable,
        preceding_on_sheet: impl IntoIterator<Item = &'a WorksheetTable>,
    ) -> Result<(), IoError> {
        self.validate(table, preceding_on_sheet)?;
        self.register(TableIdentity {
            id: table.id,
            display_name: Cow::Borrowed(&table.display_name),
            name: table.name.as_deref().map(Cow::Borrowed),
        })
    }

    /// Validate decoded tables before delivery and retain their identities for later sheets.
    pub(in crate::ooxml) fn register_imported_sheet(
        &mut self,
        tables: &[WorksheetTable],
    ) -> Result<(), IoError> {
        for (index, table) in tables.iter().enumerate() {
            self.validate(table, tables.iter().take(index))?;
            self.register(TableIdentity {
                id: table.id,
                display_name: Cow::Owned(table.display_name.clone()),
                name: table.name.clone().map(Cow::Owned),
            })?;
        }
        Ok(())
    }

    /// Reject a defined name that would make a table's display name ambiguous on save.
    pub(crate) fn validate_defined_name(&self, name: &NamedRange) -> Result<(), IoError> {
        if let Some(table) = self
            .identities
            .iter()
            .find(|table| crate::identifiers::matches(&table.display_name, &name.name))
        {
            return Err(IoError::Unsupported(
                WorkbookFeatureError::TableDisplayNameConflictsWithDefinedName {
                    table: table.display_name.to_string(),
                    name: name.name.clone(),
                    sheet_scope: name.sheet_scope,
                },
            ));
        }
        Ok(())
    }

    fn validate<'sheet>(
        &self,
        table: &WorksheetTable,
        preceding_on_sheet: impl IntoIterator<Item = &'sheet WorksheetTable>,
    ) -> Result<(), IoError> {
        table.validate_on_sheet(preceding_on_sheet, || {
            self.identities.iter().any(|other| {
                table.conflicts_with_identity(other.id, &other.display_name, other.name.as_deref())
            })
        })?;
        Ok(())
    }

    fn register(&mut self, identity: TableIdentity<'a>) -> Result<(), IoError> {
        self.identities
            .try_reserve(1)
            .map_err(|source| IoError::Allocation(AllocationError::TableIdentities(source)))?;
        // SAFETY: The preceding reservation covers this additional identity.
        self.identities.push(identity);
        Ok(())
    }
}
