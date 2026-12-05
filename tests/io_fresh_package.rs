//! Locally authored SpreadsheetML fixtures: ECMA-376 CT_Cell, CT_Row, CT_Xf,
//! shared formula linkage, OPC parts, and XML namespace semantics.
use poirot::model::{CellAddress, CellValue, Workbook};
use poirot_io::{read_workbook_bytes, write_xlsx_to_buffer};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};
fn at(s: &str) -> CellAddress {
    s.parse().unwrap()
}
fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            (name, bytes)
        })
        .collect()
}
fn pack(parts: BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
fn fixture(sheet: &str) -> Vec<u8> {
    let mut model = Workbook::new();
    model
        .add_sheet("Data")
        .unwrap()
        .set_value(at("A1"), 1.)
        .unwrap();
    let mut package = parts(&write_xlsx_to_buffer(&model).unwrap());
    package.insert("xl/worksheets/sheet1.xml".into(), sheet.as_bytes().to_vec());
    // Opaque feature payloads exercise fresh-save omission independently of parser support.
    for (name, data) in [
        (
            "xl/charts/chart1.xml",
            "<chartSpace xmlns=\"urn:chart\"><opaque/></chartSpace>",
        ),
        (
            "xl/drawings/drawing1.xml",
            "<drawing xmlns=\"urn:drawing\"/>",
        ),
        ("xl/vbaProject.bin", "macro payload"),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"drawing\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing\" Target=\"../drawings/drawing1.xml\"/></Relationships>",
        ),
    ] {
        package.insert(name.into(), data.as_bytes().to_vec());
    }
    pack(package)
}
const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x="urn:unknown"><dimension ref="A1:C2"/><sheetData><row r="1" ht="31" customHeight="1" x:flag="row"><c r="A1" x:flag="cell"><v>1</v><extLst><x:extra/></extLst></c><c r="B1" t="inlineStr"><is><r><rPr><b/></rPr><t>Rich</t></r><r><t> text</t></r></is></c><c r="C1"><f>1+2</f><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData><drawing xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="drawing"/><extLst><x:preserve/></extLst></worksheet>"#;

#[test]
fn declared_spill_without_stored_children_retains_extent_and_dynamic_metadata() {
    let mut model = Workbook::new();
    let sheet = model.add_sheet("Data").unwrap();
    let formula = "SEQUENCE(3,1,7)";
    sheet
        .set_formula_with_cached_value(at("A1"), formula, 7.0.into())
        .unwrap();
    sheet.set_spill_extent(at("A1"), at("A3"), formula).unwrap();

    let bytes = write_xlsx_to_buffer(&model).unwrap();
    let package = parts(&bytes);
    let xml = std::str::from_utf8(&package["xl/worksheets/sheet1.xml"]).unwrap();
    assert!(xml.contains("ref=\"A1:A3\""));
    assert!(xml.contains("cm=\"1\""));
    assert!(package.contains_key("xl/metadata.xml"));

    let restored = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    let sheet = restored.sheet(0).unwrap();
    assert_eq!(sheet.spill_extent(at("A1")), Some(at("A3")));
    assert_eq!(sheet.cells().len(), 1);
    assert_eq!(
        sheet.get(at("A1")).unwrap().unwrap().value,
        CellValue::Number(7.0)
    );
}

#[test]
fn fresh_save_preserves_calculation_data_and_omits_opaque_features() {
    let bytes = fixture(SHEET);
    let mut book = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_value(at("A1"), 10.).unwrap();
    sheet.set_value(at("D3"), true).unwrap();
    sheet.remove(at("A2")).unwrap();
    sheet.get_mut(at("C1")).unwrap().unwrap().value = CellValue::Number(33.);
    sheet
        .get_mut(at("C1"))
        .unwrap()
        .unwrap()
        .style
        .number_format = Some("0.000".into());
    let output = write_xlsx_to_buffer(&book).unwrap();
    let package = parts(&output);
    for path in [
        "xl/charts/chart1.xml",
        "xl/drawings/drawing1.xml",
        "xl/vbaProject.bin",
    ] {
        assert!(!package.contains_key(path));
    }
    let reopened = read_workbook_bytes::<poirot::model::Workbook>(&output).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(
        sheet.get(at("A1")).unwrap().unwrap().value,
        CellValue::Number(10.)
    );
    assert_eq!(
        sheet.get(at("B1")).unwrap().unwrap().value,
        CellValue::Text("Rich text".into())
    );
    let formula = sheet.get(at("C1")).unwrap();
    assert_eq!(formula.unwrap().formula.as_deref(), Some("1+2"));
    assert_eq!(formula.unwrap().value, CellValue::Number(33.));
    assert_eq!(
        formula.unwrap().style.number_format.as_deref(),
        Some("0.000")
    );
    assert_eq!(
        sheet.get(at("D3")).unwrap().unwrap().value,
        CellValue::Boolean(true)
    );
    assert!(sheet.get(at("A2")).unwrap().is_none());
}

