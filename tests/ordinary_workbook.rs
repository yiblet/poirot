//! Ordinary workbook edits and calculation need no evaluator workspace or change batch.
use poirot::calculation::{CalculationError, EvaluationContext};
use poirot::eval;
use poirot::files::{FileFormat, FileMetadata, ImportDiagnostic, ImportDiagnosticKind};
use poirot::styles::CellStyle;
use poirot::{Cell, CellAddress, CellError, CellValue, Workbook, Worksheet};
use std::error::Error;

fn at(address: &str) -> CellAddress {
    address.parse().unwrap()
}
fn value(book: &Workbook, sheet: usize, address: &str) -> CellValue {
    book.sheet(sheet)
        .unwrap()
        .get(at(address))
        .unwrap()
        .unwrap()
        .value
        .clone()
}
fn inputs() -> Workbook {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Inputs").unwrap();
    sheet.set_value("A1", 21).unwrap();
    sheet
        .set_formula_with_cached_value(at("B1"), "A1*2", CellValue::Number(-1.))
        .unwrap();
    sheet.set_formula(at("C1"), "B1+1").unwrap();
    book
}

#[test]
fn recalculate_replaces_saved_values_after_each_input_change() {
    let mut book = inputs();
    book.recalculate().unwrap();
    // Multiplication and addition, rather than saved caches, determine these results.
    assert_eq!(value(&book, 0, "B1"), CellValue::Number(42.));
    assert_eq!(value(&book, 0, "C1"), CellValue::Number(43.));
    book.sheet_mut(0).unwrap().set_value(at("A1"), 24.).unwrap();
    book.recalculate().unwrap();
    assert_eq!(value(&book, 0, "B1"), CellValue::Number(48.));
    assert_eq!(value(&book, 0, "C1"), CellValue::Number(49.));
    assert_eq!(
        book.sheet(0)
            .unwrap()
            .get(at("B1"))
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("A1*2")
    );
}

#[test]
fn calculated_results_survive_xlsx_buffers() {
    let mut book = inputs();
    let sheet = book.sheet_mut(0).unwrap();
    for (row, values) in [[42, -3], [5, 2]].iter().enumerate() {
        for (col, value) in values.iter().enumerate() {
            sheet.set_value((row, col + 3), *value).unwrap();
        }
    }
    sheet.set_formula("D3", "SUM(D1:E2)").unwrap();
    book.recalculate().unwrap();
    let bytes = book.save_xlsx().to_buffer().unwrap();
    let loaded = Workbook::from_bytes(&bytes).unwrap();
    assert_eq!(value(&loaded, 0, "B1"), CellValue::Number(42.));
    assert_eq!(value(&loaded, 0, "C1"), CellValue::Number(43.));
    // The imported table contains 42 - 3 + 5 + 2, whose calculated sum is 46.
    assert_eq!(value(&loaded, 0, "D1"), CellValue::Number(42.));
    assert_eq!(value(&loaded, 0, "D3"), CellValue::Number(46.));
    assert_eq!(
        loaded
            .sheet(0)
            .unwrap()
            .get(at("B1"))
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("A1*2")
    );
}

#[test]
fn recalculation_preserves_metadata_and_cell_styles() {
    let mut book = inputs();
    let metadata = FileMetadata {
        format: FileFormat::Xlsx,
        import_warnings: vec![ImportDiagnostic {
            kind: ImportDiagnosticKind::ExternalLink,
            detail: "external link omitted".into(),
        }],
    };
    book.file_metadata = Some(metadata.clone());
    book.sheet_mut(0)
        .unwrap()
        .get_mut(at("B1"))
        .unwrap()
        .unwrap()
        .style
        .number_format = Some("0.00".into());
    book.recalculate().unwrap();
    assert_eq!(book.file_metadata, Some(metadata));
    assert_eq!(
        book.sheet(0)
            .unwrap()
            .get(at("B1"))
            .unwrap()
            .unwrap()
            .style
            .number_format
            .as_deref(),
        Some("0.00")
    );
}

#[test]
fn spreadsheet_errors_are_saved_values_not_operational_failures() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Errors").unwrap();
    sheet.set_formula(at("A1"), "1/0").unwrap();
    sheet.set_formula(at("B1"), "IFERROR(A1,7)").unwrap();
    book.recalculate().unwrap();
    // Excel division by zero produces #DIV/0!; IFERROR catches spreadsheet errors.
    assert_eq!(value(&book, 0, "A1"), CellValue::Error(CellError::Div0));
    assert_eq!(value(&book, 0, "B1"), CellValue::Number(7.));
}

