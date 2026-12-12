//! Hand-derived cross tabs using Microsoft's PIVOTBY argument and totals contract.
//! https://support.microsoft.com/en-us/excel/functions/pivotby-function
//! The support page's first illustrated example shows the blank corner, column keys
//! and totals used to derive the layout expectations.
//! Data and arithmetic below are independently authored, not copied fixtures or algorithms.
use poirot::eval::overlay::{Evaluation, Overlay};
use poirot::eval::*;
use poirot::model::{CellError, CellValue, Workbook};

fn target(cell: &str) -> EvaluationTarget {
    EvaluationTarget {
        sheet: 0,
        address: cell.parse().unwrap(),
    }
}

fn result(book: &Workbook, formula: &str) -> CellValue {
    match run_formula_with_configuration(
        book,
        0,
        target("Z100").address,
        formula,
        &RunConfiguration::default(),
        EvaluationBudgets::default(),
    ) {
        EvaluationOutcome::Complete { value, .. } => value,
        other => panic!("{formula}: {other:?}"),
    }
}

fn formula(source: &str) -> CellValue {
    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    result(&book, source)
}

#[test]
fn two_axes_recompute_grand_totals_and_preserve_labels() {
    // Hand-calculated rows: (7,3,10) and (11,7,18); column totals: (18,10,28).
    let base = "PIVOTBY({2;1;1;2;1},{20;10;20;10;10},{7;2;3;11;5},SUM,0)";
    for (row, column, expected) in [
        (1, 2, 10.0),
        (1, 3, 20.0),
        (2, 1, 1.0),
        (2, 2, 7.0),
        (2, 3, 3.0),
        (2, 4, 10.0),
        (3, 2, 11.0),
        (3, 3, 7.0),
        (3, 4, 18.0),
        (4, 2, 18.0),
        (4, 3, 10.0),
        (4, 4, 28.0),
    ] {
        assert_eq!(
            formula(&format!("INDEX({base},{row},{column})")),
            expected.into()
        );
    }
    assert_eq!(
        formula(&format!("INDEX({base},1,4)")),
        CellValue::Text("Total".into())
    );
    assert_eq!(
        formula(&format!("INDEX({base},4,1)")),
        CellValue::Text("Total".into())
    );
    let average = base.replace("SUM", "AVERAGE");
    assert_eq!(
        formula(&format!("INDEX({average},2,4)")),
        (10.0 / 3.0).into()
    );
    assert_eq!(
        formula(&format!("INDEX({average},4,4)")),
        (28.0 / 5.0).into()
    );
}

#[test]
fn source_order_headers_filtering_and_both_axis_sorts() {
    for (call, expected) in [
        (
            r#"INDEX(PIVOTBY({2;1;1;2},{10;10;10;10},{"a";"b";"c";"d"},CONCAT,0),4,2)"#,
            CellValue::Text("abcd".into()),
        ),
        (
            r#"INDEX(PIVOTBY({2;1;1;2},{10;10;10;10},{"a";"b";"c";"d"},CONCAT,0,0),2,2)"#,
            CellValue::Text("bc".into()),
        ),
        (
            r#"INDEX(PIVOTBY({"Row";1;2},{"Column";10;10},{"Value";5;8},SUM,1,0),2,2)"#,
            5.0.into(),
        ),
        (
            r#"INDEX(PIVOTBY({"Row";1;2},{"Column";10;10},{"Value";5;8},SUM,,0),2,2)"#,
            5.0.into(),
        ),
        (
            "INDEX(PIVOTBY({1;2;3},{10;20;10},{#N/A;8;5},SUM,0,0,,0,,{FALSE;TRUE;TRUE}),2,3)",
            8.0.into(),
        ),
        (
            "INDEX(PIVOTBY({1;2},{10;20},{3;7},SUM,0,-1,-1,-1,-1),1,2)",
            CellValue::Text("Total".into()),
        ),
        (
            "INDEX(PIVOTBY({1;2},{10;20},{3;7},SUM,0,0,-2,0,-2),2,1)",
            2.0.into(),
        ),
        (
            "INDEX(PIVOTBY({1;2},{10;20},{3;7},SUM,0,0,-2,0,-2),1,2)",
            20.0.into(),
        ),
        ("IF(FALSE,PIVOTBY(1,2,3,MissingReducer),17)", 17.0.into()),
        (
            "INDEX(PIVOTBY({1;1},{10;10},{#N/A;7},SUM,0,0,,0),2,2)",
            CellValue::Error(CellError::NA),
        ),
        (
            "INDEX(PIVOTBY({1;1;1},{10;10;10},{2;#N/A;TRUE},COUNT,0,0,,0),2,2)",
            1.0.into(),
        ),
    ] {
        assert_eq!(formula(call), expected, "{call}");
    }
}

