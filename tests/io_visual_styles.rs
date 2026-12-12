//! Independently handwritten OOXML fixtures, not exported snapshots or third-party data.
//! Semantics: Microsoft CellFormat/ForegroundColor/FontSize documentation and
//! MS-OE376 2.1.747 (apply flags govern future named-style propagation):
//! https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/59922f8b-0edc-4e93-a822-9f22254aec46
use poirot::model::*;
use poirot_io::{
    IoError, ReadOptions, WriteOptions, read_workbook_bytes, read_workbook_bytes_with_options,
    write_xlsx_to_buffer, write_xlsx_to_buffer_with_options,
};
use std::{
    io::{Cursor, Read, Write},
    sync::Arc,
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const THEME: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Handwritten &amp; local"><a:themeElements><a:clrScheme name="Colors"><a:accent1><a:srgbClr val="123456"/></a:accent1></a:clrScheme><a:fontScheme name="Fonts"/><a:fmtScheme name="Formats"/></a:themeElements></a:theme>"#;
const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="201" formatCode="0.000&amp;&quot; kg&quot;"/></numFmts><fonts count="999999999999999999999"><font><name val="Base"/><sz val="10"/></font><font><name val="Example &amp; Font"/><sz val="11.5"/><b/><i val="true"/><u val="double"/><strike/><color rgb="80123456"/><scheme val="minor"/><family val="2"/><charset val="1"/></font><font><color indexed="0"/></font></fonts><fills><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="solid"><fgColor theme="4" tint="0.25"/><bgColor indexed="1"/></patternFill></fill></fills><borders><border/><border><left style="thin"><color rgb="FFABCDEF"/></left><right style="double"><color auto="1"/></right><top style="dashed"><color indexed="0"/></top><bottom style="mediumDashDot"><color theme="5" tint="-0.5"/></bottom></border></borders><cellStyleXfs><xf fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf fontId="0"/><xf fontId="1" fillId="1" borderId="1" numFmtId="201" xfId="0" applyFont="0"><alignment horizontal="centerContinuous" vertical="top" wrapText="1" shrinkToFit="true" textRotation="135" indent="2" readingOrder="2"/></xf><xf fontId="2"/></cellXfs><colors><indexedColors><rgbColor rgb="FF112233"/><rgbColor rgb="FF445566"/></indexedColors></colors></styleSheet>"#;
const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>3</v></c><c r="B1" s="1"><v>17</v></c><c r="C1" s="1"/><c r="D1" s="1"><f>B1+1</f><v>18</v></c><c r="E1" s="2"><v>2</v></c></row></sheetData></worksheet>"#;

/// Package handwritten parts at deliberately nonconventional OPC paths.
fn fixture(styles: &str, sheet: &str, theme: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, xml) in [
        (
            "_rels/.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="book" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="documents/book.xml"/></Relationships>"#,
        ),
        (
            "documents/_rels/book.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="cells" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="../data/cells.xml"/><Relationship Id="styles" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="../format/styles.xml"/><Relationship Id="theme" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../look/custom.xml"/></Relationships>"#,
        ),
        (
            "documents/book.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Data" sheetId="1" r:id="cells"/></sheets></workbook>"#,
        ),
        ("data/cells.xml", sheet),
        ("format/styles.xml", styles),
        ("look/custom.xml", theme),
    ] {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
/// Read a generated XML part for independent structural assertions.
fn part(bytes: &[u8], name: &str) -> String {
    let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    z.by_name(name).unwrap().read_to_string(&mut out).unwrap();
    out
}
/// Borrow one fixture cell.
fn cell<'a>(book: &'a Workbook, address: &str) -> &'a Cell {
    book.sheet(0).unwrap().get(address).unwrap().unwrap()
}

#[test]
fn explicit_general_cells_keep_their_style_with_a_formatted_workbook_default() {
    let mut book = Workbook::new();
    let formatted = CellStyle {
        number_format: Some("0.000".into()),
        ..CellStyle::default()
    };
    book.style_context = StyleContext::default().with_default_style(formatted.clone());
    let sheet = book.add_sheet("Data").unwrap();
    sheet.set_value("A1", 2.).unwrap();
    sheet.set("B1", Cell::default()).unwrap();
    sheet.set_value("C1", 2.).unwrap();
    sheet.set_style("C1", formatted.clone()).unwrap();

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(reopened.style_context.default_style(), &formatted);
    for address in ["A1", "B1", "C1"] {
        assert_eq!(cell(&reopened, address), cell(&book, address), "{address}");
    }
}