#[test]
fn imported_workbooks_allow_structural_edits_and_snapshot_roundtrip() {
    let mut book = read_workbook_bytes::<poirot::model::Workbook>(&fixture(SHEET)).unwrap();
    book.add_sheet("New")
        .unwrap()
        .set_value(at("A1"), 42.)
        .unwrap();
    book.date_system = poirot::model::DateSystem::Excel1904;
    let restored = poirot::model::snapshot::Snapshot::capture(&book)
        .into_owned()
        .restore()
        .unwrap();
    assert_eq!(book, restored);
    let reopened =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&restored).unwrap())
            .unwrap();
    assert_eq!(reopened.date_system, poirot::model::DateSystem::Excel1904);
    assert_eq!(reopened.sheets().len(), 2);
    assert_eq!(
        reopened
            .sheet(1)
            .unwrap()
            .get(at("A1"))
            .unwrap()
            .unwrap()
            .value,
        CellValue::Number(42.)
    );
}

#[test]
fn styled_only_blank_retains_presence_and_raw_format() {
    let mut source = Workbook::new();
    let sheet = source.add_sheet("Data").unwrap();
    let mut blank = poirot::model::Cell::default();
    blank.style.number_format = Some("0.000".into());
    sheet.set(at("B4"), blank).unwrap();
    let bytes = write_xlsx_to_buffer(&source).unwrap();
    let imported = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    let blank = imported.sheet(0).unwrap().get(at("B4")).unwrap().unwrap();
    assert_eq!(blank.value, CellValue::Blank);
    assert_eq!(blank.style.number_format.as_deref(), Some("0.000"));
    let reopened =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&imported).unwrap())
            .unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().get(at("B4")).unwrap(),
        Some(blank)
    );
}

#[test]
fn empty_physical_rows_remain_sparse_without_a_separate_row_scan() {
    let bytes = fixture(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="2"/><row r="1000000"/></sheetData></worksheet>"#,
    );
    let book = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    assert_eq!(
        book.sheet(0).unwrap().row_indices().collect::<Vec<_>>(),
        vec![1, 999999]
    );
    assert!(book.sheet(0).unwrap().cells().is_empty());
    let reopened =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&book).unwrap())
            .unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().row_indices().collect::<Vec<_>>(),
        vec![1, 999999]
    );
}

