//! Public modern defaults and the shared boundaries repaired by the regression audit.
use poirot::eval::overlay::Overlay;
use poirot::eval::*;
use poirot::eval::{EvaluationContext, EvaluationPolicy};
use poirot::model::{CellValue, ExcelText, Workbook};

fn target(address: &str) -> EvaluationTarget {
    EvaluationTarget {
        sheet: 0,
        address: address.parse().unwrap(),
    }
}
fn book() -> Workbook {
    let mut book = Workbook::new();
    book.add_sheet("S").unwrap();
    book
}
#[test]
fn defaults_are_consistent_and_serialized_policy_ordinals_are_preserved() {
    let configuration = RunConfiguration::default();
    let overlay = EvaluationPolicy::default();

    assert_eq!(
        configuration.array_result_policy(),
        ArrayResultPolicy::DynamicSpill
    );

    assert_eq!(configuration.array_result_policy(), overlay.arrays);

    assert_eq!(
        postcard::to_allocvec(&ArrayResultPolicy::ScalarIntersection).unwrap(),
        [0]
    );
    assert_eq!(
        postcard::to_allocvec(&ArrayResultPolicy::DynamicSpill).unwrap(),
        [1]
    );
}

#[test]
fn logical_units_preserve_unpaired_surrogates_across_snapshots() {
    let mut book = book();
    book.sheet_mut(0)
        .unwrap()
        .set_value(
            target("A1").address,
            CellValue::TextUtf16(ExcelText::from_units(vec![0xd800, 0xd83d, 0xde00, 0xdc00])),
        )
        .unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula(target("B1").address, "LEFT(A1,2)")
        .unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula(target("B2").address, "LEN(A1)")
        .unwrap();
    let context = EvaluationContext::default();
    let mut overlay = Overlay::with_workbook(&book).build().unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("B1"))
            .unwrap()
            .text_ref()
            .unwrap()
            .units()
            .collect::<Vec<_>>(),
        vec![0xd800, 0xd83d, 0xde00]
    );
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("B2"))
            .unwrap(),
        CellValue::Number(3.)
    );
    let bytes = postcard::to_allocvec(&overlay.snapshot()).unwrap();
    let (book, state) = Overlay::from_snapshot(postcard::from_bytes(&bytes).unwrap()).unwrap();
    let mut overlay = state.attach(&book).unwrap();
    let policy = overlay.policy().clone();

    overlay.set_policy(policy).unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("B2"))
            .unwrap(),
        CellValue::Number(3.)
    );
    overlay.set_value(target("A1"), "😀").unwrap();
    assert_eq!(
        overlay
            .evaluation(&context)
            .unwrap()
            .cell(target("B2"))
            .unwrap(),
        CellValue::Number(1.)
    );
}

#[test]
fn default_recalculation_atomically_publishes_and_replaces_spill_children() {
    let mut book = book();
    book.sheet_mut(0)
        .unwrap()
        .set_formula(target("A1").address, "{1,2;3,4}")
        .unwrap();
    assert!(matches!(
        run_recalculation(&mut book, Default::default(), Default::default()),
        EvaluationOutcome::Complete { value: 1, .. }
    ));
    assert_eq!(
        book.sheet(0)
            .unwrap()
            .get(target("B2").address)
            .unwrap()
            .unwrap()
            .value,
        CellValue::Number(4.)
    );
    assert_eq!(
        book.sheet(0).unwrap().spill_owner(target("B2").address),
        Some(target("A1").address)
    );
    let bytes = postcard::to_allocvec(&poirot::model::snapshot::Snapshot::capture(&book)).unwrap();
    let snapshot: poirot::model::snapshot::Snapshot<'_> = postcard::from_bytes(&bytes).unwrap();
    let mut book = snapshot.restore().unwrap();
    let before = postcard::to_allocvec(&poirot::model::snapshot::Snapshot::capture(&book)).unwrap();
    assert!(matches!(
        run_recalculation_with_receipts(
            &mut book,
            &RunConfiguration::default(),
            EvaluationBudgets {
                run_work: 1,
                ..Default::default()
            }
        ),
        EvaluationOutcome::Aborted { .. }
    ));
    assert_eq!(
        postcard::to_allocvec(&poirot::model::snapshot::Snapshot::capture(&book)).unwrap(),
        before
    );
    book.sheet_mut(0)
        .unwrap()
        .set_formula(target("A1").address, "{9}")
        .unwrap();
    assert!(matches!(
        run_recalculation_with_receipts(
            &mut book,
            &RunConfiguration::default(),
            Default::default()
        ),
        EvaluationOutcome::Complete { .. }
    ));
    assert!(
        book.sheet(0)
            .unwrap()
            .get(target("B2").address)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        book.sheet(0)
            .unwrap()
            .get(target("A1").address)
            .unwrap()
            .unwrap()
            .value,
        CellValue::Number(9.)
    );
}
