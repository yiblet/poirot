//! Original SpreadsheetML fixtures for typed worksheet record import.
use poirot::model::{CellValue, Workbook};
use poirot_io::{
    IoError, ReadIntoError, ReadOptions, WorkbookReadError, XmlCodecError, read_workbook_bytes,
    read_workbook_bytes_into, write_xlsx_to_buffer,
};
use std::io::{Cursor, Read, Write};

fn package_with_sheet(sheet: &str) -> Vec<u8> {
    package_with_sheets(&[sheet], None)
}

fn package_with_sheets(sheets: &[&str], workbook: Option<&str>) -> Vec<u8> {
    let mut book = Workbook::new();
    let worksheet_parts: Vec<_> = (1..=sheets.len())
        .map(|index| {
            book.add_sheet(format!("Data{index}")).unwrap();
            format!("xl/worksheets/sheet{index}.xml")
        })
        .collect();
    let source = write_xlsx_to_buffer(&book).unwrap();
    let mut source = zip::ZipArchive::new(Cursor::new(source)).unwrap();
    let mut target = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut part = source.by_index(index).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut contents = Vec::new();
        part.read_to_end(&mut contents).unwrap();
        target
            .start_file(&name, zip::write::SimpleFileOptions::default())
            .unwrap();
        let replacement = if name == "xl/workbook.xml" {
            workbook.map(str::as_bytes)
        } else {
            worksheet_parts
                .iter()
                .zip(sheets)
                .find(|(path, _)| name == path.as_str())
                .map(|(_, sheet)| sheet.as_bytes())
        };
        target.write_all(replacement.unwrap_or(&contents)).unwrap();
    }
    target.finish().unwrap().into_inner()
}

#[test]
fn worksheet_xml_preserves_blank_cache_and_normalized_formula() {
    // XML 1.0 §2.11 normalizes CRLF and CR to LF. SpreadsheetML CT_Cell
    // keeps absent v distinct from a present empty string value.
    let bytes = package_with_sheet(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"/><c r=\"B1\" t=\"str\"><f>IF(1,\r\n\"x\",\"y\")</f></c><c r=\"C1\" t=\"str\"><f>\"\"</f><v></v></c><c r=\"D1\" t=\"inlineStr\"><is><t>_xD800_</t></is></c></row></sheetData></worksheet>",
    );
    let book = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.get("A1").unwrap().unwrap().value, CellValue::Blank);
    let missing = sheet.get("B1").unwrap();
    assert_eq!(missing.unwrap().value, CellValue::Blank);
    assert_eq!(
        missing.unwrap().formula.as_deref(),
        Some("IF(1,\n\"x\",\"y\")")
    );
    assert_eq!(
        sheet
            .get("C1")
            .unwrap()
            .unwrap()
            .value
            .text_ref()
            .unwrap()
            .units()
            .collect::<Vec<_>>(),
        Vec::<u16>::new()
    );
    assert_eq!(
        sheet
            .get("D1")
            .unwrap()
            .unwrap()
            .value
            .text_ref()
            .unwrap()
            .units()
            .collect::<Vec<_>>(),
        vec![0xd800]
    );
    let restored =
        read_workbook_bytes::<poirot::model::Workbook>(&write_xlsx_to_buffer(&book).unwrap())
            .unwrap();
    assert_eq!(restored.sheet(0).unwrap(), sheet);
}

#[test]
fn empty_ordinary_formula_is_a_typed_error() {
    for formula in ["", " ", " = "] {
        let bytes = package_with_sheet(&format!(
            "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"><f>{formula}</f><v>1</v></c></row></sheetData></worksheet>"
        ));
        assert!(read_workbook_bytes::<poirot::model::Workbook>(&bytes).is_err());
    }
}

#[test]
fn ordinary_formula_uses_model_source_normalization() {
    let bytes = package_with_sheet(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\"><f> = 1+2 </f><v>3</v></c></row></sheetData></worksheet>",
    );
    let book = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    assert_eq!(
        book.sheet(0)
            .unwrap()
            .get("A1")
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("1+2")
    );
}

