use super::sheet_candidates::SheetCandidates;
use crate::eval::coordinates::CellSet;
use std::ops::Range;

/// The leading candidates already settled in one sheet's current ordering.
#[derive(Clone, Copy)]
pub(super) struct SettledCandidatePrefix {
    sheet: usize,
    revision: u64,
    end: usize,
}

impl SettledCandidatePrefix {
    /// Extend the leading proof using only candidates in the demand window.
    pub(super) fn advance(
        previous: Option<Self>,
        sheet: usize,
        discovery: &SheetCandidates,
        settled: &CellSet,
        window: Range<usize>,
    ) -> Option<Self> {
        let start = Self::end(previous, sheet, discovery);
        if start != window.start || window.is_empty() || settled.is_empty() {
            return previous;
        }
        let additional = discovery
            .candidates
            .get(window)
            .unwrap_or_default()
            .iter()
            .take_while(|candidate| settled.contains(&(sheet, candidate.anchor)))
            .count();
        if additional == 0 {
            return previous;
        }
        Some(Self {
            sheet,
            revision: discovery.order_revision,
            end: start.saturating_add(additional),
        })
    }

    /// Read the proof only while its sheet and candidate ordering still match.
    pub(super) fn end(prefix: Option<Self>, sheet: usize, discovery: &SheetCandidates) -> usize {
        Self::matching(prefix, sheet, discovery).map_or(0, |prefix| prefix.end)
    }

    fn matching(prefix: Option<Self>, sheet: usize, discovery: &SheetCandidates) -> Option<Self> {
        prefix.filter(|prefix| prefix.sheet == sheet && prefix.revision == discovery.order_revision)
    }
}
