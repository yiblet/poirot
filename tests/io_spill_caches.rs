use poirot::model::{
    ArrayFormulaKind, Cell, CellAddress, CellError, CellStyle, CellValue, Workbook,
};
use poirot_io::{read_workbook_bytes, write_xlsx_to_buffer};
use std::io::{Cursor, Read};
fn at(s: &str) -> CellAddress {
    s.parse().unwrap()
}
#[test]
fn dynamic_metadata_typed_children_and_blank_source_style_roundtrip() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    sheet
        .set_formula_with_cached_value(at("A1"), "{1,2,3}", CellValue::Number(1.))
        .unwrap();
    sheet
        .set(
            at("B1"),
            Cell {
                style: CellStyle {
                    number_format: Some("0.00".into()),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    sheet
        .set_spill_cached_value(at("B1"), at("A1"), "{1,2,3}", CellValue::Number(2.))
        .unwrap();
    sheet
        .set_spill_cached_value(at("C1"), at("A1"), "{1,2,3}", CellValue::Number(3.))
        .unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"<f t="array" ref="A1:C1">"#), "{xml}");
    assert!(xml.contains(r#"cm="1""#), "{xml}");
    let mut metadata = String::new();
    zip.by_name("xl/metadata.xml")
        .unwrap()
        .read_to_string(&mut metadata)
        .unwrap();
    assert!(metadata.contains("dynamicArrayProperties"));
    let reopened = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(
        sheet.array_formula_kind(at("A1")),
        Some(ArrayFormulaKind::Dynamic)
    );
    assert_eq!(sheet.spill_owner(at("B1")), Some(at("A1")));
    assert_eq!(
        sheet.get(at("C1")).unwrap().unwrap().value,
        CellValue::Number(3.)
    );
    assert!(sheet.source_cell(at("C1")).is_none());
    let source = sheet.source_cell(at("B1")).unwrap();
    assert_eq!(source.value, CellValue::Blank);
    assert_eq!(source.style.number_format.as_deref(), Some("0.00"));
}
#[test]
fn clearing_a_reopened_spill_keeps_general_over_a_formatted_workbook_default() {
    let mut book = Workbook::new();
    book.style_context = book.style_context.with_default_style(CellStyle {
        number_format: Some("0.000".into()),
        ..CellStyle::default()
    });
    let sheet = book.add_sheet("S").unwrap();
    let anchor = at("A1");
    let child = at("A2");
    let formula = "{1;2}";
    sheet
        .set_formula_with_cached_value(anchor, formula, 1.0.into())
        .unwrap();
    sheet.set_spill_extent(anchor, child, formula).unwrap();
    sheet.set(child, Cell::default()).unwrap();
    sheet
        .set_spill_cached_value(child, anchor, formula, 2.0.into())
        .unwrap();

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(
        reopened
            .style_context
            .default_style()
            .number_format
            .as_deref(),
        Some("0.000")
    );
    let sheet = reopened.sheet_mut(0).unwrap();
    assert_eq!(sheet.spill_owner(child), Some(anchor));
    assert_eq!(
        sheet.get(child).unwrap().unwrap().style,
        CellStyle::default()
    );
    sheet.clear_spill_cache(anchor);
    assert_eq!(sheet.get(child).unwrap(), Some(&Cell::default()));
}

#[test]
fn modern_error_values_and_formula_caches_survive_import() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    sheet
        .set_value(at("A1"), CellValue::Error(CellError::Spill))
        .unwrap();
    sheet
        .set_formula_with_cached_value(at("B1"), "1+2", CellValue::Error(CellError::Calc))
        .unwrap();
    let reopened =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&book).unwrap())
            .unwrap();
    assert_eq!(
        reopened
            .sheet(0)
            .unwrap()
            .get(at("A1"))
            .unwrap()
            .unwrap()
            .value,
        CellValue::Error(CellError::Spill)
    );
    assert_eq!(
        reopened
            .sheet(0)
            .unwrap()
            .get(at("B1"))
            .unwrap()
            .unwrap()
            .value,
        CellValue::Error(CellError::Calc)
    );
}
#[test]
fn export_refuses_authored_holes_and_overlapping_or_nested_spill_owners() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    sheet
        .set_formula_with_cached_value(at("A1"), "{1,2,3,4}", CellValue::Number(1.))
        .unwrap();
    sheet.set_value(at("C1"), 99.).unwrap();
    sheet
        .set_spill_cached_value(at("B1"), at("A1"), "{1,2,3,4}", CellValue::Number(2.))
        .unwrap();
    sheet
        .set_spill_cached_value(at("D1"), at("A1"), "{1,2,3,4}", CellValue::Number(4.))
        .unwrap();
    assert!(write_xlsx_to_buffer(&book).is_err());
    let sheet = book.sheet_mut(0).unwrap();
    sheet.remove(at("C1")).unwrap();
    // Styled blanks in a sparse cache rectangle are not authored blockers.
    sheet
        .set(
            at("C1"),
            Cell {
                style: CellStyle {
                    number_format: Some("0.00".into()),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    assert!(write_xlsx_to_buffer(&book).is_ok());
    let sheet = book.sheet_mut(0).unwrap();
    sheet
        .set_formula_with_cached_value(at("C1"), "{9;10}", CellValue::Number(9.))
        .unwrap();
    sheet
        .set_spill_cached_value(at("C2"), at("C1"), "{9;10}", CellValue::Number(10.))
        .unwrap();
    assert!(write_xlsx_to_buffer(&book).is_err());
}

#[test]
fn cross_sheet_references_follow_resized_spill_through_xlsx() {
    // Microsoft documents SEQUENCE's default start and step as 1, and a direct
    // reference to an empty cell as displaying 0:
    // https://support.microsoft.com/en-us/excel/functions/sequence-function
    // https://support.microsoft.com/en-us/excel/data-types-dot-functions
    let mut book = Workbook::new();
    let data = book.add_sheet("Data").unwrap();
    data.set_value("A1", 3).unwrap();
    data.set_formula("B1", "SEQUENCE(A1)").unwrap();
    let summary = book.add_sheet("Summary").unwrap();
    summary.set_formula("A1", "Data!B3").unwrap();
    summary.set_formula("A2", "SUM(Data!B1#)").unwrap();
    book.recalculate().unwrap();

    let value = |book: &Workbook, sheet: usize, address: &str| {
        book.sheet(sheet)
            .unwrap()
            .get(at(address))
            .unwrap()
            .unwrap()
            .value
            .clone()
    };
    assert_eq!(value(&book, 0, "B3"), CellValue::Number(3.));
    assert_eq!(value(&book, 1, "A1"), CellValue::Number(3.));
    assert_eq!(value(&book, 1, "A2"), CellValue::Number(6.));

    book.sheet_mut(0).unwrap().set_value("A1", 2).unwrap();
    book.recalculate().unwrap();
    assert!(book.sheet(0).unwrap().get(at("B3")).unwrap().is_none());
    assert_eq!(value(&book, 0, "B2"), CellValue::Number(2.));
    assert_eq!(value(&book, 1, "A1"), CellValue::Number(0.));
    assert_eq!(value(&book, 1, "A2"), CellValue::Number(3.));

    let bytes = book.save_xlsx().to_buffer().unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"<f t="array" ref="B1:B2">"#), "{xml}");
    assert!(!xml.contains(r#"r="B3""#), "{xml}");
    drop(zip);

    let mut reopened = Workbook::from_bytes(&bytes).unwrap();
    assert!(reopened.sheet(0).unwrap().get(at("B3")).unwrap().is_none());
    assert_eq!(value(&reopened, 0, "B2"), CellValue::Number(2.));
    assert_eq!(value(&reopened, 1, "A1"), CellValue::Number(0.));
    assert_eq!(value(&reopened, 1, "A2"), CellValue::Number(3.));
    reopened.recalculate().unwrap();
    assert!(reopened.sheet(0).unwrap().get(at("B3")).unwrap().is_none());
    assert_eq!(value(&reopened, 0, "B2"), CellValue::Number(2.));
    assert_eq!(value(&reopened, 1, "A1"), CellValue::Number(0.));
    assert_eq!(value(&reopened, 1, "A2"), CellValue::Number(3.));
    let resaved = reopened.save_xlsx().to_buffer().unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&resaved)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"<f t="array" ref="B1:B2">"#), "{xml}");
    assert!(!xml.contains(r#"r="B3""#), "{xml}");
}