#[test]
fn missing_crossings_are_empty_and_not_empty_set_reductions() {
    // First-hand Microsoft-hosted SUM workbook report (not a universal callable contract):
    // https://learn.microsoft.com/en-au/answers/questions/4454907/pivotby-function-suggestion-option-to-show-empty-c
    // It reports empty cross-tab cells that cannot be filled from inside the reducer.
    assert_eq!(
        formula("LEN(INDEX(PIVOTBY({1;2},{10;20},{3;7},SUM,0,0,,0),2,3))"),
        0.0.into()
    );
    assert_eq!(
        formula("INDEX(PIVOTBY({1;2},{10;20},{0;7},SUM,0,0,,0),2,2)"),
        0.0.into()
    );
}

#[test]
fn multilevel_both_axes_subtotals_and_relative_sets() {
    let arguments = "{1,1;1,1;1,2;1,2;2,1;2,1},{10,1;10,2;10,1;20,1;10,1;20,1},{2;3;5;7;11;13}";
    // Depth 2 orders each axis as leaves (1,1), (1,2), subtotal 1,
    // leaf (2,1), subtotal 2, then the grand total.
    let sum = format!("PIVOTBY({arguments},SUM,0,2,,2)");
    assert_eq!(formula(&format!("INDEX({sum},5,3)")), 7.0.into());
    assert_eq!(formula(&format!("INDEX({sum},8,8)")), 41.0.into());
    // At row (1,1), column (10,1), the subset sums to 2. Denominators are
    // column 18, row 5, grand total 41, parent column 5 and parent row 7.
    for (relative, expected) in [
        (0, 2.0 / 18.0),
        (1, 2.0 / 5.0),
        (2, 2.0 / 41.0),
        (3, 2.0 / 5.0),
        (4, 2.0 / 7.0),
    ] {
        let call = format!("INDEX(PIVOTBY({arguments},PERCENTOF,0,0,,0,,,{relative}),3,3)");
        assert_eq!(formula(&call), expected.into(), "{call}");
        let callback = format!(
            "INDEX(PIVOTBY({arguments},LAMBDA(subset,totalset,SUM(subset)/SUM(totalset)),0,0,,0,,,{relative}),3,3)"
        );
        assert_eq!(formula(&callback), expected.into(), "{callback}");
    }
    for (call, error) in [
        (
            "INDEX(PIVOTBY({1;2},{10;10},{2;3},LAMBDA(x,y,y),0,0,,0),2,2)",
            CellError::Calc,
        ),
        (
            "INDEX(PIVOTBY(1,10,0,LAMBDA(x,y,SUM(x)/SUM(y)),0,0,,0),2,2)",
            CellError::Div0,
        ),
    ] {
        assert_eq!(formula(call), CellValue::Error(error));
    }
    let reverse = format!("PIVOTBY({arguments},SUM,0,-2,{{1,-2}},-2,{{1,-2}})");
    assert_eq!(formula(&format!("INDEX({reverse},3,3)")), 41.0.into());
}

