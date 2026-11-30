use poirot::model::{SheetPresentation, SheetVisibility, Workbook};
use poirot_io::{read_workbook_bytes, write_xlsx_to_buffer};
use std::io::{Cursor, Read, Write};
fn parts(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            let mut b = Vec::new();
            f.read_to_end(&mut b).unwrap();
            (name, b)
        })
        .collect()
}
fn rewrite(bytes: &[u8], replace: impl Fn(&str, Vec<u8>) -> Vec<u8>) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, b) in parts(bytes) {
        let b = replace(&name, b);
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&b).unwrap();
    }
    writer.finish().unwrap().into_inner()
}
#[test]
fn independent_xml_and_reload_preserve_first_hidden_very_hidden_and_rgb() {
    let mut w = Workbook::new();
    for (name, visibility, color) in [
        ("Hidden", SheetVisibility::Hidden, Some([0x12, 0x34, 0xab])),
        ("Visible", SheetVisibility::Visible, None),
        (
            "Restricted",
            SheetVisibility::VeryHidden,
            Some([255, 0, 127]),
        ),
    ] {
        w.add_sheet(name)
            .unwrap()
            .set_presentation(SheetPresentation {
                visibility,
                tab_color: color,
            });
    }
    let bytes = write_xlsx_to_buffer(&w).unwrap();
    let package = parts(&bytes);
    let xml = String::from_utf8(
        package
            .iter()
            .find(|(n, _)| n == "xl/workbook.xml")
            .unwrap()
            .1
            .clone(),
    )
    .unwrap();
    assert!(
        xml.contains("name=\"Hidden\" sheetId=\"1\" state=\"hidden\""),
        "{xml}"
    );
    assert!(xml.contains("state=\"veryHidden\""), "{xml}");
    let xml = String::from_utf8(
        package
            .iter()
            .find(|(n, _)| n == "xl/worksheets/sheet1.xml")
            .unwrap()
            .1
            .clone(),
    )
    .unwrap();
    assert!(xml.contains("<tabColor rgb=\"FF1234AB\""), "{xml}");
    let report = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    assert_eq!(
        report
            .sheets()
            .iter()
            .map(|s| s.presentation())
            .collect::<Vec<_>>(),
        w.sheets()
            .iter()
            .map(|s| s.presentation())
            .collect::<Vec<_>>()
    );
    let lower = rewrite(&bytes, |name, b| {
        if name == "xl/worksheets/sheet1.xml" {
            String::from_utf8(b)
                .unwrap()
                .replace("FF1234AB", "ff1234ab")
                .into_bytes()
        } else {
            b
        }
    });
    assert_eq!(
        read_workbook_bytes::<poirot::model::Workbook>(&lower)
            .unwrap()
            .sheet(0)
            .unwrap()
            .presentation()
            .tab_color,
        Some([0x12, 0x34, 0xab])
    );
    // Non-RGB tab colors are not resolved; exact source styling is not retained.
    // Imports preserve all-hidden source; exporter refuses rather than exposing it.
    let changed = rewrite(&bytes, |name, b| {
        if name == "xl/workbook.xml" {
            String::from_utf8(b)
                .unwrap()
                .replace(
                    "name=\"Visible\" sheetId=\"2\"",
                    "name=\"Visible\" state=\"hidden\" sheetId=\"2\"",
                )
                .into_bytes()
        } else {
            b
        }
    });
    let report = read_workbook_bytes::<poirot::model::Workbook>(&changed).unwrap();
    assert!(
        report
            .sheets()
            .iter()
            .all(|s| s.presentation().visibility != SheetVisibility::Visible)
    );
    assert!(write_xlsx_to_buffer(&report).is_err());
}

