use crate::FileFormat;

/// Field separator for a single-sheet text file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelimitedFormat {
    /// Comma-separated fields.
    Csv,
    /// Tab-separated fields.
    Tsv,
}

impl DelimitedFormat {
    /// Separator used by the text codec.
    pub(super) fn separator(self) -> char {
        match self {
            Self::Csv => ',',
            Self::Tsv => '\t',
        }
    }

    /// File format reported to the sink.
    pub(super) fn provenance(self) -> FileFormat {
        match self {
            Self::Csv => FileFormat::Csv,
            Self::Tsv => FileFormat::Tsv,
        }
    }
}
