use crate::TableAutoFilter;

/// Fidelity of decoded AutoFilter metadata after applying supported storage rules.
pub(in crate::ooxml) enum AutoFilterProjection {
    /// All the filter metadata was represented.
    Preserved(TableAutoFilter),
    /// The controls and supported criteria remain after dropping unmodeled metadata.
    Partial(TableAutoFilter),
}

impl AutoFilterProjection {
    /// Report whether an import diagnostic must accompany the retained filter.
    pub(in crate::ooxml) fn has_omissions(&self) -> bool {
        matches!(self, Self::Partial(_))
    }

    /// Return the retained filter controls and criteria.
    pub(in crate::ooxml) fn into_filter(self) -> TableAutoFilter {
        match self {
            Self::Preserved(filter) | Self::Partial(filter) => filter,
        }
    }
}