#[test]
fn prefixed_presentation_and_cell_styles_use_workbook_metadata() {
    // CT_Worksheet orders sheetPr before sheetData (ECMA-376 Part 1 §18.3.1.99).
    let mut book = Workbook::new();
    for color in [Some([18, 52, 86]), None] {
        let name = format!("Sheet{}", book.sheets().len());
        let sheet = book.add_sheet(name).unwrap();
        sheet.set_presentation(SheetPresentation {
            visibility: SheetVisibility::Visible,
            tab_color: color,
        });
        let address = "A1".parse::<poirot::model::CellAddress>().unwrap();
        sheet
            .set_formula_with_cached_value(address, "1+2", 3.0.into())
            .unwrap();
        sheet.get_mut(address).unwrap().unwrap().style.number_format = Some("0.00".into());
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let prefixed = rewrite(&bytes, |name, bytes| {
        if !name.starts_with("xl/worksheets/") {
            return bytes;
        }
        let mut source = String::from_utf8(bytes).unwrap().replace(
            "<worksheet ",
            "<worksheet xmlns:m=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" ",
        );
        for tag in ["sheetPr", "tabColor", "sheetData"] {
            source = source
                .replace(&format!("<{tag}"), &format!("<m:{tag}"))
                .replace(&format!("</{tag}>"), &format!("</m:{tag}>"));
        }
        source.into_bytes()
    });
    let loaded = read_workbook_bytes::<poirot::model::Workbook>(&prefixed).unwrap();
    for (original, actual) in book.sheets().iter().zip(loaded.sheets()) {
        assert_eq!(actual.presentation(), original.presentation());
        assert_eq!(actual.get("A1").unwrap(), original.get("A1").unwrap());
    }
}

#[test]
fn hidden_rows_with_and_without_cells_survive_save_and_keep_subtotal_109() {
    use poirot::eval::{
        EvaluationBudgets, EvaluationOutcome, RunConfiguration, run_formula_with_configuration,
    };
    use poirot::model::{CellValue, RowVisibility};
    let manual = RowVisibility {
        manually_hidden: true,
        filtered_out: false,
    };
    let mut w = Workbook::new();
    let s = w.add_sheet("Data").unwrap();
    for (at, n) in [("A1", 2.), ("A2", 3.), ("A3", 5.), ("A4", 7.)] {
        s.set_value(at, n).unwrap();
    }
    s.set_row_visibility(1, manual).unwrap();
    s.set_row_visibility(
        3,
        RowVisibility {
            manually_hidden: false,
            filtered_out: true,
        },
    )
    .unwrap();
    // Rows 10 and 20 hold no cells; the hidden flag alone must create the saved row.
    s.set_row_visibility(9, manual).unwrap();
    s.set_row_visibility(19, manual).unwrap();
    let subtotal = |w: &Workbook| match run_formula_with_configuration(
        w,
        0,
        "Z1".parse().unwrap(),
        "SUBTOTAL(109,A1:A20)",
        &RunConfiguration::default(),
        EvaluationBudgets::default(),
    ) {
        EvaluationOutcome::Complete { value, .. } => value,
        other => panic!("{other:?}"),
    };
    // Function numbers 101-111 ignore manually hidden rows, and every SUBTOTAL ignores
    // filtered-out rows (Microsoft SUBTOTAL documentation): only 2 + 5 remain.
    assert_eq!(subtotal(&w), CellValue::Number(7.));

    let bytes = write_xlsx_to_buffer(&w).unwrap();
    let xml = String::from_utf8(
        parts(&bytes)
            .into_iter()
            .find(|(n, _)| n == "xl/worksheets/sheet1.xml")
            .unwrap()
            .1,
    )
    .unwrap();
    for row in ["2", "4", "10", "20"] {
        assert!(
            xml.contains(&format!("<row r=\"{row}\" hidden=\"1\">")),
            "{xml}"
        );
    }
    assert!(xml.contains("<row r=\"3\">"), "{xml}");

    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    // OOXML has a single row `hidden` flag, which the reader maps to `manually_hidden`.
    assert_eq!(
        sheet.row_visibility_entries().collect::<Vec<_>>(),
        vec![(1, manual), (3, manual), (9, manual), (19, manual)]
    );
    assert_eq!(
        sheet.row_indices().collect::<Vec<_>>(),
        vec![0, 1, 2, 3, 9, 19]
    );
    assert_eq!(subtotal(&reopened), CellValue::Number(7.));
    // Manually hidden rows already round-trip exactly, so a second save is stable.
    assert_eq!(
        read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&reopened).unwrap()).unwrap(),
        reopened
    );
}

