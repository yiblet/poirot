use poirot::model::{Cell, CellError, CellValue, DateSystem, Workbook};
use poirot_io::{
    IoError, ReadOptions, read_workbook, read_workbook_bytes, read_workbook_bytes_with_options,
    write_xlsx_to_buffer,
};
use std::{
    io::{Cursor, Read},
    path::PathBuf,
};

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}
fn xml(bytes: &[u8], part: &str) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = String::new();
    zip.by_name(part).unwrap().read_to_string(&mut out).unwrap();
    out
}
fn address(s: &str) -> poirot::model::CellAddress {
    s.parse().unwrap()
}
fn cell<'a>(w: &'a Workbook, s: &str) -> &'a Cell {
    w.sheet(0).unwrap().get(address(s)).unwrap().unwrap()
}

#[test]
fn xlsx_round_trips_scoped_formulas_table_filter_style_and_saved_array_together() {
    use poirot::model::{
        CellStyle, RowVisibility, SavedArrayKind, TableAutoFilter, TableColumn, TableFilterColumn,
        TableFilterValues, WorksheetTable,
    };
    use poirot_io::data::{WorkbookRecord, WorkbookSink};

    let mut book = Workbook::new();
    let data = book.add_sheet("Data").unwrap();
    data.set_value("A1", "Amount").unwrap();
    data.set_value("B1", "Region").unwrap();
    for (amount_cell, region_cell, amount, region) in [
        ("A2", "B2", 10., "East"),
        ("A3", "B3", 20., "West"),
        ("A4", "B4", 7., "East"),
    ] {
        data.set_value(amount_cell, amount).unwrap();
        data.set_value(region_cell, region).unwrap();
    }
    let excluded = RowVisibility {
        manually_hidden: false,
        filtered_out: true,
    };
    data.set_row_visibility(2, excluded).unwrap();

    let style = CellStyle {
        number_format: Some("0.000".into()),
        ..Default::default()
    };
    data.set(
        "D4",
        Cell {
            style: style.clone(),
            ..Cell::default()
        },
    )
    .unwrap();

    let anchor = address("H1");
    let last = address("H2");
    let sequence = "SEQUENCE(2,1,5,2)";
    data.set_formula_with_cached_value(anchor, sequence, 50.0.into())
        .unwrap();
    data.set_spill_extent(anchor, last, sequence).unwrap();
    data.set_spill_cached_value(last, anchor, sequence, 70.0.into())
        .unwrap();

    let range = (address("A1"), address("B4"));
    let table = WorksheetTable {
        id: 1,
        name: Some("SalesData".into()),
        display_name: "Sales".into(),
        first: range.0,
        last: range.1,
        header_row: true,
        totals_row: false,
        insert_row: false,
        style: None,
        columns: [(1, "Amount"), (2, "Region")]
            .map(|(id, name)| TableColumn {
                id,
                name: name.into(),
                calculated_formula: None,
                totals_function: None,
                totals_label: None,
                totals_formula: None,
            })
            .into(),
        auto_filter: Some(TableAutoFilter {
            range: Some(range),
            columns: vec![TableFilterColumn {
                index: 1,
                custom_filters: None,
                hidden_button: None,
                show_button: None,
                filters: Some(TableFilterValues {
                    blank: None,
                    values: vec!["East".into()],
                }),
            }],
        }),
    };
    book.record(WorkbookRecord::Table(table.clone())).unwrap();

    let summary = book.add_sheet("Summary").unwrap();
    let local_call = "Data!ScaleValue(SUBTOTAL(9,Sales[Amount]))";
    let global_call = "ScaleValue(SUBTOTAL(9,Sales[Amount]))";
    summary
        .set_formula_with_cached_value("A1", local_call, (-1.0).into())
        .unwrap();
    summary
        .set_formula_with_cached_value("A2", global_call, (-2.0).into())
        .unwrap();
    book.define_name(
        "ScaleValue",
        "LAMBDA(amount,LET(doubled,amount*2,doubled+1))",
        Some(0),
    )
    .unwrap();
    book.define_name("ScaleValue", "LAMBDA(amount,amount+100)", None)
        .unwrap();

    let bytes = book.save_xlsx().to_buffer().unwrap();
    let data_xml = xml(&bytes, "xl/worksheets/sheet1.xml");
    assert!(data_xml.contains(r#"<row r="3" hidden="1">"#));
    assert!(data_xml.contains(r#"<c r="D4" s="1"></c>"#));
    assert!(data_xml.contains(
        r#"<c r="H1" cm="1"><f t="array" ref="H1:H2">_xlfn.SEQUENCE(2,1,5,2)</f><v>50</v></c>"#
    ));
    assert!(data_xml.contains(r#"<c r="H2"><v>70</v></c>"#));
    assert!(xml(&bytes, "xl/metadata.xml").contains("dynamicArrayProperties"));
    assert!(xml(&bytes, "xl/styles.xml").contains(r#"formatCode="0.000""#));
    let table_xml = xml(&bytes, "xl/tables/table1.xml");
    assert!(table_xml.contains(r#"displayName="Sales" ref="A1:B4""#));
    assert!(table_xml.contains(
        r#"<filterColumn colId="1"><filters><filter val="East"/></filters></filterColumn>"#
    ));
    let local_source =
        "_xlfn.LAMBDA(_xlpm.amount,_xlfn.LET(_xlpm.doubled,_xlpm.amount*2,_xlpm.doubled+1))";
    assert!(xml(&bytes, "xl/workbook.xml").contains(&format!(
        r#"<definedName name="ScaleValue" localSheetId="0">{local_source}</definedName>"#,
    )));
    assert!(
        xml(&bytes, "xl/worksheets/sheet2.xml").contains(&format!("<f>{local_call}</f><v>-1</v>"))
    );

    let mut reopened = Workbook::from_bytes(&bytes).unwrap();
    let data = reopened.sheet(0).unwrap();
    assert_eq!(data.tables(), [table]);
    assert_eq!(data.row_visibility(2), excluded);
    assert_eq!(
        cell(&reopened, "D4"),
        &Cell {
            style,
            ..Cell::default()
        }
    );
    assert_eq!(data.saved_array_kind(anchor), Some(SavedArrayKind::Dynamic));
    assert_eq!(data.spill_extent(anchor), Some(last));
    assert_eq!(data.spill_owner(last), Some(anchor));
    assert_eq!(cell(&reopened, "H1").value, 50.0.into());
    assert_eq!(cell(&reopened, "H2").value, 70.0.into());
    let scoped = reopened.defined_name("ScaleValue", 0).unwrap();
    assert_eq!(scoped.sheet_scope, Some(0));
    assert_eq!(scoped.formula, local_source);
    assert_eq!(
        reopened
            .stored_cell("Summary", "A1")
            .unwrap()
            .unwrap()
            .value,
        (-1.0).into()
    );

    // East contributes 10 + 7 to the subtotal. The two scopes apply 2*n+1 and n+100.
    // The sequence starts at 5 and increments by 2. The saved results above were stale.
    reopened.recalculate().unwrap();
    for (sheet, address, expected) in [
        ("Summary", "A1", 35.),
        ("Summary", "A2", 117.),
        ("Data", "H1", 5.),
        ("Data", "H2", 7.),
    ] {
        assert_eq!(
            reopened.stored_cell(sheet, address).unwrap().unwrap().value,
            CellValue::Number(expected),
            "{sheet}!{address}",
        );
    }
}

#[test]
fn lexical_names_are_encoded_in_worksheet_and_defined_name_formulas() {
    use poirot::model::CellValue;

    // MS-XLSX §2.2.2 defines the lexical parameter and optional declarations.
    // https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/3d025add-118d-4413-9856-ab65712ec1b0
    // The outer amount is 3 and the inner amount is 4, used twice in AddAmount.
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    book.define_name(
        "AddAmount",
        "LAMBDA(amount,[extra],IF(ISOMITTED(extra),amount,amount+extra))",
        None,
    )
    .unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula("A1", "LET(amount,3,add,LAMBDA(amount,AddAmount(amount,amount)),add(amount+1)+AddAmount(amount))")
        .unwrap();

    book.define_name("outside", "7", Some(0)).unwrap();
    book.define_name("PlusOne", "LAMBDA(x,x+1)", None).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    for (at, formula) in [
        ("A2", "LET(rate,3,rate*2)"),
        ("A3", "LAMBDA(x,x+1)(4)"),
        ("A4", "LAMBDA(x,[y],IF(ISOMITTED(y),x,y))(4)"),
        ("A5", "PlusOne(4)"),
        ("A6", "LET(outside,2,Data!outside+outside)"),
    ] {
        sheet.set_formula(at, formula).unwrap();
    }

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let worksheet = xml(&bytes, "xl/worksheets/sheet1.xml").replace("&apos;", "'");
    let workbook = xml(&bytes, "xl/workbook.xml");
    assert!(
        worksheet.contains("_xlfn.LET(_xlpm.amount,3,_xlpm.add,_xlfn.LAMBDA(_xlpm.amount,ADDAMOUNT(_xlpm.amount,_xlpm.amount)),_xlpm.ADD(_xlpm.amount+1)+ADDAMOUNT(_xlpm.amount))"),
        "{worksheet}"
    );
    assert!(
        workbook.contains("_xlfn.LAMBDA(_xlpm.amount,_xlop.extra,IF"),
        "{workbook}"
    );
    assert!(
        workbook.contains("IF(_xlfn.ISOMITTED(_xlpm.extra),_xlpm.amount,_xlpm.amount+_xlpm.extra)"),
        "{workbook}"
    );
    for stored in [
        "_xlfn.LET(_xlpm.rate,3,_xlpm.rate*2)",
        "_xlfn.LAMBDA(_xlpm.x,_xlpm.x+1)(4)",
        "_xlfn.LAMBDA(_xlpm.x,_xlop.y,IF(_xlfn.ISOMITTED(_xlpm.y),_xlpm.x,_xlpm.y))(4)",
        "'Data'!outside+_xlpm.outside",
    ] {
        assert!(worksheet.contains(stored), "{stored}: {worksheet}");
    }
    assert!(workbook.contains("_xlfn.LAMBDA(_xlpm.x,_xlpm.x+1)"));
    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    reopened.recalculate().unwrap();
    for (at, expected) in [
        ("A1", 11.),
        ("A2", 6.),
        ("A3", 5.),
        ("A4", 4.),
        ("A5", 5.),
        ("A6", 9.),
    ] {
        assert_eq!(
            reopened.stored_cell("Data", at).unwrap().unwrap().value,
            CellValue::Number(expected),
            "{at}"
        );
    }
    let saved_again = write_xlsx_to_buffer(&reopened).unwrap();
    for path in ["xl/worksheets/sheet1.xml", "xl/workbook.xml"] {
        assert!(!xml(&saved_again, path).contains("_xlpm._xlpm."));
    }
}

#[test]
fn real_poi_xls_and_xlsx_preserve_sparse_values_and_empty_sheets() {
    for file in ["SimpleMultiCell.xlsx", "SimpleMultiCell.xls"] {
        let w = read_workbook::<poirot::model::Workbook>(
            repository()
                .join("crates/poirot-io/tests/fixtures")
                .join(format!("poi-{file}")),
        )
        .unwrap();
        assert_eq!(w.sheets().len(), 3, "{file}");
        assert_eq!(cell(&w, "A1").value, CellValue::Number(1.));
        assert_eq!(cell(&w, "E5").value, CellValue::Number(15.));
        assert!(w.sheet(0).unwrap().get(address("E1")).unwrap().is_none());
        assert!(w.sheet(1).unwrap().cells().is_empty());
    }
}

#[test]
fn original_stale_cache_survives_import_and_formula_is_preserved() {
    let w = read_workbook::<poirot::model::Workbook>(
        repository().join("crates/poirot-io/tests/fixtures/stale-cache.xlsx"),
    )
    .unwrap();
    assert_eq!(cell(&w, "A3").value, CellValue::Number(777.));
    assert_eq!(cell(&w, "A3").formula.as_deref(), Some("SUM(A1:A2)"));
    assert_eq!(cell(&w, "A6").value, CellValue::Text("STALE".into()));
    assert_eq!(cell(&w, "A7").value, CellValue::Boolean(false));
    assert_eq!(cell(&w, "A9").value, CellValue::Blank);
}

#[test]
fn typed_caches_literals_names_dates_and_raw_format_roundtrip() {
    let mut w = Workbook::new();
    w.date_system = DateSystem::Excel1904;
    let sheet = w.add_sheet("Data & Results").unwrap();
    let values = [
        CellValue::Number(-0.0),
        CellValue::Text("123".into()),
        CellValue::Text("TRUE".into()),
        CellValue::Text("#DIV/0!".into()),
        CellValue::Text("a<&\"b".into()),
        CellValue::Text(String::new()),
        CellValue::Boolean(true),
        CellValue::Error(CellError::Div0),
        CellValue::Blank,
    ];
    for (i, value) in values.iter().enumerate() {
        sheet
            .set_formula_with_cached_value(
                poirot::model::CellAddress::new(i as u32, 0).unwrap(),
                "IF(1<2,\"a&b\",\"c\")",
                value.clone(),
            )
            .unwrap();
    }
    sheet
        .set_value(address("B1"), CellValue::Error(CellError::NA))
        .unwrap();
    sheet
        .set_value(address("B2"), "  whitespace & < 😀  ")
        .unwrap();
    sheet
        .set_value(address("B3"), CellValue::Text(String::new()))
        .unwrap();
    sheet.set_value(address("C10"), 123.4).unwrap();
    sheet
        .get_mut(address("C10"))
        .unwrap()
        .unwrap()
        .style
        .number_format = Some("[Red]0.00;\"minus & <\"0.00".into());
    w.add_sheet("Empty").unwrap();
    w.define_name("Rate", "0.1", None).unwrap();
    w.define_name("Rate", "0.2", Some(0)).unwrap();
    let bytes = write_xlsx_to_buffer(&w).unwrap();
    let raw = xml(&bytes, "xl/worksheets/sheet1.xml");
    // Independent byte-level assertions catch numeric-string/boolean/error guessing.
    assert!(raw.contains("r=\"A2\" t=\"str\""), "{raw}");
    assert!(raw.contains("r=\"A3\" t=\"str\""));
    assert!(raw.contains("r=\"A4\" t=\"str\""));
    assert!(raw.contains("r=\"A7\" t=\"b\""));
    assert!(raw.contains("r=\"A8\" t=\"e\""));
    assert!(raw.contains("r=\"B1\" t=\"e\""));
    assert!(raw.contains("<v>-0</v>"));
    assert!(raw.contains("<f>IF(1&lt;2,&quot;a&amp;b&quot;,&quot;c&quot;)</f>"));
    let book_xml = xml(&bytes, "xl/workbook.xml");
    assert!(book_xml.contains("date1904=\"1\""));
    assert!(book_xml.contains("localSheetId=\"0\""));
    let imported = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    let actual = imported;
    assert_eq!(actual.date_system, DateSystem::Excel1904);
    assert_eq!(actual.sheets().len(), 2);
    assert!(actual.sheet(1).unwrap().cells().is_empty());
    for (i, value) in values.iter().enumerate() {
        assert_eq!(
            actual
                .sheet(0)
                .unwrap()
                .get(poirot::model::CellAddress::new(i as u32, 0).unwrap())
                .unwrap()
                .unwrap()
                .value,
            *value,
            "row {i}"
        );
    }
    assert_eq!(cell(&actual, "B1").value, CellValue::Error(CellError::NA));
    assert_eq!(
        cell(&actual, "B2").value,
        CellValue::Text("  whitespace & < 😀  ".into())
    );
    assert_eq!(cell(&actual, "B3").value, CellValue::Text(String::new()));
    assert_eq!(
        cell(&actual, "C10").style.number_format,
        cell(&w, "C10").style.number_format
    );
    assert_eq!(actual.defined_name("Rate", 0).unwrap().formula, "0.2");
    assert_eq!(actual.defined_name("Rate", 1).unwrap().formula, "0.1");
    assert!(
        !actual
            .file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .is_empty()
    );
}

#[test]
fn real_lo_export_retains_native_export_error_channel_without_reinterpreting_it() {
    let path = repository().join("crates/poirot-io/tests/fixtures/libreoffice-recalculated.xlsx");
    let w = read_workbook::<poirot::model::Workbook>(path).unwrap();
    assert_eq!(cell(&w, "A3").value, CellValue::Number(5.));
    assert_eq!(cell(&w, "A6").value, CellValue::Text("yes".into()));
    assert_eq!(cell(&w, "A8").value, CellValue::Text(String::new()));
    assert_eq!(cell(&w, "A12").value, CellValue::Error(CellError::Value));
    assert_eq!(cell(&w, "A17").value, CellValue::Number(4.));
}

#[test]
fn configured_small_budgets_and_bad_files_fail_explicitly() {
    let mut w = Workbook::new();
    w.add_sheet("S")
        .unwrap()
        .set_value(address("A1"), 1.0)
        .unwrap();
    let bytes = write_xlsx_to_buffer(&w).unwrap();
    for limits in [
        ReadOptions {
            max_input_bytes: 1,
            ..ReadOptions::default()
        },
        ReadOptions {
            max_zip_entry_bytes: 1,
            ..ReadOptions::default()
        },
        ReadOptions {
            max_zip_total_bytes: 1,
            ..ReadOptions::default()
        },
        ReadOptions {
            max_zip_entries: 1,
            ..ReadOptions::default()
        },
    ] {
        assert!(matches!(
            read_workbook_bytes_with_options::<poirot::model::Workbook>(&bytes, limits),
            Err(IoError::Quota(_))
        ));
    }
    assert!(read_workbook_bytes::<poirot::model::Workbook>(b"not a ZIP").is_err());
    assert!(write_xlsx_to_buffer(&Workbook::new()).is_err());
    w.sheet_mut(0)
        .unwrap()
        .set_value(address("A1"), f64::NAN)
        .unwrap();
    assert!(write_xlsx_to_buffer(&w).is_err());
}

#[test]
fn identifier_spelling_scope_and_permissive_names_survive_raw_xml() {
    let mut workbook = Workbook::new();
    workbook.add_sheet("Ä Data").unwrap();
    workbook.add_sheet("Other").unwrap();
    // Imported names intentionally bypass authoring grammar, and duplicate spelling
    // across scopes is valid. The exporter must preserve each raw identity.
    for (name, formula, scope) in [
        ("ÉRate", "1", None),
        ("érate", "2", Some(0)),
        ("imported odd name", "3", Some(1)),
    ] {
        workbook.named_ranges.push(poirot::model::NamedRange {
            name: name.into(),
            formula: formula.into(),
            sheet_scope: scope,
        });
    }
    let bytes = write_xlsx_to_buffer(&workbook).unwrap();
    let raw = xml(&bytes, "xl/workbook.xml");
    assert!(raw.contains("name=\"Ä Data\""), "{raw}");
    assert!(raw.contains("name=\"ÉRate\""), "{raw}");
    assert!(raw.contains("name=\"érate\" localSheetId=\"0\""), "{raw}");
    assert!(
        raw.contains("name=\"imported odd name\" localSheetId=\"1\""),
        "{raw}"
    );
    let actual = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
    assert_eq!(actual.sheets()[0].name(), "Ä Data");
    assert_eq!(actual.named_ranges, workbook.named_ranges);
    assert_eq!(actual.try_sheet_index_by_name("ä data"), Ok(Some(0)));
    assert_eq!(
        actual
            .try_defined_name("ÉRATE", 0)
            .unwrap()
            .unwrap()
            .formula,
        "2"
    );
}

#[test]
fn file_and_buffer_routes_retain_the_same_workbook_and_warnings() {
    let directory = std::env::temp_dir().join(format!("poirot-read-routes-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (extension, format) in [
        ("xlsx", poirot::model::FileFormat::Xlsx),
        ("xls", poirot::model::FileFormat::Xls),
    ] {
        let fixture = repository()
            .join("crates/poirot-io/tests/fixtures")
            .join(format!("poi-SimpleMultiCell.{extension}"));
        let bytes = std::fs::read(fixture).unwrap();
        let path = directory.join(format!("{extension}.unrelated-extension"));
        std::fs::write(&path, &bytes).unwrap();
        let expected = read_workbook_bytes::<poirot::model::Workbook>(&bytes).unwrap();
        let metadata = expected.file_metadata.as_ref().unwrap();
        assert_eq!(metadata.format, format);
        assert!(
            metadata
                .import_warnings
                .iter()
                .any(|warning| warning.kind == poirot::model::ImportDiagnosticKind::OmittedFeatures)
        );
        for actual in [
            read_workbook::<poirot::model::Workbook>(&path).unwrap(),
            poirot_io::read_workbook_with_options::<poirot::model::Workbook>(
                &path,
                ReadOptions::default(),
            )
            .unwrap(),
            read_workbook_bytes_with_options::<poirot::model::Workbook>(
                &bytes,
                ReadOptions::default(),
            )
            .unwrap(),
        ] {
            assert_eq!(actual, expected, "{extension}");
        }
        let options = ReadOptions {
            max_input_bytes: 1,
            ..ReadOptions::default()
        };
        assert!(matches!(
            poirot_io::read_workbook_with_options::<poirot::model::Workbook>(&path, options),
            Err(IoError::Quota(_))
        ));
        assert!(matches!(
            read_workbook_bytes_with_options::<poirot::model::Workbook>(&bytes, options),
            Err(IoError::Quota(_))
        ));
        std::fs::write(&path, b"unknown file signature").unwrap();
        assert!(matches!(
            read_workbook::<poirot::model::Workbook>(&path),
            Err(IoError::Unsupported(_))
        ));
        assert!(matches!(
            read_workbook_bytes::<poirot::model::Workbook>(b"unknown file signature"),
            Err(IoError::Unsupported(_))
        ));
    }
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn lexical_xlsx_storage_preserves_scope_optional_parameters_and_evaluation() {
    // Adapted from Poirot's XLSX tests at https://github.com/yiblet/poirot/commit/121f398.
    // MS-XLSX 2.2.2 defines parameter and optional-parameter storage spellings.
    let mut book = Workbook::new();
    book.add_sheet("Data").unwrap();
    book.define_name("globalRate", "10", None).unwrap();
    book.define_name("outside", "7", Some(0)).unwrap();
    book.define_name(
        "AddAmount",
        "LAMBDA(amount,[extra],IF(ISOMITTED(extra),amount,amount+extra))",
        None,
    )
    .unwrap();

    let cases = [
        (
            "A1",
            "LET(amount,3,add,LAMBDA(amount,AddAmount(amount,amount)),add(amount+1)+AddAmount(amount))",
            "_xlfn.LET(_xlpm.amount,3,_xlpm.add,_xlfn.LAMBDA(_xlpm.amount,ADDAMOUNT(_xlpm.amount,_xlpm.amount)),_xlpm.ADD(_xlpm.amount+1)+ADDAMOUNT(_xlpm.amount))",
            11.,
        ),
        (
            "A2",
            "LET(globalRate,globalRate+1,step,LET(globalRate,globalRate+1,globalRate),globalRate+step)",
            "_xlfn.LET(_xlpm.globalRate,globalRate+1,_xlpm.step,_xlfn.LET(_xlpm.globalRate,_xlpm.globalRate+1,_xlpm.globalRate),_xlpm.globalRate+_xlpm.step)",
            23.,
        ),
        (
            "A3",
            "LET(outside,2,Data!outside+outside)",
            "_xlfn.LET(_xlpm.outside,2,'Data'!outside+_xlpm.outside)",
            9.,
        ),
        (
            "A4",
            "LAMBDA(x,[y],IF(ISOMITTED(y),x,y))(4)",
            "_xlfn.LAMBDA(_xlpm.x,_xlop.y,IF(_xlfn.ISOMITTED(_xlpm.y),_xlpm.x,_xlpm.y))(4)",
            4.,
        ),
        (
            "A5",
            "_xlfn.LET(_xlpm.aDd,_xlfn.LAMBDA(_xlpm.Mix,_xlpm.Mix+1),_xlpm.aDd(4)+DAYS(6,5))",
            "_xlfn.LET(_xlpm.aDd,_xlfn.LAMBDA(_xlpm.Mix,_xlpm.Mix+1),_xlpm.aDd(4)+_xlfn.DAYS(6,5))",
            6.,
        ),
    ];
    let sheet = book.sheet_mut(0).unwrap();
    for (address, source, _, _) in cases {
        sheet.set_formula(address, source).unwrap();
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let worksheet_xml = xml(&bytes, "xl/worksheets/sheet1.xml").replace("&apos;", "'");
    let workbook_xml = xml(&bytes, "xl/workbook.xml");
    assert!(workbook_xml.contains("_xlfn.LAMBDA(_xlpm.amount,_xlop.extra,IF(_xlfn.ISOMITTED(_xlpm.extra),_xlpm.amount,_xlpm.amount+_xlpm.extra))"));
    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    reopened.recalculate().unwrap();
    for (address, _, stored, expected) in cases {
        assert!(
            worksheet_xml.contains(&format!("<f>{stored}</f>")),
            "{address}: {worksheet_xml}"
        );
        assert_eq!(
            cell(&reopened, address).value,
            CellValue::Number(expected),
            "{address}"
        );
    }
    let saved_again = write_xlsx_to_buffer(&reopened).unwrap();
    let worksheet = xml(&saved_again, "xl/worksheets/sheet1.xml").replace("&apos;", "'");
    for (address, _, stored, _) in cases {
        assert!(
            worksheet.contains(&format!("<f>{stored}</f>")),
            "{address}: {worksheet}"
        );
    }
    assert_eq!(xml(&saved_again, "xl/workbook.xml"), workbook_xml);
}

fn with_worksheet_records(bytes: &[u8], records: &str) -> Vec<u8> {
    use std::io::Write;

    let mut source = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        let name = entry.name().unwrap();
        let is_worksheet = name == "xl/worksheets/sheet1.xml";
        output
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        if is_worksheet {
            let mut worksheet = String::new();
            entry.read_to_string(&mut worksheet).unwrap();
            let end = format!("</sheetData>{records}");
            output
                .write_all(worksheet.replacen("</sheetData>", &end, 1).as_bytes())
                .unwrap();
        } else {
            std::io::copy(&mut entry, &mut output).unwrap();
        }
    }
    output.finish().unwrap().into_inner()
}

#[test]
fn blank_merged_ranges_block_spills_after_xlsx_and_snapshot_round_trips() {
    // Microsoft documents a #SPILL! error when the range intersects merged cells.
    // https://support.microsoft.com/en-gb/excel/how-to-correct-a-spill-error
    let mut plain = Workbook::new();
    plain
        .add_sheet("Data")
        .unwrap()
        .set_formula("A2", "SEQUENCE(1,3)")
        .unwrap();
    let input = write_xlsx_to_buffer(&plain).unwrap();
    let xlsx = with_worksheet_records(
        &input,
        r#"<mergeCells count="1"><mergeCell ref="B2:C2"/></mergeCells>"#,
    );
    let mut merged = read_workbook_bytes::<Workbook>(&xlsx).unwrap();
    assert_eq!(
        merged.sheet(0).unwrap().merged_ranges(),
        &[poirot::model::MergedRange::new(address("B2"), address("C2")).unwrap()]
    );
    merged.recalculate().unwrap();
    assert_eq!(
        cell(&merged, "A2").value,
        CellValue::Error(CellError::Spill)
    );
    let exported = write_xlsx_to_buffer(&merged).unwrap();
    let worksheet = xml(&exported, "xl/worksheets/sheet1.xml");
    assert!(worksheet.contains(r#"<mergeCells count="1"><mergeCell ref="B2:C2"/></mergeCells>"#));
    assert!(worksheet.contains("<v>#SPILL!</v>"));
    let snapshot = merged.save_snapshot().to_buffer().unwrap();

    for mut restored in [
        merged,
        read_workbook_bytes::<Workbook>(&exported).unwrap(),
        Workbook::restore_snapshot()
            .from_bytes(&snapshot)
            .unwrap()
            .into_evaluation(Default::default())
            .unwrap()
            .evaluation
            .into_workbook(),
    ] {
        restored.recalculate().unwrap();
        assert_eq!(
            cell(&restored, "A2").value,
            CellValue::Error(CellError::Spill)
        );
        for at in ["B2", "C2"] {
            let sheet = restored.sheet(0).unwrap();
            assert!(sheet.get(at).unwrap().is_none());
            assert!(sheet.spill_owner(address(at)).is_none());
        }
    }

    let mut control = read_workbook_bytes::<Workbook>(&input).unwrap();
    control.recalculate().unwrap();
    for (at, expected) in [("A2", 1.), ("B2", 2.), ("C2", 3.)] {
        assert_eq!(cell(&control, at).value, CellValue::Number(expected));
    }
}

#[test]
fn neighboring_xlsx_merges_survive_and_overlapping_ranges_are_rejected() {
    // Fixture provenance and redistribution license are in assets/XlsxWriter.
    let input = include_bytes!("assets/XlsxWriter/merge_range03.xlsx");
    let imported = read_workbook_bytes::<Workbook>(input).unwrap();
    let output = write_xlsx_to_buffer(&imported).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&output).unwrap();
    for book in [&imported, &reopened] {
        assert_eq!(
            book.sheet(0)
                .unwrap()
                .merged_ranges()
                .iter()
                .map(|range| (range.first().to_string(), range.last().to_string()))
                .collect::<Vec<_>>(),
            [
                ("B2".into(), "C2".into()),
                ("D2".into(), "E2".into()),
                ("F2".into(), "G2".into()),
            ]
        );
    }
    for at in ["B2", "D2", "F2"] {
        assert_eq!(cell(&imported, at), cell(&reopened, at));
    }

    let mut plain = Workbook::new();
    plain.add_sheet("Data").unwrap().set_value("A1", 1).unwrap();
    let input = write_xlsx_to_buffer(&plain).unwrap();
    for records in [
        r#"<mergeCells><mergeCell ref="B2:D3"/><mergeCell ref="D3:E4"/></mergeCells>"#,
        r#"<mergeCells><mergeCell ref="B3:B2"/></mergeCells>"#,
    ] {
        assert!(matches!(
            read_workbook_bytes::<Workbook>(&with_worksheet_records(&input, records)),
            Err(IoError::Model(
                poirot_io::ModelError::OverlappingMergedRanges
                    | poirot_io::ModelError::InvalidMergedRange { .. }
            ))
        ));
    }
}

#[test]
fn worksheet_auto_filter_survives_xlsx_and_snapshot_round_trips() {
    // Fixture provenance and redistribution license are in assets/XlsxWriter.
    let bytes = include_bytes!("assets/XlsxWriter/autofilter02.xlsx");
    let mut workbook = read_workbook_bytes::<Workbook>(bytes).unwrap();
    let input = workbook.sheet(0).unwrap();
    assert!(input.tables().is_empty());
    let filter = input.auto_filter().unwrap();
    assert_eq!((filter.first, filter.last), (address("A1"), address("D51")));
    assert_eq!(filter.columns[0].index, 0);
    assert_eq!(filter.columns[0].filters.as_ref().unwrap().values, ["East"]);
    assert!(input.row_visibility(3).manually_hidden);
    assert!(!input.row_visibility(1).manually_hidden);

    let restored = Workbook::restore_snapshot()
        .from_bytes(&workbook.save_snapshot().to_buffer().unwrap())
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    assert_eq!(restored.sheet(0).unwrap(), input);
    workbook.rename_sheet(0, "Bob's Sales").apply().unwrap();

    let output = write_xlsx_to_buffer(&workbook).unwrap();
    let sheet_xml = xml(&output, "xl/worksheets/sheet1.xml");
    assert!(sheet_xml.contains(r#"<sheetPr filterMode="1""#));
    assert!(sheet_xml.contains(r#"<autoFilter ref="A1:D51"><filterColumn colId="0"><filters><filter val="East"/></filters></filterColumn></autoFilter>"#));
    let book_xml = xml(&output, "xl/workbook.xml").replace("&apos;", "'");
    assert!(book_xml.contains(r#"<definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">'Bob''s Sales'!$A$1:$D$51</definedName>"#));
    let reopened = read_workbook_bytes::<Workbook>(&output).unwrap();
    let expected = workbook.sheet(0).unwrap();
    let reopened = reopened.sheet(0).unwrap();
    assert_eq!(reopened.auto_filter(), expected.auto_filter());
    assert_eq!(
        reopened.row_visibility_entries().collect::<Vec<_>>(),
        expected.row_visibility_entries().collect::<Vec<_>>()
    );
}

#[test]
fn worksheet_filter_retains_controls_and_reports_omitted_value_criteria() {
    use poirot_io::ImportDiagnosticKind;

    let mut workbook = Workbook::new();
    workbook.add_sheet("Data").unwrap();
    let plain = write_xlsx_to_buffer(&workbook).unwrap();
    let fixture = |criteria: &str| {
        with_worksheet_records(
            &plain,
            &format!(
                concat!(
                    r#"<autoFilter ref="A1:B3"><filterColumn colId="0" hiddenButton="1">"#,
                    "{criteria}",
                    r#"</filterColumn><filterColumn colId="1"><filters><filter val="Keep"/>"#,
                    "</filters></filterColumn></autoFilter>",
                ),
                criteria = criteria,
            ),
        )
    };

    for (criteria, omitted) in [
        (r#"<filters><filter val="East"/></filters>"#, false),
        (
            r#"<filters><filter val="East"/><dateGroupItem year="2026" dateTimeGrouping="year"/></filters>"#,
            true,
        ),
    ] {
        let book = read_workbook_bytes::<Workbook>(&fixture(criteria)).unwrap();
        let filter = book.sheet(0).unwrap().auto_filter().unwrap();
        let first = &filter.columns[0];
        assert_eq!(first.hidden_button, Some(true));
        assert_eq!(first.filters.is_none(), omitted);
        if let Some(values) = &first.filters {
            assert_eq!(values.values, ["East"]);
        }
        assert_eq!(filter.columns[1].filters.as_ref().unwrap().values, ["Keep"]);
        let warning_count = book
            .file_metadata
            .as_ref()
            .unwrap()
            .import_warnings
            .iter()
            .filter(|warning| {
                warning.kind == ImportDiagnosticKind::RepresentationLoss
                    && warning
                        .detail
                        .contains("unmodeled worksheet AutoFilter metadata")
            })
            .count();
        assert_eq!(warning_count, usize::from(omitted));
        let saved = write_xlsx_to_buffer(&book).unwrap();
        assert!(!xml(&saved, "xl/worksheets/sheet1.xml").contains("dateGroupItem"));
        let reopened = read_workbook_bytes::<Workbook>(&saved).unwrap();
        assert_eq!(reopened.sheet(0).unwrap().auto_filter(), Some(filter));
    }

    let duplicate = fixture(concat!(
        r#"<filters><dateGroupItem year="2026" dateTimeGrouping="year"/></filters>"#,
        "<filters/>",
    ));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&duplicate),
        Err(IoError::Model(
            poirot_io::ModelError::InvalidWorksheetAutoFilter
        ))
    ));
}

#[test]
fn worksheet_auto_filter_rejects_out_of_range_column_offsets() {
    use poirot::model::{TableFilterColumn, WorksheetAutoFilter};

    let mut workbook = Workbook::new();
    let sheet = workbook.add_sheet("Data").unwrap();
    let mut filter = WorksheetAutoFilter {
        first: address("A1"),
        last: address("B3"),
        columns: vec![TableFilterColumn {
            index: 1,
            custom_filters: None,
            hidden_button: Some(true),
            show_button: Some(false),
            filters: None,
        }],
    };
    sheet.set_auto_filter(Some(filter.clone())).unwrap();
    filter.last = address("A3");
    assert!(sheet.set_auto_filter(Some(filter)).is_err());
    let output = write_xlsx_to_buffer(&workbook).unwrap();
    let sheet_xml = xml(&output, "xl/worksheets/sheet1.xml");
    assert!(sheet_xml.contains(r#"<autoFilter ref="A1:B3"><filterColumn colId="1" hiddenButton="1" showButton="0"/></autoFilter>"#));
    assert!(!sheet_xml.contains("filterMode="));
}

#[test]
fn worksheet_filter_criteria_count_toward_export_limit() {
    use poirot::model::{TableFilterColumn, TableFilterValues, WorksheetAutoFilter};
    use poirot_io::{ExportLimitError, WriteOptions, plan_xlsx_export};

    let mut workbook = Workbook::new();
    let sheet = workbook.add_sheet("Data").unwrap();
    let mut filter = WorksheetAutoFilter {
        first: address("A1"),
        last: address("A2"),
        columns: vec![TableFilterColumn {
            index: 0,
            custom_filters: None,
            hidden_button: None,
            show_button: None,
            filters: Some(TableFilterValues {
                blank: None,
                values: vec!["East".into()],
            }),
        }],
    };
    sheet.set_auto_filter(Some(filter.clone())).unwrap();
    let max_source_bytes = plan_xlsx_export(&workbook, WriteOptions::default())
        .unwrap()
        .source_bytes();
    filter.columns[0].filters.as_mut().unwrap().values[0] = "x".repeat(512);
    workbook
        .sheet_mut(0)
        .unwrap()
        .set_auto_filter(Some(filter))
        .unwrap();
    assert!(matches!(
        plan_xlsx_export(
            &workbook,
            WriteOptions {
                max_source_bytes,
                ..Default::default()
            }
        ),
        Err(IoError::Limit(ExportLimitError::SourceBytes { .. }))
    ));
}

#[test]
fn worksheet_filter_database_is_reserved_for_generated_names() {
    use poirot::model::{NamedRange, WorksheetAutoFilter};
    use poirot_io::WorkbookFeatureError;

    let mut workbook = Workbook::new();
    workbook
        .add_sheet("Data")
        .unwrap()
        .set_auto_filter(Some(WorksheetAutoFilter {
            first: address("A1"),
            last: address("A2"),
            columns: Vec::new(),
        }))
        .unwrap();
    let reserved = "_XLNM._filterdatabase";
    assert!(workbook.define_name(reserved, "Data!A1", Some(0)).is_err());

    // The public name records also accept direct edits. The writer checks them
    // before synthesizing the worksheet's local Excel name.
    workbook.named_ranges.push(NamedRange {
        name: reserved.into(),
        formula: "Data!A1".into(),
        sheet_scope: Some(0),
    });
    assert!(matches!(
        write_xlsx_to_buffer(&workbook),
        Err(IoError::Unsupported(
            WorkbookFeatureError::ReservedWorksheetFilterName
        ))
    ));
}