#[test]
fn worksheet_decode_skips_extension_content_instead_of_treating_it_as_cells() {
    let bytes = package_with_sheet(
        r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:ext="urn:fixture">
            <x:sheetData><x:row>
                <ext:c r="B1"><x:v>99</x:v></ext:c>
                <x:c><x:f>2+3</x:f><x:v>5</x:v><x:extLst><x:c r="C1"><x:v>99</x:v></x:c></x:extLst></x:c>
                <x:c t="e"><x:v>#CALC!</x:v></x:c>
            </x:row></x:sheetData>
            <x:extLst><x:row r="99"><x:c r="A99"><x:v>99</x:v></x:c></x:row></x:extLst>
        </x:worksheet>"#,
    );
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet(0).unwrap();
    let formula = sheet.get("A1").unwrap().unwrap();
    assert_eq!(formula.value, CellValue::Number(5.0));
    assert_eq!(formula.formula.as_deref(), Some("2+3"));
    assert_eq!(
        sheet.get("B1").unwrap().unwrap().value,
        CellValue::Error(poirot::model::CellError::Calc),
    );
    assert_eq!(sheet.cells().len(), 2);
    assert_eq!(sheet.row_indices().collect::<Vec<_>>(), [0]);
}

#[test]
fn malformed_numeric_cache_returns_a_typed_xml_error() {
    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c t="n"><v>bad</v></c></row></sheetData></worksheet>"#,
    );
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(poirot_io::IoError::Xml(poirot_io::XmlCodecError::Number(_)))
    ));
}

#[test]
fn worksheet_import_preserves_untyped_text_and_numeric_values() {
    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row>
                <c><v>  text _x0041_  </v></c>
                <c><v>12.5</v></c>
                <c><f>"cached"</f><v>cached</v></c>
                <c><v> 12.5 </v></c>
                <c><f>" "</f><v>   </v></c>
                <c><v/></c>
                <c t="n"><v> 12.5 </v></c>
            </row></sheetData>
        </worksheet>"#,
    );
    // The legacy reader kept untyped nonnumeric values as literal text.
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(
        sheet.get("A1").unwrap().unwrap().value,
        CellValue::Text("  text _x0041_  ".into()),
    );
    assert_eq!(
        sheet.get("B1").unwrap().unwrap().value,
        CellValue::Number(12.5)
    );
    let cached = sheet.get("C1").unwrap().unwrap();
    assert_eq!(cached.formula.as_deref(), Some("\"cached\""));
    assert_eq!(cached.value, CellValue::Text("cached".into()));
    assert_eq!(
        sheet.get("D1").unwrap().unwrap().value,
        CellValue::Text(" 12.5 ".into()),
    );
    let cached_spaces = sheet.get("E1").unwrap().unwrap();
    assert_eq!(cached_spaces.formula.as_deref(), Some("\" \""));
    assert_eq!(cached_spaces.value, CellValue::Text("   ".into()));
    assert_eq!(sheet.get("F1").unwrap().unwrap().value, CellValue::Blank);
    assert_eq!(
        sheet.get("G1").unwrap().unwrap().value,
        CellValue::Number(12.5),
    );
}

#[test]
fn worksheet_import_preserves_legacy_boolean_spellings_and_empty_caches() {
    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row>
                <c t="b"><v> TRUE </v></c>
                <c t="b"><v>FaLsE</v></c>
                <c t="b"><v>true</v></c>
                <c t="b"><v>0</v></c>
                <c t="b"><f>TRUE()</f><v/></c>
                <c t="b"><v>   </v></c>
                <c t="b"><v>1</v></c>
                <c t="b"/>
            </row></sheetData>
        </worksheet>"#,
    );
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet(0).unwrap();
    for (address, expected) in [
        ("A1", CellValue::Boolean(true)),
        ("B1", CellValue::Boolean(false)),
        ("C1", CellValue::Boolean(true)),
        ("D1", CellValue::Boolean(false)),
        ("E1", CellValue::Blank),
        ("F1", CellValue::Blank),
        ("G1", CellValue::Boolean(true)),
        ("H1", CellValue::Blank),
    ] {
        assert_eq!(sheet.get(address).unwrap().unwrap().value, expected);
    }
    assert_eq!(
        sheet.get("E1").unwrap().unwrap().formula.as_deref(),
        Some("TRUE()"),
    );
}

#[test]
fn worksheet_import_rejects_malformed_boolean_values() {
    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row><c t="b"><v>yes</v></c></row></sheetData></worksheet>"#,
    );
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(poirot_io::IoError::Read(
            poirot_io::WorkbookReadError::InvalidCellBoolean { input }
        )) if input == "yes"
    ));
}

#[test]
fn worksheet_import_accepts_explicitly_empty_sheet_data() {
    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
    );
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert!(book.sheet(0).unwrap().cells().is_empty());
}

