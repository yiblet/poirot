/// Comparison used by a numeric custom filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TableFilterOperator {
    /// Equal to the operand.
    Equal,
    /// Not equal to the operand.
    NotEqual,
    /// Less than the operand.
    LessThan,
    /// Less than or equal to the operand.
    LessThanOrEqual,
    /// Greater than the operand.
    GreaterThan,
    /// Greater than or equal to the operand.
    GreaterThanOrEqual,
}
