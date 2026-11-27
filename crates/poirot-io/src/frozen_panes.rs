use crate::{CellAddress, FrozenPaneState, ModelError};
use serde::{Deserialize, Serialize};

/// Frozen leading rows and columns in the primary worksheet view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenPanes {
    rows: u32,
    columns: u32,
    top_left: CellAddress,
    state: FrozenPaneState,
}

impl FrozenPanes {
    /// Freeze leading rows and columns, optionally scrolling the remaining pane.
    ///
    /// Pass a zero count for an unfrozen axis and `None` for the first
    /// scrollable cell. At least one axis must freeze.
    pub fn new(
        rows: u32,
        columns: u32,
        top_left: Option<CellAddress>,
        state: FrozenPaneState,
    ) -> Result<Self, ModelError> {
        let panes = Self {
            rows,
            columns,
            top_left: top_left.unwrap_or(CellAddress {
                row: rows,
                col: columns,
            }),
            state,
        };
        panes.validate()?;
        Ok(panes)
    }

    /// Number of frozen leading rows.
    pub fn rows(self) -> u32 {
        self.rows
    }

    /// Number of frozen leading columns.
    pub fn columns(self) -> u32 {
        self.columns
    }

    /// Top-left visible cell in the scrollable pane.
    pub fn top_left(self) -> CellAddress {
        self.top_left
    }

    /// Behavior when the panes are unfrozen.
    pub fn state(self) -> FrozenPaneState {
        self.state
    }

    pub(crate) fn validate(self) -> Result<(), ModelError> {
        if (self.rows == 0 && self.columns == 0)
            || self.top_left.row < self.rows
            || self.top_left.col < self.columns
        {
            return Err(ModelError::InvalidFrozenPanes {
                rows: self.rows,
                columns: self.columns,
                top_left: self.top_left,
            });
        }
        self.top_left.validate()
    }
}