#[test]
fn invalid_shapes_controls_and_arity_remain_spreadsheet_errors() {
    for call in [
        "PIVOTBY(1,2,3)",
        "PIVOTBY(1,2,3,SUM,4)",
        "PIVOTBY({1;2},1,{3;4},SUM,0)",
        "PIVOTBY({1;2},{1;2},{3;4;5},SUM,0)",
        "PIVOTBY(1,2,3,SUM,0,2)",
        "PIVOTBY(1,2,3,SUM,0,0,0)",
        "PIVOTBY(1,2,3,SUM,0,0,,2)",
        "PIVOTBY(1,2,3,SUM,0,0,,0,0)",
        "PIVOTBY({1;2},{1;2},{3;4},SUM,0,0,,0,,{TRUE,FALSE})",
        "PIVOTBY(1,2,3,SUM,0,0,,0,,,5)",
    ] {
        assert_eq!(formula(call), CellValue::Error(CellError::Value), "{call}");
    }
    assert_eq!(
        formula("PIVOTBY(1,2,3,SUM,0,0,,0,,FALSE)"),
        CellValue::Error(CellError::Calc)
    );
    assert_eq!(
        formula("INDEX(PIVOTBY(1,2,0,PERCENTOF,0,0,,0),2,2)"),
        CellValue::Error(CellError::Div0)
    );
}

#[test]
fn automatic_headers_allow_multilevel_groups_with_or_without_source_headers() {
    // Contextures' Excel-authored required-argument examples 02 and 04 show
    // group keys and grand totals without a separate field-name row.
    // https://contextures.com/excelpivotbyfunctionexamples.html
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    for (cell, value) in [
        ("A1", "Region"),
        ("B1", "Product"),
        ("C1", "Year"),
        ("D1", "Units"),
        ("A2", "East"),
        ("A3", "East"),
        ("B2", "Tea"),
        ("B3", "Coffee"),
    ] {
        sheet.set_value(cell, value).unwrap();
    }
    for (cell, value) in [("C2", 2025.0), ("C3", 2025.0), ("D2", 3.0), ("D3", 7.0)] {
        sheet.set_value(cell, value).unwrap();
    }

    for source in [
        "PIVOTBY(A1:B3,C1:C3,D1:D3,SUM)",
        "PIVOTBY(A2:B3,C2:C3,D2:D3,SUM)",
        "PIVOTBY(A1:B3,C1:C3,D1:D3,SUM,1)",
    ] {
        assert_eq!(result(&book, &format!("ROWS({source})")), 4.0.into());
        assert_eq!(result(&book, &format!("COLUMNS({source})")), 4.0.into());
        for (row, column, expected) in [
            (1, 1, CellValue::Text(String::new())),
            (1, 2, CellValue::Text(String::new())),
            (1, 3, 2025.0.into()),
            (2, 2, CellValue::Text("Coffee".into())),
            (2, 3, 7.0.into()),
            (3, 2, CellValue::Text("Tea".into())),
            (3, 3, 3.0.into()),
            (4, 1, CellValue::Text("Total".into())),
            (4, 4, 10.0.into()),
        ] {
            assert_eq!(
                result(&book, &format!("INDEX({source},{row},{column})")),
                expected,
                "{source}"
            );
        }
    }

    // Optional-argument example 01 shows empty labels beside subtotals and
    // uses “Grand Total” when the same axis includes subtotals.
    let by_units = "PIVOTBY(A1:B3,C1:C3,D1:D3,SUM,,,-3)";
    assert_eq!(result(&book, &format!("ROWS({by_units})")), 5.0.into());
    for (row, column, expected) in [
        (4, 1, CellValue::Text("East".into())),
        (4, 2, CellValue::Text(String::new())),
        (4, 4, 10.0.into()),
        (5, 1, CellValue::Text("Grand Total".into())),
    ] {
        assert_eq!(
            result(&book, &format!("INDEX({by_units},{row},{column})")),
            expected
        );
    }

    for source in [
        "PIVOTBY(C1:C3,A1:B3,D1:D3,SUM)",
        "PIVOTBY(C2:C3,A2:B3,D2:D3,SUM)",
    ] {
        assert_eq!(result(&book, &format!("ROWS({source})")), 4.0.into());
        assert_eq!(result(&book, &format!("COLUMNS({source})")), 4.0.into());
        assert_eq!(
            result(&book, &format!("INDEX({source},2,2)")),
            CellValue::Text("Coffee".into())
        );
        assert_eq!(result(&book, &format!("INDEX({source},3,3)")), 3.0.into());
        assert_eq!(result(&book, &format!("INDEX({source},4,4)")), 10.0.into());
    }
}

