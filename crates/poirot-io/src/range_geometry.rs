//! Sparse overlap checks for ordered, inclusive worksheet rectangles.

use crate::CellAddress;
use std::collections::BTreeMap;

/// Sort ordered rectangles by origin and report whether any pair shares a cell.
pub(crate) fn sort_disjoint(rectangles: &mut [(CellAddress, CellAddress)]) -> bool {
    // SAFETY: The comparator keys constructed here contain only primitive u32
    // fields, whose tuple order is total for every possible input coordinate.
    rectangles.sort_unstable_by_key(|(anchor, last)| (anchor.row, anchor.col, last.row, last.col));
    let mut active = BTreeMap::<u32, u32>::new();
    let mut endings = BTreeMap::<u32, Vec<u32>>::new();
    for &(anchor, last) in rectangles.iter() {
        while endings
            .first_key_value()
            .is_some_and(|(end, _)| *end <= anchor.row)
        {
            if let Some((_, cols)) = endings.pop_first() {
                for col in cols {
                    active.remove(&col);
                }
            }
        }
        // SAFETY: Both queries have one unbounded endpoint, so their bounds
        // cannot be reversed or equal excluded bounds for any u32 column.
        if active
            .range(..=anchor.col)
            .next_back()
            .is_some_and(|(_, end)| *end >= anchor.col)
            || active
                .range(anchor.col..)
                .next()
                .is_some_and(|(start, _)| *start <= last.col)
        {
            return false;
        }
        active.insert(anchor.col, last.col);
        endings
            .entry(last.row.saturating_add(1))
            .or_default()
            .push(anchor.col);
    }
    true
}