#[test]
fn fixed_xlsx_arrays_keep_their_extent_and_legacy_result_shapes() {
    use poirot::model::{ArrayFormulaKind, CellError};

    // Independently authored worksheet XML with ordinary SpreadsheetML arrays
    // and no XLDAPR metadata. Microsoft documents clipping and #N/A padding.
    // https://support.microsoft.com/en-us/excel/dynamic-array-formulas-vs-legacy-cse-array-formulas
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
        <row r="1">
          <c r="B1"><f t="array" ref="B1:B3">TRANSPOSE({4,9})</f><v>1</v></c>
          <c r="D1"><f t="array" ref="D1:D2">TRANSPOSE({5,10,15})</f><v>1</v></c>
          <c r="F1"><f>ROWS(_xlfn.ANCHORARRAY(B1))</f><v>3</v></c>
        </row>
        <row r="2"><c r="B2"><v>2</v></c><c r="D2"><v>2</v></c></row>
        <row r="3"><c r="D3"><v>99</v></c></row>
        <row r="4"><c r="B4"><v>100</v></c></row>
        </sheetData></worksheet>"#;
    let mut book = read_workbook_bytes::<Workbook>(&fixture(xml)).unwrap();
    for (anchor, last) in [("B1", "B3"), ("D1", "D2")] {
        let sheet = book.sheet(0).unwrap();
        assert_eq!(
            sheet.array_formula_kind(at(anchor)),
            Some(ArrayFormulaKind::Fixed)
        );
        assert_eq!(sheet.spill_extent(at(anchor)), Some(at(last)));
    }
    {
        // Demand the missing cached child first to exercise fixed-range discovery.
        let mut eval = book.evaluation().build().unwrap();
        let child = eval.target("Data!B3").unwrap();
        assert_eq!(eval.cell(child).unwrap(), CellValue::Error(CellError::NA));
    }
    let expected = [
        ("B1", 4.0.into()),
        ("B2", 9.0.into()),
        ("B3", CellValue::Error(CellError::NA)),
        ("B4", 100.0.into()),
        ("D1", 5.0.into()),
        ("D2", 10.0.into()),
        ("D3", 99.0.into()),
        ("F1", CellValue::Error(CellError::Ref)),
    ];
    book.recalculate().unwrap();
    for (address, expected) in &expected {
        assert_eq!(
            &book.stored_cell("Data", *address).unwrap().unwrap().value,
            expected,
            "{address}"
        );
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let exported = parts(&bytes);
    let sheet = std::str::from_utf8(&exported["xl/worksheets/sheet1.xml"]).unwrap();
    assert!(sheet.contains(r#"<f t="array" ref="B1:B3">TRANSPOSE({4,9})</f>"#));
    assert!(sheet.contains(r#"<f t="array" ref="D1:D2">TRANSPOSE({5,10,15})</f>"#));
    assert!(!sheet.contains("cm="));
    assert!(!exported.contains_key("xl/metadata.xml"));

    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    reopened.recalculate().unwrap();
    for (address, expected) in &expected {
        assert_eq!(
            &reopened
                .stored_cell("Data", *address)
                .unwrap()
                .unwrap()
                .value,
            expected,
            "{address}"
        );
    }
    let bytes = reopened.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&bytes)
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    let sheet = restored.sheet(0).unwrap();
    assert_eq!(
        sheet.array_formula_kind(at("B1")),
        Some(ArrayFormulaKind::Fixed)
    );
    assert_eq!(sheet.spill_extent(at("B1")), Some(at("B3")));
}

#[test]
fn authored_fixed_range_blocks_a_crossing_dynamic_spill_before_child_caches_exist() {
    use poirot::model::CellError;

    // The only intersection is B2, which has no saved cell in this package.
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
        <row r="1"><c r="B1"><f>_xlfn.SEQUENCE(3)</f></c></row>
        <row r="2"><c r="A2"><f t="array" ref="A2:C2">{11,12,13}</f></c></row>
        </sheetData></worksheet>"#;
    let mut book = read_workbook_bytes::<Workbook>(&fixture(xml)).unwrap();
    assert!(book.stored_cell("Data", "B2").unwrap().is_none());
    let spill_error = CellValue::Error(CellError::Spill);
    for order in [
        [("Data!B2", 12.0.into()), ("Data!B1", spill_error.clone())],
        [("Data!B1", spill_error.clone()), ("Data!B2", 12.0.into())],
    ] {
        let mut eval = book.evaluation().build().unwrap();
        for (address, expected) in order {
            let target = eval.target(address).unwrap();
            assert_eq!(eval.cell(target).unwrap(), expected, "{address}");
        }
    }
    book.recalculate().unwrap();
    for (address, expected) in [
        ("A2", 11.0.into()),
        ("B2", 12.0.into()),
        ("C2", 13.0.into()),
        ("B1", spill_error),
    ] {
        assert_eq!(
            book.stored_cell("Data", address).unwrap().unwrap().value,
            expected,
            "{address}"
        );
    }
}

#[test]
fn editing_a_fixed_array_child_invalidates_the_extent_with_or_without_cached_values() {
    use poirot::model::ArrayFormulaKind;

    let anchor = CellAddress::new(0, 0).unwrap();
    let child = CellAddress::new(1, 0).unwrap();
    let last = CellAddress::new(2, 0).unwrap();
    let formula = "SEQUENCE(3)";
    for (cache_child, cache_last) in [(false, false), (false, true), (true, true)] {
        let mut book = Workbook::new();
        let sheet = book.add_sheet("Data").unwrap();
        sheet.set_formula(anchor, formula).unwrap();
        sheet
            .set_array_formula_extent(anchor, last, formula, ArrayFormulaKind::Fixed)
            .unwrap();
        if cache_child {
            sheet
                .set_spill_cached_value(child, anchor, formula, 2.0.into())
                .unwrap();
        }
        if cache_last {
            sheet
                .set_spill_cached_value(last, anchor, formula, 3.0.into())
                .unwrap();
        }
        let mut batch = book.clone();
        batch
            .replace_cells([(0, child, Some(poirot::model::Cell::new(99.0)))])
            .unwrap();
        book.sheet_mut(0).unwrap().set_value(child, 99.0).unwrap();
        for workbook in [&book, &batch] {
            let sheet = workbook.sheet(0).unwrap();
            assert_eq!(sheet.spill_extent(anchor), None);
            assert_eq!(sheet.get(child).unwrap().unwrap().value, 99.0.into());
            assert!(sheet.get(last).unwrap().is_none());
        }
    }
}
