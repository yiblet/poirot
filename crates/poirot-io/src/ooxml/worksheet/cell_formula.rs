use crate::CellAddress;

/// Final SpreadsheetML formula shape with borrowed stored text where emitted.
pub(super) enum CellFormula<'a> {
    Ordinary(&'a str),
    SharedMaster {
        index: u32,
        first: CellAddress,
        last: CellAddress,
        text: &'a str,
    },
    SharedFollower {
        index: u32,
    },
    Array {
        last: CellAddress,
        text: &'a str,
    },
}
