use super::cell_cache::CellCache;
use super::cell_formula::CellFormula;
use crate::CellAddress;
use std::num::NonZeroUsize;

/// Final worksheet cell attributes, formula shape and typed cache for XML emission.
pub(super) struct CellEncoding<'a> {
    pub(super) address: CellAddress,
    pub(super) style_id: Option<NonZeroUsize>,
    pub(super) dynamic_metadata: bool,
    pub(super) formula: Option<CellFormula<'a>>,
    pub(super) cache: CellCache<'a>,
}
