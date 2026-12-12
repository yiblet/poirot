//! Independent Microsoft implicit-intersection examples and SINGLE serialization parity.
//! https://support.microsoft.com/en-us/excel/implicit-intersection-operator
//! Scalar publication/provenance beyond these rules remains an explicit Poirot contract.
use poirot::model::{CellAddress, CellError, CellValue, Workbook};

fn workbook() -> Workbook {
    let mut workbook = Workbook::new();
    workbook.add_sheet("Sheet1").unwrap();
    workbook
}

#[test]
fn explicit_selection_preserves_scalar_types_and_uses_array_top_left() {
    let workbook = workbook();
    let at = CellAddress { row: 9, col: 25 };
    for (formula, expected) in [
        ("@42", CellValue::Number(42.)),
        ("@\"0042\"", CellValue::from("0042")),
        ("@TRUE", CellValue::Boolean(true)),
        ("@#N/A", CellValue::Error(CellError::NA)),
        ("@@\"text\"", CellValue::from("text")),
        ("@{\"text\",20;30,40}", CellValue::from("text")),
        ("@{#DIV/0!,20;30,40}", CellValue::Error(CellError::Div0)),
        ("@{10;20;30}", CellValue::Number(10.)),
    ] {
        assert_eq!(
            match poirot::eval::run_formula(
                &workbook,
                0,
                at,
                formula,
                Default::default(),
                Default::default()
            ) {
                poirot::eval::EvaluationOutcome::Complete { value, .. } => value,
                outcome => panic!("evaluation aborted: {outcome:?}"),
            },
            expected,
            "{formula}"
        );
    }
}

#[test]
fn explicit_selection_reads_vector_coordinate_and_rejects_ambiguous_or_outside_ranges() {
    let mut workbook = workbook();
    let sheet = workbook.sheet_mut(0).unwrap();
    for (row, col, value) in [
        (0, 0, 10.),
        (1, 0, 20.),
        (2, 0, 30.),
        (0, 1, 40.),
        (0, 2, 50.),
        (1, 1, 60.),
    ] {
        sheet.set_value(CellAddress { row, col }, value).unwrap();
    }
    // Invalid formulas elsewhere in a vector must not be read by @.
    sheet
        .set_formula_with_cached_value(
            CellAddress { row: 2, col: 0 },
            "UNKNOWN_FUNCTION()",
            CellValue::Number(0.),
        )
        .unwrap();
    for (formula, at, expected) in [
        (
            "@A1:A3",
            CellAddress { row: 1, col: 25 },
            CellValue::Number(20.),
        ),
        (
            "@A1:C1",
            CellAddress { row: 9, col: 1 },
            CellValue::Number(40.),
        ),
        (
            "@A1:A3+2",
            CellAddress { row: 1, col: 25 },
            CellValue::Number(22.),
        ),
        (
            "@A1",
            CellAddress { row: 9, col: 25 },
            CellValue::Number(10.),
        ),
        (
            "@A1:A3",
            CellAddress { row: 9, col: 25 },
            CellValue::Error(CellError::Value),
        ),
        (
            "@A1:C1",
            CellAddress { row: 9, col: 25 },
            CellValue::Error(CellError::Value),
        ),
        (
            "@A1:B2",
            CellAddress { row: 1, col: 1 },
            CellValue::Error(CellError::Value),
        ),
        (
            "@(A1:A2,B1:B2)",
            CellAddress { row: 1, col: 25 },
            CellValue::Error(CellError::Value),
        ),
        (
            "@(A1:A2 A2:B2)",
            CellAddress { row: 9, col: 25 },
            CellValue::Number(20.),
        ),
        (
            "@(A1:A2 B1:B2)",
            CellAddress { row: 1, col: 25 },
            CellValue::Error(CellError::Null),
        ),
    ] {
        assert_eq!(
            match poirot::eval::run_formula(
                &workbook,
                0,
                at,
                formula,
                Default::default(),
                Default::default()
            ) {
                poirot::eval::EvaluationOutcome::Complete { value, .. } => value,
                outcome => panic!("evaluation aborted: {outcome:?}"),
            },
            expected,
            "{formula}"
        );
    }
    workbook
        .sheet_mut(0)
        .unwrap()
        .set_value(CellAddress { row: 1, col: 0 }, 25.)
        .unwrap();
    assert_eq!(
        match poirot::eval::run_formula(
            &workbook,
            0,
            CellAddress { row: 1, col: 25 },
            "@A1:A3",
            Default::default(),
            Default::default()
        ) {
            poirot::eval::EvaluationOutcome::Complete { value, .. } => value,
            outcome => panic!("evaluation aborted: {outcome:?}"),
        },
        CellValue::Number(25.)
    );
}

