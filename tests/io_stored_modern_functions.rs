//! Independent storage tests from Microsoft's MS-XLSX §2.2.3 function table.
//! https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/5d1b6d44-6fc1-4ecd-8fef-0b27406cc2bf
use poirot::model::Workbook;
use poirot_io::{read_workbook_bytes, write_xlsx_to_buffer};
use std::io::{Cursor, Read, Write};
#[test]
fn writer_encodes_modern_functions_and_reader_retains_storage_spelling() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    let examples = [
        (
            "A1",
            "FILTER({2;5},{TRUE;FALSE})",
            "_xlfn._xlws.FILTER({2;5},{TRUE;FALSE})",
        ),
        ("D1", "SORT({5;2})", "_xlfn._xlws.SORT({5;2})"),
        ("G1", "TAKE({2;5},1)", "_xlfn.TAKE({2;5},1)"),
        (
            "J1",
            "TEXTBEFORE(\"a:b\",\":\")",
            "_xlfn.TEXTBEFORE(\"a:b\",\":\")",
        ),
        ("M1", "_xlfn._xlws.SORT({8;3})", "_xlfn._xlws.SORT({8;3})"),
        ("P1", "IFNA(#N/A,7)", "_xlfn.IFNA(#N/A,7)"),
        ("S1", "NORM.DIST(0,0,1,TRUE)", "_xlfn.NORM.DIST(0,0,1,TRUE)"),
        (
            "V1",
            "SUM(_xlfn.TAKE({2;5},1),TAKE({3;8},1))",
            "SUM(_xlfn.TAKE({2;5},1),_xlfn.TAKE({3;8},1))",
        ),
        ("Y1", "LEN(\"FILTER(1)\")", "LEN(\"FILTER(1)\")"),
        ("AB1", "_xlfn._xlws.UNKNOWN(1)", "_xlfn._xlws.UNKNOWN(1)"),
    ];
    for (cell, formula, _) in examples {
        sheet.set_formula(cell, formula).unwrap();
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let reopened = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    for (cell, _, stored) in examples {
        assert!(
            xml.contains(&stored.replace('"', "&quot;")),
            "{stored}: {xml}"
        );
        assert_eq!(
            reopened
                .sheet(0)
                .unwrap()
                .get(cell)
                .unwrap()
                .unwrap()
                .formula
                .as_deref(),
            Some(stored)
        );
    }
}
#[test]
fn regex_names_are_encoded_without_rewriting_pattern_literals() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    let examples = [
        (
            "A1",
            r#"REGEXTEST("REGEXTEST(x)","REGEXTEST")"#,
            r#"_xlfn.REGEXTEST("REGEXTEST(x)","REGEXTEST")"#,
        ),
        (
            "D1",
            r#"REGEXEXTRACT("a1 b2","\d+",1)"#,
            r#"_xlfn.REGEXEXTRACT("a1 b2","\d+",1)"#,
        ),
        (
            "G1",
            r#"REGEXREPLACE("a1","([a-z])(\d)","$2:$1")"#,
            r#"_xlfn.REGEXREPLACE("a1","([a-z])(\d)","$2:$1")"#,
        ),
    ];
    for (cell, source, _) in examples {
        sheet.set_formula(cell, source).unwrap();
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    for (cell, _, stored) in examples {
        assert_eq!(
            reopened
                .sheet(0)
                .unwrap()
                .get(cell)
                .unwrap()
                .unwrap()
                .formula
                .as_deref(),
            Some(stored)
        );
    }
}

