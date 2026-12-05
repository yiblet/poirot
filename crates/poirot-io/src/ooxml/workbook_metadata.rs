use crate::{DateSystem, NamedRange, SheetPresentation};

/// Settings and sheet presentation decoded before workbook records are delivered.
#[derive(Default)]
pub(crate) struct WorkbookMetadata {
    pub(crate) date_system: DateSystem,
    pub(crate) names: Vec<NamedRange>,
    pub(crate) sheets: Vec<SheetPresentation>,
}