#[test]
fn explicit_selection_records_only_the_selected_cell_dependency() {
    use poirot::eval::{
        DependencyRead, DependencyReadSink, EvaluationBudgets, EvaluationInputs, EvaluationRun,
        EvaluationTarget, FormulaCompiler, PreparationPolicy, ReadEvent, WorkbookView,
    };
    #[derive(Default)]
    /// Records dependencies to verify intersection reads only its selected cell.
    struct Reads(Vec<DependencyRead>);
    impl DependencyReadSink for Reads {
        fn read(&mut self, event: ReadEvent) {
            self.0.push(event.read);
        }
    }
    let mut workbook = workbook();
    let selected = EvaluationTarget {
        sheet: 0,
        address: CellAddress { row: 1, col: 0 },
    };
    workbook
        .sheet_mut(0)
        .unwrap()
        .set_value(selected.address, "selected")
        .unwrap();
    let policy = PreparationPolicy::default();
    let mut compiler = FormulaCompiler::default();
    let plan = compiler.compile_workbook(&workbook, &policy);
    for formula in ["@A1:A3", "SINGLE(A1:A3)"] {
        let expression = compiler.compile_formula(formula, &policy);
        let mut reads = Reads::default();
        {
            let mut run = EvaluationRun::new(
                WorkbookView::new(&workbook, &plan, &policy).unwrap(),
                EvaluationInputs::default(),
                EvaluationBudgets::default(),
            )
            .unwrap()
            .with_dependency_sink(&mut reads);
            let outcome = run
                .evaluate_formula(
                    EvaluationTarget {
                        sheet: 0,
                        address: CellAddress { row: 1, col: 25 },
                    },
                    &expression,
                )
                .unwrap();
            assert_eq!(outcome, CellValue::from("selected"));
        }
        let cells: Vec<_> = reads
            .0
            .into_iter()
            .filter_map(|read| match read {
                DependencyRead::Cell(target) => Some(target),
                _ => None,
            })
            .collect();
        assert_eq!(cells, vec![selected]);
    }
}

#[test]
fn single_and_operator_share_modern_source_projection_under_documented_rules() {
    use poirot::eval::{
        EvaluationBudgets, EvaluationOutcome, RunConfiguration, run_formula_with_configuration,
    };
    let mut workbook = workbook();
    let sheet = workbook.sheet_mut(0).unwrap();
    for (address, value) in [("A1", 11.), ("A2", 23.), ("B1", 47.)] {
        sheet.set_value(address, value).unwrap();
    }
    sheet.set_formula("A3", "UNKNOWN_FUNCTION()").unwrap();
    let at = "Z2".parse().unwrap();
    {
        let config = RunConfiguration::default();
        for (source, expected) in [
            ("42", CellValue::Number(42.)),
            ("\"0042\"", CellValue::from("0042")),
            ("TRUE", CellValue::Boolean(true)),
            ("#N/A", CellValue::Error(CellError::NA)),
            ("{\"top\",2;3,4}", CellValue::from("top")),
            ("A1", CellValue::Number(11.)),
            ("A1:A3", CellValue::Number(23.)),
            ("A1:B2", CellValue::Error(CellError::Value)),
            ("(A1:A3,B8:B9)", CellValue::Number(23.)),
            ("(A1:A3,B1:B3)", CellValue::Error(CellError::Value)),
            ("SEQUENCE(3,2,7)", CellValue::Number(7.)),
            ("ROW(A4:A6)", CellValue::Number(4.)),
        ] {
            {}
            for formula in [
                format!("@({source})"),
                format!("SINGLE({source})"),
                format!("_xlfn.SINGLE({source})"),
            ] {
                assert!(
                    matches ! (run_formula_with_configuration (& workbook , 0 , at , & formula , & config , EvaluationBudgets :: default ()) , EvaluationOutcome :: Complete { value , .. } if value == expected),
                    "{formula}"
                );
            }
        }
        for formula in ["SINGLE()", "SINGLE(A1,INDIRECT(\"[missing.xlsx]S!A1\"))"] {
            assert!(
                matches!(
                    run_formula_with_configuration(
                        &workbook,
                        0,
                        at,
                        formula,
                        &config,
                        EvaluationBudgets::default()
                    ),
                    EvaluationOutcome::Complete {
                        value: CellValue::Error(CellError::Value),
                        ..
                    }
                ),
                "{formula}"
            );
        }
    }
}

