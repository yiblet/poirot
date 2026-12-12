//! Sheet rename and clone accounting for worksheet-rule formulas.
use poirot::model::{
    ConditionalFormat, ConditionalRule, DataValidation, ValidationKind, Workbook, WorksheetRange,
    WorksheetRules, clone_footprint::CloneFootprint,
};

fn validation(formula1: Option<&str>, formula2: Option<&str>) -> DataValidation {
    DataValidation {
        ranges: vec![WorksheetRange {
            first: "A1".parse().unwrap(),
            last: "A2".parse().unwrap(),
        }],
        kind: Some(ValidationKind::List),
        operator: None,
        error_style: None,
        allow_blank: None,
        show_drop_down: None,
        show_input_message: None,
        show_error_message: None,
        prompt_title: Some("title".into()),
        prompt: Some("help".into()),
        error_title: Some("bad".into()),
        error: Some("stop".into()),
        formula1: formula1.map(str::to_owned),
        formula2: formula2.map(str::to_owned),
    }
}

#[test]
fn rename_rewrites_rules_and_keeps_opaque_list_literals() {
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    let sheet = book.add_sheet("Rules").unwrap();
    sheet
        .set_rules(WorksheetRules {
            validations: vec![
                validation(Some("=Data!$A$1:$A$4"), Some("Data!B1")),
                validation(Some("One,Two,Three"), None),
                validation(Some("\"Data!A1,Other\""), None),
                validation(Some("OtherData!A1,Other!B2"), None),
            ],
            conditional_formats: vec![ConditionalFormat {
                ranges: vec![WorksheetRange {
                    first: "C1".parse().unwrap(),
                    last: "C3".parse().unwrap(),
                }],
                rules: vec![ConditionalRule {
                    formula: "=Data!A1>0".into(),
                    priority: 1,
                    stop_if_true: None,
                    fill: None,
                }],
            }],
        })
        .unwrap();
    let outcome = book.rename_sheet(0, "O'Brien Data").apply().unwrap();
    assert_eq!(outcome.changed_sources.len(), 3);
    let rules = book.sheet(1).unwrap().rules().unwrap();
    assert_eq!(
        rules.validations[0].formula1.as_deref(),
        Some("='O''Brien Data'!$A$1:'O''Brien Data'!$A$4")
    );
    assert_eq!(
        rules.validations[0].formula2.as_deref(),
        Some("'O''Brien Data'!B1")
    );
    assert_eq!(
        rules.conditional_formats[0].rules[0].formula,
        "='O''Brien Data'!A1>0"
    );
    assert_eq!(
        rules.validations[1].formula1.as_deref(),
        Some("One,Two,Three")
    );
    assert_eq!(
        rules.validations[2].formula1.as_deref(),
        Some("\"Data!A1,Other\"")
    );
    assert_eq!(
        rules.validations[3].formula1.as_deref(),
        Some("OtherData!A1,Other!B2")
    );
}

#[test]
fn malformed_affected_rule_aborts_atomically() {
    for formula in ["Data!A1+", "Data ! A1+"] {
        let mut book = Workbook::new();
        book.add_sheet("Data").unwrap();
        book.add_sheet("Rules")
            .unwrap()
            .set_rules(WorksheetRules {
                validations: vec![validation(Some(formula), None)],
                conditional_formats: vec![],
            })
            .unwrap();
        let before = book.clone();
        assert!(book.rename_sheet(0, "New").apply().is_err());
        assert_eq!(book, before);
    }
}

#[test]
fn clone_footprint_counts_all_validation_and_conditional_formula_text() {
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    let before = CloneFootprint::measure(&book).unwrap();
    let v = validation(Some("Data!A1"), Some("Data!A2"));
    let rule = ConditionalRule {
        formula: "Data!A1>0".into(),
        priority: 1,
        stop_if_true: None,
        fill: None,
    };
    let expected = [
        "title",
        "help",
        "bad",
        "stop",
        "Data!A1",
        "Data!A2",
        "Data!A1>0",
    ]
    .into_iter()
    .map(str::len)
    .sum::<usize>();
    book.sheet_mut(0)
        .unwrap()
        .set_rules(WorksheetRules {
            validations: vec![v],
            conditional_formats: vec![ConditionalFormat {
                ranges: vec![WorksheetRange {
                    first: "C1".parse().unwrap(),
                    last: "C1".parse().unwrap(),
                }],
                rules: vec![rule],
            }],
        })
        .unwrap();
    assert_eq!(
        CloneFootprint::measure(&book).unwrap().text_bytes,
        before.text_bytes + expected
    );
}

#[test]
fn renamed_validation_survives_xlsx_save_and_reopen() {
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    book.add_sheet("Rules")
        .unwrap()
        .set_rules(WorksheetRules {
            validations: vec![validation(Some("Data!$A$1:$A$4"), None)],
            conditional_formats: vec![],
        })
        .unwrap();
    book.rename_sheet(0, "O'Brien Data").apply().unwrap();
    let bytes = book.save_xlsx().to_buffer().unwrap();
    let reopened = Workbook::from_bytes(&bytes).unwrap();
    let rules = reopened.sheet(1).unwrap().rules().unwrap();
    assert_eq!(
        rules.validations[0].formula1.as_deref(),
        Some("'O''Brien Data'!$A$1:'O''Brien Data'!$A$4")
    );
}