#[test]
fn random_and_trim_storage_preserve_literals_and_arguments() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    for (at, source) in [
        ("A1", "RANDARRAY(2,3,-5,7,TRUE)"),
        ("G1", r#"TRIMRANGE(A1:D5,1,2)&"TRIMRANGE(1)""#),
    ] {
        sheet.set_formula(at, source).unwrap();
    }
    let reopened =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&book).unwrap())
            .unwrap();
    for (at, expected) in [
        ("A1", "_xlfn.RANDARRAY(2,3,-5,7,TRUE)"),
        ("G1", r#"_xlfn.TRIMRANGE(A1:D5,1,2)&"TRIMRANGE(1)""#),
    ] {
        assert_eq!(
            reopened
                .sheet(0)
                .unwrap()
                .get(at)
                .unwrap()
                .unwrap()
                .formula
                .as_deref(),
            Some(expected)
        );
    }
}
#[test]
fn grouping_storage_keeps_aggregation_identifiers_and_string_literals() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    let source = r#"GROUPBY({1;1},{2;8},HSTACK(SUM,PERCENTOF),0,0)&"GROUPBY(1)""#;
    sheet.set_formula("A1", source).unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    assert_eq!(
        reopened
            .sheet(0)
            .unwrap()
            .get("A1")
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some(r#"_xlfn.GROUPBY({1;1},{2;8},_xlfn.HSTACK(SUM,PERCENTOF),0,0)&"GROUPBY(1)""#)
    );
}

#[test]
fn scalar_utility_storage_uses_normative_names_and_preserves_literals() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    let examples = [
        ("A1", "MUNIT(2)", "_xlfn.MUNIT(2)"),
        (
            "D1",
            "NETWORKDAYS.INTL(45292,45298,1)",
            "NETWORKDAYS.INTL(45292,45298,1)",
        ),
        (
            "G1",
            "ACOT(1)+ISO.CEILING(1.2)",
            "_xlfn.ACOT(1)+ISO.CEILING(1.2)",
        ),
        (
            "J1",
            r#"EUROCONVERT(1,"DEM","EUR")&"MUNIT(2)""#,
            r#"EUROCONVERT(1,"DEM","EUR")&"MUNIT(2)""#,
        ),
        (
            "M1",
            "MULTINOMIAL(2,3)+XOR(TRUE,FALSE)",
            "MULTINOMIAL(2,3)+_xlfn.XOR(TRUE,FALSE)",
        ),
    ];
    for (cell, source, _) in examples {
        sheet.set_formula(cell, source).unwrap();
    }
    let reopened =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&book).unwrap())
            .unwrap();
    for (cell, _, stored) in examples {
        assert_eq!(
            reopened
                .sheet(0)
                .unwrap()
                .get(cell)
                .unwrap()
                .unwrap()
                .formula
                .as_deref(),
            Some(stored)
        );
    }
}