#[test]
fn handwritten_components_context_default_blank_and_formula_are_preserved() {
    let mut book =
        read_workbook_bytes::<poirot::model::Workbook>(&fixture(STYLES, SHEET, THEME)).unwrap();
    assert_eq!(book.style_context.theme(), Some(THEME.as_bytes()));
    assert_eq!(
        book.style_context.indexed_palette(),
        &[[255, 17, 34, 51], [255, 68, 85, 102]]
    );
    assert_eq!(book.style_context.default_style(), &cell(&book, "A1").style);
    assert!(book.sheet(0).unwrap().get("F1").unwrap().is_none());
    let s = &cell(&book, "B1").style;
    assert_eq!(s.number_format.as_deref(), Some("0.000&\" kg\""));
    let format = s.number_format.as_ref().unwrap();
    for address in ["C1", "D1"] {
        assert!(std::sync::Arc::ptr_eq(
            format,
            cell(&book, address).style.number_format.as_ref().unwrap(),
        ));
    }
    let v = s.visual.as_deref().unwrap();
    let f = v.font.as_ref().unwrap();
    assert_eq!(f.name.as_deref(), Some("Example & Font"));
    assert_eq!(f.size.unwrap().get(), 11.5);
    assert!(f.bold && f.italic && f.strike);
    assert_eq!(f.underline, Some(Underline::Double));
    assert_eq!(
        f.color,
        Some(StyleColor {
            source: ColorSource::Argb([128, 18, 52, 86]),
            tint: None
        })
    );
    assert_eq!(f.scheme, Some(FontScheme::Minor));
    assert_eq!(f.family, Some(FontFamily::Swiss));
    assert_eq!(f.charset, Some(1));
    let fill = v.fill.as_ref().unwrap();
    assert_eq!(fill.pattern, PatternType::Solid);
    assert_eq!(
        fill.foreground,
        Some(StyleColor {
            source: ColorSource::Theme(ThemeColor::Accent1),
            tint: Some(Tint::new(0.25).unwrap())
        })
    );
    let b = v.borders.as_ref().unwrap();
    assert_eq!(b.left.as_ref().unwrap().line, Some(BorderLine::Thin));
    assert_eq!(
        b.right.as_ref().unwrap().color.unwrap().source,
        ColorSource::Automatic
    );
    assert_eq!(
        b.top.as_ref().unwrap().color.unwrap().source,
        ColorSource::Indexed(IndexedColor::new(0).unwrap())
    );
    assert_eq!(
        b.bottom.as_ref().unwrap().line,
        Some(BorderLine::MediumDashDot)
    );
    let a = v.alignment.as_ref().unwrap();
    assert_eq!(a.horizontal, Some(HorizontalAlignment::CenterContinuous));
    assert_eq!(a.vertical, Some(VerticalAlignment::Top));
    assert!(a.wrap_text && a.shrink_to_fit);
    assert_eq!(
        a.rotation,
        Some(TextRotation::Degrees(RotationDegrees::new(-45).unwrap()))
    );
    assert_eq!(a.indent, 2);
    assert_eq!(a.reading_order, Some(ReadingOrder::RightToLeft));
    assert_eq!(cell(&book, "C1").value, CellValue::Blank);
    assert_eq!(cell(&book, "D1").formula.as_deref(), Some("B1+1"));
    assert!(Arc::ptr_eq(
        s.visual.as_ref().unwrap(),
        cell(&book, "C1").style.visual.as_ref().unwrap()
    ));
    assert_eq!(
        cell(&book, "E1")
            .style
            .visual
            .as_ref()
            .unwrap()
            .font
            .as_ref()
            .unwrap()
            .color
            .unwrap()
            .source,
        ColorSource::Indexed(IndexedColor::new(0).unwrap())
    );
    let expected_style = s.clone();
    let separate_visual = Arc::new(v.clone());
    assert!(!Arc::ptr_eq(s.visual.as_ref().unwrap(), &separate_visual));
    book.sheet_mut(0)
        .unwrap()
        .get_mut("C1")
        .unwrap()
        .unwrap()
        .style
        .visual = Some(separate_visual);

    let out = write_xlsx_to_buffer(&book).unwrap();
    let styles = part(&out, "xl/styles.xml");
    for expected in [
        r#"<name val="Example &amp; Font"/>"#,
        r#"<sz val="11.5"/>"#,
        r#"<u val="double"/>"#,
        r#"<color rgb="80123456"/>"#,
        r#"<fgColor theme="4" tint="0.25"/>"#,
        r#"<right style="double"><color auto="1"/></right>"#,
        r#"<bottom style="mediumDashDot"><color theme="5" tint="-0.5"/></bottom>"#,
        r#"horizontal="centerContinuous""#,
        r#"textRotation="135""#,
        r#"<rgbColor rgb="FF112233"/>"#,
        r#"formatCode="0.000&amp;&quot; kg&quot;""#,
    ] {
        assert!(styles.contains(expected), "{expected}\n{styles}");
    }
    let sheet = part(&out, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<c r="A1"><v>3</v></c>"#));
    assert!(sheet.contains(r#"<c r="B1" s="1"><v>17</v></c>"#));
    assert!(sheet.contains(r#"<c r="C1" s="1"></c>"#));
    assert!(sheet.contains(r#"<c r="D1" s="1"><f>B1+1</f><v>18</v></c>"#));
    let mut zip = ZipArchive::new(Cursor::new(&out)).unwrap();
    let mut theme_bytes = String::new();
    zip.by_name("xl/theme/poirot.xml")
        .unwrap()
        .read_to_string(&mut theme_bytes)
        .unwrap();
    assert_eq!(theme_bytes, THEME);
    assert!(part(&out, "xl/_rels/workbook.xml.rels").contains(r#"Target="/xl/theme/poirot.xml""#));
    assert!(
        part(&out, "[Content_Types].xml")
            .contains("application/vnd.openxmlformats-officedocument.theme+xml")
    );
    let reloaded = read_workbook_bytes::<poirot::model::Workbook>(&out).unwrap();
    for address in ["B1", "C1", "D1"] {
        let restored = &cell(&reloaded, address).style;
        assert_eq!(restored, &expected_style);
        assert!(Arc::ptr_eq(
            cell(&reloaded, "B1").style.visual.as_ref().unwrap(),
            restored.visual.as_ref().unwrap(),
        ));
    }
}
#[test]
fn dangling_references_and_malformed_supported_values_fail() {
    for (from, to) in [
        ("fontId=\"1\"", "fontId=\"3\""),
        ("fillId=\"1\"", "fillId=\"2\""),
        ("borderId=\"1\"", "borderId=\"2\""),
        ("xfId=\"0\"", "xfId=\"1\""),
        ("numFmtId=\"201\" xfId", "numFmtId=\"202\" xfId"),
        ("11.5", "NaN"),
        ("tint=\"0.25\"", "tint=\"2\""),
        ("theme=\"4\"", "theme=\"12\""),
        ("indexed=\"1\"", "indexed=\"66\""),
        ("textRotation=\"135\"", "textRotation=\"181\""),
        ("indent=\"2\"", "indent=\"65536\""),
        ("wrapText=\"1\"", "wrapText=\"maybe\""),
        ("rgb=\"80123456\"", "rgb=\"123456\""),
        ("style=\"thin\"", "style=\"unknown\""),
    ] {
        assert!(
            read_workbook_bytes::<poirot::model::Workbook>(&fixture(
                &STYLES.replace(from, to),
                SHEET,
                THEME
            ))
            .is_err(),
            "{from} -> {to}"
        );
    }
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture(
            STYLES,
            &SHEET.replace("s=\"2\"", "s=\"3\""),
            THEME
        )),
        Err(IoError::Read(
            poirot_io::WorkbookReadError::CellStyleIndexOutOfRange
        ))
    ));
}
#[test]
fn unsupported_indexed_font_color_is_omitted_only_when_unreferenced() {
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts>
    <font><name val="Base"/></font>
    <font><color indexed="81"/></font>
    <font><name val="Used"/><color indexed="0"/></font>
  </fonts>
  <cellStyleXfs><xf fontId="0"/></cellStyleXfs>
  <cellXfs><xf fontId="0"/><xf fontId="2"/></cellXfs>
</styleSheet>"#;
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" s="1"><v>42</v></c></row></sheetData></worksheet>"#;
    let workbook = read_workbook_bytes::<Workbook>(&fixture(styles, sheet, THEME)).unwrap();
    let font = cell(&workbook, "A1")
        .style
        .visual
        .as_deref()
        .unwrap()
        .font
        .as_ref()
        .unwrap();
    assert_eq!(font.name.as_deref(), Some("Used"));
    assert_eq!(
        font.color.unwrap().source,
        ColorSource::Indexed(IndexedColor::new(0).unwrap())
    );
    let warnings = &workbook.file_metadata.unwrap().import_warnings;
    assert!(warnings.iter().any(|warning| {
        warning.kind == poirot_io::ImportDiagnosticKind::RepresentationLoss
            && warning
                .detail
                .contains("unsupported indexed colors in unreferenced fonts")
    }));

    for used_styles in [
        styles.replace(r#"fontId="2""#, r#"fontId="1""#),
        styles.replace(
            r#"<cellStyleXfs><xf fontId="0"/></cellStyleXfs>"#,
            r#"<cellStyleXfs><xf fontId="1"/></cellStyleXfs>"#,
        ),
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts><font><color indexed="81"/></font></fonts></styleSheet>"#.into(),
    ] {
        assert!(matches!(
            read_workbook_bytes::<Workbook>(&fixture(&used_styles, sheet, THEME)),
            Err(IoError::Model(poirot_io::ModelError::InvalidIndexedColor {
                value: 81
            }))
        ));
    }
}

#[test]
fn source_and_generated_xml_limits_refuse_styles_and_theme() {
    let input = fixture(STYLES, SHEET, THEME);
    assert!(matches!(
        read_workbook_bytes_with_options::<poirot::model::Workbook>(
            &input,
            ReadOptions::default().max_zip_entry_bytes(STYLES.len() as u64 - 1)
        ),
        Err(IoError::Quota(_))
    ));
    let book = read_workbook_bytes::<poirot::model::Workbook>(&input).unwrap();
    let output = write_xlsx_to_buffer(&book).unwrap();
    let size = part(&output, "xl/styles.xml").len() as u64;
    assert!(
        write_xlsx_to_buffer_with_options(
            &book,
            WriteOptions {
                max_zip_entry_bytes: size - 1,
                ..Default::default()
            }
        )
        .is_err()
    );
    let mut book = book;
    for theme in [
        "<theme xmlns=\"urn:wrong\"/>",
        "<!DOCTYPE a:theme SYSTEM \"https://example.invalid/dtd\"><a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/>",
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"/><extra/>",
    ] {
        assert!(
            read_workbook_bytes::<poirot::model::Workbook>(&fixture(STYLES, SHEET, theme)).is_err()
        );
        book.style_context = StyleContext::new(Some(theme.as_bytes().to_vec()), vec![]).unwrap();
        assert!(write_xlsx_to_buffer(&book).is_err());
    }
}
#[test]
fn unsupported_styles_warn_while_range_styles_remain_sparse() {
    let styles = STYLES
        .replace(
            "<colors>",
            "<cellStyles><cellStyle name=\"Custom\" xfId=\"0\"/></cellStyles><extLst/><colors>",
        )
        .replace("<patternFill patternType=\"none\"/>", "<gradientFill/>")
        .replace("<border/>", "<border><diagonal/><start/></border>");
    let sheet = SHEET
        .replace(
            "<sheetData>",
            "<cols><col min=\"1\" max=\"16384\" style=\"1\"/></cols><sheetData>",
        )
        .replace("<row r=\"1\">", "<row r=\"1\" s=\"1\" customFormat=\"1\">");
    let book =
        read_workbook_bytes::<poirot::model::Workbook>(&fixture(&styles, &sheet, THEME)).unwrap();
    assert_eq!(book.sheet(0).unwrap().cells().len(), 5);
    let warnings = &book.file_metadata.as_ref().unwrap().import_warnings;
    assert!(
        !warnings
            .iter()
            .any(|warning| warning.detail.contains("row/column style inheritance"))
    );
    for text in ["gradientFill", "diagonal", "start", "cellStyles", "extLst"] {
        assert!(warnings.iter().any(|w| w.detail.contains(text)), "{text}");
    }
}

#[test]
fn namespace_extensions_do_not_spoof_components_and_font_names_share_across_xfs() {
    let styles = STYLES
        .replace(
            "<sz val=\"11.5\"/>",
            "<x:sz xmlns:x=\"urn:extension\" val=\"999\"/><sz xmlns=\"\"><sz val=\"0\"/></sz><sz val=\"11.5\"/>",
        )
        .replace("<xf fontId=\"2\"/>", "<xf fontId=\"1\"/>");
    let theme = THEME.replace(
        "</a:theme>",
        "<a:extLst>A &amp; B &#38; &#x26;</a:extLst></a:theme>",
    );
    let book =
        read_workbook_bytes::<poirot::model::Workbook>(&fixture(&styles, SHEET, &theme)).unwrap();
    let b = cell(&book, "B1").style.visual.as_ref().unwrap();
    let e = cell(&book, "E1").style.visual.as_ref().unwrap();
    assert!(!Arc::ptr_eq(b, e));
    assert!(Arc::ptr_eq(
        b.font.as_ref().unwrap().name.as_ref().unwrap(),
        e.font.as_ref().unwrap().name.as_ref().unwrap()
    ));
    assert_eq!(b.font.as_ref().unwrap().size.unwrap().get(), 11.5);
    assert!(
        book.file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .any(|w| w.detail.contains("foreign namespace extensions"))
    );
    assert!(write_xlsx_to_buffer(&book).is_ok());
}
#[test]
fn missing_required_font_values_and_unsafe_xml_text_fail() {
    for (from, to) in [
        ("<sz val=\"11.5\"/>", "<sz/>"),
        ("<scheme val=\"minor\"/>", "<scheme/>"),
        ("<name val=\"Base\"/>", "<name/>"),
        ("<charset val=\"1\"/>", "<charset/>"),
        ("<family val=\"2\"/>", "<family/>"),
    ] {
        assert!(
            read_workbook_bytes::<poirot::model::Workbook>(&fixture(
                &STYLES.replace(from, to),
                SHEET,
                THEME
            ))
            .is_err()
        );
    }
    for text in ["&undefined;", "&#0;"] {
        let theme = THEME.replace(
            "</a:theme>",
            &format!("<a:extLst>{text}</a:extLst></a:theme>"),
        );
        assert!(
            read_workbook_bytes::<poirot::model::Workbook>(&fixture(STYLES, SHEET, &theme))
                .is_err()
        );
    }
    let mut book =
        read_workbook_bytes::<poirot::model::Workbook>(&fixture(STYLES, SHEET, THEME)).unwrap();
    book.sheet_mut(0)
        .unwrap()
        .get_mut("B1")
        .unwrap()
        .unwrap()
        .style
        .number_format = Some("bad\u{0}format".into());
    assert!(write_xlsx_to_buffer(&book).is_err());
}

#[test]
fn late_xml_failure_precedes_a_semantic_style_error() {
    let styles = STYLES
        .replace(r#"<name val="Base"/>"#, "<name/>")
        .replace("</styleSheet>", "<extLst>&undefined;</extLst></styleSheet>");
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture(&styles, SHEET, THEME)),
        Err(IoError::Style(
            poirot_io::StyleDecodeError::UnknownEntityInMetadata
        )),
    ));
}

#[test]
fn ignored_style_attributes_validate_characters_and_entities() {
    let read = |value| {
        let styles = STYLES.replace(
            "</styleSheet>",
            &format!("<extLst value=\"{value}\"/></styleSheet>"),
        );
        read_workbook_bytes::<Workbook>(&fixture(&styles, SHEET, THEME))
    };
    assert!(read("plain ASCII 127").is_ok());
    assert!(read("A\t\n文本 &amp; &#x26;").is_ok());
    for value in ["x\u{1}y", "x\u{fffe}y", "x&#x1;y"] {
        assert!(matches!(
            read(value),
            Err(IoError::Unsupported(
                poirot_io::WorkbookFeatureError::StyleStringContainsInvalidXmlCharacter
            )),
        ));
    }
    assert!(matches!(read("x&undefined;y"), Err(IoError::Xml(_))));
}

#[test]
fn ignored_theme_subtrees_still_check_namespace_declarations() {
    let theme = THEME.replace(
        "</a:theme>",
        "<a:extLst><a:ext xmlns:xml=\"urn:reserved\"/></a:extLst></a:theme>",
    );
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture(STYLES, SHEET, &theme)),
        Err(IoError::Xml(poirot_io::XmlCodecError::Parse(
            quick_xml::Error::Namespace(quick_xml::name::NamespaceError::InvalidXmlPrefixBind(_))
        ))),
    ));
}

#[test]
fn equal_components_with_distinct_source_ids_share_visuals() {
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
        <fonts><font/><font><b/></font><font><b/></font></fonts>
        <fills><fill/><fill><patternFill patternType="solid"/></fill><fill><patternFill patternType="solid"/></fill></fills>
        <borders><border/><border><left style="thin"/></border><border><left style="thin"/></border></borders>
        <cellXfs>
            <xf/>
            <xf fontId="1" fillId="1" borderId="1"/>
            <xf fontId="2" fillId="2" borderId="2" numFmtId="2"/>
            <xf fontId="2" fillId="2" borderId="2"><alignment/></xf>
        </cellXfs>
    </styleSheet>"#;
    let sheet = SHEET.replace("<c r=\"D1\" s=\"1\">", "<c r=\"D1\" s=\"3\">");
    let book = read_workbook_bytes::<Workbook>(&fixture(styles, &sheet, THEME)).unwrap();
    let plain = &cell(&book, "B1").style;
    let formatted = &cell(&book, "E1").style;
    let aligned = &cell(&book, "D1").style;
    assert_eq!(plain.number_format, None);
    assert_eq!(formatted.number_format.as_deref(), Some("0.00"));
    assert!(Arc::ptr_eq(
        plain.visual.as_ref().unwrap(),
        formatted.visual.as_ref().unwrap()
    ));
    assert_eq!(plain.visual.as_ref().unwrap().alignment, None);
    assert_eq!(
        aligned.visual.as_ref().unwrap().alignment,
        Some(Alignment::default())
    );
}

#[test]
fn row_column_defaults_and_explicit_styles_survive_xlsx_edits() {
    // Hand-authored OOXML: row s applies only with customFormat=1; a cell's
    // explicit s overrides row and column defaults. See ISO 29500 row and col:
    // https://c-rex.net/samples/ooxml/e1/Part4/OOXML_P4_DOCX_row_topic_ID0EIKD5.html
    // https://webapp.docx4java.org/OnlineDemo/ecma376/SpreadsheetML/col.html
    // Row-over-column precedence is also described in the Excel format guide:
    // https://www.openoffice.org/sc/excelfileformat.pdf#page=89
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cols><col min="2" max="2" width="12" customWidth="1" style="1"/></cols><sheetData><row r="3" s="2" customFormat="1"><c r="A3"><v>1</v></c><c r="B3" s="0"><v>2</v></c><c r="C3" s="1"><v>3</v></c></row></sheetData></worksheet>"#;
    let mut book = read_workbook_bytes::<Workbook>(&fixture(STYLES, sheet, THEME)).unwrap();
    let default_style = book.style_context.default_style().clone();
    let layout = book.sheet(0).unwrap().layout().unwrap();
    assert_eq!(layout.column_styles.len(), 1);
    assert_eq!(layout.column_styles[0].first, 1);
    assert_eq!(layout.row_styles.len(), 1);
    assert!(
        layout.cell_style_origins.get(&"B3".parse().unwrap()) == Some(&CellStyleOrigin::Explicit)
    );
    assert_eq!(
        layout.cell_style_origins.get(&"A3".parse().unwrap()),
        Some(&CellStyleOrigin::Inherited(default_style.clone()))
    );
    let row_style = layout.row_styles[&2].clone();
    let column_style = layout.column_styles[0].style.clone();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_value("B4", 7.).unwrap();
    sheet.set_value("D3", 9.).unwrap();
    sheet.set_style("E3", CellStyle::default()).unwrap();
    sheet.set_value("B3", 20.).unwrap();
    sheet.set_formula("E3", "2+3").unwrap();
    sheet.remove("C3").unwrap();
    sheet.set_value("C3", 33.).unwrap();
    assert_eq!(sheet.effective_style("C3").unwrap(), Some(&row_style));
    assert_eq!(sheet.effective_style("B4").unwrap(), Some(&column_style));
    assert_eq!(sheet.effective_style("D3").unwrap(), Some(&row_style));
    assert_eq!(sheet.effective_style("B3").unwrap(), Some(&default_style));
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let snapshot_book = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    assert_eq!(
        snapshot_book.sheet(0).unwrap().layout(),
        book.sheet(0).unwrap().layout()
    );
    assert_eq!(
        snapshot_book
            .sheet(0)
            .unwrap()
            .effective_style("B4")
            .unwrap(),
        Some(&column_style)
    );
    assert_eq!(
        snapshot_book
            .sheet(0)
            .unwrap()
            .effective_style("D3")
            .unwrap(),
        Some(&row_style)
    );
    let output = write_xlsx_to_buffer(&book).unwrap();
    let xml = part(&output, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<col min="2" max="2" width="12" customWidth="1" style="2"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<row r="3" s="1" customFormat="1">"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<c r="B3" s="0">"#), "{xml}");
    assert!(xml.contains(r#"<c r="E3" s="3">"#), "{xml}");
    assert!(xml.contains(r#"<c r="B4">"#), "{xml}");
    assert!(xml.contains(r#"<c r="D3">"#), "{xml}");
    let reopened = read_workbook_bytes::<Workbook>(&output).unwrap();
    let layout = reopened.sheet(0).unwrap().layout().unwrap();
    assert_eq!(layout.row_styles[&2], row_style);
    assert_eq!(layout.column_styles[0].style, column_style);
    for at in ["A3", "B4", "D3"] {
        assert!(
            layout.cell_style_origins.get(&at.parse().unwrap())
                == Some(&CellStyleOrigin::Inherited(default_style.clone())),
            "{at}"
        );
    }
    for at in ["B3", "E3"] {
        assert!(
            layout.cell_style_origins.get(&at.parse().unwrap()) == Some(&CellStyleOrigin::Explicit),
            "{at}"
        );
    }
}

#[test]
fn inherited_styles_validate_indices_and_row_custom_format() {
    for sheet in [
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cols><col min="2" max="2" style="999"/></cols><sheetData/></worksheet>"#,
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="3" s="999" customFormat="1"/></sheetData></worksheet>"#,
    ] {
        assert!(read_workbook_bytes::<Workbook>(&fixture(STYLES, sheet, THEME)).is_err());
    }
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="3" s="1" customFormat="0"><c r="A3"><v>1</v></c></row></sheetData></worksheet>"#;
    let book = read_workbook_bytes::<Workbook>(&fixture(STYLES, sheet, THEME)).unwrap();
    assert!(
        book.sheet(0)
            .unwrap()
            .layout()
            .is_none_or(|layout| layout.row_styles.is_empty())
    );
}

#[test]
fn overlapping_width_and_style_spans_round_trip_without_flattening() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    let style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    sheet
        .set_layout(WorksheetLayout {
            column_widths: vec![ColumnWidth::new(0, 3, 15.).unwrap()],
            column_styles: vec![ColumnStyle {
                first: 1,
                last: 2,
                style: style.clone(),
            }],
            ..Default::default()
        })
        .unwrap();
    sheet.set_value("B2", 12.).unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let xml = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<col min="1" max="1" width="15" customWidth="1"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<col min="2" max="3" width="15" customWidth="1" style="1"/>"#),
        "{xml}"
    );
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(
        sheet.layout().unwrap().column_widths,
        [ColumnWidth::new(0, 3, 15.).unwrap()]
    );
    assert_eq!(sheet.effective_style("B2").unwrap(), Some(&style));
}

#[test]
fn range_styles_are_counted_in_clone_footprint() {
    use poirot::model::clone_footprint::CloneFootprint;
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    let before = CloneFootprint::measure(&book).unwrap();
    let style = CellStyle {
        number_format: Some("0.000".into()),
        ..Default::default()
    };
    book.sheet_mut(0)
        .unwrap()
        .set_layout(WorksheetLayout {
            row_styles: [(2, style.clone())].into(),
            column_styles: vec![ColumnStyle {
                first: 1,
                last: 1,
                style,
            }],
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        CloneFootprint::measure(&book).unwrap().text_bytes,
        before.text_bytes + 10
    );
}

#[test]
fn style_origins_follow_edits_mutable_access_and_row_removal() {
    use poirot::model::CellStyleOrigin;
    let mut book = Workbook::new();
    let column = CellStyle {
        number_format: Some("0.0".into()),
        ..Default::default()
    };
    let row = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    let explicit = CellStyle {
        number_format: Some("0.000".into()),
        ..Default::default()
    };
    let sheet = book.add_sheet("Data").unwrap();
    sheet.set_value("B1", 1.).unwrap();
    sheet.set_value("B2", 2.).unwrap();
    sheet.set_style("B2", CellStyle::default()).unwrap();
    sheet
        .set_layout(WorksheetLayout {
            row_styles: [(2, row.clone())].into(),
            column_styles: vec![ColumnStyle {
                first: 1,
                last: 1,
                style: column.clone(),
            }],
            ..Default::default()
        })
        .unwrap();
    assert_eq!(sheet.effective_style("B1").unwrap(), Some(&column));
    assert_eq!(
        sheet.effective_style("B2").unwrap(),
        Some(&CellStyle::default())
    );
    let _ = sheet.get_mut("B1").unwrap().unwrap();
    assert_eq!(sheet.effective_style("B1").unwrap(), Some(&column));
    sheet.get_mut("B1").unwrap().unwrap().style = explicit.clone();
    sheet.set_value("B3", 3.).unwrap();
    sheet.row_mut(2).unwrap().get_mut(1).unwrap().unwrap().style = explicit.clone();
    assert_eq!(sheet.effective_style("B1").unwrap(), Some(&explicit));
    assert_eq!(sheet.effective_style("B3").unwrap(), Some(&explicit));
    book.replace_cells([
        (0, "B1".parse().unwrap(), Some(Cell::new(7.))),
        (0, "B2".parse().unwrap(), None),
    ])
    .unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    assert_eq!(
        sheet.effective_style("B1").unwrap(),
        Some(&CellStyle::default())
    );
    assert_eq!(sheet.effective_style("B2").unwrap(), Some(&column));
    assert!(
        !sheet
            .layout()
            .unwrap()
            .cell_style_origins
            .contains_key(&"B2".parse().unwrap())
    );
    assert!(sheet.remove_row(2).unwrap());
    assert!(!sheet.layout().unwrap().row_styles.contains_key(&2));
    assert!(
        !sheet
            .layout()
            .unwrap()
            .cell_style_origins
            .keys()
            .any(|at| at.row == 2)
    );
    assert_eq!(
        sheet
            .layout()
            .unwrap()
            .cell_style_origins
            .get(&"B1".parse().unwrap()),
        Some(&CellStyleOrigin::Explicit)
    );
    let reopened = read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(
        sheet.effective_style("B1").unwrap(),
        Some(&CellStyle::default())
    );
    assert_eq!(sheet.effective_style("B2").unwrap(), Some(&column));
    assert!(sheet.row(2).is_none());
}

#[test]
fn spill_children_inherit_column_style_after_reopen() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    let style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    sheet
        .set_layout(WorksheetLayout {
            column_styles: vec![ColumnStyle {
                first: 1,
                last: 1,
                style: style.clone(),
            }],
            ..Default::default()
        })
        .unwrap();
    sheet.set_formula("B1", "SEQUENCE(2)").unwrap();
    book.recalculate().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().effective_style("B2").unwrap(),
        Some(&style)
    );
    let output = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&output).unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().effective_style("B2").unwrap(),
        Some(&style)
    );
}

#[test]
fn sparse_column_style_lookup_finds_spans_at_boundaries() {
    let styles: Vec<_> = (0..1000)
        .map(|index| ColumnStyle {
            first: index * 2,
            last: index * 2,
            style: CellStyle {
                number_format: Some(format!("0.{index}").into()),
                ..Default::default()
            },
        })
        .collect();
    let layout = WorksheetLayout {
        column_styles: styles,
        ..Default::default()
    };
    layout.validate().unwrap();
    for index in 0..1000 {
        assert_eq!(
            layout
                .column_style(index * 2)
                .unwrap()
                .number_format
                .as_deref(),
            Some(format!("0.{index}").as_str())
        );
        assert!(layout.column_style(index * 2 + 1).is_none());
    }
}

#[test]
fn ordinary_cells_do_not_create_range_style_layout_on_reopen() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    sheet.set_value("A1", 3.).unwrap();
    sheet.set_value("B1", 4.).unwrap();
    sheet
        .set_style(
            "B1",
            CellStyle {
                number_format: Some("0.00".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
    assert!(reopened.sheet(0).unwrap().layout().is_none());
}

#[test]
fn implicit_nonstandard_default_and_explicit_equal_xf_remain_distinct() {
    let styles = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="201" formatCode="0.000"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellXfs count="2"><xf numFmtId="201"/><xf numFmtId="201"/></cellXfs></styleSheet>"#;
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><v>2</v></c></row></sheetData></worksheet>"#;
    let mut book = read_workbook_bytes::<Workbook>(&fixture(styles, sheet, THEME)).unwrap();
    let default_style = book.style_context.default_style().clone();
    assert_ne!(default_style, CellStyle::default());
    let row_style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    let mut edited = book.sheet(0).unwrap().get("A1").unwrap().unwrap().clone();
    edited.value = 7.0.into();
    book.sheet_mut(0)
        .unwrap()
        .set("A1", edited.clone())
        .unwrap();
    edited.value = 8.0.into();
    book.replace_cells([(0, "A1".parse().unwrap(), Some(edited))])
        .unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_layout(WorksheetLayout {
            row_styles: [(0, row_style.clone())].into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        book.sheet(0).unwrap().effective_style("A1").unwrap(),
        Some(&row_style)
    );
    assert_eq!(
        book.sheet(0).unwrap().effective_style("B1").unwrap(),
        Some(&default_style)
    );
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let xml = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<c r="A1">"#), "{xml}");
    assert!(xml.contains(r#"<c r="B1" s="0">"#), "{xml}");
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().effective_style("A1").unwrap(),
        Some(&row_style)
    );
    assert_eq!(
        reopened.sheet(0).unwrap().effective_style("B1").unwrap(),
        Some(&default_style)
    );
}

#[test]
fn removing_last_explicit_style_clears_empty_layout() {
    let mut book = Workbook::new();
    let sheet = book.add_sheet("Data").unwrap();
    sheet.set_value("A1", 4.).unwrap();
    sheet.set_style("A1", CellStyle::default()).unwrap();
    assert!(sheet.layout().is_some());
    sheet.remove("A1").unwrap();
    assert!(sheet.layout().is_none());
    let restored = Workbook::restore_snapshot()
        .from_bytes(&book.save_snapshot().to_buffer().unwrap())
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    assert_eq!(restored, book);
}

#[test]
fn replacing_fixed_array_child_keeps_inherited_column_style() {
    for batch in [false, true] {
        let mut book = Workbook::new();
        let sheet = book.add_sheet("Data").unwrap();
        let style = CellStyle {
            number_format: Some("0.00".into()),
            ..Default::default()
        };
        sheet
            .set_layout(WorksheetLayout {
                column_styles: vec![ColumnStyle {
                    first: 1,
                    last: 1,
                    style: style.clone(),
                }],
                ..Default::default()
            })
            .unwrap();
        sheet.set_formula("B1", "{1;2}").unwrap();
        sheet
            .set_array_formula_extent(
                "B1".parse().unwrap(),
                "B2".parse().unwrap(),
                "{1;2}",
                poirot::model::ArrayFormulaKind::Fixed,
            )
            .unwrap();
        sheet
            .set_spill_cached_value(
                "B2".parse().unwrap(),
                "B1".parse().unwrap(),
                "{1;2}",
                2.0.into(),
            )
            .unwrap();
        if batch {
            book.replace_cells([(0, "B2".parse().unwrap(), Some(Cell::new(9.)))])
                .unwrap();
        } else {
            book.sheet_mut(0).unwrap().set("B2", Cell::new(9.)).unwrap();
        }
        assert_eq!(
            book.sheet(0).unwrap().effective_style("B2").unwrap(),
            Some(&style)
        );
        let reopened =
            read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
        assert_eq!(
            reopened.sheet(0).unwrap().effective_style("B2").unwrap(),
            Some(&style)
        );
    }
}