#[test]
fn single_preserves_operator_scalar_publication_and_operational_failure_contracts() {
    use poirot::eval::{
        EvaluationError, EvaluationOutcome, RunConfiguration, run_formula_with_configuration,
    };
    let mut workbook = workbook();
    workbook
        .sheet_mut(0)
        .unwrap()
        .set_value("A1", "12")
        .unwrap();
    let at = "Z2".parse().unwrap();
    {
        let config = RunConfiguration::default();
        for source in ["A1", "{\"12\"}", "\"12\""] {
            for formula in [
                format!("SUM(@({source}))"),
                format!("SUM(SINGLE({source}))"),
            ] {
                assert!(
                    matches!(
                        run_formula_with_configuration(
                            &workbook,
                            0,
                            at,
                            &formula,
                            &config,
                            Default::default()
                        ),
                        EvaluationOutcome::Complete {
                            value: CellValue::Number(12.),
                            ..
                        }
                    ),
                    "{formula}"
                );
            }
        }
        for formula in [
            "IFERROR(SINGLE(INDIRECT(\"[missing.xlsx]S!A1\")),7)",
            "IFERROR(@INDIRECT(\"[missing.xlsx]S!A1\"),7)",
        ] {
            assert!(
                matches!(
                    run_formula_with_configuration(
                        &workbook,
                        0,
                        at,
                        formula,
                        &config,
                        Default::default()
                    ),
                    EvaluationOutcome::Aborted {
                        failure: EvaluationError::UnsupportedCapability { .. },
                        ..
                    }
                ),
                "{formula}"
            );
        }
    }
}

#[test]
fn imported_legacy_intersection_and_modern_controls() {
    use poirot::calculation::{ArrayResultPolicy, EvaluationContext, EvaluationPolicy};
    use std::io::{Cursor, Read, Write};

    // Independently authored formula and cached legacy result. Microsoft states
    // old formulas intersect ranges with the formula's row; the explicit @
    // operator exposes that selection, while removing it can spill. Ordinary
    // XLSX formula records do not select a Poirot policy; the caller chooses it:
    // https://support.microsoft.com/en-us/excel/implicit-intersection-operator
    for (formula, scalar) in [("A1:A3*2", true), ("A1:A3*2", false), ("@A1:A3*2", false)] {
        let mut source = workbook();
        let sheet = source.sheet_mut(0).unwrap();
        for (address, value) in [("A1", 3), ("A2", 5), ("A3", 7)] {
            sheet.set_value(address, value).unwrap();
        }
        sheet.set_formula("B2", formula).unwrap();
        let bytes = if !scalar && !formula.starts_with('@') {
            source.recalculate().unwrap();
            source.save_xlsx().to_buffer().unwrap()
        } else {
            // Insert a hand-authored ordinary SpreadsheetML formula record into
            // the package. The cached 10 follows the documented intersection.
            let seed = source.save_xlsx().to_buffer().unwrap();
            let mut input = zip::ZipArchive::new(Cursor::new(seed)).unwrap();
            let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
            for index in 0..input.len() {
                let mut entry = input.by_index(index).unwrap();
                let name = entry.name().unwrap().into_owned();
                let mut data = Vec::new();
                entry.read_to_end(&mut data).unwrap();
                if name == "xl/worksheets/sheet1.xml" {
                    data = format!(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>3</v></c></row><row r="2"><c r="A2"><v>5</v></c><c r="B2"><f>{formula}</f><v>10</v></c></row><row r="3"><c r="A3"><v>7</v></c></row></sheetData></worksheet>"#).into_bytes();
                }
                output
                    .start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                output.write_all(&data).unwrap();
            }
            output.finish().unwrap().into_inner()
        };
        let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut xml = String::new();
        zip.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        if !scalar && !formula.starts_with('@') {
            assert!(
                xml.contains(r#"<f t="array" ref="B2:B4">A1:A3*2</f>"#),
                "{xml}"
            );
            assert!(zip.by_name("xl/metadata.xml").is_ok());
        } else {
            assert!(xml.contains(&format!("<f>{formula}</f><v>10</v>")), "{xml}");
        }
        let mut imported = Workbook::from_bytes(&bytes).unwrap();
        assert_eq!(
            imported
                .sheet(0)
                .unwrap()
                .get("B2")
                .unwrap()
                .unwrap()
                .formula
                .as_deref(),
            Some(formula)
        );
        let policy = EvaluationPolicy {
            arrays: if scalar {
                ArrayResultPolicy::ScalarIntersection
            } else {
                ArrayResultPolicy::DynamicSpill
            },
            ..Default::default()
        };
        imported
            .recalculate_with_policy(EvaluationContext::default(), policy)
            .unwrap();
        let cell = imported.sheet(0).unwrap().get("B2").unwrap().unwrap();
        eprintln!("{formula}, scalar={scalar}: {:?}", cell.value);
        if scalar {
            assert_eq!(cell.value, CellValue::Number(10.));
            assert!(imported.sheet(0).unwrap().get("B3").unwrap().is_none());
        } else {
            assert_eq!(
                cell.value,
                if formula.starts_with('@') {
                    CellValue::Number(10.)
                } else {
                    CellValue::Number(6.)
                }
            );
            let sheet = imported.sheet(0).unwrap();
            if formula.starts_with('@') {
                assert!(sheet.get("B3").unwrap().is_none());
            } else {
                assert_eq!(
                    sheet.get("B3").unwrap().unwrap().value,
                    CellValue::Number(10.)
                );
                assert_eq!(
                    sheet.get("B4").unwrap().unwrap().value,
                    CellValue::Number(14.)
                );
            }
        }
    }
}