#[test]
fn direct_overlay_source_changes_and_spill_geometry() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    for (cell, value) in [
        ("A1", 1.0),
        ("A2", 1.0),
        ("A3", 2.0),
        ("B1", 10.0),
        ("B2", 20.0),
        ("B3", 10.0),
        ("C1", 2.0),
        ("C2", 8.0),
        ("C3", 6.0),
        ("D1", 1.0),
        ("D2", 1.0),
        ("D3", 1.0),
    ] {
        sheet.set_value(cell, value).unwrap();
    }
    sheet
        .set_formula("F1", "PIVOTBY(A1:A3,B1:B3,C1:C3,SUM,0,0,,0,,D1:D3)")
        .unwrap();
    let mut direct = Evaluation::with_workbook(&book)
        .build(Default::default())
        .unwrap();
    assert_eq!(direct.cell(target("G2")).unwrap(), 2.0.into());
    assert_eq!(direct.cell(target("H2")).unwrap(), 8.0.into());
    drop(direct);
    let mut overlay = Overlay::with_workbook(book).build().unwrap();
    let context = EvaluationContext::default();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("G3"))
            .unwrap(),
        6.0.into()
    );
    overlay.set_value(target("C1"), 3.0).unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("G2"))
            .unwrap(),
        3.0.into()
    );
    overlay.set_value(target("D2"), 0.0).unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("H2"))
            .unwrap(),
        CellValue::Blank
    );
    overlay.set_value(target("A3"), 1.0).unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("G2"))
            .unwrap(),
        9.0.into()
    );
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("G3"))
            .unwrap(),
        CellValue::Blank
    );
}

#[test]
fn budget_refusals_and_blocked_spills_preserve_operational_policy() {
    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    assert!(matches!(
        run_formula_with_configuration(
            &book,
            0,
            target("Z100").address,
            "IFERROR(SUM(PIVOTBY(SEQUENCE(100),SEQUENCE(100),SEQUENCE(100),SUM,0,0,,0)),99)",
            &RunConfiguration::default(),
            EvaluationBudgets {
                materialized_values: 1000,
                ..Default::default()
            }
        ),
        EvaluationOutcome::Aborted { .. }
    ));
    let sheet = book.sheet_mut(0).unwrap();
    sheet
        .set_formula("A1", "PIVOTBY({1;2},{10;20},{3;4},SUM,0,0,,0)")
        .unwrap();
    sheet.set_value("B2", 19.0).unwrap();
    let mut direct = Evaluation::with_workbook(&book)
        .build(Default::default())
        .unwrap();
    assert_eq!(
        direct.cell(target("A1")).unwrap(),
        CellValue::Error(CellError::Spill)
    );
}

#[test]
fn pivotby_invokes_unary_lambdas_on_nonempty_intersections_and_totals() {
    for (source, expected) in [
        (
            "INDEX(PIVOTBY({1;1;2},{10;10;20},{2;3;4},LAMBDA(x,SUM(x)*2),0,1,,1),2,2)",
            CellValue::Number(10.),
        ),
        (
            "INDEX(PIVOTBY({1;1;2},{10;10;20},{2;3;4},LAMBDA(x,SUM(x)*2),0,1,,1),2,3)",
            CellValue::Text("".into()),
        ),
        (
            "INDEX(PIVOTBY({1;1;2},{10;10;20},{2;3;4},LAMBDA(x,SUM(x)*2),0,1,,1),4,4)",
            CellValue::Number(18.),
        ),
        (
            "INDEX(PIVOTBY({1;1},{10;10},{2;3},LAMBDA(x,x),0,0,,0),2,2)",
            CellValue::Error(CellError::Calc),
        ),
        (
            "PIVOTBY(1,2,3,LAMBDA(x,y,z,x),0)",
            CellValue::Error(CellError::Value),
        ),
        (
            "PIVOTBY(1,2,3,UnknownReducer,0)",
            CellValue::Error(CellError::Name),
        ),
    ] {
        assert_eq!(formula(source), expected, "{source}");
    }
}