#[test]
fn worksheet_import_reports_missing_sheet_data_before_emitting_sheet() {
    for content in ["", "<ext:sheetData/>"] {
        let bytes = package_with_sheet(&format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:ext="urn:fixture">{content}</worksheet>"#,
        ));
        let mut sink = Workbook::new();
        assert!(matches!(
            read_workbook_bytes_into(&bytes, ReadOptions::default(), &mut sink),
            Err(ReadIntoError::Codec(IoError::Read(
                WorkbookReadError::MissingWorksheetData
            )))
        ));
        assert!(sink.sheets().is_empty());
    }
}

#[test]
fn worksheet_import_validates_trailing_xml_before_emitting_sheet() {
    let fixture = |tail| {
        package_with_sheet(&format!(
            concat!(
                r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
                r#"<sheetData><row><c><v>42</v></c></row></sheetData></worksheet>{}"#,
            ),
            tail
        ))
    };
    let accepted = fixture(" \t\r\n<!-- end of worksheet --><?é\u{301}-2 end?><?\u{10000}?>\n");
    let book = read_workbook_bytes::<Workbook>(&accepted).unwrap();
    assert_eq!(
        book.sheet(0).unwrap().get("A1").unwrap().unwrap().value,
        CellValue::Number(42.)
    );

    for tail in [
        "<extra/>",
        "text",
        "&#x20;",
        "<![CDATA[ ]]>",
        "<??>",
        "<?123?>",
        "<?bad/name?>",
        "<?\u{301}start?>",
        "<?\u{f0000}?>",
        "<?target \u{1}?>",
        "<!-- \u{1} -->",
    ] {
        let mut sink = Workbook::new();
        assert!(
            matches!(
                read_workbook_bytes_into(&fixture(tail), ReadOptions::default(), &mut sink),
                Err(ReadIntoError::Codec(IoError::Xml(
                    XmlCodecError::UnexpectedWorksheetDocumentTail
                )))
            ),
            "{tail}"
        );
        assert!(sink.sheets().is_empty());
    }
    for tail in ["<!-- truncated", "<!-- bad -- comment -->", "<?truncated"] {
        let mut sink = Workbook::new();
        assert!(
            matches!(
                read_workbook_bytes_into(&fixture(tail), ReadOptions::default(), &mut sink),
                Err(ReadIntoError::Codec(IoError::Xml(XmlCodecError::Parse(_))))
            ),
            "{tail}"
        );
        assert!(sink.sheets().is_empty());
    }
}

#[test]
fn worksheet_import_reads_cells_without_a_usable_dimension() {
    for dimension in ["", r#"<dimension ref="A1"/>"#, r#"<dimension ref="A0:"/>"#] {
        let bytes = package_with_sheet(&format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
                {dimension}<sheetData><row r="4"><c r="C4"><v>72</v></c></row></sheetData>
            </worksheet>"#,
        ));
        let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        let sheet = book.sheet(0).unwrap();
        assert_eq!(sheet.row_indices().collect::<Vec<_>>(), [3]);
        assert_eq!(sheet.cells().len(), 1);
        assert_eq!(
            sheet.get("C4").unwrap().unwrap().value,
            CellValue::Number(72.)
        );
    }
}

#[test]
fn shared_formulas_translate_from_the_master_cell_despite_an_unusable_range() {
    for range in ["", "A0:", "C2:C3"] {
        let bytes = package_with_sheet(&format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
                <sheetData>
                    <row r="1"><c r="B1"><f t="shared" si="7"/><v>10</v></c></row>
                    <row r="2"><c r="B2"><f t="shared" si="7" ref="{range}">A1+$A$1</f></c></row>
                    <row r="3"><c r="B3"><f t="shared" si="7"/><v>30</v></c></row>
                </sheetData>
            </worksheet>"#,
        ));
        let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        let sheet = book.sheet(0).unwrap();
        for (address, expected, cache) in [
            ("B1", "#REF!+$A$1", CellValue::Number(10.)),
            ("B2", "A1+$A$1", CellValue::Blank),
            ("B3", "A2+$A$1", CellValue::Number(30.)),
        ] {
            let cell = sheet.get(address).unwrap().unwrap();
            assert_eq!(cell.formula.as_deref(), Some(expected));
            assert_eq!(cell.value, cache);
        }
    }
}

