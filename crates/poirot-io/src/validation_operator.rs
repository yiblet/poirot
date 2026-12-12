/// The comparison applied by a worksheet validation rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ValidationOperator {
    /// Inside both endpoints.
    Between,
    /// Outside both endpoints.
    NotBetween,
    /// Equal to the first operand.
    Equal,
    /// Different from the first operand.
    NotEqual,
    /// Less than the first operand.
    LessThan,
    /// Less than or equal to the first operand.
    LessThanOrEqual,
    /// Greater than the first operand.
    GreaterThan,
    /// Greater than or equal to the first operand.
    GreaterThanOrEqual,
}