#[test]
fn pivotby_custom_callbacks_are_budgeted_on_included_groups() {
    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    let outcome = run_formula_with_configuration(
        &book,
        0,
        target("Z100").address,
        "PIVOTBY(1,2,3,LAMBDA(x,SUM(SEQUENCE(1000))),0,0,,0)",
        &RunConfiguration::default(),
        EvaluationBudgets {
            materialized_values: 20,
            ..Default::default()
        },
    );
    assert!(matches!(
        outcome,
        EvaluationOutcome::Aborted {
            failure: EvaluationError::Budget(_),
            ..
        }
    ));
}

#[test]
fn pivotby_checks_output_capacity_before_running_custom_sort_reducers() {
    use poirot::eval::functions::{extensions::*, registry::Arity};

    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    let mut registry = ExtensionRegistry::new();
    registry
        .register(
            ExtensionNamespace::UserDefined,
            "COUNT_CALL",
            "pivot-budget-test",
            ExtensionContract {
                arity: Arity {
                    minimum: 0,
                    maximum: 0,
                },
                evaluation: ExtensionEvaluationStrategy::Eager,
                capabilities: ExtensionCapabilities {
                    references: false,
                    arrays: false,
                    context: false,
                },
                cacheability: ExtensionCacheability::Volatile,
            },
            |_: &mut dyn ExtensionHost| Ok(ExtensionOutput::Scalar(1.0.into())),
        )
        .unwrap();
    // Twelve groups per axis plus one label row and column produce 169 cells.
    // A limit of 100 admits each input and grouping axis independently.
    let source = "PIVOTBY(SEQUENCE(12),SEQUENCE(12),SEQUENCE(12),LAMBDA(x,COUNT_CALL()),0,0,-2,0)";
    let run = |budgets| {
        run_formula_with_extensions(
            &book,
            0,
            target("Z100").address,
            source,
            ExtensionExecution {
                registry: &registry,
                context: Default::default(),
                budgets,
            },
        )
    };
    let failed = run(EvaluationBudgets {
        materialized_values: 100,
        ..Default::default()
    });
    assert!(matches!(
        failed.outcome,
        EvaluationOutcome::Aborted {
            failure: EvaluationError::Budget(_),
            ..
        }
    ));
    assert!(failed.trace.invocations.is_empty());
    let completed = run(Default::default());
    assert!(matches!(
        completed.outcome,
        EvaluationOutcome::Complete { .. }
    ));
    assert!(!completed.trace.invocations.is_empty());
}

#[test]
fn pivotby_callback_edits_respect_output_visibility() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    sheet.set_value("F1", 2.).unwrap();
    sheet.set_value("F2", 5.).unwrap();
    sheet
        .set_formula(
            "A1",
            "PIVOTBY({1;1;2},{10;20;20},{2;3;4},LAMBDA(x,IF(ROWS(x)>1,1/$F$2,SUM(x)*$F$1)),0,0,,0)",
        )
        .unwrap();
    let context = EvaluationContext::default();
    let mut overlay = Overlay::with_workbook(&book).build().unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("B2"))
            .unwrap(),
        CellValue::Number(4.)
    );
    overlay.set_value(target("F2"), 0.).unwrap();
    {
        let mut run = overlay.evaluation(&context).unwrap();
        assert_eq!(run.cell(target("B2")).unwrap(), CellValue::Number(4.));
        assert_eq!(run.usage().formula_executions, 0);
    }
    overlay.set_value(target("F1"), 3.).unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("B2"))
            .unwrap(),
        CellValue::Number(6.)
    );
}