/// Hand-authored worksheet layout in SpreadsheetML order, including a later view.
const WORKSHEET_LAYOUT: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetPr><tabColor rgb="FF123456"/></sheetPr>
  <sheetViews>
    <sheetView workbookViewId="0"><pane xSplit="2.0" ySplit="3" topLeftCell="D6" state="frozenSplit"/></sheetView>
    <sheetView workbookViewId="1"><pane xSplit="1" topLeftCell="B1" state="frozen"/></sheetView>
  </sheetViews>
  <cols><col min="2" max="4" width="12.75" customWidth="1"/></cols>
  <sheetData>
    <row r="1" ht="24.5" customHeight="1" hidden="1"><c r="A1"><v>42</v></c></row>
    <row r="4000" ht="32"/>
  </sheetData>
  <mergeCells count="2"><mergeCell ref="A1:D2"/><mergeCell ref="E1:F2"/></mergeCells>
</worksheet>"#;

fn fixture_worksheet(source: &str) -> Vec<u8> {
    let mut workbook = Workbook::new();
    workbook.add_sheet("Layout").unwrap();
    let blank = write_xlsx_to_buffer(&workbook).unwrap();
    rewrite(&blank, |name, existing| {
        if name == "xl/worksheets/sheet1.xml" {
            source.as_bytes().to_vec()
        } else {
            existing
        }
    })
}

fn worksheet_xml(bytes: &[u8]) -> String {
    let (_, sheet) = parts(bytes)
        .into_iter()
        .find(|(name, _)| name == "xl/worksheets/sheet1.xml")
        .unwrap();
    String::from_utf8(sheet).unwrap()
}

