//! Checked retained payload/count accounting for callers before model cloning.
//! Counts describe model storage, not allocator overhead or resident memory.
//!
//! ```rust
//! use poirot::model::{CellValue, Workbook};
//! use poirot::model::clone_footprint::CloneFootprint;
//!
//! let mut book = Workbook::new();
//! book.add_sheet("Data")?.set_value("A1", "baseline")?;
//! let before = CloneFootprint::measure(&book).ok_or("accounting overflow")?;
//! let projected = CloneFootprint::measure_with_assignments(
//!     &book, &[(0, "B1".parse()?, CellValue::Number(42.))],
//! ).ok_or("invalid assignment or accounting overflow")?;
//! assert_eq!(projected.cells, before.cells + 1);
//! assert_eq!(book.sheet(0).ok_or("missing sheet")?.cells().len(), 1);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
use crate::model::{Cell, Workbook};
use std::collections::{BTreeMap, BTreeSet};

/// Logical record counts and text bytes that a workbook clone would retain.
/// See the [module example](crate::model::clone_footprint) for checking projected assignments without cloning.
/// Used to check caller limits before cloning; excludes allocator overhead and peak memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CloneFootprint {
    /// Worksheet records included in a workbook clone.
    pub sheets: usize,
    /// Stored cell payloads included in a workbook clone.
    pub cells: usize,
    /// Explicit row-presence records included in a workbook clone.
    pub rows: usize,
    /// Explicit visibility overrides included in a workbook clone.
    pub row_visibility: usize,
    /// Defined-name records included in a workbook clone.
    pub named_ranges: usize,
    /// Every logical textual payload retained by Workbook: names, formulas, formats
    /// and font names (counted per cell), plus theme/palette metadata bytes
    /// and cell text (including physical UTF-16 bytes).
    pub text_bytes: usize,
}
impl CloneFootprint {
    /// Exact storage accounting for resolved set_value assignments, without a clone.
    /// Later assignments to a coordinate replace earlier ones.
    pub fn measure_with_assignments(
        workbook: &Workbook,
        assignments: &[(usize, crate::model::CellAddress, crate::model::CellValue)],
    ) -> Option<Self> {
        let mut result = Self::measure(workbook)?;
        let mut sheets = BTreeMap::new();
        for (sheet, address, value) in assignments {
            address.validate().ok()?;
            workbook.sheet(*sheet)?;
            sheets
                .entry(*sheet)
                .or_insert_with(BTreeMap::new)
                .insert(*address, value);
        }
        for (sheet, final_values) in sheets {
            let worksheet = workbook.sheet(sheet)?;
            let fixed_invalidated = worksheet.fixed_spill_anchors_touched(&final_values);
            let restores_source =
                |owner| final_values.contains_key(&owner) || fixed_invalidated.contains(&owner);
            let invalidated_extents = fixed_invalidated
                .iter()
                .copied()
                .chain(final_values.keys().copied())
                .chain(final_values.keys().filter_map(|address| {
                    worksheet.spill_cache.get(address).map(|spill| spill.owner)
                }))
                .collect::<BTreeSet<_>>();
            for anchor in invalidated_extents {
                if let Some(extent) = worksheet.saved_spill_extents().get(&anchor) {
                    result.text_bytes = result.text_bytes.checked_sub(extent.formula.len())?;
                }
            }
            for (&address, spill) in &worksheet.spill_cache {
                if restores_source(spill.owner) {
                    if let Some(cell) = worksheet.get_validated(address) {
                        result.cells = result.cells.checked_sub(1)?;
                        result.text_bytes = result
                            .text_bytes
                            .checked_sub(content_bytes(cell)?)?
                            .checked_sub(cell.style.text_bytes()?)?;
                    }
                    if let Some(source) = &spill.source {
                        result.cells = result.cells.checked_add(1)?;
                        // Source style is already counted while the child is cached.
                        result.text_bytes =
                            result.text_bytes.checked_add(content_bytes(source)?)?;
                    }
                } else if final_values.contains_key(&address)
                    && let Some(source) = &spill.source
                {
                    result.text_bytes =
                        result.text_bytes.checked_sub(source.style.text_bytes()?)?;
                }
            }
            let mut added_rows = BTreeSet::new();
            for (&address, &value) in &final_values {
                let cell = match worksheet.spill_cache.get(&address) {
                    Some(spill) if restores_source(spill.owner) => spill.source.as_ref(),
                    _ => worksheet.get_validated(address),
                };
                if let Some(cell) = cell {
                    result.text_bytes = result.text_bytes.checked_sub(content_bytes(cell)?)?;
                } else {
                    result.cells = result.cells.checked_add(1)?;
                    if !worksheet.rows.contains(&address.row) && added_rows.insert(address.row) {
                        result.rows = result.rows.checked_add(1)?;
                    }
                }
                result.text_bytes = result.text_bytes.checked_add(value.text_storage_bytes())?;
            }
        }
        Some(result)
    }
    /// Count retained source records without cloning their payloads.
    pub fn measure(workbook: &Workbook) -> Option<Self> {
        let mut result = Self {
            sheets: workbook.sheets.len(),
            named_ranges: workbook.named_ranges.len(),
            text_bytes: workbook.style_context.retained_bytes()?,
            ..Self::default()
        };
        for sheet in &workbook.sheets {
            result.cells = result.cells.checked_add(sheet.cells().len())?;
            result.rows = result.rows.checked_add(sheet.rows.len())?;
            result.row_visibility = result.row_visibility.checked_add(sheet.visibility.len())?;
            result.text_bytes = result.text_bytes.checked_add(sheet.name.len())?;
            if let Some(layout) = sheet.layout() {
                for origin in layout.cell_style_origins.values() {
                    if let crate::model::CellStyleOrigin::Inherited(style) = origin {
                        result.text_bytes = result.text_bytes.checked_add(style.text_bytes()?)?;
                    }
                }
                for style in layout
                    .row_styles
                    .values()
                    .chain(layout.column_styles.iter().map(|span| &span.style))
                {
                    result.text_bytes = result.text_bytes.checked_add(style.text_bytes()?)?;
                }
            }
            if let Some(filter) = sheet.auto_filter() {
                for filters in filter
                    .columns
                    .iter()
                    .filter_map(|column| column.filters.as_ref())
                {
                    for value in &filters.values {
                        result.text_bytes = result.text_bytes.checked_add(value.len())?;
                    }
                }
            }
            if let Some(rules) = sheet.rules() {
                for validation in &rules.validations {
                    for text in [
                        &validation.prompt_title,
                        &validation.prompt,
                        &validation.error_title,
                        &validation.error,
                        &validation.formula1,
                        &validation.formula2,
                    ]
                    .into_iter()
                    .flatten()
                    {
                        result.text_bytes = result.text_bytes.checked_add(text.len())?;
                    }
                }
                for format in &rules.conditional_formats {
                    for rule in &format.rules {
                        result.text_bytes = result.text_bytes.checked_add(rule.formula.len())?;
                    }
                }
            }
            for extent in sheet.saved_spill_extents().values() {
                result.text_bytes = result.text_bytes.checked_add(extent.formula.len())?;
            }
            for cell in sheet
                .spill_cache
                .values()
                .filter_map(|spill| spill.source.as_ref())
            {
                result.text_bytes = result.text_bytes.checked_add(cell.style.text_bytes()?)?;
            }
            for cell in sheet.cells().values() {
                result.text_bytes = result
                    .text_bytes
                    .checked_add(cell.value.text_storage_bytes())?;
                result.text_bytes = result
                    .text_bytes
                    .checked_add(cell.formula.as_ref().map_or(0, String::len))?;
                result.text_bytes = result.text_bytes.checked_add(cell.style.text_bytes()?)?;
            }
        }
        for name in &workbook.named_ranges {
            result.text_bytes = result.text_bytes.checked_add(name.name.len())?;
            result.text_bytes = result.text_bytes.checked_add(name.formula.len())?;
        }
        if let Some(metadata) = &workbook.file_metadata {
            for diagnostic in &metadata.import_warnings {
                result.text_bytes = result.text_bytes.checked_add(diagnostic.detail.len())?;
            }
        }
        Some(result)
    }
}
/// Count a cell's value and formula payload without its display style.
fn content_bytes(cell: &Cell) -> Option<usize> {
    cell.value
        .text_storage_bytes()
        .checked_add(cell.formula.as_ref().map_or(0, String::len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CellValue, ExcelText, NamedRange};
    #[test]
    fn counts_all_owned_text_and_removed_cell_rows() {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_sheet("S").unwrap();
        sheet
            .set_value("A1", CellValue::from(ExcelText::from_units(vec![0xd800])))
            .unwrap();
        sheet.get_mut("A1").unwrap().unwrap().style.number_format = Some("0.0".into());
        sheet.set_value("A2", "removed").unwrap();
        sheet.remove("A2").unwrap();
        workbook.named_ranges.push(NamedRange {
            name: "N".into(),
            formula: "S!A1".into(),
            sheet_scope: None,
        });
        let footprint = CloneFootprint::measure(&workbook).unwrap();
        assert_eq!(footprint.cells, 1);
        assert_eq!(footprint.rows, 2);
        assert_eq!(footprint.text_bytes, 1 + 2 + 3 + 1 + 4);
    }
    #[test]
    fn overlay_footprint_matches_staging_formula_clear_replacement_and_removed_rows() {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_sheet("S").unwrap();
        sheet
            .set_formula_with_cached_value("A1", "long formula", CellValue::Text("old text".into()))
            .unwrap();
        sheet.get_mut("A1").unwrap().unwrap().style.number_format = Some("0.000".into());
        sheet.set_value("A3", "removed").unwrap();
        sheet.remove("A3").unwrap();
        let assignments = vec![
            (0, "A1".parse().unwrap(), CellValue::Blank),
            (0, "A3".parse().unwrap(), CellValue::Text("new".into())),
            (0, "B4".parse().unwrap(), CellValue::Number(-0.)),
            (
                0,
                "A1".parse().unwrap(),
                CellValue::Text("replacement".into()),
            ),
        ];
        let expected = CloneFootprint::measure_with_assignments(&workbook, &assignments).unwrap();
        for (sheet, address, value) in assignments {
            workbook
                .sheet_mut(sheet)
                .unwrap()
                .set_value(address, value)
                .unwrap();
        }
        assert_eq!(expected, CloneFootprint::measure(&workbook).unwrap());
        assert_eq!(expected.rows, 3);
    }
}

#[cfg(test)]
mod spill_extent_accounting_tests {
    use super::*;
    #[test]
    fn saved_extent_source_identity_is_counted_and_removed_with_an_anchor_edit() {
        let mut book = Workbook::new();
        let sheet = book.add_sheet("S").unwrap();
        let at = "A1".parse().unwrap();
        sheet.set_formula(at, "{7}").unwrap();
        sheet.set_spill_extent(at, at, "{7}").unwrap();
        assert_eq!(CloneFootprint::measure(&book).unwrap().text_bytes, 7);
        let assignments = [(0, at, 9.0.into())];
        let expected = CloneFootprint::measure_with_assignments(&book, &assignments).unwrap();
        book.sheet_mut(0).unwrap().set_value(at, 9.).unwrap();
        assert_eq!(expected, CloneFootprint::measure(&book).unwrap());
    }

    #[test]
    fn projected_fixed_array_edits_match_source_and_batch_storage() {
        use crate::model::{ArrayFormulaKind, CellAddress, CellStyle, CellValue};

        let anchor: CellAddress = "A1".parse().unwrap();
        let edited: CellAddress = "A2".parse().unwrap();
        let synthetic: CellAddress = "A3".parse().unwrap();
        let styled: CellAddress = "A4".parse().unwrap();
        let formula = "SEQUENCE(4)";
        let style = CellStyle {
            number_format: Some("0.000".into()),
            ..Default::default()
        };
        for cached in [false, true] {
            let mut book = Workbook::new();
            let sheet = book.add_sheet("Data").unwrap();
            sheet.set_formula(anchor, formula).unwrap();
            sheet
                .set_array_formula_extent(anchor, styled, formula, ArrayFormulaKind::Fixed)
                .unwrap();
            if cached {
                sheet.set_style(styled, style.clone()).unwrap();
                sheet
                    .set_spill_cached_value(synthetic, anchor, formula, "temporary text".into())
                    .unwrap();
                sheet
                    .set_spill_cached_value(styled, anchor, formula, "cached styled text".into())
                    .unwrap();
            }
            for addresses in [&[edited][..], &[edited, synthetic][..]] {
                let assignments: Vec<_> = addresses
                    .iter()
                    .map(|&address| (0, address, CellValue::Text("input".into())))
                    .collect();
                let projected =
                    CloneFootprint::measure_with_assignments(&book, &assignments).unwrap();
                let mut direct = book.clone();
                for (_, address, value) in &assignments {
                    direct
                        .sheet_mut(0)
                        .unwrap()
                        .set_value(*address, value.clone())
                        .unwrap();
                }
                let mut batch = book.clone();
                batch
                    .replace_cells(
                        assignments.into_iter().map(|(sheet, address, value)| {
                            (sheet, address, Some(Cell::new(value)))
                        }),
                    )
                    .unwrap();
                for staged in [&direct, &batch] {
                    assert_eq!(projected, CloneFootprint::measure(staged).unwrap());
                    let sheet = staged.sheet(0).unwrap();
                    assert_eq!(sheet.spill_extent(anchor), None);
                    if !addresses.contains(&synthetic) {
                        assert!(sheet.get(synthetic).unwrap().is_none());
                    }
                    if cached {
                        let source = sheet.get(styled).unwrap().unwrap();
                        assert_eq!(source.value, CellValue::Blank);
                        assert_eq!(source.style, style);
                    }
                }
            }
        }
    }
}