#[test]
fn operational_abort_does_not_publish_earlier_results() {
    let mut book = inputs();
    book.sheet_mut(0)
        .unwrap()
        .set_formula(at("D1"), "REPT(\"x\",64)")
        .unwrap();
    let before = book.clone();
    let context = EvaluationContext {
        limits: (eval::EvaluationBudgets {
            text_bytes: 8,
            ..Default::default()
        })
        .into(),
        ..Default::default()
    };
    let error = book.recalculate_with_context(context).unwrap_err();
    assert!(matches!(error, CalculationError::Evaluation(_)));
    assert!(error.source().is_some());
    assert_eq!(book, before);
    // A later unrestricted call is a fresh calculation, independent of the abort.
    book.recalculate().unwrap();
    assert_eq!(value(&book, 0, "B1"), CellValue::Number(42.));
    assert_eq!(value(&book, 0, "D1"), CellValue::Text("x".repeat(64)));
}

#[test]
fn invalid_calculation_settings_do_not_mutate_the_workbook() {
    let mut book = inputs();
    let before = book.clone();
    let context = EvaluationContext {
        limits: (eval::EvaluationBudgets {
            depth: 129,
            ..Default::default()
        })
        .into(),
        ..Default::default()
    };
    let error = book.recalculate_with_context(context).unwrap_err();
    assert!(matches!(error, CalculationError::Preparation(_)));
    assert!(error.source().is_some());
    assert_eq!(book, before);
}

#[test]
fn explicit_context_controls_clock_and_reproducible_randomness() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Clock").unwrap();
    sheet.set_formula(at("A1"), "TODAY()").unwrap();
    sheet.set_formula(at("B1"), "RAND()").unwrap();
    let context = EvaluationContext {
        as_of_time: std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_609_459_200),
        randomness_seed: 42,
        localization: eval::Localization {
            utc_offset_seconds: 0,
            date_order: eval::DateOrder::MonthDayYear,
        },
        ..Default::default()
    };
    book.recalculate_with_context(context.clone()).unwrap();
    // 2021-01-01 is day 44197 in Excel's 1900 date system, including its leap-day convention.
    assert_eq!(value(&book, 0, "A1"), CellValue::Number(44197.));
    let CellValue::Number(random) = value(&book, 0, "B1") else {
        panic!("RAND must return a number")
    };
    assert!((0.0..1.0).contains(&random));
    book.recalculate_with_context(context).unwrap();
    assert_eq!(value(&book, 0, "B1"), CellValue::Number(random));
}

#[test]
fn recalculate_publishes_spills_and_clears_stale_children() {
    let mut book = Workbook::new();
    book.add_sheet("Arrays")
        .unwrap()
        .set_formula(at("A1"), "{1,2;3,4}")
        .unwrap();
    book.recalculate().unwrap();
    for (address, expected) in [("A1", 1.), ("B1", 2.), ("A2", 3.), ("B2", 4.)] {
        assert_eq!(value(&book, 0, address), CellValue::Number(expected));
    }
    // Direct source mutation is public too: recalculation must not preserve an old footprint.
    book.sheet_mut(0)
        .unwrap()
        .get_mut(at("A1"))
        .unwrap()
        .unwrap()
        .formula = Some("9".into());
    book.recalculate().unwrap();
    assert_eq!(value(&book, 0, "A1"), CellValue::Number(9.));
    for address in ["B1", "A2", "B2"] {
        assert!(book.sheet(0).unwrap().get(at(address)).unwrap().is_none());
    }
}

