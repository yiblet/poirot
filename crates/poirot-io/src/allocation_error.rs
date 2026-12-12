/// Allocation refusal while constructing workbook data.
#[derive(Debug, thiserror::Error)]
pub enum AllocationError {
    /// Worksheet rule storage could not be reserved.
    #[error("worksheet rule allocation refused")]
    WorksheetRules(#[source] std::collections::TryReserveError),
    /// File buffer allocation was refused by the operating system.
    #[error("workbook file buffer allocation refused")]
    FileBuffer {
        /// Underlying out-of-memory IO failure.
        #[source]
        source: std::io::Error,
    },
    /// A delimited text buffer could not be reserved.
    #[error("delimited text buffer allocation refused")]
    DelimitedBuffer(#[source] std::collections::TryReserveError),
    /// Export style identities could not be reserved.
    #[error("export style identity allocation refused")]
    ExportStyles(#[source] std::collections::TryReserveError),
    /// Imported style table could not be reserved.
    #[error("style table allocation refused")]
    StyleTable(#[source] std::collections::TryReserveError),
    /// Shared visual style references could not be reserved.
    #[error("shared visual style allocation refused")]
    SharedStyles(#[source] std::collections::TryReserveError),
    /// Workbook table identities could not be reserved.
    #[error("workbook table identity allocation refused")]
    TableIdentities(#[source] std::collections::TryReserveError),
    /// Saved array ownership records could not be reserved on import.
    #[error("array cache ownership allocation refused")]
    ArrayCacheOwnership(#[source] std::collections::TryReserveError),
    /// Spill formula export storage could not be reserved.
    #[error("spill formula export allocation refused")]
    SpillFormula(#[source] std::collections::TryReserveError),
    /// Lexical formula traversal or bindings could not be reserved for export.
    #[error("lexical formula export allocation refused")]
    FormulaBindings(#[source] std::collections::TryReserveError),
}
