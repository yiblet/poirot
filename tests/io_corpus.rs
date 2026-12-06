//! Public XLSX round-trip checks against the pinned XlsxWriter comparison workbooks.

use poirot::model::{CellValue, SavedArrayKind, Workbook, Worksheet};
use poirot_io::{ReadOptions, read_workbook_bytes_with_options, write_xlsx_to_buffer};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const FIXTURE_COUNT: usize = 1034;
const EXPECTED_GAPS: &str = include_str!("io_corpus/known-gaps.tsv");

#[test]
#[ignore = "requires the external corpus fetched by tools/fetch_io_corpus.py"]
fn xlsx_corpus_roundtrip() {
    let corpus = PathBuf::from(
        std::env::var_os("POIROT_IO_CORPUS")
            .expect("set POIROT_IO_CORPUS to the fetched directory"),
    );
    let paths = fixture_paths(&corpus);
    let mut expected = expected_gaps();
    let mut gaps_by_stage = BTreeMap::<&str, usize>::new();
    let mut changes = Vec::new();
    for (name, path) in paths {
        let previous = expected.remove(name.as_str());
        match roundtrip(
            &name,
            &fs::read(path).unwrap_or_else(|error| panic!("{name}: {error}")),
        ) {
            Ok(()) => {
                if let Some((stage, detail)) = previous {
                    changes.push(format!("{name}: resolved gap ({stage}: {detail})"));
                }
            }
            Err((stage, detail)) => {
                *gaps_by_stage.entry(stage).or_default() += 1;
                if Some((stage, detail.as_str())) != previous {
                    changes.push(format!("{name}\t{stage}\t{detail}"));
                }
            }
        }
    }
    let gap_count: usize = gaps_by_stage.values().sum();
    println!(
        "XLSX corpus: {FIXTURE_COUNT} cases, {} round trips, {gap_count} gaps {gaps_by_stage:?}",
        FIXTURE_COUNT - gap_count
    );
    assert!(
        expected.is_empty(),
        "gaps refer to missing fixtures: {expected:?}"
    );
    assert!(
        changes.is_empty(),
        "corpus outcomes changed:\n{}",
        changes.join("\n")
    );
}

fn fixture_paths(corpus: &Path) -> Vec<(String, PathBuf)> {
    let manifest = fs::read_to_string(corpus.join("SHA256SUMS")).expect("read corpus manifest");
    let names: BTreeSet<_> = manifest
        .lines()
        .map(|line| line.split_once("  ").expect("malformed corpus manifest").1)
        .collect();
    let mut paths = Vec::new();
    for entry in fs::read_dir(corpus).expect("read corpus directory") {
        let path = entry.expect("read corpus file").path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("xlsx") {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .expect("fixture filename is UTF-8");
            paths.push((name.to_owned(), path));
        }
    }
    paths.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    assert_eq!(names.len(), FIXTURE_COUNT);
    assert!(paths.iter().map(|(name, _)| name.as_str()).eq(names));
    paths
}

fn expected_gaps() -> BTreeMap<&'static str, (&'static str, &'static str)> {
    let mut expected = BTreeMap::new();
    for line in EXPECTED_GAPS.lines().filter(|line| !line.starts_with('#')) {
        let (name, rest) = line.split_once('\t').expect("gap needs a filename");
        let (stage, detail) = rest.split_once('\t').expect("gap needs a stage and cause");
        assert!(expected.insert(name, (stage, detail)).is_none());
    }
    expected
}

fn roundtrip(name: &str, bytes: &[u8]) -> Result<(), (&'static str, String)> {
    let options = ReadOptions::default()
        .max_input_bytes(32 * 1024 * 1024)
        .max_zip_entry_bytes(32 * 1024 * 1024)
        .max_zip_total_bytes(128 * 1024 * 1024)
        .max_zip_entries(10_000);
    let original = read_workbook_bytes_with_options::<Workbook>(bytes, options)
        .map_err(|error| ("import", format!("{error:?}")))?;
    // Checked independently against the pinned worksheet and cell metadata XML.
    let expected = match name {
        "array_formula01.xlsx"
        | "array_formula02.xlsx"
        | "array_formula03.xlsx"
        | "array_formula04.xlsx"
        | "autofit12.xlsx" => Some(SavedArrayKind::Fixed),
        "dynamic_array01.xlsx" | "dynamic_array02.xlsx" | "embed_image05.xlsx" => {
            Some(SavedArrayKind::Dynamic)
        }
        _ => None,
    };
    if let Some(kind) = expected {
        let kinds: Vec<_> = original
            .sheets()
            .iter()
            .flat_map(|sheet| {
                sheet
                    .spill_extents()
                    .map(|(anchor, _)| sheet.saved_array_kind(anchor))
            })
            .collect();
        if kinds != [Some(kind)] {
            return Err((
                "fidelity",
                format!("expected one {kind:?} array, got {kinds:?}"),
            ));
        }
    }
    let bytes =
        write_xlsx_to_buffer(&original).map_err(|error| ("export", format!("{error:?}")))?;
    let reopened = read_workbook_bytes_with_options::<Workbook>(&bytes, options)
        .map_err(|error| ("reopen", format!("{error:?}")))?;
    compare_workbooks(&original, &reopened).map_err(|detail| ("fidelity", detail))
}

fn compare_workbooks(original: &Workbook, reopened: &Workbook) -> Result<(), String> {
    if original.date_system != reopened.date_system {
        return Err("date system changed".into());
    }
    if original.named_ranges != reopened.named_ranges {
        return Err("defined names changed".into());
    }
    if original.style_context != reopened.style_context {
        return Err("workbook style context changed".into());
    }
    if original.sheets().len() != reopened.sheets().len() {
        return Err("worksheet count changed".into());
    }
    for (left, right) in original.sheets().iter().zip(reopened.sheets()) {
        compare_sheets(left, right)
            .map_err(|detail| format!("sheet {:?}: {detail}", left.name()))?;
    }
    Ok(())
}

fn compare_sheets(left: &Worksheet, right: &Worksheet) -> Result<(), String> {
    if left.name() != right.name() || left.presentation() != right.presentation() {
        return Err("sheet name or presentation changed".into());
    }
    if left.layout() != right.layout() {
        return Err("worksheet layout differs".into());
    }
    if left.auto_filter() != right.auto_filter() {
        return Err("worksheet AutoFilter differs".into());
    }
    if left.row_indices().ne(right.row_indices())
        || left
            .row_visibility_entries()
            .ne(right.row_visibility_entries())
    {
        return Err("row presence or visibility changed".into());
    }
    if left.spill_extents().ne(right.spill_extents())
        || left.spill_children().ne(right.spill_children())
    {
        return Err("saved array ownership changed".into());
    }
    if left
        .spill_extents()
        .any(|(anchor, _)| left.saved_array_kind(anchor) != right.saved_array_kind(anchor))
    {
        return Err("saved array kind changed".into());
    }
    if left.cells().len() != right.cells().len() {
        return Err("stored cell count changed".into());
    }
    for ((at, left), (target, right)) in left.cells().iter().zip(right.cells().iter()) {
        let values_match = match (&left.value, &right.value) {
            (CellValue::Number(left), CellValue::Number(right)) => {
                left.to_bits() == right.to_bits()
            }
            (left, right) => left == right,
        };
        if at != target || !values_match {
            return Err(format!("{at}: stored cell address or value changed"));
        }
        if left.formula != right.formula {
            return Err(format!("{at}: formula changed"));
        }
        if left.style != right.style {
            return Err(format!("{at}: cell style changed"));
        }
    }
    Ok(())
}
