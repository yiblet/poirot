//! Locally authored SpreadsheetML fixtures: ECMA-376 CT_Cell, CT_Row, CT_Xf,
//! shared formula linkage, OPC parts, and XML namespace semantics.
use poirot::files::XlsxSaveError;
use poirot::model::{CellAddress, CellValue, ExcelText, NamedRange, Workbook};
use poirot_io::data::{WorkbookRecord, WorkbookSink};
use poirot_io::{
    IoError, ReadIntoError, ReadOptions, WorkbookFeatureError, WorkbookReadError,
    read_workbook_bytes, read_workbook_bytes_into, write_xlsx_to_buffer,
};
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

#[test]
fn input_validation_survives_xlsx_and_snapshot_roundtrips() {
    use poirot_io::{ValidationErrorStyle, ValidationKind, ValidationOperator};

    // CT_DataValidation: <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.datavalidation>
    let sheet = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>"#,
        r#"<dataValidations count="2"><dataValidation type="list" showErrorMessage="1" errorStyle="stop" sqref="A1"><formula1>Choices</formula1></dataValidation>"#,
        r#"<dataValidation type="whole" operator="between" allowBlank="0" showErrorMessage="1" errorStyle="stop" sqref="B1:B2"><formula1>1</formula1><formula2>10&#13;</formula2></dataValidation></dataValidations></worksheet>"#,
    );
    let mut package = parts(&fixture(sheet));
    let workbook_xml = String::from_utf8(package["xl/workbook.xml"].clone()).unwrap();
    package.insert("xl/workbook.xml".into(), workbook_xml.replace("<calcPr", r#"<definedNames><definedName name="Choices" localSheetId="0">Data!$C$1:$C$2</definedName></definedNames><calcPr"#).into_bytes());
    let source = pack(package);
    let book = read_workbook_bytes::<Workbook>(&source).unwrap();
    assert!(
        book.named_ranges
            .iter()
            .any(|name| name.name == "Choices" && name.sheet_scope == Some(0))
    );
    let rules = book.sheet(0).unwrap().rules().unwrap();
    assert_eq!(rules.validations.len(), 2);
    assert_eq!(rules.validations[0].kind, Some(ValidationKind::List));
    assert_eq!(rules.validations[0].formula1.as_deref(), Some("Choices"));
    assert_eq!(rules.validations[1].kind, Some(ValidationKind::Whole));
    assert_eq!(
        rules.validations[1].operator,
        Some(ValidationOperator::Between)
    );
    assert_eq!(
        rules.validations[1].error_style,
        Some(ValidationErrorStyle::Stop)
    );
    assert_eq!(rules.validations[1].show_error_message, Some(true));
    let output = write_xlsx_to_buffer(&book).unwrap();
    let xml = String::from_utf8(parts(&output)["xl/worksheets/sheet1.xml"].clone()).unwrap();
    assert!(xml.contains(r#"type="list""#));
    assert!(xml.contains(r#"sqref="B1:B2""#));
    assert!(xml.contains("<formula1>1</formula1><formula2>10&#13;</formula2>"));
    let reopened = read_workbook_bytes::<Workbook>(&output).unwrap();
    assert_eq!(reopened.sheet(0).unwrap().rules(), Some(rules));
    assert!(
        reopened
            .named_ranges
            .iter()
            .any(|name| name.name == "Choices" && name.sheet_scope == Some(0))
    );
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    assert_eq!(restored.sheet(0).unwrap().rules(), Some(rules));
    let mut invalid_book = book.clone();
    let mut invalid_rules = rules.clone();
    invalid_rules.validations[0].formula1 = Some("bad\0formula".into());
    assert!(
        invalid_book
            .sheet_mut(0)
            .unwrap()
            .set_rules(invalid_rules)
            .is_err()
    );
    assert_eq!(invalid_book, book);
}

#[test]
fn conditional_expression_rules_and_differential_fills_roundtrip() {
    // CT_ConditionalFormatting and CT_Dxf use formulas and differential fills:
    // https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.conditionalformatting
    let sheet = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>"#,
        r#"<conditionalFormatting sqref="A2:A5"><cfRule type="expression" dxfId="0" priority="1" stopIfTrue="1"><formula>A2&gt;Limit&#13;</formula></cfRule>"#,
        r#"<cfRule type="expression" dxfId="1" priority="2"><formula>A2&lt;Limit</formula></cfRule></conditionalFormatting></worksheet>"#,
    );
    let mut package = parts(&fixture(sheet));
    let styles = String::from_utf8(package["xl/styles.xml"].clone()).unwrap();
    let dxfs = concat!(
        r#"<dxfs count="2"><dxf><fill><patternFill><bgColor rgb="FFFF0000"/></patternFill></fill></dxf>"#,
        r#"<dxf><fill><patternFill><bgColor rgb="FF00FF00"/></patternFill></fill></dxf></dxfs>"#,
    );
    package.insert(
        "xl/styles.xml".into(),
        styles
            .replace("</styleSheet>", &format!("{dxfs}</styleSheet>"))
            .into_bytes(),
    );
    let workbook = String::from_utf8(package["xl/workbook.xml"].clone()).unwrap();
    package.insert(
        "xl/workbook.xml".into(),
        workbook
            .replace(
                "<calcPr",
                r#"<definedNames><definedName name="Limit">10</definedName></definedNames><calcPr"#,
            )
            .into_bytes(),
    );
    let mut book = read_workbook_bytes::<Workbook>(&pack(package)).unwrap();
    let expected = book.sheet(0).unwrap().rules().unwrap().clone();
    let rules = &expected.conditional_formats[0].rules;
    assert_eq!(rules[0].formula, "A2>Limit\r");
    assert_eq!(rules[0].stop_if_true, Some(true));
    assert_ne!(rules[0].fill, rules[1].fill);
    assert_eq!(rules[0].priority, 1);
    assert_eq!(rules[1].priority, 2);
    let mut invalid = expected.clone();
    invalid.conditional_formats[0].rules[1].priority = 1;
    let before = book.clone();
    assert!(book.sheet_mut(0).unwrap().set_rules(invalid).is_err());
    assert_eq!(book, before);
    book.sheet_mut(0).unwrap().set_value("A2", 12).unwrap();
    book.recalculate().unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let saved = parts(&bytes);
    let xml = String::from_utf8(saved["xl/worksheets/sheet1.xml"].clone()).unwrap();
    assert!(xml.contains("A2&gt;Limit&#13;"));
    assert!(xml.contains(r#"stopIfTrue="1""#));
    let styles = String::from_utf8(saved["xl/styles.xml"].clone()).unwrap();
    assert!(styles.contains(r#"rgb="FFFF0000""#));
    assert!(styles.contains(r#"rgb="FF00FF00""#));
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(reopened.sheet(0).unwrap().rules(), Some(&expected));
    let snapshot = reopened.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    assert_eq!(restored.sheet(0).unwrap().rules(), Some(&expected));
}

#[test]
fn foreign_differential_does_not_hide_later_supported_rules() {
    let sheet = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>"#,
        r#"<conditionalFormatting sqref="A1"><cfRule type="expression" dxfId="0" priority="1"><formula>A1&gt;1</formula></cfRule></conditionalFormatting>"#,
        r#"<conditionalFormatting sqref="B1"><cfRule type="expression" dxfId="1" priority="2"><formula>B1&gt;1</formula></cfRule></conditionalFormatting></worksheet>"#,
    );
    let mut package = parts(&fixture(sheet));
    let styles = String::from_utf8(package["xl/styles.xml"].clone()).unwrap();
    let dxfs = concat!(
        r#"<dxfs count="2"><dxf><x:extra xmlns:x="urn:foreign"/></dxf>"#,
        r#"<dxf><fill><patternFill><bgColor rgb="FF00FF00"/></patternFill></fill></dxf></dxfs></styleSheet>"#,
    );
    package.insert(
        "xl/styles.xml".into(),
        styles.replace("</styleSheet>", dxfs).into_bytes(),
    );
    let book = read_workbook_bytes::<Workbook>(&pack(package)).unwrap();
    let formats = &book.sheet(0).unwrap().rules().unwrap().conditional_formats;
    assert_eq!(formats.len(), 1);
    assert_eq!(formats[0].ranges[0].first, at("B1"));
    assert_eq!(formats[0].rules[0].formula, "B1>1");
    assert!(formats[0].rules[0].fill.is_some());
    assert!(
        book.file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .any(|warning| warning
                .detail
                .contains("Unsupported XLSX conditional formatting"))
    );
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().rules(),
        book.sheet(0).unwrap().rules()
    );
}

#[test]
fn unsupported_differential_style_discards_the_conditional_group_with_warning() {
    let sheet = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>"#,
        r#"<conditionalFormatting sqref="A2:A5"><cfRule type="expression" dxfId="0" priority="1"><formula>A2&gt;1</formula></cfRule></conditionalFormatting></worksheet>"#,
    );
    let mut package = parts(&fixture(sheet));
    let styles = String::from_utf8(package["xl/styles.xml"].clone()).unwrap();
    package.insert(
        "xl/styles.xml".into(),
        styles
            .replace(
                "</styleSheet>",
                r#"<dxfs count="1"><dxf><font><b/></font></dxf></dxfs></styleSheet>"#,
            )
            .into_bytes(),
    );
    let book = read_workbook_bytes::<Workbook>(&pack(package)).unwrap();
    assert!(book.sheet(0).unwrap().rules().is_none());
    assert!(
        book.file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .any(|warning| warning
                .detail
                .contains("Unsupported XLSX conditional formatting"))
    );
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let xml = String::from_utf8(parts(&bytes)["xl/worksheets/sheet1.xml"].clone()).unwrap();
    assert!(!xml.contains("conditionalFormatting"));
}

#[test]
fn unsupported_validation_is_diagnosed_and_not_partially_exported() {
    let sheet = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/>"#,
        r#"<dataValidations count="1"><dataValidation type="list" imeMode="off" sqref="A1"><formula1>Choices</formula1></dataValidation></dataValidations></worksheet>"#,
    );
    let book = read_workbook_bytes::<Workbook>(&fixture(sheet)).unwrap();
    assert!(book.sheet(0).unwrap().rules().is_none());
    assert!(
        book.file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .any(|warning| warning.detail.contains("Unsupported XLSX data validation"))
    );
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let xml = String::from_utf8(parts(&bytes)["xl/worksheets/sheet1.xml"].clone()).unwrap();
    assert!(!xml.contains("dataValidation"));
}
const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x="urn:unknown"><dimension ref="A1:C2"/><sheetData><row r="1" ht="31" customHeight="1" x:flag="row"><c r="A1" x:flag="cell"><v>1</v><extLst><x:extra/></extLst></c><c r="B1" t="inlineStr"><is><r><rPr><b/></rPr><t>Rich</t></r><r><t> text</t></r></is></c><c r="C1"><f>1+2</f><v>3</v></c></row><row r="2"><c r="A2"><v>2</v></c></row></sheetData><drawing xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="drawing"/><extLst><x:preserve/></extLst></worksheet>"#;

#[test]
fn invalid_formula_and_name_characters_fail_before_opening_the_destination() {
    let mut base = Workbook::new();
    base.add_sheet("Data").unwrap();
    let mut cell = base.clone();
    cell.sheet_mut(0)
        .unwrap()
        .set_formula("B2", "\"forbidden\u{1}\"")
        .unwrap();
    let mut caption = base.clone();
    caption.named_ranges.push(NamedRange {
        name: "Invalid\u{fffe}Name".into(),
        formula: "1".into(),
        sheet_scope: None,
    });
    let mut name_formula = base;
    name_formula
        .define_name("Useful", "\"forbidden\u{0}\"", None)
        .unwrap();
    let cases = [
        (
            cell,
            WorkbookFeatureError::InvalidCellFormulaXmlCharacter {
                sheet: "Data".into(),
                address: at("B2"),
                character: '\u{1}',
            },
        ),
        (
            caption,
            WorkbookFeatureError::InvalidDefinedNameCaptionXmlCharacter {
                name: "Invalid\u{fffe}Name".into(),
                character: '\u{fffe}',
            },
        ),
        (
            name_formula,
            WorkbookFeatureError::InvalidDefinedNameFormulaXmlCharacter {
                name: "Useful".into(),
                character: '\u{0}',
            },
        ),
    ];
    for (index, (book, expected)) in cases.into_iter().enumerate() {
        assert!(matches!(
            poirot_io::plan_xlsx_export(&book, poirot_io::WriteOptions::default()),
            Err(IoError::Unsupported(error)) if error == expected
        ));
        let path = std::env::temp_dir().join(format!(
            "poirot-xlsx-xml-character-{}-{index}.xlsx",
            std::process::id(),
        ));
        assert!(!path.exists());
        assert!(matches!(
            book.save_xlsx().write_file(&path),
            Err(XlsxSaveError::Io(IoError::Unsupported(error))) if error == expected
        ));
        assert!(!path.exists());
        std::fs::File::create_new(&path)
            .unwrap()
            .write_all(b"preexisting sentinel")
            .unwrap();
        assert!(matches!(
            book.save_xlsx().write_file(&path),
            Err(XlsxSaveError::Io(IoError::Unsupported(error))) if error == expected
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"preexisting sentinel");
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn export_rejects_defined_names_scoped_to_an_absent_worksheet() {
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    book.named_ranges.push(NamedRange {
        name: "LocalRate".into(),
        formula: "0.2".into(),
        sheet_scope: Some(1),
    });
    assert!(matches!(
        write_xlsx_to_buffer(&book),
        Err(IoError::Model(
            poirot_io::ModelError::InvalidWorksheetIndex { index: 1 }
        ))
    ));
}

#[test]
fn formula_and_name_markup_carriage_returns_and_excel_text_survive_save() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    let formula = "\"<a&b>\r\nc\"";
    let raw = CellValue::TextUtf16(ExcelText::from_units(vec![0x61, 0x1, 0xd800, 0xd]));
    sheet
        .set_formula_with_cached_value("A1", formula, raw.clone())
        .unwrap();
    sheet.set_value("B1", raw.clone()).unwrap();
    // Imported names can have raw captions outside the authored-name grammar.
    let name = NamedRange {
        name: "Imported<&\"\t\r\nName".into(),
        formula: "\"<name&value>\r\nnext\"".into(),
        sheet_scope: Some(0),
    };
    book.named_ranges.push(name.clone());
    let bytes = book.save_xlsx().to_buffer().unwrap();
    let package = parts(&bytes);
    let text = |path: &str| std::str::from_utf8(&package[path]).unwrap();
    let worksheet = text("xl/worksheets/sheet1.xml");
    assert!(worksheet.contains("&lt;a&amp;b&gt;&#13;\n"));
    assert!(worksheet.contains("a_x0001__xD800__x000D_"));
    let workbook = text("xl/workbook.xml");
    assert!(workbook.contains("Imported&lt;&amp;&quot;_x0009__x000D__x000A_Name"));
    assert!(workbook.contains("&lt;name&amp;value&gt;&#13;\n"));
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(reopened.named_ranges, [name]);
    let sheet = reopened.sheet(0).unwrap();
    let cell = sheet.get("A1").unwrap().unwrap();
    assert_eq!(cell.formula.as_deref(), Some(formula));
    assert_eq!(cell.value, raw);
    assert_eq!(sheet.get("B1").unwrap().unwrap().value, raw);
}

#[test]
fn xlsx_name_attributes_round_trip_literal_escape_shapes_and_sheet_references() {
    use poirot::model::{SheetPresentation, SheetVisibility};

    let literal = "A_x000D_B";
    let carriage_return = "A\rB";
    let special = "Alpha\t\n\r & < > ' \" Ω";
    let name = "Rate_x000D_B";
    let mut book = Workbook::new();
    let summary = book.add_sheet("Summary").unwrap();
    summary
        .set_formula("A1", "'A_x000D_B'!A1+'A\rB'!A1")
        .unwrap();
    summary.set_formula("A2", name).unwrap();
    summary
        .set_formula("A3", "'A_x000D_B'!Rate_x000D_B")
        .unwrap();
    let sheet = book.add_sheet(literal).unwrap();
    sheet.set_value("A1", 11.).unwrap();
    sheet.set_presentation(SheetPresentation {
        visibility: SheetVisibility::Hidden,
        ..Default::default()
    });
    book.add_sheet(carriage_return)
        .unwrap()
        .set_value("A1", 17.)
        .unwrap();
    book.add_sheet(special).unwrap();
    book.define_name(name, "2", None).unwrap();
    book.define_name(name, "3", Some(1)).unwrap();

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let package = parts(&bytes);
    let workbook = std::str::from_utf8(&package["xl/workbook.xml"]).unwrap();
    assert!(workbook.contains(r#"name="A_x005F_x000D_B""#));
    assert!(workbook.contains(r#"name="A_x000D_B""#));
    assert!(workbook.contains("Alpha_x0009__x000A__x000D_ &amp; &lt; &gt; &apos; &quot; Ω"));
    assert!(workbook.contains(r#"<definedName name="Rate_x005F_x000D_B">2</definedName>"#));
    assert!(
        workbook
            .contains(r#"<definedName name="Rate_x005F_x000D_B" localSheetId="1">3</definedName>"#)
    );
    let formulas = std::str::from_utf8(&package["xl/worksheets/sheet1.xml"]).unwrap();
    assert!(formulas.contains("&apos;A_x000D_B&apos;!A1+&apos;A&#13;B&apos;!A1"));

    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(
        reopened
            .sheets()
            .iter()
            .map(|sheet| sheet.name())
            .collect::<Vec<_>>(),
        ["Summary", literal, carriage_return, special]
    );
    assert_eq!(
        reopened.sheet(1).unwrap().presentation().visibility,
        SheetVisibility::Hidden
    );
    assert_eq!(reopened.named_ranges, book.named_ranges);
    reopened.recalculate().unwrap();
    let summary = reopened.sheet(0).unwrap();
    for (address, expected) in [("A1", 28.), ("A2", 2.), ("A3", 3.)] {
        assert_eq!(
            summary.get(address).unwrap().unwrap().value,
            CellValue::Number(expected),
            "{address}"
        );
    }
}

#[test]
fn defined_names_use_excel_function_spellings_and_preserve_other_sources() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    sheet.set_formula("A1", "ModernName").unwrap();
    sheet.set_formula("A2", "PrefixedName").unwrap();
    sheet.set_formula("A3", "BasicName").unwrap();
    let definitions = [
        (
            "ModernName",
            r#"CONCAT("left","right")"#,
            r#"_xlfn.CONCAT("left","right")"#,
            "_xlfn.CONCAT(&quot;left&quot;,&quot;right&quot;)",
        ),
        (
            "PrefixedName",
            "_xlfn.BASE(15,16)",
            "_xlfn.BASE(15,16)",
            "_xlfn.BASE(15,16)",
        ),
        ("BasicName", "SUM(1, 2)", "SUM(1, 2)", "SUM(1, 2)"),
        (
            "OpaqueName",
            "Sales[[#Headers],[#Totals],[Amount]]",
            "Sales[[#Headers],[#Totals],[Amount]]",
            "Sales[[#Headers],[#Totals],[Amount]]",
        ),
    ];
    for (name, source, _, _) in definitions {
        book.define_name(name, source, None).unwrap();
    }
    let raw_definitions = [
        ("RawBasicName", "=SUM(1, 2)", "SUM(1, 2)"),
        (
            "RawOpaqueName",
            "=Sales[[#Headers],[#Totals],[Amount]]",
            "Sales[[#Headers],[#Totals],[Amount]]",
        ),
        ("RawEqualsName", "==", ""),
    ];
    for (name, formula, _) in raw_definitions {
        book.named_ranges.push(NamedRange {
            name: name.into(),
            formula: formula.into(),
            sheet_scope: None,
        });
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let package = parts(&bytes);
    let xml = std::str::from_utf8(&package["xl/workbook.xml"]).unwrap();
    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    for (name, _, source, stored) in definitions {
        assert!(xml.contains(&format!(
            r#"<definedName name="{name}">{stored}</definedName>"#
        )));
        assert_eq!(reopened.defined_name(name, 0).unwrap().formula, source);
    }
    for (name, stored, reopened_source) in raw_definitions {
        assert!(xml.contains(&format!(
            r#"<definedName name="{name}">{stored}</definedName>"#
        )));
        assert_eq!(
            reopened.defined_name(name, 0).unwrap().formula,
            reopened_source
        );
    }
    reopened.recalculate().unwrap();
    let sheet = reopened.sheet(0).unwrap();
    for (address, expected) in [
        ("A1", CellValue::Text("leftright".into())),
        ("A2", CellValue::Text("F".into())),
        ("A3", CellValue::Number(3.)),
    ] {
        assert_eq!(sheet.get(address).unwrap().unwrap().value, expected);
    }
}

#[test]
fn direct_package_declares_sparse_worksheets_and_selects_the_first_visible_tab() {
    use poirot::model::{SheetPresentation, SheetVisibility};

    let mut workbook = Workbook::new();
    workbook
        .add_sheet("Hidden")
        .unwrap()
        .set_presentation(SheetPresentation {
            visibility: SheetVisibility::Hidden,
            tab_color: None,
        });
    let sheet = workbook.add_sheet("Data & results").unwrap();
    sheet.set_value(at("D2"), 1.0).unwrap();
    sheet.set_value(at("B8"), 2.0).unwrap();

    let bytes = write_xlsx_to_buffer(&workbook).unwrap();
    assert_eq!(bytes, write_xlsx_to_buffer(&workbook).unwrap());
    let package = parts(&bytes);
    let xml = |path: &str| std::str::from_utf8(&package[path]).unwrap();
    assert!(xml("_rels/.rels").contains("Target=\"xl/workbook.xml\""));
    assert!(xml("[Content_Types].xml").contains("PartName=\"/xl/worksheets/sheet2.xml\""));
    assert!(xml("xl/_rels/workbook.xml.rels").contains("Target=\"worksheets/sheet2.xml\""));
    assert!(xml("xl/workbook.xml").contains("name=\"Data &amp; results\""));
    assert!(xml("xl/workbook.xml").contains("activeTab=\"1\""));
    assert!(!xml("xl/worksheets/sheet1.xml").contains("tabSelected"));
    let data = xml("xl/worksheets/sheet2.xml");
    assert!(data.contains("<dimension ref=\"B2:D8\""));
    assert!(data.contains("tabSelected=\"1\""));
    assert_eq!(
        read_workbook_bytes::<Workbook>(&bytes)
            .unwrap()
            .sheet(1)
            .unwrap()
            .name(),
        "Data & results"
    );
}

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

fn fixture_with_cell_metadata(sheet: &str) -> Vec<u8> {
    let mut package = parts(&fixture(sheet));
    let path = "xl/_rels/workbook.xml.rels";
    let rels = std::str::from_utf8(&package[path]).unwrap().replace(
        "</Relationships>",
        r#"<Relationship Id="rIdCellMetadata" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata" Target="meta/cells.xml"/></Relationships>"#,
    );
    package.insert(path.into(), rels.into_bytes());
    let path = "[Content_Types].xml";
    let types = std::str::from_utf8(&package[path]).unwrap().replace(
        "</Types>",
        r#"<Override PartName="/xl/meta/cells.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml"/></Types>"#,
    );
    package.insert(path.into(), types.into_bytes());

    // Original fixture using Excel's one-based cm and t, and zero-based v.
    // https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/2fd4e47f-0965-4c60-95bd-cff980b6c325
    // https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.metadatarecord
    let metadata = r#"<s:metadata xmlns:s="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:d="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray" xmlns:other="urn:other">
      <s:metadataTypes count="2"><s:metadataType name="XLOTHER"/><s:metadataType name="XLDAPR" cellMeta="1"/></s:metadataTypes>
      <s:futureMetadata name="XLDAPR" count="2">
        <s:bk><s:extLst><s:ext uri="{BDBB8CDC-FA1E-496E-A857-3C3F30C029C3}"><other:dynamicArrayProperties fDynamic="1"/></s:ext></s:extLst></s:bk>
        <s:bk><s:extLst><s:ext uri="{BDBB8CDC-FA1E-496E-A857-3C3F30C029C3}"><d:dynamicArrayProperties fDynamic="true" fCollapsed="0"/></s:ext></s:extLst></s:bk>
      </s:futureMetadata>
      <s:futureMetadata name="XLOTHER" count="1"><s:bk/></s:futureMetadata>
      <s:cellMetadata count="3">
        <s:bk><s:rc t="1" v="0"/></s:bk>
        <s:bk><s:rc t="2" v="1"/></s:bk>
        <s:bk><s:rc t="2" v="0"/></s:bk>
      </s:cellMetadata>
    </s:metadata>"#;
    package.insert("xl/meta/cells.xml".into(), metadata.as_bytes().to_vec());
    pack(package)
}

const MIXED_ARRAYS: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
    <row r="1">
      <c r="A1" cm="1"><f t="array" ref="A1:A2">{1;2}</f><v>1</v></c>
      <c r="C1" cm="2"><f t="array" ref="C1:C2">{3;4}</f><v>3</v></c>
      <c r="E1" cm="3"><f t="array" ref="E1">{5}</f><v>5</v></c>
      <c r="G1"><f>3+4</f><v>100</v></c>
    </row>
    <row r="2"><c r="A2"><v>2</v></c><c r="C2"><v>4</v></c></row>
  </sheetData></worksheet>"#;

/// Collect accepted workbook records and optionally reject an array child.
#[derive(Default)]
struct ArrayRecordSink {
    records: Vec<WorkbookRecord>,
    rejected_child: Option<CellAddress>,
}

impl WorkbookSink for ArrayRecordSink {
    type Error = CellAddress;

    fn record(&mut self, record: WorkbookRecord) -> Result<(), Self::Error> {
        if let WorkbookRecord::ArrayCell { address, .. } = &record
            && Some(*address) == self.rejected_child
        {
            return Err(*address);
        }
        self.records.push(record);
        Ok(())
    }
}

#[test]
fn invalid_array_relationships_fail_before_the_sheet_reaches_the_sink() {
    for (replacement, expected) in [
        (
            MIXED_ARRAYS.replace("A1:A2", "B1:B2"),
            WorkbookReadError::InvalidArrayFormulaCacheRange,
        ),
        (
            MIXED_ARRAYS.replace(r#"<c r="A2"><v>2</v></c>"#, r#"<c r="A1"><v>2</v></c>"#),
            WorkbookReadError::ArrayCacheHasNoFormulaAnchor,
        ),
        (
            MIXED_ARRAYS.replace(
                r#"<c r="A2"><v>2</v></c>"#,
                r#"<c r="A2"><f>1+1</f><v>2</v></c>"#,
            ),
            WorkbookReadError::ArrayCacheOverlapsAnAuthoredFormula,
        ),
        (
            MIXED_ARRAYS.replace("A1:A2", "A1:C2"),
            WorkbookReadError::OverlappingArrayFormulaCacheRanges,
        ),
    ] {
        let mut sink = ArrayRecordSink::default();
        assert!(
            matches!(
                read_workbook_bytes_into(
                    &fixture_with_cell_metadata(&replacement),
                    ReadOptions::default(),
                    &mut sink,
                ),
                Err(ReadIntoError::Codec(IoError::Read(error))) if error == expected
            ),
            "{expected:?}"
        );
        assert!(matches!(
            sink.records.as_slice(),
            [WorkbookRecord::Workbook { .. }]
        ));
    }
}

#[test]
fn saved_array_records_keep_sink_order_and_stop_after_a_rejected_child() {
    let source = MIXED_ARRAYS.replace("A1:A2", "A1:B3").replace(
        "</sheetData>",
        r#"<row r="3"><c r="A3"><v>8</v></c></row></sheetData>"#,
    );
    let bytes = fixture_with_cell_metadata(&source);
    let mut sink = ArrayRecordSink::default();
    let record_order = |records: &[WorkbookRecord]| {
        records
            .iter()
            .map(|record| match record {
                WorkbookRecord::Workbook { .. } => "workbook".into(),
                WorkbookRecord::Sheet { .. } => "sheet".into(),
                WorkbookRecord::Row { index, .. } => format!("row:{index}"),
                WorkbookRecord::Cell { address, .. } => format!("cell:{address}"),
                WorkbookRecord::Array { anchor, last, .. } => format!("array:{anchor}:{last}"),
                WorkbookRecord::ArrayCell {
                    address, anchor, ..
                } => format!("child:{address}:{anchor}"),
                WorkbookRecord::FileMetadata(_) => "metadata".into(),
                _ => panic!("unexpected record: {record:?}"),
            })
            .collect::<Vec<String>>()
    };
    let expected = [
        "workbook",
        "sheet",
        "row:0",
        "row:1",
        "row:2",
        "cell:A1",
        "cell:C1",
        "cell:E1",
        "cell:G1",
        "array:A1:B3",
        "array:C1:C2",
        "array:E1:E1",
        "child:A2:A1",
        "child:C2:C1",
        "child:A3:A1",
        "metadata",
    ];
    read_workbook_bytes_into(&bytes, ReadOptions::default(), &mut sink).unwrap();
    assert_eq!(record_order(&sink.records), expected);

    sink.records.clear();
    sink.rejected_child = Some(at("C2"));
    assert!(matches!(
        read_workbook_bytes_into(&bytes, ReadOptions::default(), &mut sink),
        Err(ReadIntoError::Sink(address)) if address == at("C2")
    ));
    assert_eq!(record_order(&sink.records), expected[..13]);
}

#[test]
fn fixed_and_dynamic_arrays_retain_kinds_through_xlsx_and_native_snapshots() {
    use poirot::model::SavedArrayKind::{Dynamic, Fixed};

    let book = Workbook::from_bytes(&fixture_with_cell_metadata(MIXED_ARRAYS)).unwrap();
    let bytes = book.save_xlsx().to_buffer().unwrap();
    let package = parts(&bytes);
    let xml = std::str::from_utf8(&package["xl/worksheets/sheet1.xml"]).unwrap();
    assert!(xml.contains(r#"<c r="A1"><f t="array" ref="A1:A2">"#));
    assert!(xml.contains(r#"<c r="C1" cm="1"><f t="array" ref="C1:C2">"#));
    assert!(xml.contains(r#"<c r="E1"><f t="array" ref="E1:E1">"#));
    assert_eq!(xml.matches("cm=").count(), 1);
    let metadata = std::str::from_utf8(&package["xl/metadata.xml"]).unwrap();
    assert!(metadata.contains(r#"<rc t="1" v="0"/>"#));
    assert!(metadata.contains(r#"fDynamic="1""#));
    assert!(!package.contains_key("xl/meta/cells.xml"));

    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_artifact()
        .into_parts()
        .0;
    let reimported = Workbook::from_bytes(&bytes).unwrap();
    for book in [&book, &restored, &reimported] {
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.saved_array_kind(at("A1")), Some(Fixed));
        assert_eq!(sheet.saved_array_kind(at("C1")), Some(Dynamic));
        assert_eq!(sheet.saved_array_kind(at("E1")), Some(Fixed));
        assert_eq!(sheet.spill_extent(at("A1")), Some(at("A2")));
        assert_eq!(sheet.spill_owner(at("A2")), Some(at("A1")));
        assert_eq!(sheet.get("A2").unwrap().unwrap().value, 2.0.into());
        assert_eq!(sheet.get("C2").unwrap().unwrap().value, 4.0.into());
    }

    let mut fixed_only = restored;
    fixed_only.sheet_mut(0).unwrap().remove("C1").unwrap();
    let bytes = fixed_only.save_xlsx().to_buffer().unwrap();
    assert!(!parts(&bytes).contains_key("xl/metadata.xml"));
}

#[test]
fn fixed_arrays_recalculate_into_their_declared_xlsx_rectangles() {
    use poirot::model::{CellError, SavedArrayKind};

    // Microsoft documents clipping and #N/A padding for legacy CSE arrays.
    // https://support.microsoft.com/en-us/excel/dynamic-array-formulas-vs-legacy-cse-array-formulas
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
        <row r="1">
          <c r="A1"><v>5</v></c>
          <c r="B1"><f t="array" ref="B1:B2">A1+{0;1}</f><v>2</v></c>
          <c r="D1"><f t="array" ref="D1:D3">{7;9}</f><v>1</v></c>
          <c r="G1"><f t="array" ref="G1:G2">{10;20;30}</f><v>1</v></c>
          <c r="H1"><f>ROWS(_xlfn.ANCHORARRAY(B1))</f><v>2</v></c>
        </row>
        <row r="2"><c r="B2"><v>3</v></c><c r="D2"><v>1</v></c><c r="G2"><v>1</v></c></row>
        <row r="3"><c r="G3"><v>99</v></c></row>
        </sheetData></worksheet>"#;
    let mut book = Workbook::from_bytes(&fixture(xml)).unwrap();
    assert_eq!(
        book.stored_cell("Data", "B2").unwrap().unwrap().value,
        3.0.into()
    );
    assert!(book.stored_cell("Data", "D3").unwrap().is_none());
    {
        let mut evaluation = book.evaluation().build().unwrap();
        let child = evaluation.target("Data!D3").unwrap();
        assert_eq!(
            evaluation.cell(child).unwrap(),
            CellValue::Error(CellError::NA)
        );
    }

    book.recalculate().unwrap();
    let reopened = Workbook::from_bytes(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_artifact()
        .into_parts()
        .0;
    for workbook in [&book, &reopened, &restored] {
        for (address, value) in [
            ("B1", 5.0.into()),
            ("B2", 6.0.into()),
            ("D1", 7.0.into()),
            ("D2", 9.0.into()),
            ("D3", CellValue::Error(CellError::NA)),
            ("G1", 10.0.into()),
            ("G2", 20.0.into()),
            ("G3", 99.0.into()),
            ("H1", CellValue::Error(CellError::Ref)),
        ] {
            assert_eq!(
                workbook
                    .stored_cell("Data", address)
                    .unwrap()
                    .unwrap()
                    .value,
                value
            );
        }
        let sheet = workbook.sheet(0).unwrap();
        for (anchor, last) in [("B1", "B2"), ("D1", "D3"), ("G1", "G2")] {
            assert_eq!(
                sheet.saved_array_kind(at(anchor)),
                Some(SavedArrayKind::Fixed)
            );
            assert_eq!(sheet.spill_extent(at(anchor)), Some(at(last)));
        }
    }
}

#[test]
fn an_uncached_fixed_rectangle_blocks_an_intersecting_dynamic_array() {
    use poirot::model::CellError;

    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
        <row r="1"><c r="C1"><f>_xlfn.SEQUENCE(3)</f></c></row>
        <row r="2"><c r="B2"><f t="array" ref="B2:D2">{4,8,12}</f></c></row>
        </sheetData></worksheet>"#;
    let mut book = Workbook::from_bytes(&fixture(xml)).unwrap();
    assert!(book.stored_cell("Data", "C2").unwrap().is_none());
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_artifact()
        .into_parts()
        .0;
    let blocked = CellValue::Error(CellError::Spill);
    for workbook in [&book, &restored] {
        for order in [
            [("Data!C1", blocked.clone()), ("Data!C2", 8.0.into())],
            [("Data!C2", 8.0.into()), ("Data!C1", blocked.clone())],
        ] {
            let mut evaluation = workbook.evaluation().build().unwrap();
            for (address, value) in order {
                let target = evaluation.target(address).unwrap();
                assert_eq!(evaluation.cell(target).unwrap(), value);
            }
        }
    }
    book.recalculate().unwrap();
    assert_eq!(
        book.stored_cell("Data", "C1").unwrap().unwrap().value,
        blocked
    );
    assert_eq!(
        book.stored_cell("Data", "C2").unwrap().unwrap().value,
        8.0.into()
    );
}

#[test]
fn saved_dynamic_rectangles_do_not_add_fixed_ownership_scan_work() {
    let profiles = [false, true].map(|saved_geometry| {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_sheet("Data").unwrap();
        for row in 0..50 {
            let anchor = CellAddress { row, col: 0 };
            sheet.set_formula(anchor, "SEQUENCE(1,2)").unwrap();
            if saved_geometry {
                let last = CellAddress { row, col: 1 };
                sheet
                    .set_spill_extent(anchor, last, "SEQUENCE(1,2)")
                    .unwrap();
            }
        }
        let mut evaluation = workbook.evaluation().profiling(true).build().unwrap();
        for row in 1..=50 {
            let target = evaluation.target(&format!("Data!B{row}")).unwrap();
            assert_eq!(evaluation.cell(target).unwrap(), 2.0.into());
        }
        let usage = evaluation.finish().usage.unwrap();
        (usage.sparse_entries, usage.work_units)
    });
    assert_eq!(profiles[0], profiles[1]);
}

#[test]
fn scalar_intersection_rejects_fixed_arrays_and_keeps_saved_values() {
    use poirot::calculation::{Evaluation, EvaluationError, EvaluationPolicy, EvaluationTarget};
    use poirot::eval::{ArrayResultPolicy, CapabilityId, EvaluationReasonError};

    let book = Workbook::from_bytes(&fixture_with_cell_metadata(MIXED_ARRAYS)).unwrap();
    let mut run = Evaluation::with_workbook(&book)
        .policy(EvaluationPolicy {
            arrays: ArrayResultPolicy::ScalarIntersection,
            ..EvaluationPolicy::default()
        })
        .build()
        .unwrap();
    assert!(matches!(
        run.cell(EvaluationTarget {
            sheet: 0,
            address: at("A1")
        }),
        Err(EvaluationError::UnsupportedCapability {
            capability: CapabilityId::ArrayEvaluation,
            reason: EvaluationReasonError::FixedArrayEvaluation,
            ..
        })
    ));
    assert_eq!(
        book.stored_cell("Data", "A2").unwrap().unwrap().value,
        2.0.into()
    );
}

#[test]
fn trust_saved_restores_complete_fixed_arrays_and_rejects_invalid_caches() {
    use poirot::calculation::{EvaluationContext, EvaluationError, EvaluationPolicy};
    use poirot::eval::{EvaluationReasonError, ProducerPolicy};

    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
        <row r="1"><c r="A1"><f t="array" ref="A1:A2">{1;2}</f><v>11</v></c></row>
        <row r="2"><c r="A2"><v>22</v></c></row>
        </sheetData></worksheet>"#;
    let book = Workbook::from_bytes(&fixture(xml)).unwrap();
    let policy = EvaluationPolicy {
        producers: ProducerPolicy::TrustSaved,
        ..EvaluationPolicy::default()
    };
    let mut trusted = book.evaluation().policy(policy.clone()).build().unwrap();
    let anchor = trusted.target("Data!A1").unwrap();
    let child = trusted.target("Data!A2").unwrap();
    assert_eq!(trusted.cell(child).unwrap(), 22.0.into());
    assert_eq!(trusted.cell(anchor).unwrap(), 11.0.into());

    let incomplete =
        Workbook::from_bytes(&fixture(&xml.replace(r#"<c r="A2"><v>22</v></c>"#, ""))).unwrap();
    let mut trusted = incomplete
        .evaluation()
        .policy(policy.clone())
        .build()
        .unwrap();
    assert!(matches!(
        trusted.cell(anchor),
        Err(EvaluationError::UnsupportedCapability {
            reason:
                EvaluationReasonError::CallerTrustedSavedSpillIsIncompleteOrLacksDeclaredGeometry,
            ..
        })
    ));

    let mut overlay = book.overlay().policy(policy).build().unwrap();
    overlay.set_value(child, 33.0).unwrap();
    let context = EvaluationContext::default();
    assert!(matches!(
        overlay.evaluation(&context).unwrap().cell(anchor),
        Err(EvaluationError::UnsupportedCapability {
            reason: EvaluationReasonError::CallerTrustedSavedSpillHasAnEditedChild,
            ..
        })
    ));
}

#[test]
fn dangling_array_cell_metadata_is_a_read_error() {
    let sheet = MIXED_ARRAYS.replace(r#"cm="2""#, r#"cm="4""#);
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture_with_cell_metadata(&sheet)),
        Err(poirot_io::IoError::Read(
            poirot_io::WorkbookReadError::InvalidArrayCellMetadata
        ))
    ));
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

#[test]
fn enabled_iteration_is_reported_without_enabling_circular_calculation() {
    use poirot::CellError;
    use poirot::files::ImportDiagnosticKind;

    // Locally authored OOXML: the fixed point of (x+1)/2 is 1. CT_CalcPr's
    // iterate attribute is an XML boolean whose default is false (ECMA-376).
    let mut source = Workbook::new();
    source
        .add_sheet("Data")
        .unwrap()
        .set_formula_with_cached_value("A1", "(A1+1)/2", 1.0.into())
        .unwrap();
    let original = parts(&source.save_xlsx().to_buffer().unwrap());
    for (attribute, enabled) in [
        ("iterate=\"1\"", true),
        ("iterate=\"true\"", true),
        ("iterate=\"0\"", false),
        ("iterate=\"false\"", false),
        ("", false),
    ] {
        let mut package = original.clone();
        let xml = String::from_utf8(package["xl/workbook.xml"].clone()).unwrap();
        package.insert(
            "xl/workbook.xml".into(),
            xml.replace("<calcPr ", &format!("<calcPr {attribute} "))
                .into_bytes(),
        );
        let mut book = Workbook::from_bytes(&pack(package)).unwrap();
        let warnings = &book.file_metadata.as_ref().unwrap().import_warnings;
        assert_eq!(
            warnings.iter().any(
                |warning| warning.kind == ImportDiagnosticKind::RepresentationLoss
                    && warning.detail.contains("iterative calculation")
            ),
            enabled,
            "{attribute}: {warnings:?}"
        );
        assert_eq!(
            book.sheet(0).unwrap().get(at("A1")).unwrap().unwrap().value,
            CellValue::Number(1.)
        );
        book.recalculate().unwrap();
        assert_eq!(
            book.sheet(0).unwrap().get(at("A1")).unwrap().unwrap().value,
            CellValue::Error(CellError::Ref)
        );
    }
}
