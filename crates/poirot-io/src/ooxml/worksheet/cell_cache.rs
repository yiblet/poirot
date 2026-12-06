use crate::data::CellValueRef;
use crate::{CellError, IoError, WorkbookFeatureError};
use std::borrow::Cow;

/// SpreadsheetML cell payload prepared with its worksheet storage type.
pub(super) enum CellCache<'a> {
    Blank,
    Number(f64),
    Boolean(bool),
    Error(CellError),
    FormulaText(Cow<'a, str>),
    InlineText(Cow<'a, str>),
}

impl<'a> CellCache<'a> {
    /// Classify a literal cell or formula result and prepare SpreadsheetML text.
    pub(super) fn project(value: CellValueRef<'a>, has_formula: bool) -> Result<Self, IoError> {
        match value {
            CellValueRef::Blank => Ok(Self::Blank),
            CellValueRef::Number(n) if n.is_finite() => Ok(Self::Number(n)),
            CellValueRef::Number(_) => Err(IoError::Unsupported(
                WorkbookFeatureError::NonfiniteFormulaCache,
            )),
            CellValueRef::Boolean(value) => Ok(Self::Boolean(value)),
            CellValueRef::Error(error) => Ok(Self::Error(error)),
            CellValueRef::Text(text) => {
                let text = crate::spreadsheet_string::encode(text);
                Ok(if has_formula {
                    Self::FormulaText(text)
                } else {
                    Self::InlineText(text)
                })
            }
        }
    }

    /// Return the XML type attribute, omitting it for blank and numeric cells.
    pub(super) fn xml_type(&self) -> Option<&'static str> {
        match self {
            Self::Blank | Self::Number(_) => None,
            Self::Boolean(_) => Some("b"),
            Self::Error(_) => Some("e"),
            Self::FormulaText(_) => Some("str"),
            Self::InlineText(_) => Some("inlineStr"),
        }
    }
}
