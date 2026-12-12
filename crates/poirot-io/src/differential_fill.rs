use crate::{PatternType, StyleColor};

/// A conditional-format fill whose omitted properties do not override the cell.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct DifferentialFill {
    /// Pattern override, when present.
    pub pattern: Option<PatternType>,
    /// Foreground color override, when present.
    pub foreground: Option<StyleColor>,
    /// Background color override, when present.
    pub background: Option<StyleColor>,
}