#[test]
fn ordinary_formula_setter_clears_cache_and_preserves_style() {
    let mut sheet = Worksheet::new("Inputs").unwrap();
    let style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    let mut cell = Cell::new(17.);
    cell.style = style.clone();
    sheet.set(at("A1"), cell).unwrap();
    sheet.set_formula(at("A1"), " = 1+2 ").unwrap();
    let cell = sheet.get(at("A1")).unwrap();
    assert_eq!(cell.unwrap().formula.as_deref(), Some("1+2"));
    assert_eq!(cell.unwrap().value, CellValue::Blank);
    assert_eq!(cell.unwrap().style, style);
    let before = sheet.clone();
    let error: poirot_io::ModelError = sheet.set_formula(at("A1"), " = ").unwrap_err();
    assert!(!error.to_string().is_empty());
    assert_eq!(sheet, before);
    assert!(
        sheet
            .set_formula(
                CellAddress {
                    row: u32::MAX,
                    col: 0
                },
                "1"
            )
            .is_err()
    );
    assert_eq!(sheet, before);
    sheet
        .set_formula_with_cached_value(at("A1"), "4+5", CellValue::Number(999.))
        .unwrap();
    assert_eq!(
        sheet.get(at("A1")).unwrap().unwrap().value,
        CellValue::Number(999.)
    );
    assert_eq!(sheet.get(at("A1")).unwrap().unwrap().style, style);
}

#[test]
fn rename_updates_quoted_references_and_defined_names() {
    let mut book = Workbook::new();
    book.add_sheet("Old data")
        .unwrap()
        .set_value(at("A1"), 21.)
        .unwrap();
    book.add_sheet("Results")
        .unwrap()
        .set_formula(at("A1"), "'Old data'!A1*2")
        .unwrap();
    book.define_name("Input", "'Old data'!A1", None).unwrap();
    book.sheet_mut(1)
        .unwrap()
        .set_formula(at("B1"), "Input+1")
        .unwrap();
    let outcome = book.rename_sheet(0, "New's data").apply().unwrap();
    assert_eq!(outcome.changed_sources.len(), 2);
    assert_eq!(book.sheet(0).unwrap().name(), "New's data");
    assert_eq!(
        book.sheet(1)
            .unwrap()
            .get(at("A1"))
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("'New''s data'!A1*2")
    );
    assert_eq!(
        book.defined_name("Input", 1).unwrap().formula,
        "'New''s data'!A1"
    );
    book.recalculate().unwrap();
    assert_eq!(value(&book, 1, "A1"), CellValue::Number(42.));
    assert_eq!(value(&book, 1, "B1"), CellValue::Number(22.));
}

#[test]
fn rename_failures_leave_names_formulas_and_values_unchanged() {
    let mut book = inputs();
    book.add_sheet("Taken").unwrap();
    for (sheet, name) in [(0, "Taken"), (0, "bad/name"), (10, "New")] {
        let before = book.clone();
        assert!(book.rename_sheet(sheet, name).apply().is_err());
        assert_eq!(book, before);
    }
    book.sheet_mut(0)
        .unwrap()
        .set_formula(at("D1"), "SUM(")
        .unwrap();
    let before = book.clone();
    assert!(book.rename_sheet(0, "New").apply().is_err());
    assert_eq!(book, before);
}

#[test]
fn named_cell_read_distinguishes_missing_cells_and_stored_blanks() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Customer's quote").unwrap();
    sheet.set_value(at("A1"), CellValue::Blank).unwrap();
    sheet.set_value(at("B1"), 25.).unwrap();

    assert_eq!(
        book.stored_cell("Customer's quote", at("A1"))
            .unwrap()
            .unwrap()
            .value,
        CellValue::Blank
    );
    assert_eq!(
        book.stored_cell("CUSTOMER'S QUOTE", at("B1"))
            .unwrap()
            .unwrap()
            .value,
        CellValue::Number(25.)
    );
    assert!(
        book.stored_cell("Customer's quote", at("C1"))
            .unwrap()
            .is_none()
    );
    assert!(book.stored_cell("Missing", at("A1")).unwrap().is_none());
}

#[test]
fn named_cell_read_returns_stored_formula_results_until_recalculation() {
    let mut book = inputs();
    assert_eq!(
        book.stored_cell("Inputs", at("B1")).unwrap().unwrap().value,
        CellValue::Number(-1.)
    );
    book.recalculate().unwrap();
    book.sheet_by_name_mut("Inputs")
        .unwrap()
        .set_value(at("A1"), 24.)
        .unwrap();
    // Reading does not evaluate: the previous 21 * 2 result remains until calculation.
    assert_eq!(
        book.stored_cell("Inputs", at("B1")).unwrap().unwrap().value,
        CellValue::Number(42.)
    );
    book.recalculate().unwrap();
    assert_eq!(
        book.stored_cell("Inputs", at("B1")).unwrap().unwrap().value,
        CellValue::Number(48.)
    );
}

