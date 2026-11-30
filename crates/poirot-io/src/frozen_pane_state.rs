use serde::{Deserialize, Serialize};

/// Whether unfreezing restores the previous split panes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrozenPaneState {
    /// Unfreezing removes the panes.
    #[default]
    Frozen,
    /// Unfreezing restores split panes.
    FrozenSplit,
}
