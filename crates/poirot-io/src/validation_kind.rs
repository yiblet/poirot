/// The kind of constraint applied to entered cell values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ValidationKind {
    /// No restriction.
    None,
    /// Whole numbers.
    Whole,
    /// Decimal numbers.
    Decimal,
    /// A list of permitted entries.
    List,
    /// Dates.
    Date,
    /// Times.
    Time,
    /// Length of text.
    TextLength,
    /// Formula that determines whether input is valid.
    Custom,
}
