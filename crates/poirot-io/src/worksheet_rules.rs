use crate::{ConditionalFormat, DataValidation, ModelError};

/// Saved validation and conditional-format rules for one worksheet.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorksheetRules {
    /// Input validation constraints.
    pub validations: Vec<DataValidation>,
    /// Formula-based conditional formats.
    pub conditional_formats: Vec<ConditionalFormat>,
}

impl WorksheetRules {
    /// Check rule targets and priorities.
    pub fn validate(&self) -> Result<(), ModelError> {
        for validation in &self.validations {
            validation.validate()?;
        }
        let mut priorities = std::collections::HashSet::new();
        for format in &self.conditional_formats {
            if format.ranges.is_empty() || format.rules.is_empty() {
                return Err(ModelError::InvalidWorksheetRule);
            }
            for range in &format.ranges {
                range.validate()?;
            }
            if format.rules.iter().any(|rule| {
                rule.priority == 0
                    || !priorities.insert(rule.priority)
                    || rule.formula.is_empty()
                    || crate::xml_character::first_forbidden(&rule.formula).is_some()
            }) {
                return Err(ModelError::InvalidWorksheetRule);
            }
        }
        Ok(())
    }
}