#[test]
fn shared_formulas_report_missing_and_duplicate_masters() {
    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row><c><f t="shared" si="7"/><v>10</v></c></row></sheetData>
        </worksheet>"#,
    );
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(IoError::Read(WorkbookReadError::SharedFormulaHasNoMaster))
    ));

    let bytes = package_with_sheet(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row>
                <c r="A1"><f t="shared" si="7" ref="A1:C1">A2</f></c>
                <c r="B1"><f t="shared" si="7" ref="B1:C1">A3</f></c>
                <c r="C1"><f t="shared" si="7"/></c>
            </row></sheetData>
        </worksheet>"#,
    );
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(IoError::Read(
            WorkbookReadError::DuplicateSharedFormulaMaster { index: 7 }
        ))
    ));
}

#[test]
fn shared_formula_indices_are_local_to_the_worksheet() {
    let worksheet = |master| {
        format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
                <sheetData><row>
                    <c r="A1"><f t="shared" si="7" ref="A1:B1">{master}</f></c>
                    <c r="B1"><f t="shared" si="7"/></c>
                </row></sheetData>
            </worksheet>"#,
        )
    };
    let bytes = package_with_sheets(&[&worksheet("C2"), &worksheet("D3")], None);
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    for (index, expected) in [(0, "D2"), (1, "E3")] {
        let sheet = book.sheet(index).unwrap();
        let follower = sheet.get("B1").unwrap().unwrap();
        assert_eq!(follower.formula.as_deref(), Some(expected));
    }
}

#[test]
fn worksheet_text_combines_xml_events_without_losing_literal_data() {
    // XML 1.0 normalizes literal CR/CRLF in text and CDATA. Character
    // references are resolved after that normalization (sections 2.11 and 4.6).
    let worksheet = concat!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
            <sheetData><row>
                <c t="str"><f>&quot;<![CDATA[<&>]]>&quot;<!--formula-->&amp;<?fixture split?>&#34;right&#x22;</f><v>  first"#,
        "\r\n<![CDATA[second\r<&amp;]]>",
        r#"<!--cache-->&#13;&amp;lt;  </v></c>
                <c t="n"><v>1<![CDATA[2]]>.&#53;</v></c>
                <c t="inlineStr"><is><t xml:space="preserve"> <![CDATA[&lt;<x>]]>&#x1F600;<!--text-->&apos; </t></is></c>
                <c t="inlineStr"><is><r><t>one<![CDATA[&]]></t></r><r><t>&lt;two&gt;</t></r></is></c>
            </row></sheetData>
        </worksheet>"#,
    );
    let book = read_workbook_bytes::<Workbook>(&package_with_sheet(worksheet)).unwrap();
    let sheet = book.sheet(0).unwrap();
    let formula = sheet.get("A1").unwrap().unwrap();
    assert_eq!(formula.formula.as_deref(), Some(r#""<&>"&"right""#));
    assert_eq!(
        formula.value,
        CellValue::Text("  first\nsecond\n<&amp;\r&lt;  ".into()),
    );
    assert_eq!(
        sheet.get("B1").unwrap().unwrap().value,
        CellValue::Number(12.5)
    );
    assert_eq!(
        sheet.get("C1").unwrap().unwrap().value,
        CellValue::Text(" &lt;<x>😀' ".into()),
    );
    assert_eq!(
        sheet.get("D1").unwrap().unwrap().value,
        CellValue::Text("one&<two>".into()),
    );
}

#[test]
fn defined_names_decode_text_events_and_ignore_comments() {
    let workbook = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
        xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
            <sheets><sheet name="Data1" sheetId="1" r:id="rId1"/></sheets>
            <definedNames><definedName name="Useful">Data1!<![CDATA[$A]]><!--name-->&#36;1</definedName></definedNames>
        </workbook>"#;
    let worksheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let bytes = package_with_sheets(&[worksheet], Some(workbook));
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(
        book.defined_name("Useful", 0).unwrap().formula,
        "Data1!$A$1"
    );
}

#[test]
fn worksheet_text_reports_unexpected_elements_and_invalid_references() {
    let bytes = |content| {
        package_with_sheet(&format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
                <sheetData><row><c t="str"><v>{content}</v></c></row></sheetData>
            </worksheet>"#,
        ))
    };
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes("a<nested/>b")),
        Err(IoError::Xml(XmlCodecError::UnexpectedSpreadsheetTextContent { element })) if element == "v"
    ));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes("&unknown;")),
        Err(IoError::Xml(XmlCodecError::UnknownSpreadsheetTextEntity { name })) if name == "unknown"
    ));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes("&#xzz;")),
        Err(IoError::Xml(XmlCodecError::Parse(_)))
    ));
}