#[test]
fn pivotby_storage_and_native_grouping_reducers_reopen_and_recalculate() {
    use poirot::model::CellValue;

    // Adapted from Poirot commits bbb1b35 and 118fad6. A workbook name overrides
    // bare SUM, while Excel's stored eta-reduced SUM and AVERAGE select builtins.
    let pivot = r#"PIVOTBY({"East";"West"},{2025;2025},{3;7},SUM,0,0,,0)"#;
    let group = r#"GROUPBY({"East";"East";"West"},{3;7;11},SUM,0,0)"#;
    let mut book = Workbook::new();
    book.define_name("SUM", "LAMBDA(values,SUM(values)*10)", None)
        .unwrap();
    let sheet = book.add_sheet("S").unwrap();
    sheet.set_formula("A1", pivot).unwrap();
    sheet.set_formula("D1", pivot).unwrap();
    sheet.set_formula("G1", group).unwrap();
    book.recalculate().unwrap();
    let output = write_xlsx_to_buffer(&book).unwrap();

    let stored_pivot = format!("_xlfn.{pivot}");
    let stored_group = format!("_xlfn.{group}");
    let native_pivot = stored_pivot.replace(",SUM,", ",_xleta.SUM,");
    let native_group = stored_group.replace(",SUM,", ",_xleta.AVERAGE,");
    let array_xml = |range: &str, formula: &str| {
        format!(
            r#"<f t="array" ref="{range}">{}</f>"#,
            formula.replace('"', "&quot;")
        )
    };
    let mut input = zip::ZipArchive::new(Cursor::new(&output)).unwrap();
    let mut modified = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let path = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if path == "xl/worksheets/sheet1.xml" {
            let worksheet = String::from_utf8(bytes).unwrap();
            assert!(worksheet.contains(&array_xml("A1:B3", &stored_pivot)));
            assert!(worksheet.contains(&array_xml("D1:E3", &stored_pivot)));
            assert!(worksheet.contains(&array_xml("G1:H2", &stored_group)));
            bytes = worksheet
                .replace(
                    &array_xml("D1:E3", &stored_pivot),
                    &array_xml("D1:E3", &native_pivot),
                )
                .replace(
                    &array_xml("G1:H2", &stored_group),
                    &array_xml("G1:H2", &native_group),
                )
                .into_bytes();
        }
        modified
            .start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        modified.write_all(&bytes).unwrap();
    }

    let bytes = modified.finish().unwrap().into_inner();
    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(
        sheet.get("E2").unwrap().unwrap().value,
        CellValue::Number(30.)
    );
    assert_eq!(
        sheet.get("H1").unwrap().unwrap().value,
        CellValue::Number(100.)
    );
    reopened.recalculate().unwrap();
    let saved = read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&reopened).unwrap()).unwrap();
    for book in [&reopened, &saved] {
        let sheet = book.sheet(0).unwrap();
        for (anchor, last, source) in [
            ("A1", "B3", &stored_pivot),
            ("D1", "E3", &native_pivot),
            ("G1", "H2", &native_group),
        ] {
            assert_eq!(
                sheet.get(anchor).unwrap().unwrap().formula.as_deref(),
                Some(source.as_str())
            );
            assert_eq!(
                sheet.spill_extent(anchor.parse().unwrap()),
                Some(last.parse().unwrap())
            );
        }
        for (address, expected) in [
            ("B1", 2025.),
            ("B2", 30.),
            ("B3", 70.),
            ("E1", 2025.),
            ("E2", 3.),
            ("E3", 7.),
            ("H1", 5.),
            ("H2", 11.),
        ] {
            assert_eq!(
                sheet.get(address).unwrap().unwrap().value,
                CellValue::Number(expected),
                "{address}"
            );
        }
    }
}

#[test]
fn pivotby_storage_reopens_and_recalculates_its_spill() {
    use poirot::eval::EvaluationTarget;
    use poirot::eval::overlay::Evaluation;
    use poirot::model::CellValue;

    let source = r#"PIVOTBY({"East";"West"},{2025;2025},{3;7},SUM,0,0,,0)"#;
    let mut book = Workbook::new();
    let sheet = book.add_sheet("S").unwrap();
    sheet.set_formula("A1", source).unwrap();
    let native = r#"_xlfn.PIVOTBY({"East";"West"},{2025;2025},{3;7},_xleta.SUM,0,0,,0)"#;
    sheet.set_formula("D1", native).unwrap();
    sheet
        .set_spill_extent("D1".parse().unwrap(), "E3".parse().unwrap(), native)
        .unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let (through_formula, _) = xml.split_once("</f>").unwrap();
    let (_, formula_text) = through_formula.rsplit_once('>').unwrap();
    assert!(formula_text.starts_with("_xlfn.PIVOTBY("), "{xml}");

    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(
        sheet.get("D1").unwrap().unwrap().formula.as_deref(),
        Some(native)
    );
    assert_eq!(
        sheet.spill_extent("D1".parse().unwrap()),
        Some("E3".parse().unwrap())
    );
    let cell = sheet.get("A1").unwrap().unwrap();
    assert!(
        cell.formula
            .as_deref()
            .unwrap()
            .starts_with("_xlfn.PIVOTBY(")
    );
    let mut evaluation = Evaluation::with_workbook(&reopened)
        .build(Default::default())
        .unwrap();
    for (address, expected) in [
        ("B1", 2025.0.into()),
        ("A2", CellValue::Text("East".into())),
        ("B2", 3.0.into()),
        ("A3", CellValue::Text("West".into())),
        ("B3", 7.0.into()),
        ("E1", 2025.0.into()),
        ("E2", 3.0.into()),
        ("E3", 7.0.into()),
    ] {
        let target = EvaluationTarget {
            sheet: 0,
            address: address.parse().unwrap(),
        };
        assert_eq!(evaluation.cell(target).unwrap(), expected, "{address}");
    }
}