#[test]
fn root_and_model_workbooks_share_storage_and_raw_rename_is_explicit() {
    let mut book: poirot::model::Workbook = inputs();
    let root: &Workbook = &book;
    assert!(std::ptr::eq(root, &book));
    let sheets = book.sheets().as_ptr();
    book.define_name("Rate", "Inputs!A1", None).unwrap();
    assert_eq!(book.sheets().as_ptr(), sheets);
    book.apply([poirot::model::WorkbookChange::RenameSheetMetadata {
        sheet: 0,
        name: "Raw".into(),
    }])
    .unwrap();
    assert_eq!(book.sheet(0).unwrap().name(), "Raw");
    assert_eq!(book.defined_name("Rate", 0).unwrap().formula, "Inputs!A1");
    assert_eq!(
        book.sheet(0)
            .unwrap()
            .get(at("B1"))
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("A1*2")
    );
}

#[test]
fn complete_model_comparison_gate() {
    // Original scenarios, authored for Poirot under the repository's MIT terms.
    // Microsoft documents DATE, VLOOKUP, implicit intersection, and SEQUENCE:
    // https://support.microsoft.com/en-us/excel/functions/date-function
    // https://support.microsoft.com/en-us/excel/functions/vlookup-function
    // https://support.microsoft.com/en-us/excel/implicit-intersection-operator
    // https://support.microsoft.com/en-us/excel/functions/sequence-function
    // The date-system assumption is Excel 1900; no Excel run is claimed.
    /// Expected stored values at selected model coordinates.
    type Expected = Vec<(&'static str, Option<CellValue>)>;
    /// One model, edit, and independently calculated checkpoints.
    struct Case {
        name: &'static str,
        book: Workbook,
        edit: (&'static str, f64),
        original: Expected,
        edited: Expected,
        formulas: Vec<(&'static str, &'static str)>,
        original_extents: Vec<(&'static str, &'static str)>,
        edited_extents: Vec<(&'static str, &'static str)>,
    }
    fn number(value: f64) -> Option<CellValue> {
        Some(CellValue::Number(value))
    }
    fn inspect(book: &Workbook, expected: &Expected, stage: &str, mismatches: &mut Vec<String>) {
        for (address, expected) in expected {
            let observed = book
                .sheet(0)
                .unwrap()
                .get(*address)
                .unwrap()
                .map(|cell| cell.value.clone());
            if observed != *expected {
                mismatches.push(format!(
                    "{stage} {address}: expected {expected:?}, got {observed:?}"
                ));
            }
        }
    }
    fn run(case: &mut Case) -> Result<Vec<String>, Box<dyn Error>> {
        let mut mismatches = Vec::new();
        for (stage, expected) in [("original", &case.original), ("edited", &case.edited)] {
            if stage == "edited" {
                case.book
                    .sheet_mut(0)
                    .unwrap()
                    .set_value(case.edit.0, case.edit.1)?;
            }
            case.book.recalculate()?;
            inspect(&case.book, expected, stage, &mut mismatches);
            let sheet = case.book.sheet(0).unwrap();
            let table = sheet.tables().to_vec();
            let extents: Vec<_> = sheet.spill_extents().collect();
            let expected_extents = if stage == "original" {
                &case.original_extents
            } else {
                &case.edited_extents
            };
            let actual_extents: Vec<_> = extents
                .iter()
                .map(|(first, last)| (first.to_string(), last.to_string()))
                .collect();
            let expected_extents: Vec<_> = expected_extents
                .iter()
                .map(|(first, last)| (first.to_string(), last.to_string()))
                .collect();
            if actual_extents != expected_extents {
                mismatches.push(format!(
                    "{stage}: extents {actual_extents:?} != {expected_extents:?}"
                ));
            }
            let bytes = case.book.save_xlsx().to_buffer()?;
            let mut reopened = Workbook::from_bytes(&bytes)?;
            inspect(
                &reopened,
                expected,
                &format!("{stage} saved"),
                &mut mismatches,
            );
            if reopened
                .sheet(0)
                .unwrap()
                .spill_extents()
                .collect::<Vec<_>>()
                != extents
            {
                mismatches.push(format!("{stage}: array extents changed"));
            }
            if reopened.sheet(0).unwrap().tables() != table {
                mismatches.push(format!("{stage}: table metadata changed"));
            }
            for (address, formula) in &case.formulas {
                let observed = reopened
                    .sheet(0)
                    .unwrap()
                    .get(*address)
                    .unwrap()
                    .and_then(|cell| cell.formula.as_deref());
                if observed != Some(*formula) {
                    mismatches.push(format!(
                        "{stage} {address}: formula {observed:?} != {formula}"
                    ));
                }
            }
            reopened.recalculate()?;
            inspect(
                &reopened,
                expected,
                &format!("{stage} reopened"),
                &mut mismatches,
            );
            case.book = reopened;
        }
        Ok(mismatches)
    }

    let mut calendar = Workbook::new();
    let sheet = calendar.add_sheet("Data").unwrap();
    for (address, value) in [
        ("A1", 1),
        ("D1", 1),
        ("D2", 2),
        ("E1", 10),
        ("E2", 20),
        ("G1", 3),
        ("G2", 5),
        ("G3", 7),
    ] {
        sheet.set_value(address, value).unwrap();
    }
    for (address, formula) in [
        ("B1", "DATE(2024,A1,1)"),
        ("B2", "@G1:G3*2"),
        ("C1", "VLOOKUP(A1,D1:E2,2,FALSE)"),
        ("H1", "SEQUENCE(A1+1)"),
    ] {
        sheet.set_formula(address, formula).unwrap();
    }
    sheet
        .set_formula_with_cached_value("K1", "A1*{1;2}", 1.0.into())
        .unwrap();
    sheet
        .set_array_formula_extent(
            "K1".parse().unwrap(),
            "K2".parse().unwrap(),
            "A1*{1;2}",
            poirot::model::ArrayFormulaKind::Fixed,
        )
        .unwrap();
    let calendar = Case {
        name: "calendar_lookup_spill",
        book: calendar,
        edit: ("A1", 2.),
        // 2024-01-01 and 2024-02-01 are Excel serials 45292 and 45323.
        original: vec![
            ("B1", number(45292.)),
            ("B2", number(10.)),
            ("C1", number(10.)),
            ("H1", number(1.)),
            ("H2", number(2.)),
            ("H3", None),
            ("K1", number(1.)),
            ("K2", number(2.)),
        ],
        edited: vec![
            ("B1", number(45323.)),
            ("B2", number(10.)),
            ("C1", number(20.)),
            ("H1", number(1.)),
            ("H2", number(2.)),
            ("H3", number(3.)),
            ("K1", number(2.)),
            ("K2", number(4.)),
        ],
        original_extents: vec![("H1", "H2"), ("K1", "K2")],
        edited_extents: vec![("H1", "H3"), ("K1", "K2")],
        formulas: vec![
            ("B1", "DATE(2024,A1,1)"),
            ("B2", "@G1:G3*2"),
            ("C1", "VLOOKUP(A1,D1:E2,2,FALSE)"),
            ("H1", "_xlfn.SEQUENCE(A1+1)"),
            ("K1", "A1*{1;2}"),
        ],
    };
    // The repository's original structured-reference fixture has Amount 3,7
    // and its fixed total is 10. Editing 3 to 5 yields 12 and doubles to 10.
    let table = Case {
        name: "sales_table",
        book: Workbook::from_bytes(include_bytes!("assets/structured-references.xlsx")).unwrap(),
        edit: ("A2", 5.),
        original: vec![
            ("B2", number(6.)),
            ("B3", number(14.)),
            ("D1", number(10.)),
            ("D2", number(10.)),
        ],
        edited: vec![
            ("B2", number(10.)),
            ("B3", number(14.)),
            ("D1", number(12.)),
            ("D2", number(10.)),
        ],
        original_extents: vec![],
        edited_extents: vec![],
        formulas: vec![("D1", "SUM(Sales[Amount])"), ("D2", "SUM(Sales[#Totals])")],
    };
    let mut blocked = Vec::new();
    let mut mismatch = Vec::new();
    for mut case in [calendar, table] {
        match run(&mut case) {
            Ok(issues) if issues.is_empty() => eprintln!(
                "{}: pass (values, types, spill cells, formulas and tables)",
                case.name
            ),
            Ok(issues) => {
                eprintln!("{}: mismatches {issues:?}", case.name);
                mismatch.push(case.name);
            }
            Err(error) => {
                eprintln!("{}: blocked: {error}", case.name);
                blocked.push(case.name);
            }
        }
    }
    assert!(
        blocked.is_empty() && mismatch.is_empty(),
        "blocked={blocked:?}; mismatches={mismatch:?}"
    );
}
