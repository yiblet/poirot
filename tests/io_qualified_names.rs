use poirot::model::{CellAddress, CellValue, Workbook};
use poirot_io::{read_workbook_bytes, write_xlsx_to_buffer};
#[test]
fn xlsx_retains_qualified_formula_and_scoped_name_identity() {
    let mut workbook = Workbook::new();
    workbook.add_sheet("Caller").unwrap();
    workbook.add_sheet("O'Brien").unwrap();
    workbook.define_name("Rate", "10", None).unwrap();
    workbook.define_name("Rate", "30", Some(1)).unwrap();
    let at = CellAddress { row: 0, col: 0 };
    workbook
        .sheet_mut(0)
        .unwrap()
        .set_formula_with_cached_value(at, "'O''Brien'!Rate", CellValue::Number(-999.))
        .unwrap();
    let bytes = write_xlsx_to_buffer(&workbook).unwrap();
    let imported = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    assert_eq!(imported.named_ranges, workbook.named_ranges);
    assert_eq!(
        imported
            .sheet(0)
            .unwrap()
            .get(at)
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("'O''Brien'!Rate")
    );
    assert_eq!(
        poirot_parsing::formula::parse_formula(
            imported
                .sheet(0)
                .unwrap()
                .get(at)
                .unwrap()
                .unwrap()
                .formula
                .as_ref()
                .unwrap()
        )
        .unwrap(),
        poirot_parsing::formula::Expr::QualifiedName {
            sheet: "O'Brien".into(),
            name: "Rate".into()
        }
    );
}

#[test]
fn scoped_print_areas_survive_xlsx_roundtrip() {
    use poirot::model::NamedRange;
    use std::io::{Cursor, Read};

    // ECMA-376 Part 1, definedName/localSheetId: built-in print areas are
    // sheet-scoped names whose formulas may contain multiple references.
    let mut book = Workbook::new();
    book.add_sheet("Budget FY26").unwrap();
    book.add_sheet("Other").unwrap();
    let names = vec![
        NamedRange {
            name: "_xlnm.Print_Area".into(),
            formula: "'Budget FY26'!$A$1:$D$20,'Budget FY26'!$F$1:$H$20".into(),
            sheet_scope: Some(0),
        },
        NamedRange {
            name: "_xlnm.Print_Area".into(),
            formula: "Other!$B$2:$C$5".into(),
            sheet_scope: Some(1),
        },
    ];
    let input = with_defined_names(
        &book,
        concat!(
            r#"<definedName name="_xlnm.Print_Area" localSheetId="0">'Budget FY26'!$A$1:$D$20,'Budget FY26'!$F$1:$H$20</definedName>"#,
            r#"<definedName name="_xlnm.Print_Area" localSheetId="1">Other!$B$2:$C$5</definedName>"#,
        ),
    );
    let imported = Workbook::from_bytes(&input).unwrap();
    assert_eq!(imported.named_ranges, names);
    let output = imported.save_xlsx().to_buffer().unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&output)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"<definedName name="_xlnm.Print_Area" localSheetId="0">&apos;Budget FY26&apos;!$A$1:$D$20,&apos;Budget FY26&apos;!$F$1:$H$20</definedName>"#), "{xml}");
    assert!(
        xml.contains(
            r#"<definedName name="_xlnm.Print_Area" localSheetId="1">Other!$B$2:$C$5</definedName>"#
        ),
        "{xml}"
    );
    assert_eq!(Workbook::from_bytes(&output).unwrap().named_ranges, names);
}

#[test]
fn scoped_print_titles_survive_xlsx_roundtrip() {
    use poirot::model::NamedRange;
    use std::io::{Cursor, Read};

    // ECMA-376 Part 1 defines Print_Titles as a sheet-scoped built-in name.
    let mut book = Workbook::new();
    book.add_sheet("Budget FY26").unwrap();
    book.add_sheet("Other").unwrap();
    let names = vec![
        NamedRange {
            name: "_xlnm.Print_Titles".into(),
            formula: "'Budget FY26'!$1:$2,'Budget FY26'!$A:$A".into(),
            sheet_scope: Some(0),
        },
        NamedRange {
            name: "_xlnm.Print_Titles".into(),
            formula: "Other!$3:$3,Other!$B:$C".into(),
            sheet_scope: Some(1),
        },
    ];
    let input = with_defined_names(
        &book,
        concat!(
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">'Budget FY26'!$1:$2,'Budget FY26'!$A:$A</definedName>"#,
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="1">Other!$3:$3,Other!$B:$C</definedName>"#,
        ),
    );
    let imported = Workbook::from_bytes(&input).unwrap();
    assert_eq!(imported.named_ranges, names);
    let output = imported.save_xlsx().to_buffer().unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&output)).unwrap();
    let mut xml = String::new();
    zip.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">&apos;Budget FY26&apos;!$1:$2,&apos;Budget FY26&apos;!$A:$A</definedName>"#), "{xml}");
    assert!(xml.contains(r#"<definedName name="_xlnm.Print_Titles" localSheetId="1">Other!$3:$3,Other!$B:$C</definedName>"#), "{xml}");
    assert_eq!(Workbook::from_bytes(&output).unwrap().named_ranges, names);
}

// Insert locally authored SpreadsheetML names into an otherwise valid package.
fn with_defined_names(book: &Workbook, names: &str) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};

    let bytes = book.save_xlsx().to_buffer().unwrap();
    let mut input = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..input.len() {
        let mut part = input.by_index(index).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        if name == "xl/workbook.xml" {
            let xml = String::from_utf8(bytes).unwrap();
            bytes = xml
                .replace(
                    "<calcPr",
                    &format!("<definedNames>{names}</definedNames><calcPr"),
                )
                .into_bytes();
        }
        output
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        output.write_all(&bytes).unwrap();
    }
    output.finish().unwrap().into_inner()
}