#[test]
fn authored_layout_is_independently_checked_and_survives_edits_and_saves() {
    use poirot::model::{ColumnWidth, FrozenPaneState, FrozenPanes, MergedRange, RowHeight};
    use poirot_io::{CellAddress, CellValue, WriteOptions, plan_xlsx_export};
    let address = |source: &str| source.parse::<CellAddress>().unwrap();
    let mut workbook =
        read_workbook_bytes::<Workbook>(&fixture_worksheet(WORKSHEET_LAYOUT)).unwrap();
    let sheet = workbook.sheet(0).unwrap();
    let layout = sheet.layout().unwrap();
    let freeze = layout.frozen_panes.unwrap();
    assert_eq!((freeze.rows(), freeze.columns()), (3, 2));
    assert_eq!(freeze.top_left(), address("D6"));
    assert_eq!(freeze.state(), FrozenPaneState::FrozenSplit);
    assert_eq!(layout.row_heights.get(&0).unwrap().points(), 24.5);
    assert_eq!(layout.row_heights.get(&3999).unwrap().points(), 32.0);
    let width = layout.column_widths[0];
    assert_eq!((width.first(), width.last(), width.width()), (1, 3, 12.75));
    assert_eq!(layout.merged_ranges[0].first(), address("A1"));
    assert_eq!(layout.merged_ranges[0].last(), address("D2"));
    assert_eq!(layout.merged_ranges[1].first(), address("E1"));
    assert_eq!(layout.merged_ranges[1].last(), address("F2"));
    assert_eq!(sheet.presentation().tab_color, Some([18, 52, 86]));
    assert!(sheet.row_visibility(0).manually_hidden);
    assert_eq!(sheet.row_indices().collect::<Vec<_>>(), [0, 3999]);
    assert_eq!(sheet.cells().len(), 1);
    assert_eq!(
        sheet.get("A1").unwrap().unwrap().value,
        CellValue::Number(42.0)
    );
    assert!(
        workbook
            .file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .any(|warning| warning
                .detail
                .contains("panes outside the primary worksheet view"))
    );

    let saved = worksheet_xml(&write_xlsx_to_buffer(&workbook).unwrap());
    assert!(saved.contains(r#"<pane xSplit="2" ySplit="3" topLeftCell="D6" activePane="bottomRight" state="frozenSplit"/>"#), "{saved}");
    assert!(!saved.contains("workbookViewId=\"1\""), "{saved}");

    let mut edited = layout.clone();
    edited.frozen_panes = Some(FrozenPanes::new(5, 0, None, FrozenPaneState::Frozen).unwrap());
    edited.column_widths = vec![ColumnWidth::new(0, poirot_io::MAX_COLUMNS - 1, 13.5).unwrap()];
    edited
        .row_heights
        .insert(poirot_io::MAX_ROWS - 1, RowHeight::new(18.0).unwrap());
    edited.merged_ranges = vec![MergedRange::new(address("B2"), address("F3")).unwrap()];
    let sheet = workbook.sheet_mut(0).unwrap();
    sheet.set_layout(edited.clone()).unwrap();
    assert!(sheet.remove_row(3999).unwrap());
    edited.row_heights.remove(&3999);
    assert_eq!(sheet.layout(), Some(&edited));
    assert_eq!(
        sheet.row_indices().collect::<Vec<_>>(),
        [0, poirot_io::MAX_ROWS - 1]
    );

    let plan = plan_xlsx_export(&workbook, WriteOptions::default()).unwrap();
    assert_eq!(plan.row_count(), 2);
    assert_eq!(plan.cell_count(), 1);
    let bytes = plan.execute().unwrap();
    let xml = worksheet_xml(&bytes);
    assert!(
        xml.contains(
            r#"<pane ySplit="5" topLeftCell="A6" activePane="bottomLeft" state="frozen"/>"#
        ),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<row r="1" ht="24.5" customHeight="1" hidden="1">"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<row r="1048576" ht="18" customHeight="1">"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<col min="1" max="16384" width="13.5" customWidth="1"/>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<mergeCell ref="B2:F3"/>"#), "{xml}");
    assert!(xml.find("<cols>") < xml.find("<sheetData>"));
    assert!(xml.find("</sheetData>") < xml.find("<mergeCells"));
    assert!(!xml.contains("r=\"4000\""), "{xml}");

    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(reopened.sheet(0).unwrap(), workbook.sheet(0).unwrap());
    let snapshot = workbook.save_snapshot().to_buffer().unwrap();
    let restored = poirot::eval::artifact::decode(
        &snapshot,
        Default::default(),
        poirot::eval::artifact::PreparedPolicy::SourceOnly,
    )
    .unwrap();
    assert_eq!(
        restored.workbook().sheet(0).unwrap(),
        workbook.sheet(0).unwrap()
    );
}

#[test]
fn movable_splits_are_reported_and_malformed_layout_is_rejected() {
    use poirot_io::{IoError, ModelError, WorkbookReadError};
    let split = WORKSHEET_LAYOUT
        .replace("state=\"frozenSplit\"", "state=\"split\"")
        .replace("xSplit=\"2.0\"", "xSplit=\"6150.5\"");
    let movable = read_workbook_bytes::<Workbook>(&fixture_worksheet(&split)).unwrap();
    assert_eq!(
        movable.sheet(0).unwrap().layout().unwrap().frozen_panes,
        None
    );
    assert!(
        movable
            .file_metadata
            .unwrap()
            .import_warnings
            .iter()
            .any(|warning| warning.detail.contains("movable splits"))
    );

    let invalid = WORKSHEET_LAYOUT.replace("xSplit=\"2.0\"", "xSplit=\"2.5\"");
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture_worksheet(&invalid)),
        Err(IoError::Read(WorkbookReadError::InvalidFrozenPaneCount {
            attribute: "xSplit",
            ..
        }))
    ));
    let invalid = WORKSHEET_LAYOUT.replace("E1:F2", "D2:F2");
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture_worksheet(&invalid)),
        Err(IoError::Model(ModelError::OverlappingMergedRanges))
    ));
    let invalid = WORKSHEET_LAYOUT.replace("width=\"12.75\"", "width=\"256\"");
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&fixture_worksheet(&invalid)),
        Err(IoError::Model(ModelError::InvalidColumnWidth { .. }))
    ));
}
