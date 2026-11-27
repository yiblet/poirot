/// Calculation behavior recorded for a saved array formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SavedArrayKind {
    /// The legacy array formula occupies a fixed declared rectangle.
    Fixed,
    /// A dynamic array spills from its anchor.
    Dynamic,
}
