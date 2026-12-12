use crate::DifferentialFill;

/// A formula-based conditional format and its differential fill.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConditionalRule {
    /// Relative formula controlling the rule.
    pub formula: String,
    /// Workbook rule priority, where one is highest.
    pub priority: u32,
    /// Whether matching this rule stops later rules.
    pub stop_if_true: Option<bool>,
    /// Differential fill, if specified.
    pub fill: Option<DifferentialFill>,
}