#[test]
fn pivotby_sorts_custom_aggregates_and_updates_after_source_edits() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    for (address, value) in [("G1", 1.), ("G2", 2.), ("G3", 8.), ("G4", 4.)] {
        sheet.set_value(address, value).unwrap();
    }
    sheet.set_value("F1", 0.).unwrap();
    sheet
        .set_formula(
            "A1",
            "PIVOTBY({1;1;2;2},{10;20;10;20},G1:G4,LAMBDA(x,IF(AND(ROWS(x)=2,SUM(x)=3),SUM(x)+$F$1,SUM(x))),0,0,-2,0,2)",
        )
        .unwrap();
    let context = EvaluationContext::default();
    let mut overlay = Overlay::with_workbook(&book).build().unwrap();
    for (value, row, first_column) in [(0., 2., 20.), (10., 1., 20.)] {
        overlay.set_value(target("F1"), value).unwrap();
        let mut run = overlay.evaluation(&context).unwrap();
        assert_eq!(run.cell(target("A2")).unwrap(), CellValue::Number(row));
        assert_eq!(
            run.cell(target("B1")).unwrap(),
            CellValue::Number(first_column)
        );
    }
}

#[test]
fn multiple_value_fields_publish_side_by_side_in_each_column_group() {
    // Contextures' Excel-authored required-argument example 03 repeats the
    // column labels and leaves the rightmost total cells as empty text.
    // https://contextures.com/excelpivotbyfunctionexamples.html
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    for (cell, value) in [
        ("A1", "Region"),
        ("B1", "Year"),
        ("C1", "Units"),
        ("D1", "Revenue"),
        ("A2", "East"),
        ("A3", "West"),
    ] {
        sheet.set_value(cell, value).unwrap();
    }
    for (cell, value) in [
        ("B2", 2025.0),
        ("B3", 2025.0),
        ("C2", 3.0),
        ("D2", 30.0),
        ("C3", 7.0),
        ("D3", 140.0),
    ] {
        sheet.set_value(cell, value).unwrap();
    }
    let source = "PIVOTBY(A2:A3,B2:B3,C2:D3,SUM,0)";
    assert_eq!(result(&book, &format!("ROWS({source})")), 4.0.into());
    assert_eq!(result(&book, &format!("COLUMNS({source})")), 5.0.into());
    for (row, column, expected) in [
        (1, 2, 2025.0.into()),
        (1, 3, 2025.0.into()),
        (1, 4, CellValue::Text("Total".into())),
        (1, 5, CellValue::Text("Total".into())),
        (2, 2, 3.0.into()),
        (2, 3, 30.0.into()),
        (3, 2, 7.0.into()),
        (3, 3, 140.0.into()),
        (4, 2, 10.0.into()),
        (4, 3, 170.0.into()),
    ] {
        assert_eq!(
            result(&book, &format!("INDEX({source},{row},{column})")),
            expected
        );
    }
    assert_eq!(
        result(&book, &format!("LEN(INDEX({source},4,5))")),
        0.0.into()
    );
    assert_eq!(
        result(&book, "INDEX(PIVOTBY(A2:A3,B2:B3,C2:C3,SUM,0),4,3)"),
        10.0.into()
    );
}

