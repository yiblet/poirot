//! Recover array cache ownership so derived saved values cannot become authored
//! spill blockers after reopening. Walk stored children, never expand a declared range.
use crate::CellAddress;
use crate::IoError;
use crate::data::{CellValueRef, SheetSource, WorkbookSource};
use std::collections::BTreeMap;

/// Preserve declared source extents, falling back to sparse child bounds for legacy
/// manually attached caches. The export validator rejects authored holes.
pub(crate) fn bounds(
    sheet: &impl SheetSource,
) -> Result<BTreeMap<CellAddress, CellAddress>, IoError> {
    let mut ranges: BTreeMap<_, _> = sheet.spill_extents().collect();
    for (address, _) in sheet.cells() {
        if let Some(owner) = sheet.spill_owner(address) {
            if owner.row > address.row
                || owner.col > address.col
                || sheet.get(owner).is_none_or(|c| c.formula.is_none())
            {
                return Err(IoError::Unsupported(
                    crate::WorkbookFeatureError::InvalidSpillCacheAnchorGeometry,
                ));
            }
            if sheet
                .spill_extent(owner)
                .is_some_and(|last| address.row > last.row || address.col > last.col)
            {
                return Err(IoError::Unsupported(
                    crate::WorkbookFeatureError::SpillChildLiesOutsideDeclaredExtent,
                ));
            }
            let last = ranges.entry(owner).or_insert(owner);
            last.row = last.row.max(address.row);
            last.col = last.col.max(address.col);
        }
    }
    Ok(ranges)
}
/// Check sparse rectangular ownership using a row sweep without expanding cells.
pub(super) fn validate_disjoint_ranges(
    arrays: &mut [(CellAddress, CellAddress)],
) -> Result<(), IoError> {
    // SAFETY: The comparator keys constructed here contain only primitive u32
    // fields, whose tuple order is total for every possible input coordinate.
    arrays.sort_unstable_by_key(|(anchor, last)| (anchor.row, anchor.col, last.row, last.col));
    let mut active = BTreeMap::<u32, u32>::new();
    let mut endings = BTreeMap::<u32, Vec<u32>>::new();
    for &(anchor, last) in arrays.iter() {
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
            return Err(IoError::Read(
                crate::WorkbookReadError::OverlappingArrayFormulaCacheRanges,
            ));
        }
        active.insert(anchor.col, last.col);
        endings
            .entry(last.row.saturating_add(1))
            .or_default()
            .push(anchor.col);
    }
    Ok(())
}
/// Refuse to claim unrelated authored content or another anchor's caches inside
/// a declared XLSX array rectangle. Each disjoint range uses a sparse stored query.
pub(crate) fn validate_spills(workbook: &impl WorkbookSource) -> Result<(), IoError> {
    for sheet in workbook.sheets() {
        let mut ranges = bounds(sheet)?.into_iter().collect::<Vec<_>>();
        validate_disjoint_ranges(&mut ranges)?;
        for (anchor, last) in ranges {
            for (address, cell) in sheet.stored_range(anchor, last) {
                if address == anchor || sheet.spill_owner(address) == Some(anchor) {
                    continue;
                }
                if sheet.spill_owner(address).is_some()
                    || cell.formula.is_some()
                    || cell.value != CellValueRef::Blank
                {
                    return Err(IoError::Unsupported(
                        crate::WorkbookFeatureError::AuthoredSpillContent {
                            sheet: sheet.name().into(),
                            address,
                        },
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SheetPresentation;
    use crate::data::SheetSource;
    use crate::test_support::Workbook;
    fn at(s: &str) -> CellAddress {
        s.parse().unwrap()
    }

    fn apply(xml: &str, workbook: &mut Workbook) -> Result<(), IoError> {
        crate::ooxml::decode_worksheet(
            xml.as_bytes(),
            &[],
            SheetPresentation::default(),
            &[],
            &[],
            &mut vec![],
        )?
        .emit("S".into(), workbook)?;
        Ok(())
    }

    #[test]
    fn sparse_full_grid_extent_visits_only_stored_children() {
        let mut book = Workbook::new();
        apply(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><f t="array" ref="A1:XFD1048576">{1,2}</f></c></row><row r="1048576"><c r="XFD1048576"><v>2</v></c></row></sheetData></worksheet>"#,&mut book).unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.cells().len(), 2);
        assert_eq!(sheet.row_indices().len(), 2);
        assert_eq!(sheet.spill_owner(at("XFD1048576")), Some(at("A1")));
        assert!(sheet.source_cell(at("XFD1048576")).is_none());
    }
    #[test]
    fn malformed_or_overlapping_ranges_are_rejected_before_ownership_publication() {
        for range in ["B1:C1", "A1:A0", "A1:XFE1", "A1:A1048577"] {
            let mut book = Workbook::new();
            assert!(apply(&format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c><f t="array" ref="{range}">{{1,2}}</f></c></row></sheetData></worksheet>"#),&mut book).is_err());
            assert!(book.sheets().is_empty());
        }
        let mut book = Workbook::new();
        assert!(apply(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><f t="array" ref="A1:B3">{1,2}</f></c></row><row r="2"><c r="B2"><f t="array" ref="B2:C4">{3,4}</f></c></row></sheetData></worksheet>"#,&mut book).is_err());
        assert!(book.sheets().is_empty());
    }
    #[test]
    fn many_disjoint_arrays_restore_sparse_children_in_one_batch() {
        let mut book = Workbook::new();
        let mut xml = String::from(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        );
        for row in 0..1000 {
            let anchor = CellAddress::new(row * 2, 0).unwrap();
            let child = CellAddress::new(row * 2, 1).unwrap();
            xml.push_str(&format!(r#"<row r="{}"><c r="{anchor}"><f t="array" ref="{anchor}:{child}">{{1,2}}</f></c><c r="{child}"><v>2</v></c></row>"#,row*2+1));
        }
        xml.push_str("</sheetData></worksheet>");
        apply(&xml, &mut book).unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.cells().len(), 2000);
        for row in 0..1000 {
            assert_eq!(
                sheet.spill_owner(CellAddress::new(row * 2, 1).unwrap()),
                Some(CellAddress::new(row * 2, 0).unwrap())
            );
        }
    }
    #[test]
    fn array_declarations_retain_singleton_and_incomplete_extents_but_shared_refs_do_not() {
        let mut singleton = Workbook::new();
        apply(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c><f t="array" ref="A1">{1,2}</f></c></row></sheetData></worksheet>"#,&mut singleton).unwrap();
        assert_eq!(
            singleton.sheet(0).unwrap().complete_spill_extent(at("A1")),
            Some(at("A1"))
        );
        let mut incomplete = Workbook::new();
        apply(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c><f t="array" ref="A1:B2">{1,2;3,4}</f></c></row><row><c r="B2"><v>4</v></c></row></sheetData></worksheet>"#,&mut incomplete).unwrap();
        assert_eq!(
            incomplete.sheet(0).unwrap().spill_extent(at("A1")),
            Some(at("B2"))
        );
        assert_eq!(
            incomplete.sheet(0).unwrap().complete_spill_extent(at("A1")),
            None
        );
        assert_eq!(
            bounds(incomplete.sheet(0).unwrap()).unwrap().get(&at("A1")),
            Some(&at("B2"))
        );
        let mut shared = Workbook::new();
        apply(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c><f t="shared" si="0" ref="A1:B2">1+2</f></c></row></sheetData></worksheet>"#,&mut shared).unwrap();
        assert_eq!(shared.sheet(0).unwrap().spill_extent(at("A1")), None);
        assert!(bounds(shared.sheet(0).unwrap()).unwrap().is_empty());
    }
}
