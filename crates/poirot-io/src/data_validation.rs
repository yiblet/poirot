use crate::{ModelError, ValidationErrorStyle, ValidationKind, ValidationOperator, WorksheetRange};

/// A saved worksheet input constraint and its user-facing settings.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DataValidation {
    /// Target rectangles in source order.
    pub ranges: Vec<WorksheetRange>,
    /// Validation category, when explicitly specified.
    pub kind: Option<ValidationKind>,
    /// Comparison, when explicitly specified.
    pub operator: Option<ValidationOperator>,
    /// Error alert style, when explicitly specified.
    pub error_style: Option<ValidationErrorStyle>,
    /// Whether blank input is accepted.
    pub allow_blank: Option<bool>,
    /// The source showDropDown flag; true suppresses the dropdown arrow in Excel.
    pub show_drop_down: Option<bool>,
    /// Whether to display an input message.
    pub show_input_message: Option<bool>,
    /// Whether to display an error alert.
    pub show_error_message: Option<bool>,
    /// Input prompt title.
    pub prompt_title: Option<String>,
    /// Input prompt text.
    pub prompt: Option<String>,
    /// Error alert title.
    pub error_title: Option<String>,
    /// Error alert text.
    pub error: Option<String>,
    /// First operand or list formula in source spelling.
    pub formula1: Option<String>,
    /// Second operand in source spelling.
    pub formula2: Option<String>,
}

impl DataValidation {
    /// Validate the target rectangles before storage or output.
    pub fn validate(&self) -> Result<(), ModelError> {
        if self.ranges.is_empty() {
            return Err(ModelError::InvalidWorksheetRule);
        }
        for range in &self.ranges {
            range.validate()?;
        }
        if [&self.formula1, &self.formula2]
            .into_iter()
            .flatten()
            .any(|formula| crate::xml_character::first_forbidden(formula).is_some())
        {
            return Err(ModelError::InvalidWorksheetRule);
        }
        Ok(())
    }
}