#[test]
fn multiple_value_fields_sort_and_reduce_each_measure_independently() {
    let cases = [
        // Sort rows by revenue descending although East has more units.
        (
            "INDEX(PIVOTBY({1;2},{10;10},{7,30;3,140},SUM,0,0,-3),2,1)",
            2.0,
        ),
        // Sort columns by revenue descending although column 10 has more units.
        (
            "INDEX(PIVOTBY({1;1},{10;20},{7,30;3,140},SUM,0,0,,0,-3),1,2)",
            20.0,
        ),
        // Relative reductions use each measure's own total.
        (
            "INDEX(PIVOTBY({1;2},{10;10},{3,30;7,140},PERCENTOF,0,0,,0),2,3)",
            30.0 / 170.0,
        ),
        // A callback receives values from one source column at a time.
        (
            "INDEX(PIVOTBY({1;1},{10;10},{3,30;7,140},LAMBDA(xs,SUM(xs)*2),0,0,,0),2,3)",
            340.0,
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(formula(source), expected.into(), "{source}");
    }
    assert_eq!(
        formula("PIVOTBY(1,2,{3,4},SUM,0,0,4)"),
        CellValue::Error(CellError::Value)
    );
}

#[test]
fn multiple_value_fields_leave_column_subtotal_cells_empty() {
    // The EGTools comparison reports that native Excel leaves both column
    // subtotal and column grand-total cells empty with multiple measures.
    // https://manual.egtools.kr/en/functions/microsoft-365/PIVOTBY/
    let pivot = "PIVOTBY({1;1;1},{10,1;10,2;20,1},{2,20;3,30;7,70},SUM,0,1,,2)";
    assert_eq!(formula(&format!("COLUMNS({pivot})")), 13.0.into());
    for (column, expected) in [
        (2, 2.0.into()),
        (3, 20.0.into()),
        (4, 3.0.into()),
        (5, 30.0.into()),
        (6, CellValue::Text(String::new())),
        (7, CellValue::Text(String::new())),
        (8, 7.0.into()),
        (9, 70.0.into()),
        (12, CellValue::Text(String::new())),
        (13, CellValue::Text(String::new())),
    ] {
        assert_eq!(formula(&format!("INDEX({pivot},3,{column})")), expected);
    }
}

#[test]
fn multiple_value_fields_use_empty_text_in_the_header_corner() {
    let pivot = "PIVOTBY({1;2},{2025;2025},{3,30;7,140},SUM,0)";
    let corner = formula(&format!("INDEX({pivot},1,1)"));
    assert_eq!(corner, CellValue::Text(String::new()));
}

#[test]
fn multiple_value_fields_with_automatic_headers_and_aggregate_sorted_subtotals() {
    let pivot = r#"PIVOTBY({"Region","Product";"East","Tea";"East","Coffee"},{"Year";2025;2025},{"Units","Revenue";7,30;3,140},SUM,,,-4)"#;
    assert_eq!(formula(&format!("ROWS({pivot})")), 5.0.into());
    assert_eq!(formula(&format!("COLUMNS({pivot})")), 6.0.into());
    // Automatic headers remove the source field names. Sorting by the second
    // measure puts Coffee first despite its lower units and includes an East subtotal.
    for (row, column, expected) in [
        (1, 1, CellValue::Text(String::new())),
        (1, 3, 2025.0.into()),
        (1, 4, 2025.0.into()),
        (2, 2, CellValue::Text("Coffee".into())),
        (2, 3, 3.0.into()),
        (2, 4, 140.0.into()),
        (3, 2, CellValue::Text("Tea".into())),
        (4, 1, CellValue::Text("East".into())),
        (4, 2, CellValue::Text(String::new())),
        (4, 3, 10.0.into()),
        (4, 4, 170.0.into()),
        (5, 1, CellValue::Text("Grand Total".into())),
        (5, 6, CellValue::Text(String::new())),
    ] {
        assert_eq!(formula(&format!("INDEX({pivot},{row},{column})")), expected);
    }
}

#[test]
fn explicit_field_headers_publish_input_or_generated_names() {
    // Microsoft defines the modes; this independent report describes the layout:
    // https://support.microsoft.com/en-us/excel/functions/pivotby-function
    // https://github.com/storytold/gridcraft/issues/1456
    let input =
        r#"PIVOTBY({"Region";"East";"West"},{"Year";2025;2026},{"Revenue";5;8},SUM,3,0,,0)"#;
    let generated = r#"PIVOTBY({"East";"West"},{2025;2026},{5;8},SUM,2,0,,0)"#;
    for (source, labels) in [
        (input, ["Year", "Region", "Revenue"]),
        (generated, ["Column Field 1", "Row Field 1", "Value 1"]),
    ] {
        for (row, col, text) in [
            (1, 2, labels[0]),
            (3, 1, labels[1]),
            (3, 2, labels[2]),
            (3, 3, labels[2]),
            (4, 1, "East"),
            (5, 1, "West"),
        ] {
            assert_eq!(
                formula(&format!("INDEX({source},{row},{col})")),
                CellValue::Text(text.into()),
                "{source} ({row},{col})"
            );
        }
        for (row, col, value) in [(2, 2, 2025.), (2, 3, 2026.), (4, 2, 5.), (5, 3, 8.)] {
            assert_eq!(
                formula(&format!("INDEX({source},{row},{col})")),
                value.into()
            );
        }
        assert_eq!(formula(&format!("ROWS({source})")), 5.0.into());
        assert_eq!(formula(&format!("COLUMNS({source})")), 3.0.into());
    }
    let source = r#"PIVOTBY({"R";"a"},{"First","Second";"x","y"},{"V";3},SUM,3,0,,0)"#;
    assert_eq!(
        formula(&format!("INDEX({source},1,2)")),
        CellValue::Text("First, Second".into())
    );
    assert_eq!(formula(&format!("ROWS({source})")), 5.0.into());
}

#[test]
fn reducer_vectors_follow_orientation_for_intersections_and_totals() {
    // Microsoft documents orientation; independently reported Excel 365 output
    // shows reducer labels, empty intersections and totals in these positions.
    // https://support.microsoft.com/en-us/excel/functions/pivotby-function
    // https://github.com/storytold/gridcraft/issues/1456
    for (vector, checks, rows, cols) in [
        (
            "HSTACK(SUM,AVERAGE)",
            vec![
                (3, 2, 10.),
                (3, 3, 5.),
                (3, 6, 10.),
                (3, 7, 5.),
                (4, 4, 11.),
                (4, 5, 11.),
                (5, 6, 21.),
                (5, 7, 7.),
            ],
            5.,
            7.,
        ),
        (
            "VSTACK(SUM,AVERAGE)",
            vec![
                (2, 3, 10.),
                (3, 3, 5.),
                (2, 5, 10.),
                (3, 5, 5.),
                (4, 4, 11.),
                (5, 4, 11.),
                (6, 5, 21.),
                (7, 5, 7.),
            ],
            7.,
            5.,
        ),
    ] {
        let call = format!(
            r#"PIVOTBY({{"East";"East";"West"}},{{2025;2025;2026}},{{3;7;11}},{vector},0,1,,1)"#
        );
        assert_eq!(formula(&format!("ROWS({call})")), rows.into());
        assert_eq!(formula(&format!("COLUMNS({call})")), cols.into());
        for (row, col, expected) in checks {
            assert_eq!(
                formula(&format!("INDEX({call},{row},{col})")),
                expected.into(),
                "{call} ({row},{col})"
            );
        }
        let (r, c) = if vector.starts_with("HSTACK") {
            (3, 4)
        } else {
            (2, 4)
        };
        assert_eq!(formula(&format!("LEN(INDEX({call},{r},{c}))")), 0.0.into());
    }
    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    assert!(matches!(
        run_formula_with_configuration(
            &book,
            0,
            target("Z100").address,
            "PIVOTBY(1,2,{3,4},HSTACK(SUM,AVERAGE),0,0,,0)",
            &RunConfiguration::default(),
            EvaluationBudgets::default()
        ),
        EvaluationOutcome::Aborted {
            failure: EvaluationError::UnsupportedCapability { .. },
            ..
        }
    ));
}

#[test]
fn reducer_vector_output_obeys_materialization_budget() {
    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    assert!(matches!(
        run_formula_with_configuration(
            &book,
            0,
            target("Z100").address,
            "IFERROR(SUM(PIVOTBY(SEQUENCE(100),SEQUENCE(100),SEQUENCE(100),HSTACK(SUM,AVERAGE),0,0,,0)),99)",
            &RunConfiguration::default(),
            EvaluationBudgets {
                materialized_values: 1000,
                ..Default::default()
            }
        ),
        EvaluationOutcome::Aborted { .. }
    ));
}
