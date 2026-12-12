/// The alert presented when a worksheet validation rule fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ValidationErrorStyle {
    /// Reject invalid input unless corrected.
    Stop,
    /// Warn about invalid input.
    Warning,
    /// Inform the user about invalid input.
    Information,
}
