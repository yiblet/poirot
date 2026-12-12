use crate::{ConditionalRule, WorksheetRange};

/// Formula-based conditional rules applied to worksheet ranges.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConditionalFormat {
    /// Target rectangles in source order.
    pub ranges: Vec<WorksheetRange>,
    /// Rules in source order.
    pub rules: Vec<ConditionalRule>,
}
