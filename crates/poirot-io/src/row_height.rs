use crate::ModelError;
use serde::{Deserialize, Serialize};

/// An explicit worksheet row height in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RowHeight(f64);

impl RowHeight {
    /// Validate an Excel row height from 0 to 409 points.
    ///
    /// See [Excel specifications and limits](https://support.microsoft.com/en-us/excel/excel-specifications-and-limits).
    pub fn new(points: f64) -> Result<Self, ModelError> {
        let height = Self(points);
        height.validate()?;
        Ok(height)
    }

    /// Row height measured in points.
    pub fn points(self) -> f64 {
        self.0
    }

    pub(crate) fn validate(self) -> Result<(), ModelError> {
        if !(0.0..=409.0).contains(&self.0) {
            return Err(ModelError::InvalidRowHeight { points: self.0 });
        }
        Ok(())
    }
}
