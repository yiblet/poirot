use poirot::model::{ModelError, Workbook};
use poirot_io::{IoError, read_workbook_bytes, write_xlsx_to_buffer};
use std::io::{Cursor, Read, Write};

// Original minimal SpreadsheetML authored for this feature. No third-party data.
// Selector meanings follow https://support.microsoft.com/en-us/excel/using-structured-references-with-excel-tables.
const FIXTURE: &[u8] = include_bytes!("assets/structured-references.xlsx");

#[test]
fn header_content_edits_are_rejected_without_changing_the_table_or_references() {
    use poirot::model::{Cell, CellStyle, CellValue};

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    let original = sheet.get("A1").unwrap().unwrap().clone();
    let table = sheet.tables()[0].clone();
    let formula = sheet.get("D1").unwrap().unwrap().formula.clone();
    assert!(matches!(
        sheet.set_value("A1", "Revenue"),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(matches!(
        sheet.set(
            "A1",
            Cell {
                value: CellValue::from("Revenue"),
                ..original.clone()
            }
        ),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(matches!(
        sheet.set_formula("A1", "1"),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(matches!(
        sheet.set_formula_with_cached_value("A1", "1", 1.0.into()),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(matches!(
        sheet.remove("A1"),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(matches!(
        sheet.get_mut("A1"),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(matches!(
        sheet.row_mut(0).unwrap().get_mut(0),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert!(sheet.row_mut(1).unwrap().get_mut(0).unwrap().is_some());
    assert!(sheet.row_mut(0).unwrap().get_mut(u32::MAX).is_err());
    assert!(matches!(
        sheet.remove_row(0),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert_eq!(sheet.get("A1").unwrap(), Some(&original));
    assert_eq!(sheet.tables(), std::slice::from_ref(&table));
    assert_eq!(sheet.get("D1").unwrap().unwrap().formula, formula);
    sheet.set_value("A1", original.value.clone()).unwrap();
    let style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    sheet.set_style("A1", style.clone()).unwrap();
    sheet.set_formula("E1", "SUM(Sales[Amount])").unwrap();

    let before = book.clone();
    assert!(matches!(
        book.replace_cells([
            (0, "E2".parse().unwrap(), Some(Cell::new(99))),
            (0, "A1".parse().unwrap(), Some(Cell::new("Revenue")))
        ]),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert_eq!(book, before);

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    assert_eq!(sheet.tables(), [table]);
    assert_eq!(sheet.get("A1").unwrap().unwrap().value, original.value);
    assert_eq!(sheet.get("A1").unwrap().unwrap().style, style);
    assert_eq!(sheet.get("D1").unwrap().unwrap().formula, formula);
    assert_eq!(
        sheet.get("E1").unwrap().unwrap().formula.as_deref(),
        Some("SUM(Sales[Amount])")
    );
}

#[test]
fn table_header_cannot_receive_a_spill_cache_child() {
    use poirot::model::CellValue;

    let bytes = rewrite_table(|xml| xml.replace(r#"ref="A1:B4""#, r#"ref="B1:C4""#));
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_formula("A1", "SEQUENCE(1,2)").unwrap();
    let before = sheet.clone();
    assert!(matches!(
        sheet.set_spill_cached_value(
            "B1".parse().unwrap(),
            "A1".parse().unwrap(),
            "SEQUENCE(1,2)",
            CellValue::Number(2.)
        ),
        Err(poirot_io::ModelError::TableHeaderEdit { .. })
    ));
    assert_eq!(*sheet, before);
}

#[test]
fn tables_and_formula_text_round_trip_through_xlsx_and_source_snapshot() {
    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let sheet = book.sheet(0).unwrap();
    let table = &sheet.tables()[0];
    assert_eq!(table.id, 1);
    assert_eq!(table.display_name, "Sales");
    assert_eq!(table.first.to_string(), "A1");
    assert_eq!(table.last.to_string(), "B4");
    assert!(table.header_row && table.totals_row);
    assert_eq!(
        table
            .columns
            .iter()
            .map(|col| (col.id, col.name.as_str()))
            .collect::<Vec<_>>(),
        [(1, "Amount"), (2, "Twice")]
    );
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();
    assert_eq!(restored.sheet(0).unwrap().tables(), sheet.tables());

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let output = reopened.sheet(0).unwrap();
    assert_eq!(output.tables(), sheet.tables());
    for (address, formula) in [
        ("B2", "Sales[[#This Row],[Amount]]*2"),
        ("B3", "Sales[[#This Row],[Amount]]*2"),
        ("D1", "SUM(Sales[Amount])"),
        ("D2", "SUM(Sales[#Totals])"),
    ] {
        let load = |sheet: &poirot::model::Worksheet| {
            sheet
                .get(address)
                .unwrap()
                .unwrap()
                .formula
                .clone()
                .unwrap()
        };
        assert_eq!(load(sheet).trim_start_matches('='), formula);
        assert_eq!(load(output), load(sheet));
    }
    assert!(matches!(
        book.duplicate_sheet(0, "Copy"),
        Err(ModelError::DuplicateWorksheetTables)
    ));
    assert_eq!(book.sheets().len(), 1);
}

#[test]
fn empty_table_selector_reads_only_the_data_rows() {
    use poirot::model::CellValue;

    // MS-OI29500 defines [] as an alias for [#Data].
    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_formula("D1", "SUM(Sales[])").unwrap();
    sheet.set_formula("D2", "SUM(Sales[#Data])").unwrap();
    book.recalculate().unwrap();
    for address in ["D1", "D2"] {
        assert_eq!(
            book.stored_cell("Data", address).unwrap().unwrap().value,
            CellValue::Number(30.)
        );
    }
}

#[test]
fn dynamic_spills_cannot_cross_table_boundaries() {
    use poirot::model::{CellError, CellValue};

    // Excel rejects spilled array formulas in tables, even when cells are blank.
    // https://support.microsoft.com/en-us/excel/how-to-correct-a-spill-error
    let bytes = rewrite_table(|xml| xml.replace(r#"ref="A1:B4""#, r#"ref="B2:C5""#));
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.remove("B3").unwrap();
    sheet.set_formula("C3", "SEQUENCE(1)").unwrap();
    sheet.set_formula("A3", "SEQUENCE(1,2)").unwrap();
    sheet.set_formula("B5", "SEQUENCE(2)").unwrap();
    sheet.set_formula("D5", "SEQUENCE(2)").unwrap();

    book.recalculate().unwrap();
    let sheet = book.sheet(0).unwrap();
    for (address, expected) in [
        ("C3", CellValue::Number(1.)),
        ("A3", CellValue::Error(CellError::Spill)),
        ("B5", CellValue::Error(CellError::Spill)),
        ("D5", CellValue::Number(1.)),
        ("D6", CellValue::Number(2.)),
    ] {
        assert_eq!(sheet.get(address).unwrap().unwrap().value, expected);
    }
    for address in ["B3", "B6"] {
        assert!(sheet.get(address).unwrap().is_none());
    }
}

#[test]
fn table_insert_row_is_excluded_from_data_after_round_trips() {
    use poirot::model::{CellError, CellValue};

    // The Open XML table definition reserves a distinct row for insertRow.
    // A populated worksheet cell in that slot must not become table data.
    let bytes =
        rewrite_table(|xml| xml.replace(r#"ref="A1:B4""#, r#"ref="A1:B3" insertRow="true""#));
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    book.sheet_mut(0).unwrap().remove("B3").unwrap();
    let xlsx = write_xlsx_to_buffer(&book).unwrap();
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    let restored = Workbook::restore_snapshot()
        .from_bytes(&snapshot)
        .unwrap()
        .into_evaluation(Default::default())
        .unwrap()
        .evaluation
        .into_workbook();

    for mut workbook in [
        book,
        read_workbook_bytes::<Workbook>(&xlsx).unwrap(),
        restored,
    ] {
        let table = &workbook.sheet(0).unwrap().tables()[0];
        assert!(table.insert_row && table.totals_row);
        workbook.recalculate().unwrap();
        for (address, expected) in [
            ("A2", CellValue::Number(3.)),
            ("D1", CellValue::Error(CellError::Ref)),
            ("D2", CellValue::Number(7.)),
        ] {
            assert_eq!(
                workbook
                    .stored_cell("Data", address)
                    .unwrap()
                    .unwrap()
                    .value,
                expected
            );
        }
    }
}

#[test]
fn table_insert_row_must_fit_alongside_headers_and_totals() {
    let bytes = rewrite_table(|xml| xml.replace(r#"ref="A1:B4""#, r#"ref="A1:B2" insertRow="1""#));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(IoError::Model(
            poirot_io::ModelError::InvalidWorksheetTable { .. }
        ))
    ));
}

#[test]
fn growing_an_empty_table_fills_its_insert_row_first() {
    let bytes = rewrite_table(|xml| {
        xml.replace(r#"ref="A1:B4""#, r#"ref="A1:B2" insertRow="1""#)
            .replace(r#"totalsRowCount="1""#, r#"totalsRowCount="0""#)
            .replace("<tableColumns", r#"<autoFilter ref="A1:B1"/><tableColumns"#)
            .replace(
                r#"<tableColumn id="2" name="Twice"/>"#,
                r#"<tableColumn id="2" name="Twice"><calculatedColumnFormula>A2*2</calculatedColumnFormula></tableColumn>"#,
            )
    });
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.remove("A2").unwrap();
    sheet.remove("B2").unwrap();

    sheet.grow_table_rows("Sales", 1).unwrap();
    let table = &sheet.tables()[0];
    assert!(!table.insert_row);
    assert_eq!(table.last, "B2".parse().unwrap());
    assert_eq!(
        table.auto_filter.as_ref().unwrap().range.unwrap().1,
        table.last
    );
    assert_eq!(
        sheet.get("B2").unwrap().unwrap().formula.as_deref(),
        Some("A2*2")
    );
}

#[test]
fn invalid_column_metadata_is_refused() {
    let bytes =
        rewrite_table(|xml| xml.replace(r#"id="2" name="Twice""#, r#"id="1" name="Twice""#));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(IoError::Model(
            poirot_io::ModelError::InvalidWorksheetTable { .. }
        ))
    ));
}

#[test]
fn optional_name_and_xml_escaped_caption_round_trip() {
    use poirot::model::CellValue;

    for optional_name in ["", r#" name="""#] {
        let bytes = rewrite_table(|xml| {
            xml.replace(r#" name="Sales""#, optional_name)
                .replace(r#"name="Twice""#, r#"name="Quoted &quot;A &amp; B&quot;""#)
        });
        let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        book.sheet_mut(0)
            .unwrap()
            .set_formula("H1", "SUM(Sales[Amount])")
            .unwrap();
        book.recalculate().unwrap();
        let sheet = book.sheet(0).unwrap();
        let table = &sheet.tables()[0];
        assert_eq!(table.name, None);
        assert_eq!(table.display_name, "Sales");
        assert_eq!(table.columns[1].name, "Quoted \"A & B\"");
        assert_eq!(
            sheet.get("H1").unwrap().unwrap().value,
            CellValue::Number(10.)
        );
        let reopened =
            read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
        assert_eq!(
            reopened.sheet(0).unwrap().tables(),
            std::slice::from_ref(table)
        );
    }
    for display_name in ["", r#"displayName="""#] {
        let bytes = rewrite_table(|xml| xml.replace(r#"displayName="Sales""#, display_name));
        assert!(matches!(
            read_workbook_bytes::<Workbook>(&bytes),
            Err(IoError::Model(
                poirot_io::ModelError::InvalidWorksheetTable { .. }
            ))
        ));
    }
}

#[test]
fn table_identity_is_workbook_wide_and_geometry_is_worksheet_local() {
    use poirot_io::data::{WorkbookRecord, WorkbookSink};

    for second_sheet in [false, true] {
        let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
        let mut peer = book.sheet(0).unwrap().tables()[0].clone();
        peer.id = 2;
        peer.name = None;
        peer.display_name = "Other".into();
        let (first, last) = if second_sheet {
            book.add_sheet("Second").unwrap();
            ("A1", "B4")
        } else {
            // A second table with a different identity still cannot claim the same cells.
            let mut conflicting = book.clone();
            conflicting
                .record(WorkbookRecord::Table(peer.clone()))
                .unwrap();
            assert!(matches!(
                write_xlsx_to_buffer(&conflicting),
                Err(IoError::Model(poirot_io::ModelError::InvalidWorksheetTable { name })) if name == "Other"
            ));
            ("A5", "B8")
        };
        peer.first = first.parse().unwrap();
        peer.last = last.parse().unwrap();
        book.record(WorkbookRecord::Table(peer.clone())).unwrap();

        let output = write_xlsx_to_buffer(&book).unwrap();
        let reopened = read_workbook_bytes::<Workbook>(&output).unwrap();
        let sheet = reopened.sheet(usize::from(second_sheet)).unwrap();
        assert_eq!(sheet.tables().last(), Some(&peer));

        let invalid = rewrite_package_parts(&output, |path, xml| {
            (path == "xl/tables/table2.xml").then(|| {
                if second_sheet {
                    xml.replacen(r#" id="2""#, r#" id="1""#, 1)
                } else {
                    xml.replacen(r#"ref="A5:B8""#, r#"ref="A1:B4""#, 1)
                }
            })
        });
        assert!(matches!(
            read_workbook_bytes::<Workbook>(&invalid),
            Err(IoError::Model(poirot_io::ModelError::InvalidWorksheetTable { name })) if name == "Other"
        ));
    }
}

#[test]
fn default_internal_table_names_conflict_with_explicit_aliases_in_either_order() {
    use poirot_io::data::{WorkbookRecord, WorkbookSink};

    let seed = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let mut default = seed.sheet(0).unwrap().tables()[0].clone();
    default.name = None;
    let mut explicit = default.clone();
    explicit.id = 2;
    explicit.name = Some("LegacyAlias".into());
    explicit.display_name = "Other".into();
    explicit.first = "A6".parse().unwrap();
    explicit.last = "B9".parse().unwrap();

    for (tables, collision) in [
        ([default.clone(), explicit.clone()], "Other"),
        ([explicit, default], "Sales"),
    ] {
        let mut book = Workbook::new();
        book.add_sheet("Data").unwrap();
        for table in tables {
            book.record(WorkbookRecord::Table(table)).unwrap();
        }
        let control = write_xlsx_to_buffer(&book).unwrap();
        let reopened = read_workbook_bytes::<Workbook>(&control).unwrap();
        assert_eq!(
            reopened.sheet(0).unwrap().tables(),
            book.sheet(0).unwrap().tables()
        );

        for alias in ["", r#" name="""#] {
            let input = rewrite_package_parts(&control, |path, xml| match path {
                "xl/tables/table1.xml" => {
                    Some(xml.replacen("<table ", &format!("<table{alias} "), 1))
                }
                "xl/tables/table2.xml" => {
                    Some(xml.replace(r#"name="LegacyAlias""#, r#"name="sALES""#))
                }
                _ => None,
            });
            assert!(matches!(
                read_workbook_bytes::<Workbook>(&input),
                Err(IoError::Model(poirot_io::ModelError::InvalidWorksheetTable { name })) if name == collision
            ));
        }
    }
}

#[test]
fn table_display_name_collisions_are_typed_before_xlsx_file_output() {
    use poirot::files::XlsxSaveError;
    use poirot::model::{NamedRange, Worksheet};
    use poirot_io::data::WorkbookSource;
    use poirot_io::{WorkbookFeatureError, WriteOptions, plan_xlsx_export, write_xlsx};

    /// A downstream workbook provider with independent defined-name storage.
    struct External<'a> {
        sheets: &'a [Worksheet],
        names: [NamedRange; 1],
    }
    impl WorkbookSource for External<'_> {
        type Sheet = Worksheet;

        fn sheets(&self) -> impl ExactSizeIterator<Item = &Worksheet> {
            self.sheets.iter()
        }

        fn named_ranges(&self) -> impl Iterator<Item = &NamedRange> {
            self.names.iter()
        }
    }

    for (index, (name, scope)) in [("sALES", None), ("SALES", Some(1))]
        .into_iter()
        .enumerate()
    {
        let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
        book.add_sheet("Other").unwrap();
        let source = External {
            sheets: book.sheets(),
            names: [NamedRange {
                name: name.into(),
                formula: "1".into(),
                sheet_scope: scope,
            }],
        };
        let expected = WorkbookFeatureError::TableDisplayNameConflictsWithDefinedName {
            table: "Sales".into(),
            name: name.into(),
            sheet_scope: scope,
        };
        assert!(matches!(
            plan_xlsx_export(&source, WriteOptions::default()),
            Err(IoError::Unsupported(error)) if error == expected
        ));
        let path = std::env::temp_dir().join(format!(
            "poirot-xlsx-table-name-{}-{index}.xlsx",
            std::process::id()
        ));
        assert!(!path.exists());
        assert!(
            matches!(write_xlsx(&source, &path), Err(IoError::Unsupported(error)) if error == expected)
        );
        assert!(!path.exists());

        book.define_name(name, "1", scope).unwrap();
        std::fs::File::create_new(&path)
            .unwrap()
            .write_all(b"existing file")
            .unwrap();
        assert!(matches!(
            book.save_xlsx().write_file(&path),
            Err(XlsxSaveError::Io(IoError::Unsupported(error))) if error == expected
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"existing file");
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn table_alias_and_unresolved_case_mapping_preserve_distinct_names() {
    let input = rewrite_table(|xml| {
        xml.replace(r#" name="Sales""#, r#" name="LegacyAlias""#)
            .replace(r#"displayName="Sales""#, r#"displayName="Σales""#)
    });
    let mut book = read_workbook_bytes::<Workbook>(&input).unwrap();
    book.define_name("legacyAlias", "1", None).unwrap();
    book.define_name("σales", "2", Some(0)).unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(reopened.named_ranges, book.named_ranges);
    assert_eq!(
        reopened.sheet(0).unwrap().tables(),
        book.sheet(0).unwrap().tables()
    );
}

#[test]
fn escaped_table_attributes_preserve_reference_captions_and_filter_values() {
    use poirot::model::CellValue;

    let bytes = rewrite_table(|xml| {
        xml.replace(r#"displayName="Sales""#, r#"displayName="Sales_x005F_x0041_""#)
            .replace(r#" name="Sales""#, r#" name="Internal_x005F_x0042_""#)
            .replace(r#"name="Amount""#, r#"name="_x005F_x0041_""#)
            .replace(
                "<tableColumns",
                r#"<autoFilter ref="A1:B3"><filterColumn colId="0"><filters><filter val="a_x0009_b_x000A_c_x000D_d_x0001_"/></filters></filterColumn></autoFilter><tableColumns"#,
            )
            .replace("</table>", r#"<tableStyleInfo name="Custom_x005F_x0043_"/></table>"#)
    });
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula("H1", "SUM(Sales_x0041_[_x0041_])")
        .unwrap();
    let table = &book.sheet(0).unwrap().tables()[0];
    assert_eq!(table.name.as_deref(), Some("Internal_x0042_"));
    assert_eq!(table.display_name, "Sales_x0041_");
    assert_eq!(table.columns[0].name, "_x0041_");
    assert_eq!(
        table.style.as_ref().unwrap().name.as_deref(),
        Some("Custom_x0043_")
    );
    let criteria = table.auto_filter.as_ref().unwrap().columns[0]
        .filters
        .as_ref()
        .unwrap();
    assert_eq!(criteria.values, ["a\tb\nc\rd\u{1}"]);

    let exported = write_xlsx_to_buffer(&book).unwrap();
    let mut package = zip::ZipArchive::new(Cursor::new(&exported)).unwrap();
    let mut xml = String::new();
    package
        .by_name("xl/tables/table1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"name="_x005F_x0041_""#));
    assert!(xml.contains(r#"val="a_x0009_b_x000A_c_x000D_d_x0001_""#));
    let reopened = read_workbook_bytes::<Workbook>(&exported).unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().tables(),
        std::slice::from_ref(table)
    );

    for mut workbook in [book, reopened] {
        workbook.recalculate().unwrap();
        assert_eq!(
            workbook.stored_cell("Data", "H1").unwrap().unwrap().value,
            CellValue::Number(10.)
        );
    }
}

#[test]
fn table_attributes_with_lone_surrogate_escapes_are_refused() {
    let bytes = rewrite_table(|xml| xml.replace(r#"name="Amount""#, r#"name="_xD800_""#));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(IoError::Model(
            poirot_io::ModelError::InvalidWorksheetTable { .. }
        ))
    ));
}

fn rewrite_table(rewrite: impl Fn(&str) -> String) -> Vec<u8> {
    rewrite_fixture_part("xl/tables/table1.xml", rewrite)
}

fn rewrite_fixture_part(path: &str, rewrite: impl Fn(&str) -> String) -> Vec<u8> {
    rewrite_package_parts(FIXTURE, |name, xml| (name == path).then(|| rewrite(xml)))
}

fn rewrite_package_parts(bytes: &[u8], rewrite: impl Fn(&str, &str) -> Option<String>) -> Vec<u8> {
    let mut input = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        writer
            .start_file(
                entry.name().unwrap(),
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
        let mut xml = String::new();
        entry.read_to_string(&mut xml).unwrap();
        let replacement = rewrite(&entry.name().unwrap(), &xml);
        writer
            .write_all(replacement.as_deref().unwrap_or(&xml).as_bytes())
            .unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn qualified_table_selectors_use_the_imported_sections_and_columns() {
    use poirot::eval::{EvaluationOutcome, run_formula};
    use poirot::model::{CellError, CellValue};

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    book.add_sheet("Summary").unwrap();
    // The fixture's data rows are 3 and 7, with separate headers and a literal 10
    // in the totals row. Selector meanings follow the Microsoft reference above.
    for (formula, expected) in [
        ("SUM(Sales[Amount])", CellValue::Number(10.)),
        ("SUM(sALES[[#DATA],[aMOUNT]])", CellValue::Number(10.)),
        ("SUM(Sales[[#Totals],[Amount]])", CellValue::Number(10.)),
        ("SUM(Sales[[#All],[Amount]])", CellValue::Number(20.)),
        (
            "INDEX(Sales[[#Headers],[Amount]],1)",
            CellValue::Text("Amount".into()),
        ),
        ("COLUMNS(Sales[[Amount]:[Twice]])", CellValue::Number(2.)),
        ("ROWS(Sales)", CellValue::Number(2.)),
        ("SUM(Sales[Unknown])", CellValue::Error(CellError::Ref)),
        (
            "SUM(UnknownTable[Amount])",
            CellValue::Error(CellError::Name),
        ),
    ] {
        let result = run_formula(
            &book,
            1,
            "B1".parse().unwrap(),
            formula,
            Default::default(),
            Default::default(),
        );
        let EvaluationOutcome::Complete { value, .. } = result else {
            panic!("{formula}: {result:?}");
        };
        assert_eq!(value, expected, "{formula}");
    }
}

#[test]
fn table_area_reads_invalidate_incremental_results_after_cell_edits() {
    use poirot::calculation::EvaluationContext;
    use poirot::model::CellValue;

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    book.add_sheet("Summary")
        .unwrap()
        .set_formula("A1", "SUM(Sales[Amount])")
        .unwrap();
    let mut scenario = book.overlay().build().unwrap();
    let local = scenario.target("Data!D1").unwrap();
    let cross = scenario.target("Summary!A1").unwrap();
    let totals = scenario.target("Data!D2").unwrap();
    let input = scenario.target("Data!A2").unwrap();
    let context = EvaluationContext::default();
    for (amount, expected) in [(3., 10.), (5., 12.)] {
        scenario.set_value(input, amount).unwrap();
        let mut run = scenario.evaluation(&context).unwrap();
        assert_eq!(run.cell(local).unwrap(), CellValue::Number(expected));
        assert_eq!(run.cell(cross).unwrap(), CellValue::Number(expected));
        assert_eq!(run.cell(totals).unwrap(), CellValue::Number(10.));
    }

    let bytes = scenario.save_snapshot().to_buffer().unwrap();
    let mut restored = Workbook::restore_snapshot()
        .prepared_policy(poirot::snapshots::PreparedPolicy::RequireCompatible)
        .from_bytes(&bytes)
        .unwrap()
        .into_overlay()
        .unwrap();
    restored.set_value(input, 9.).unwrap();
    let mut run = restored.evaluation(&context).unwrap();
    assert_eq!(run.cell(local).unwrap(), CellValue::Number(16.));
    assert_eq!(run.cell(cross).unwrap(), CellValue::Number(16.));
}

#[test]
fn formula_copy_preserves_table_column_spelling_and_translates_cell_addresses() {
    use poirot_parsing::formula::{FormulaLocation, TranslationPlan, TranslationPolicy};

    let translated = TranslationPlan::new(
        "SUM(Sales[[#Headers],[#Data],[A1]])+A1+ROWS(Sales['#Count])",
        FormulaLocation { row: 0, column: 0 },
        FormulaLocation { row: 1, column: 1 },
        TranslationPolicy::default(),
    )
    .unwrap();
    assert_eq!(
        translated.replacement().trim_start_matches('='),
        "SUM(Sales[[#Headers],[#Data],[A1]])+B2+ROWS(Sales['#Count])"
    );
}

#[test]
fn current_row_selectors_use_the_formula_row_and_plain_local_columns_use_data_rows() {
    use poirot::eval::{EvaluationOutcome, run_formula};
    use poirot::model::{CellError, CellValue};

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    book.add_sheet("Summary").unwrap();
    // The source table spans A1:B4. Rows 2 and 3 contain 3 and 7.
    // See Microsoft Structure References, MS-OI29500 section 3.2.3.1.1.
    for (sheet, address, formula, expected) in [
        (0, "B2", "[@Amount]", CellValue::Number(3.)),
        (0, "B3", "[@[Amount]]", CellValue::Number(7.)),
        (0, "B2", "[[#This Row],[Amount]]", CellValue::Number(3.)),
        (0, "B3", "SUM([Amount])", CellValue::Number(10.)),
        (0, "D3", "Sales[@Amount]", CellValue::Number(7.)),
        (
            0,
            "D2",
            "COLUMNS(Sales[@[Amount]:[Twice]])",
            CellValue::Number(2.),
        ),
        (
            1,
            "D2",
            "Sales[[#This Row],[Amount]]",
            CellValue::Number(3.),
        ),
        (0, "B1", "[@Amount]", CellValue::Error(CellError::Value)),
        (
            0,
            "B4",
            "Sales[@Amount]",
            CellValue::Error(CellError::Value),
        ),
        (
            0,
            "B5",
            "Sales[@Amount]",
            CellValue::Error(CellError::Value),
        ),
        (0, "D2", "[@Amount]", CellValue::Error(CellError::Value)),
        (1, "B2", "[@Amount]", CellValue::Error(CellError::Value)),
    ] {
        let result = run_formula(
            &book,
            sheet,
            address.parse().unwrap(),
            formula,
            Default::default(),
            Default::default(),
        );
        let EvaluationOutcome::Complete { value, .. } = result else {
            panic!("{address}: {formula}: {result:?}");
        };
        assert_eq!(value, expected, "{address}: {formula}");
    }
}

#[test]
fn unqualified_table_column_intersects_in_arithmetic_but_not_sum() {
    use poirot::eval::{EvaluationOutcome, run_formula};
    use poirot::model::CellValue;

    // Microsoft documents row-wise multiplication in "Qualifying structured
    // references in calculated columns". The two source amounts are 3 and 7.
    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    for (address, formula, expected) in [
        ("B2", "[Amount]*2", 6.),
        ("B3", "[Amount]*2", 14.),
        ("B4", "SUM([Amount])", 10.),
    ] {
        let result = run_formula(
            &book,
            0,
            address.parse().unwrap(),
            formula,
            Default::default(),
            Default::default(),
        );
        let EvaluationOutcome::Complete { value, .. } = result else {
            panic!("{result:?}");
        };
        assert_eq!(value, CellValue::Number(expected));
        book.sheet_mut(0)
            .unwrap()
            .set_formula(address, formula)
            .unwrap();
    }
    book.recalculate().unwrap();
    for (address, expected) in [("B2", 6.), ("B3", 14.), ("B4", 10.)] {
        assert_eq!(
            book.stored_cell("Data", address).unwrap().unwrap().value,
            CellValue::Number(expected)
        );
    }
}

#[test]
fn table_arithmetic_in_array_consumers_keeps_every_data_row() {
    use poirot::model::CellValue;

    // Both forms square the complete data column before SUMPRODUCT sums it.
    // The data contains 3 and 7, so the expected result is 9 + 49.
    for formula in [
        "SUMPRODUCT([Amount]*[Amount])",
        "SUMPRODUCT([[#Data],[Amount]]*[[#Data],[Amount]])",
    ] {
        let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
        book.sheet_mut(0)
            .unwrap()
            .set_formula("B2", formula)
            .unwrap();
        book.recalculate().unwrap();
        assert_eq!(
            book.stored_cell("Data", "B2").unwrap().unwrap().value,
            CellValue::Number(58.),
            "{formula}"
        );
    }
}

#[test]
fn short_calculated_column_formulas_track_row_edits_after_reopening() {
    use poirot::calculation::EvaluationContext;
    use poirot::model::CellValue;

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    for at in ["B2", "B3"] {
        sheet.set_formula(at, "[Amount]*2").unwrap();
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let context = EvaluationContext::default();
    for book in [book, reopened] {
        let mut scenario = book.overlay().build().unwrap();
        let input = scenario.target("Data!A3").unwrap();
        let first = scenario.target("Data!B2").unwrap();
        let second = scenario.target("Data!B3").unwrap();
        {
            let mut eval = scenario.evaluation(&context).unwrap();
            assert_eq!(eval.cell(first).unwrap(), CellValue::Number(6.));
            assert_eq!(eval.cell(second).unwrap(), CellValue::Number(14.));
        }
        scenario.set_value(input, 9.).unwrap();
        assert_eq!(
            scenario.cached_value(first).as_deref(),
            Some(&CellValue::Number(6.))
        );
        let mut eval = scenario.evaluation(&context).unwrap();
        assert_eq!(eval.cell(first).unwrap(), CellValue::Number(6.));
        assert_eq!(eval.cell(second).unwrap(), CellValue::Number(18.));
    }
}

#[test]
fn current_row_formulas_reopen_and_invalidate_only_the_edited_row() {
    use poirot::calculation::EvaluationContext;
    use poirot::model::CellValue;

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula("B2", "[@Amount]*2")
        .unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    assert_eq!(
        reopened
            .sheet(0)
            .unwrap()
            .get("B2")
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("[@Amount]*2")
    );
    let context = EvaluationContext::default();
    for book in [&book, &reopened] {
        let mut scenario = book.overlay().build().unwrap();
        let input = scenario.target("Data!A2").unwrap();
        let first = scenario.target("Data!B2").unwrap();
        let second = scenario.target("Data!B3").unwrap();
        {
            let mut eval = scenario.evaluation(&context).unwrap();
            assert_eq!(eval.cell(first).unwrap(), CellValue::Number(6.));
            assert_eq!(eval.cell(second).unwrap(), CellValue::Number(14.));
        }
        scenario.set_value(input, 5.).unwrap();
        assert_eq!(
            scenario.cached_value(second).as_deref(),
            Some(&CellValue::Number(14.))
        );
        let mut eval = scenario.evaluation(&context).unwrap();
        assert_eq!(eval.cell(first).unwrap(), CellValue::Number(10.));
        assert_eq!(eval.cell(second).unwrap(), CellValue::Number(14.));
    }
}

#[test]
fn translating_a_current_row_reference_keeps_its_row_selector() {
    use poirot_parsing::formula::{FormulaLocation, TranslationPlan, TranslationPolicy};

    let translated = TranslationPlan::new(
        "[@[Sales Amount]]+A2",
        FormulaLocation { row: 1, column: 1 },
        FormulaLocation { row: 2, column: 1 },
        TranslationPolicy::default(),
    )
    .unwrap();
    assert_eq!(
        translated.replacement().trim_start_matches('='),
        "[[#This Row],[Sales Amount]]+A3"
    );
}

#[test]
fn xlsx_map_over_two_table_columns_recomputes_after_edits() {
    use poirot::calculation::EvaluationContext;
    use poirot::eval::{ArrayResultPolicy, EvaluationPolicy};
    use poirot::model::CellValue;

    // Adapt the Microsoft MAP table-column example to the source fixture's
    // two numeric columns. Each callback adds the corresponding two values.
    // https://support.microsoft.com/en-us/excel/functions/map-function
    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    book.add_sheet("Summary")
        .unwrap()
        .set_formula("A1", "MAP(Sales[Amount],Sales[Twice],LAMBDA(a,b,a+b))")
        .unwrap();
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let imported = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let mut scenario = imported
        .overlay()
        .policy(EvaluationPolicy {
            arrays: ArrayResultPolicy::DynamicSpill,
            ..Default::default()
        })
        .build()
        .unwrap();
    let context = EvaluationContext::default();
    let source = scenario.target("Data!A3").unwrap();
    let first = scenario.target("Summary!A1").unwrap();
    let second = scenario.target("Summary!A2").unwrap();
    for (value, expected) in [(7., 21.), (10., 30.)] {
        scenario.set_value(source, value).unwrap();
        let mut eval = scenario.evaluation(&context).unwrap();
        assert_eq!(eval.cell(first).unwrap(), CellValue::Number(9.));
        assert_eq!(eval.cell(second).unwrap(), CellValue::Number(expected));
    }
}

#[test]
fn indirect_resolves_intact_table_selectors_in_the_callers_context() {
    use poirot::eval::{EvaluationBudgets, EvaluationError, EvaluationOutcome, run_formula};
    use poirot::model::{CellError, CellValue};

    let bytes =
        rewrite_table(|xml| xml.replace(r#"name="Twice""#, r#"name="Notes!Net: O&apos;Brien""#));
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    book.add_sheet("Summary").unwrap();
    // Microsoft documents A1-mode INDIRECT reference text and bracketed table
    // selectors. The fixture contains Amount 3 and 7 and the doubled column.
    // https://support.microsoft.com/en-us/excel/functions/indirect-function
    // https://support.microsoft.com/en-us/excel/using-structured-references-with-excel-tables
    for (sheet, address, formula, expected) in [
        (1, "A1", r#"SUM(INDIRECT("Sales[Amount]"))"#, 10.0.into()),
        (
            1,
            "A1",
            r#"SUM(INDIRECT("Sales[[Notes!Net: O''Brien]]"))"#,
            20.0.into(),
        ),
        (
            1,
            "A1",
            r#"COLUMNS(INDIRECT("Sales[[Amount]:[Notes!Net: O''Brien]]"))"#,
            2.0.into(),
        ),
        (0, "B3", r#"INDIRECT("[@Amount]")"#, 7.0.into()),
        (0, "D2", r#"INDIRECT("R[0]C[-3]",FALSE)"#, 3.0.into()),
        (
            1,
            "A1",
            r#"INDIRECT("Sales[Amount]",FALSE)"#,
            CellValue::Error(CellError::Ref),
        ),
        (
            1,
            "A1",
            r#"INDIRECT("Sales[Missing]")"#,
            CellValue::Error(CellError::Ref),
        ),
        (
            1,
            "A1",
            r#"INDIRECT("UnknownTable[Amount]")"#,
            CellValue::Error(CellError::Ref),
        ),
        (
            1,
            "A1",
            r#"INDIRECT("Sales[Amount]+A1")"#,
            CellValue::Error(CellError::Ref),
        ),
        (
            1,
            "A1",
            r#"INDIRECT("Sales[Amount")"#,
            CellValue::Error(CellError::Ref),
        ),
    ] {
        let result = run_formula(
            &book,
            sheet,
            address.parse().unwrap(),
            formula,
            Default::default(),
            Default::default(),
        );
        let EvaluationOutcome::Complete { value, .. } = result else {
            panic!("{formula}: {result:?}");
        };
        assert_eq!(value, expected, "{formula}");
    }

    let external = run_formula(
        &book,
        1,
        "A1".parse().unwrap(),
        r#"IFERROR(INDIRECT("[outside.xlsx]Data!Sales[[Notes!Net: O''Brien]]"),99)"#,
        Default::default(),
        Default::default(),
    );
    assert!(matches!(
        external,
        EvaluationOutcome::Aborted {
            failure: EvaluationError::UnsupportedCapability { .. },
            ..
        }
    ));
    let restricted = run_formula(
        &book,
        1,
        "A1".parse().unwrap(),
        r#"IFERROR(INDIRECT("Sales[Amount]"),99)"#,
        Default::default(),
        EvaluationBudgets {
            text_bytes: 30,
            ..Default::default()
        },
    );
    assert!(matches!(
        restricted,
        EvaluationOutcome::Aborted {
            failure: EvaluationError::Budget(_),
            ..
        }
    ));
}

#[test]
fn indirect_tracks_the_consumed_table_column_and_memoizes_within_each_cycle() {
    use poirot::calculation::EvaluationContext;
    use poirot::model::CellValue;

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    // Make the two columns independent so no transitive read masks reuse.
    let data = book.sheet_mut(0).unwrap();
    data.set_value("B2", 6.0).unwrap();
    data.set_value("B3", 14.0).unwrap();
    let sheet = book.add_sheet("Summary").unwrap();
    sheet.set_value("A1", "Sales[Amount]").unwrap();
    sheet.set_formula("B1", "SUM(INDIRECT(A1))").unwrap();
    sheet.set_value("C1", 0.0).unwrap();
    let mut scenario = book.overlay().build().unwrap();
    let text = scenario.target("Summary!A1").unwrap();
    let output = scenario.target("Summary!B1").unwrap();
    let unrelated = scenario.target("Summary!C1").unwrap();
    let amount = scenario.target("Data!A2").unwrap();
    let twice = scenario.target("Data!B2").unwrap();
    let context = EvaluationContext::default();
    for (edit, cached_before_cycle, expected) in [
        (None, None, 10.0),
        (Some((unrelated, 1.0.into())), Some(10.0), 10.0),
        (Some((amount, 5.0.into())), None, 12.0),
        (
            Some((text, CellValue::Text("Sales[Twice]".into()))),
            None,
            20.0,
        ),
        (Some((amount, 9.0.into())), Some(20.0), 20.0),
        (Some((twice, 11.0.into())), None, 25.0),
    ] {
        if let Some((target, value)) = edit {
            scenario.set_value(target, value).unwrap();
        }
        assert_eq!(
            scenario.cached_value(output).as_deref(),
            cached_before_cycle.map(CellValue::Number).as_ref()
        );
        // A new cycle recalculates volatile INDIRECT. A second read inside that
        // cycle uses its memoized result without parsing the selector again.
        let mut cycle = scenario.evaluation_with_profiling(&context, true).unwrap();
        for _ in 0..2 {
            assert_eq!(cycle.cell(output).unwrap(), CellValue::Number(expected));
        }
        let usage = cycle.finish().execution.unwrap();
        assert_eq!(usage.formula_executions, 1);
        assert_eq!(usage.dynamic_parse_attempts, 1);
    }
}

#[test]
fn combined_table_sections_roundtrip_and_track_included_rows() {
    use poirot::calculation::EvaluationContext;
    use poirot::model::CellValue;
    use poirot::snapshots::PreparedPolicy;

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let sheet = book.add_sheet("Summary").unwrap();
    let formulas = [
        (
            "A1",
            "ROWS(Sales[[#Headers],[#Data]])",
            CellValue::Number(3.),
        ),
        (
            "A2",
            "INDEX(Sales[[#Headers],[#Data],[Amount]],1)",
            CellValue::Text("Amount".into()),
        ),
        (
            "A3",
            "SUM(Sales[[#Headers],[#Data],[Amount]])",
            CellValue::Number(10.),
        ),
        (
            "A4",
            "SUM(Sales[[#Data],[#Totals],[Amount]])",
            CellValue::Number(20.),
        ),
        (
            "A5",
            "COLUMNS(Sales[[#Data],[#Totals],[Amount]:[Twice]])",
            CellValue::Number(2.),
        ),
    ];
    for (address, formula, _) in &formulas {
        sheet.set_formula(*address, *formula).unwrap();
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let mut scenario = reopened.overlay().build().unwrap();
    let context = EvaluationContext::default();
    for (address, formula, expected) in formulas {
        assert_eq!(
            reopened
                .sheet(1)
                .unwrap()
                .get(address)
                .unwrap()
                .unwrap()
                .formula
                .as_deref(),
            Some(formula)
        );
        let target = scenario.target(&format!("Summary!{address}")).unwrap();
        assert_eq!(
            scenario.evaluation(&context).unwrap().cell(target).unwrap(),
            expected
        );
    }
    let data = scenario.target("Data!A2").unwrap();
    let totals = scenario.target("Data!A4").unwrap();
    let headers_and_data = scenario.target("Summary!A3").unwrap();
    let data_and_totals = scenario.target("Summary!A4").unwrap();
    let snapshot = scenario.save_snapshot().to_buffer().unwrap();
    let mut restored = Workbook::restore_snapshot()
        .prepared_policy(PreparedPolicy::RequireCompatible)
        .from_bytes(&snapshot)
        .unwrap()
        .into_overlay()
        .unwrap();
    restored.set_value(totals, 20.).unwrap();
    {
        let mut run = restored.evaluation(&context).unwrap();
        assert_eq!(run.cell(headers_and_data).unwrap(), CellValue::Number(10.));
        assert_eq!(run.cell(data_and_totals).unwrap(), CellValue::Number(30.));
    }
    restored.set_value(data, 5.).unwrap();
    let mut run = restored.evaluation(&context).unwrap();
    assert_eq!(run.cell(headers_and_data).unwrap(), CellValue::Number(12.));
    assert_eq!(run.cell(data_and_totals).unwrap(), CellValue::Number(32.));
}

#[test]
fn combined_data_and_totals_exclude_the_insert_placeholder() {
    use poirot::model::CellValue;

    // MS-OI29500 defines the combined selector as the union of its two sections.
    // The fixture's A2, A3 and A4 contain 3, 7 and 10 respectively.
    let bytes = rewrite_table(|xml| xml.replace(r#"ref="A1:B4""#, r#"ref="A1:B4" insertRow="1""#));
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet
        .set_formula("D3", "SUM(Sales[[#Data],[#Totals],[Amount]])")
        .unwrap();
    sheet
        .set_formula(
            "D4",
            r#"SUM(INDIRECT("Sales[[#Data],[#Totals],[Amount]]"))"#,
        )
        .unwrap();
    book.recalculate().unwrap();
    for address in ["D3", "D4"] {
        assert_eq!(
            book.stored_cell("Data", address).unwrap().unwrap().value,
            CellValue::Number(13.)
        );
    }
}

#[test]
fn combined_table_sections_require_each_selected_section() {
    use poirot::eval::{EvaluationOutcome, run_formula};
    use poirot::model::{CellError, CellValue};

    for (from, to, selector) in [
        (
            "headerRowCount=\"1\"",
            "headerRowCount=\"0\"",
            "[#Headers],[#Data]",
        ),
        (
            "totalsRowCount=\"1\"",
            "totalsRowCount=\"0\"",
            "[#Data],[#Totals]",
        ),
        ("A1:B4", "A1:B2", "[#Headers],[#Data]"),
        ("A1:B4", "A1:B2", "[#Data],[#Totals]"),
    ] {
        let bytes = rewrite_table(|xml| xml.replace(from, to));
        let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        let formula = format!("ROWS(Sales[{selector}])");
        assert!(
            matches!(
                run_formula(
                    &book,
                    0,
                    "E1".parse().unwrap(),
                    &formula,
                    Default::default(),
                    Default::default()
                ),
                EvaluationOutcome::Complete {
                    value: CellValue::Error(CellError::Ref),
                    ..
                }
            ),
            "{from} -> {to}, {formula}"
        );
    }
}

#[test]
fn table_definitions_survive_xlsx_and_source_snapshots() {
    // Original input values and formula text. SpreadsheetML defines these records
    // separately from sheet cells.
    // https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/working-with-tables
    let bytes = rewrite_table(|xml| {
        xml.replace(
            "<tableColumns",
            r#"<autoFilter ref="A1:B3"><filterColumn colId="0" hiddenButton="1" showButton="false"><filters blank="true" calendarType="gregorian"><filter val=" A&amp;&quot; "/><filter val=""/></filters></filterColumn></autoFilter><tableColumns"#,
        )
        .replace(
            r#"<tableColumn id="2" name="Twice"/>"#,
            r#"<tableColumn id="2" name="Twice"><calculatedColumnFormula array="1">IF([@Amount]&lt;7,<![CDATA["A&B"]]><!--formula-->,&quot;&quot;)&#13;</calculatedColumnFormula></tableColumn>"#,
        )
        .replace(
            "</table>",
            r#"<tableStyleInfo name="TableStyleMedium2" showFirstColumn="1" showLastColumn="0" showRowStripes="true" showColumnStripes="false"/></table>"#,
        )
    });
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let table = &book.sheet(0).unwrap().tables()[0];
    let style = table.style.as_ref().unwrap();
    assert_eq!(style.name.as_deref(), Some("TableStyleMedium2"));
    assert_eq!(
        [
            style.show_first_column,
            style.show_last_column,
            style.show_row_stripes,
            style.show_column_stripes
        ],
        [Some(true), Some(false), Some(true), Some(false)]
    );
    let filter = table.auto_filter.as_ref().unwrap();
    assert_eq!(
        filter.range,
        Some(("A1".parse().unwrap(), "B3".parse().unwrap()))
    );
    let column = &filter.columns[0];
    assert_eq!(
        (column.index, column.hidden_button, column.show_button),
        (0, Some(true), Some(false))
    );
    let criteria = column.filters.as_ref().unwrap();
    assert_eq!(criteria.blank, Some(true));
    assert_eq!(criteria.values, [" A&\" ", ""]);
    let formula = table.columns[1].calculated_formula.as_ref().unwrap();
    assert_eq!(formula.array, Some(true));
    assert_eq!(formula.text, concat!(r#"IF([@Amount]<7,"A&B","")"#, "\r"));
    for restored in [
        read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap(),
        Workbook::restore_snapshot()
            .from_bytes(&book.save_snapshot().to_buffer().unwrap())
            .unwrap()
            .into_evaluation(Default::default())
            .unwrap()
            .evaluation
            .into_workbook(),
    ] {
        assert_eq!(
            restored.sheet(0).unwrap().tables(),
            std::slice::from_ref(table)
        );
        assert_eq!(
            restored.sheet(0).unwrap().get("B2").unwrap(),
            book.sheet(0).unwrap().get("B2").unwrap()
        );
    }
}

#[test]
fn empty_filters_are_distinct_from_missing_filters_and_unmodeled_criteria_warn() {
    let base = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    assert!(base.sheet(0).unwrap().tables()[0].auto_filter.is_none());
    for filter in [
        r#"<autoFilter ref="A1:B3"/>"#,
        r#"<autoFilter ref="A1:B3"><filterColumn colId="0"><dynamicFilter type="today"/></filterColumn></autoFilter>"#,
    ] {
        let bytes =
            rewrite_table(|xml| xml.replace("<tableColumns", &format!("{filter}<tableColumns")));
        let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        let table = &book.sheet(0).unwrap().tables()[0];
        assert!(table.auto_filter.is_some());
        if filter.contains("dynamicFilter") {
            assert!(
                book.file_metadata
                    .as_ref()
                    .unwrap()
                    .import_warnings
                    .iter()
                    .any(|warning| warning
                        .detail
                        .contains("unmodeled metadata for Excel table"))
            );
        }
        let reopened =
            read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
        assert_eq!(
            reopened.sheet(0).unwrap().tables(),
            std::slice::from_ref(table)
        );
    }
}

#[test]
fn literal_table_filters_preserve_values_across_xml_formatting() {
    let input = |criteria: &str| {
        rewrite_table(|xml| {
            xml.replace("<tableColumns", &format!(concat!(
                r#"<autoFilter ref="A1:B3"><filterColumn colId="0"><filters blank="1" calendarType="gregorian">"#,
                "{}",
                "</filters></filterColumn></autoFilter><tableColumns",
            ), criteria))
        })
    };
    let canonical =
        read_workbook_bytes::<Workbook>(&input(r#"<filter val=" 10 &amp; 20 "/>"#)).unwrap();
    let tables = canonical.sheet(0).unwrap().tables();
    let values = tables[0].auto_filter.as_ref().unwrap().columns[0]
        .filters
        .as_ref()
        .unwrap();
    assert_eq!(values.blank, Some(true));
    assert_eq!(values.values, [" 10 & 20 "]);
    for formatting in [
        "",
        "\r\n   \t",
        "<!-- producer -->",
        "<?producer format?><![CDATA[ \t]]>&#x20;&#13;",
    ] {
        let explicit = format!(r#"<filter val=" 10 &amp; 20 ">{formatting}</filter>"#);
        let book = read_workbook_bytes::<Workbook>(&input(&explicit)).unwrap();
        assert_eq!(book.sheet(0).unwrap().tables(), tables);
        assert_eq!(book.file_metadata, canonical.file_metadata);
        let reopened =
            read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
        assert_eq!(reopened.sheet(0).unwrap().tables(), tables);
    }

    for unsupported in [
        r#"<filter val="10"><child/></filter>"#,
        r#"<filter val="10">&amp;</filter>"#,
        r#"<filter val="10">&#xA0;</filter>"#,
        r#"<filter val="10"/><dateGroupItem year="2026" dateTimeGrouping="year"/>"#,
    ] {
        let book = read_workbook_bytes::<Workbook>(&input(unsupported)).unwrap();
        let filter = book.sheet(0).unwrap().tables()[0]
            .auto_filter
            .as_ref()
            .unwrap();
        assert_eq!(filter.columns[0].filters, None);
        assert!(
            book.file_metadata
                .unwrap()
                .import_warnings
                .iter()
                .any(|warning| {
                    warning.kind == poirot_io::ImportDiagnosticKind::RepresentationLoss
                        && warning
                            .detail
                            .contains("unmodeled metadata for Excel table")
                })
        );
    }

    assert!(matches!(
        read_workbook_bytes::<Workbook>(&input(r#"<filter val="10">&unknown;</filter>"#)),
        Err(IoError::Model(
            poirot_io::ModelError::InvalidWorksheetTable { .. }
        ))
    ));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&input(r#"<filter val="10"></wrong>"#)),
        Err(IoError::Xml(poirot_io::XmlCodecError::Parse(_)))
    ));
}

#[test]
fn malformed_table_filter_geometry_or_columns_are_rejected() {
    for filter in [
        r#"<autoFilter ref="A1:C3"/>"#,
        r#"<autoFilter ref="A1:B3"><filterColumn colId="2"/></autoFilter>"#,
        r#"<autoFilter ref="A1:B3"><filterColumn colId="0"/><filterColumn colId="0"/></autoFilter>"#,
    ] {
        let bytes =
            rewrite_table(|xml| xml.replace("<tableColumns", &format!("{filter}<tableColumns")));
        assert!(
            matches!(
                read_workbook_bytes::<Workbook>(&bytes),
                Err(IoError::Model(
                    poirot_io::ModelError::InvalidWorksheetTable { .. }
                ))
            ),
            "{filter}"
        );
    }
}

#[test]
fn table_definition_payloads_obey_export_and_snapshot_quotas() {
    use poirot::snapshots::{SnapshotError, SnapshotLimits};
    use poirot_io::{ExportLimitError, WriteOptions, plan_xlsx_export};

    let base = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let filter = format!(
        r#"<autoFilter ref="A1:B3"><filterColumn colId="0"><filters><filter val="{}"/></filters></filterColumn></autoFilter>"#,
        "p".repeat(10_000)
    );
    let bytes =
        rewrite_table(|xml| xml.replace("<tableColumns", &format!("{filter}<tableColumns")));
    let book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let base_bytes = plan_xlsx_export(&base, WriteOptions::default())
        .unwrap()
        .source_bytes();
    let opts = WriteOptions {
        max_source_bytes: base_bytes,
        ..Default::default()
    };
    assert!(matches!(
        plan_xlsx_export(&book, opts),
        Err(IoError::Limit(ExportLimitError::SourceBytes { .. }))
    ));

    let limits = SnapshotLimits::default().max_decoded_bytes(4_000);
    let base_snapshot = base.save_snapshot().to_buffer().unwrap();
    assert!(
        Workbook::restore_snapshot()
            .limits(limits)
            .from_bytes(&base_snapshot)
            .is_ok()
    );
    let snapshot = book.save_snapshot().to_buffer().unwrap();
    assert!(matches!(
        Workbook::restore_snapshot()
            .limits(limits)
            .from_bytes(&snapshot),
        Err(SnapshotError::Quota(_))
    ));
}

#[test]
fn external_table_relationships_are_refused() {
    use poirot_io::opc::OpcError;

    let bytes = rewrite_fixture_part("xl/worksheets/_rels/sheet1.xml.rels", |xml| {
        xml.replace(
            r#"Target="../tables/table1.xml""#,
            r#"Target="https://example.invalid/table.xml" TargetMode="External""#,
        )
    });
    assert!(matches!(
        read_workbook_bytes::<Workbook>(&bytes),
        Err(IoError::Opc(OpcError::ExternalRelationship { .. }))
    ));
}

fn growable_table(formula: &str, filter_end: &str, array: bool) -> Workbook {
    let bytes = rewrite_table(|xml| {
        xml.replace(r#"ref="A1:B4""#, r#"ref="A1:B3""#)
            .replace(r#"totalsRowCount="1""#, r#"totalsRowCount="0""#)
            .replace("<tableColumns", &format!(r#"<autoFilter ref="A1:{filter_end}"/><tableColumns"#))
            .replace(
                r#"<tableColumn id="2" name="Twice"/>"#,
                &format!(r#"<tableColumn id="2" name="Twice"><calculatedColumnFormula array="{}">{formula}</calculatedColumnFormula></tableColumn>"#, u8::from(array)),
            )
    });
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    book.sheet_mut(0).unwrap().remove("A4").unwrap();
    book
}

#[test]
fn table_calculated_columns_follow_sheet_rename_and_fill_new_rows() {
    use poirot::editing::FormulaSource;
    use poirot::model::CellValue;

    let mut book = growable_table("Inputs!A2", "B3", false);
    let inputs = book.add_sheet("Inputs").unwrap();
    inputs.set_value("A2", 12.).unwrap();
    inputs.set_value("A4", 34.).unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula("B2", "Inputs!A2")
        .unwrap();

    let outcome = book.rename_sheet(1, "Renamed Inputs").apply().unwrap();
    assert_eq!(
        outcome.changed_sources,
        [
            FormulaSource::Cell {
                sheet: 0,
                address: "B2".parse().unwrap(),
            },
            FormulaSource::CalculatedColumn {
                sheet: 0,
                table: 0,
                column: 1,
            },
        ]
    );

    // Reload before growing to exercise the table definition written to XLSX.
    let mut reopened =
        read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
    let sheet = reopened.sheet_mut(0).unwrap();
    let formula = sheet.tables()[0].columns[1]
        .calculated_formula
        .as_ref()
        .unwrap();
    assert_eq!(formula.text, "'Renamed Inputs'!A2");
    assert_eq!(formula.array, Some(false));
    sheet.grow_table_rows("Sales", 1).unwrap();
    reopened.recalculate().unwrap();
    for (address, formula, value) in [
        ("B2", "'Renamed Inputs'!A2", 12.),
        ("B4", "'Renamed Inputs'!A4", 34.),
    ] {
        let cell = reopened.stored_cell("Data", address).unwrap().unwrap();
        assert_eq!(cell.formula.as_deref(), Some(formula));
        assert_eq!(cell.value, CellValue::Number(value));
    }
}

#[test]
fn lexical_calculated_column_storage_can_fill_new_rows_after_reopening() {
    use poirot::model::CellValue;

    // Adapted from Poirot's XLSX tests at https://github.com/yiblet/poirot/commit/121f398.
    let book = growable_table("LET(amount,[@Amount],amount*2)", "B3", false);
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut package = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    package
        .by_name("xl/tables/table1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let source = "_xlfn.LET(_xlpm.amount,[[#This Row],[Amount]],_xlpm.amount*2)";
    assert!(xml.contains(&format!(
        r#"<calculatedColumnFormula array="0">{source}</calculatedColumnFormula>"#
    )));

    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet_mut(0).unwrap();
    assert_eq!(
        sheet.tables()[0].columns[1]
            .calculated_formula
            .as_ref()
            .unwrap()
            .text,
        source
    );
    sheet.grow_table_rows("Sales", 1).unwrap();
    sheet.set_value("A4", 5.).unwrap();
    reopened.recalculate().unwrap();
    assert_eq!(
        reopened.stored_cell("Data", "B4").unwrap().unwrap().value,
        CellValue::Number(10.)
    );
}

#[test]
fn translating_a_calculated_column_changes_its_definition() {
    use poirot::editing::{FormulaLocation, FormulaSource, TranslationRequest};

    let mut book = growable_table("A2*2", "B3", false);
    let source = FormulaSource::CalculatedColumn {
        sheet: 0,
        table: 0,
        column: 1,
    };
    let original = book.stored_cell("Data", "B2").unwrap().cloned();
    let changed = book
        .translate_formulas()
        .request(TranslationRequest {
            source: source.clone(),
            from: FormulaLocation { row: 1, column: 1 },
            to: FormulaLocation { row: 2, column: 1 },
        })
        .apply()
        .unwrap();
    assert_eq!(changed, [source]);
    assert_eq!(book.stored_cell("Data", "B2").unwrap().cloned(), original);
    let table = &book.sheet(0).unwrap().tables()[0];
    let formula = table.columns[1].calculated_formula.as_ref().unwrap();
    assert_eq!(formula.text, "A3*2");
    assert_eq!(formula.array, Some(false));
}

#[test]
fn unsupported_calculated_column_formula_rejects_rename_atomically() {
    use poirot::editing::{EditError, FormulaSource};

    let mut book = growable_table("Inputs!A2+", "B3", false);
    book.add_sheet("Inputs").unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula("B2", "Inputs!A2")
        .unwrap();
    let before = book.clone();
    assert!(matches!(
        book.rename_sheet(1, "Renamed Inputs").apply(),
        Err(EditError::Formula {
            target: FormulaSource::CalculatedColumn {
                sheet: 0,
                table: 0,
                column: 1,
            },
            ..
        })
    ));
    assert_eq!(book, before);
}

#[test]
fn table_growth_moves_totals_and_fills_new_calculated_rows() {
    use poirot::model::{CellStyle, CellValue, TableGrowthError};

    let bytes = rewrite_table(|xml| {
        xml.replace(
        r#"<tableColumn id="2" name="Twice"/>"#,
        r#"<tableColumn id="2" name="Twice"><calculatedColumnFormula>Sales[[#This Row],[Amount]]*2</calculatedColumnFormula></tableColumn>"#,
    )
    });
    let mut book = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_formula("A4", "SUM(Sales[Amount])").unwrap();
    let style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    sheet.set_style("A4", style.clone()).unwrap();
    sheet.set_value("A6", 99.).unwrap();
    let before = sheet.clone();
    assert!(matches!(
        sheet.grow_table_rows("Sales", 2),
        Err(TableGrowthError::Occupied { .. })
    ));
    assert_eq!(*sheet, before);
    sheet.remove("A6").unwrap();
    sheet.grow_table_rows("Sales", 2).unwrap();
    assert_eq!(sheet.tables()[0].last, "B6".parse().unwrap());
    assert_eq!(
        sheet.get("A6").unwrap().unwrap().formula.as_deref(),
        Some("SUM(Sales[Amount])")
    );
    assert_eq!(sheet.get("A6").unwrap().unwrap().style, style);
    assert_eq!(sheet.get("A4").unwrap().unwrap().value, CellValue::Blank);
    for address in ["B4", "B5"] {
        assert_eq!(
            sheet.get(address).unwrap().unwrap().formula.as_deref(),
            Some("Sales[[#This Row],[Amount]]*2")
        );
    }
    sheet.set_value("A4", 4.).unwrap();
    sheet.set_value("A5", 6.).unwrap();
    book.recalculate().unwrap();
    for address in ["A6", "D2"] {
        assert_eq!(
            book.sheet(0).unwrap().get(address).unwrap().unwrap().value,
            CellValue::Number(20.)
        );
    }
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    reopened.recalculate().unwrap();
    for address in ["A6", "D2"] {
        assert_eq!(
            reopened
                .sheet(0)
                .unwrap()
                .get(address)
                .unwrap()
                .unwrap()
                .value,
            CellValue::Number(20.)
        );
    }
    assert_eq!(
        reopened.sheet(0).unwrap().get("A6").unwrap().unwrap().style,
        style
    );
}

#[test]
fn table_growth_consumes_insert_placeholder_before_moving_totals() {
    let input = rewrite_table(|xml| {
        xml.replace(r#"ref="A1:B4""#, r#"ref="A1:B4" insertRow="true""#)
            .replace("<tableColumns", r#"<autoFilter ref="A1:B2"/><tableColumns"#)
    });
    let mut book = read_workbook_bytes::<Workbook>(&input).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.remove("A3").unwrap();
    sheet.remove("B3").unwrap();
    sheet.set_formula("A4", "SUM(A2:A2)").unwrap();
    sheet.grow_table_rows("Sales", 1).unwrap();
    assert_eq!(sheet.tables()[0].last, "B4".parse().unwrap());
    assert!(!sheet.tables()[0].insert_row);
    assert_eq!(
        sheet.tables()[0]
            .auto_filter
            .as_ref()
            .unwrap()
            .range
            .unwrap()
            .1,
        "B3".parse().unwrap()
    );
    assert_eq!(
        sheet.get("A4").unwrap().unwrap().formula.as_deref(),
        Some("SUM(A2:A2)")
    );
}

#[test]
fn explicit_table_growth_fills_calculated_columns_and_updates_spills() {
    use poirot::model::{CellStyle, CellValue};

    let mut book = growable_table("A2*2+$E$1", "B3", false);
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_value("E1", 1.).unwrap();
    sheet
        .set_formula("G1", "MAP(Sales[Amount],LAMBDA(x,x*10))")
        .unwrap();
    let style = CellStyle {
        number_format: Some("0.00".into()),
        ..Default::default()
    };
    sheet.set_style("B4", style.clone()).unwrap();
    let original = sheet.get("B2").unwrap().unwrap().formula.clone();
    book.recalculate().unwrap();
    assert_eq!(
        book.sheet(0).unwrap().spill_extent("G1".parse().unwrap()),
        Some("G2".parse().unwrap())
    );
    let sheet = book.sheet_mut(0).unwrap();
    sheet.grow_table_rows("sALES", 2).unwrap();
    let table = &sheet.tables()[0];
    assert_eq!(table.last, "B5".parse().unwrap());
    assert_eq!(
        table.auto_filter.as_ref().unwrap().range.unwrap().1,
        "B5".parse().unwrap()
    );
    assert_eq!(sheet.get("B2").unwrap().unwrap().formula, original);
    for (address, formula) in [("B4", "A4*2+$E$1"), ("B5", "A5*2+$E$1")] {
        assert_eq!(
            sheet.get(address).unwrap().unwrap().formula.as_deref(),
            Some(formula)
        );
    }
    assert_eq!(sheet.get("B4").unwrap().unwrap().style, style);
    sheet.set_value("A4", 8.).unwrap();
    sheet.set_value("A5", 9.).unwrap();
    book.recalculate().unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(
        sheet.get("D1").unwrap().unwrap().value,
        CellValue::Number(27.)
    );
    assert_eq!(
        sheet.get("B4").unwrap().unwrap().value,
        CellValue::Number(17.)
    );
    assert_eq!(
        sheet.get("G4").unwrap().unwrap().value,
        CellValue::Number(90.)
    );
    assert_eq!(
        sheet.spill_extent("G1".parse().unwrap()),
        Some("G4".parse().unwrap())
    );

    let mut reopened =
        read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
    assert_eq!(reopened.sheet(0).unwrap().tables(), sheet.tables());
    assert_eq!(
        reopened
            .sheet(0)
            .unwrap()
            .get("B5")
            .unwrap()
            .unwrap()
            .formula
            .as_deref(),
        Some("A5*2+$E$1")
    );
    reopened.recalculate().unwrap();
    assert_eq!(
        reopened.sheet(0).unwrap().get("G4").unwrap().unwrap().value,
        CellValue::Number(90.)
    );
    let mut scenario = reopened.overlay().build().unwrap();
    let input = scenario.target("Data!A5").unwrap();
    let sum = scenario.target("Data!D1").unwrap();
    let calculated = scenario.target("Data!B5").unwrap();
    let context = poirot::calculation::EvaluationContext::default();
    assert_eq!(
        scenario.evaluation(&context).unwrap().cell(sum).unwrap(),
        CellValue::Number(27.)
    );
    scenario.set_value(input, 10.0).unwrap();
    let mut evaluation = scenario.evaluation(&context).unwrap();
    assert_eq!(evaluation.cell(sum).unwrap(), CellValue::Number(28.));
    assert_eq!(evaluation.cell(calculated).unwrap(), CellValue::Number(21.));
}

#[test]
fn table_growth_rejects_intersecting_merges_and_retains_adjacent_merges() {
    use poirot::model::{MergedRange, TableGrowthError, WorksheetLayout};

    let mut book = growable_table("A2*2", "B3", false);
    let blocking = MergedRange::new("A4".parse().unwrap(), "A5".parse().unwrap()).unwrap();
    let adjacent = MergedRange::new("C4".parse().unwrap(), "D4".parse().unwrap()).unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_layout(WorksheetLayout {
            merged_ranges: vec![blocking, adjacent],
            ..Default::default()
        })
        .unwrap();
    let mut book = read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    let before = sheet.clone();
    assert!(matches!(
        sheet.grow_table_rows("Sales", 1),
        Err(TableGrowthError::MergedRange { first, last })
            if first == blocking.first() && last == blocking.last()
    ));
    assert_eq!(*sheet, before);

    sheet
        .set_layout(WorksheetLayout {
            merged_ranges: vec![adjacent],
            ..Default::default()
        })
        .unwrap();
    sheet.grow_table_rows("Sales", 1).unwrap();
    assert_eq!(sheet.tables()[0].last, "B4".parse().unwrap());
    assert_eq!(sheet.layout().unwrap().merged_ranges, [adjacent]);
}

#[test]
fn table_growth_refuses_partial_and_conflicting_edits_atomically() {
    use poirot::model::TableGrowthError as Error;
    use poirot_io::data::{WorkbookRecord, WorkbookSink};

    let mut book = growable_table("A1048574", "B3", false);
    let before = book.clone();
    assert!(matches!(
        book.sheet_mut(0).unwrap().grow_table_rows("Sales", 2),
        Err(Error::Formula { address, .. }) if address == "B5".parse().unwrap()
    ));
    assert_eq!(book, before);

    let mut book = growable_table("A2*2", "B3", false);
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_value("A4", 100.).unwrap();
    assert_eq!(sheet.tables()[0].last, "B3".parse().unwrap());
    let before = sheet.clone();
    assert!(matches!(
        sheet.grow_table_rows("Sales", 1),
        Err(Error::Occupied { address }) if address == "A4".parse().unwrap()
    ));
    assert!(matches!(
        sheet.grow_table_rows("Sales", u32::MAX),
        Err(Error::RowBounds)
    ));
    assert_eq!(*sheet, before);

    sheet.remove("A4").unwrap();
    sheet.set_formula("A4", "SEQUENCE(1,3)").unwrap();
    sheet
        .set_spill_extent(
            "A4".parse().unwrap(),
            "C4".parse().unwrap(),
            "SEQUENCE(1,3)",
        )
        .unwrap();
    let before = sheet.clone();
    assert!(matches!(
        sheet.grow_table_rows("Sales", 1),
        Err(Error::Spill { anchor }) if anchor == "A4".parse().unwrap()
    ));
    assert_eq!(*sheet, before);
    sheet.remove("A4").unwrap();

    let mut peer = sheet.tables()[0].clone();
    peer.id = 2;
    peer.name = None;
    peer.display_name = "NextTable".into();
    peer.first = "A5".parse().unwrap();
    peer.last = "B6".parse().unwrap();
    peer.auto_filter = None;
    book.record(WorkbookRecord::Table(peer)).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    let before = sheet.clone();
    assert!(matches!(
        sheet.grow_table_rows("Sales", 2),
        Err(Error::InvalidTable(_))
    ));
    assert_eq!(*sheet, before);

    let mut original = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    original
        .sheet_mut(0)
        .unwrap()
        .set_formula("A4", "SUM(A2:A3)")
        .unwrap();
    let before = original.clone();
    let mut partial = growable_table("A2*2", "B2", false);
    let mut array = growable_table("A2*2", "B3", true);
    assert!(matches!(
        original.sheet_mut(0).unwrap().grow_table_rows("Sales", 1),
        Err(Error::TotalsFormula { .. })
    ));
    assert_eq!(original, before);
    assert!(matches!(
        partial.sheet_mut(0).unwrap().grow_table_rows("Sales", 1),
        Err(Error::FilterRange)
    ));
    assert!(matches!(
        array.sheet_mut(0).unwrap().grow_table_rows("Sales", 1),
        Err(Error::ArrayFormula { .. })
    ));
}

#[test]
fn calculated_column_formulas_store_lexical_names() {
    let input = rewrite_table(|xml| {
        xml.replace(
            r#"<tableColumn id="2" name="Twice"/>"#,
            r#"<tableColumn id="2" name="Twice"><calculatedColumnFormula>LET(amount,[@Amount],amount*2)</calculatedColumnFormula></tableColumn>"#,
        )
    });
    let workbook = read_workbook_bytes::<Workbook>(&input).unwrap();
    let exported = write_xlsx_to_buffer(&workbook).unwrap();
    let reopened = read_workbook_bytes::<Workbook>(&exported).unwrap();
    let formula = reopened.sheet(0).unwrap().tables()[0].columns[1]
        .calculated_formula
        .as_ref()
        .unwrap();
    assert_eq!(
        formula.text,
        "_xlfn.LET(_xlpm.amount,[[#This Row],[Amount]],_xlpm.amount*2)"
    );
}

#[test]
fn imported_subtotals_distinguish_table_filters_from_manually_hidden_rows() {
    use poirot::model::{CellValue, RowVisibility};

    // Original worksheet records based on Microsoft's documented SUBTOTAL rules.
    // https://support.microsoft.com/en-us/excel/functions/subtotal-function
    let table = rewrite_table(|xml| {
        xml.replace(
            "<tableColumns",
            r#"<autoFilter ref="A1:B6"><filterColumn colId="1"><filters><filter val="A"/></filters></filterColumn></autoFilter><tableColumns"#,
        )
        .replace(r#"ref="A1:B4""#, r#"ref="A1:B7""#)
        .replace(r#"name="Twice""#, r#"name="Category""#)
    });
    let input = rewrite_package_parts(&table, |name, xml| {
        if name != "xl/worksheets/sheet1.xml" {
            return None;
        }
        let start = xml.find("<sheetData>").unwrap();
        let end = xml.find("</sheetData>").unwrap();
        let rows = r#"<sheetData>
          <row r="1"><c r="A1" t="inlineStr"><is><t>Amount</t></is></c><c r="B1" t="inlineStr"><is><t>Category</t></is></c><c r="D1"><f>SUBTOTAL(9,Sales[Amount])</f></c></row>
          <row r="2"><c r="A2"><v>10</v></c><c r="B2" t="inlineStr"><is><t>A</t></is></c><c r="D2"><f>SUBTOTAL(109,Sales[Amount])</f></c></row>
          <row r="3" hidden="1"><c r="A3"><v>20</v></c><c r="B3" t="inlineStr"><is><t>B</t></is></c></row>
          <row r="4" hidden="1"><c r="A4"><v>30</v></c><c r="B4"><f>"A"</f></c></row>
          <row r="5" hidden="1"><c r="A5"><v>50</v></c></row>
          <row r="6" hidden="1"><c r="B6" t="inlineStr"><is><t>a</t></is></c></row>
          <row r="7" hidden="1"><c r="B7" t="inlineStr"><is><t>Grand total</t></is></c></row>"#;
        Some(format!("{}{rows}{}", &xml[..start], &xml[end..]))
    });

    let mut book = read_workbook_bytes::<Workbook>(&input).unwrap();
    for pass in 0..2 {
        let sheet = book.sheet(0).unwrap();
        for (row, filtered) in [(2, true), (3, false), (4, true), (5, false), (6, false)] {
            assert_eq!(
                sheet.row_visibility(row),
                RowVisibility {
                    manually_hidden: !filtered,
                    filtered_out: filtered,
                }
            );
        }
        assert_eq!(sheet.row_visibility(1), RowVisibility::default());
        book.recalculate().unwrap();
        for (address, expected) in [("D1", 40.), ("D2", 10.)] {
            assert_eq!(
                book.stored_cell("Data", address).unwrap().unwrap().value,
                CellValue::Number(expected)
            );
        }
        if pass == 0 {
            book = read_workbook_bytes::<Workbook>(&write_xlsx_to_buffer(&book).unwrap()).unwrap();
        }
    }
}

#[test]
fn table_edits_match_fresh_and_reopened_indirect_spills_at_each_checkpoint() {
    use poirot::calculation::{EvaluationContext, Overlay};
    use poirot::model::CellValue;

    let mut book = growable_table("A2*2", "B3", false);
    let sheet = book.sheet_mut(0).unwrap();
    for (address, formula) in [
        ("F2", r#"INDIRECT("Sales[Amount]")"#),
        ("H2", "SUM(Sales[Amount])"),
        ("H3", "ROWS(F2#)"),
    ] {
        sheet.set_formula(address, formula).unwrap();
    }
    let mut scenario = Overlay::with_workbook(book.clone()).build().unwrap();
    let context = EvaluationContext::default();

    for (stage, total, rows, first, second, third) in [
        (0, 10.0, 2.0, 3.0.into(), 7.0, CellValue::Blank),
        (1, 14.0, 2.0, 3.0.into(), 11.0, CellValue::Blank),
        (2, 27.0, 3.0, 3.0.into(), 11.0, 13.0.into()),
        (3, 24.0, 3.0, 0.0.into(), 11.0, 13.0.into()),
    ] {
        let sheet = book.sheet_mut(0).unwrap();
        match stage {
            1 => {
                sheet.set_value("A3", 11.0).unwrap();
                scenario
                    .set_value(scenario.target("Data!A3").unwrap(), 11.0)
                    .unwrap();
            }
            2 => {
                // Structural edits require a new overlay over the expanded table.
                sheet.grow_table_rows("Sales", 1).unwrap();
                sheet.set_value("A4", 13.0).unwrap();
                scenario = Overlay::with_workbook(book.clone()).build().unwrap();
            }
            3 => {
                sheet.remove("A2").unwrap();
                scenario
                    .remove_cell(scenario.target("Data!A2").unwrap())
                    .unwrap();
            }
            _ => {}
        }
        let outputs = [
            ("Data!H2", total.into()),
            ("Data!H3", rows.into()),
            ("Data!F2", first),
            ("Data!F3", second.into()),
            ("Data!F4", third),
        ];

        {
            let mut fresh = book.evaluation().build().unwrap();
            let targets = outputs
                .each_ref()
                .map(|(address, _)| scenario.target(address).unwrap());
            let mut retained = scenario.evaluation(&context).unwrap();
            for ((address, expected), target) in outputs.iter().zip(targets) {
                assert_eq!(
                    &retained.cell(target).unwrap(),
                    expected,
                    "incremental {stage} {address}"
                );
                assert_eq!(
                    &fresh.cell(target).unwrap(),
                    expected,
                    "fresh {stage} {address}"
                );
            }
        }

        let bytes = scenario.save_xlsx().to_buffer().unwrap();
        let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        let last = if rows == 2.0 { "F3" } else { "F4" };
        assert_eq!(
            reopened
                .sheet(0)
                .unwrap()
                .spill_extent("F2".parse().unwrap()),
            Some(last.parse().unwrap()),
            "reopened extent at checkpoint {stage}"
        );
        reopened.recalculate().unwrap();
        for (address, expected) in &outputs {
            let (_, cell) = address.split_once('!').unwrap();
            let actual = reopened
                .stored_cell("Data", cell)
                .unwrap()
                .map_or(CellValue::Blank, |cell| cell.value.clone());
            assert_eq!(&actual, expected, "reopened {stage} {address}");
        }
    }
}

#[test]
fn table_totals_choices_and_custom_formulas_survive_round_trips() {
    use poirot::model::{CellValue, TotalsRowFunction};

    // The worksheet formulas and table definitions are separate TableColumn records.
    // https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.tablecolumn
    let input = rewrite_table(|xml| {
        xml.replace(r#"ref="A1:B4""#, r#"ref="A1:D4""#)
            .replace(r#"<tableColumns count="2">"#, r#"<tableColumns count="4">"#)
            .replace(
                r#"<tableColumn id="1" name="Amount"/>"#,
                r#"<tableColumn id="1" name="Amount" totalsRowFunction="custom"><totalsRowFormula array="0">MAX(Sales[Amount])-MIN(Sales[Amount])</totalsRowFormula></tableColumn>"#,
            )
            .replace(
                r#"<tableColumn id="2" name="Twice"/>"#,
                concat!(
                    r#"<tableColumn id="2" name="Twice" totalsRowFunction="sum"/>"#,
                    r#"<tableColumn id="3" name="Quantity" totalsRowFunction="count"/>"#,
                    r#"<tableColumn id="4" name="Label" totalsRowLabel="Grand &amp; total"/>"#,
                ),
            )
    });
    let mut book = read_workbook_bytes::<Workbook>(&input).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_value("C1", "Quantity").unwrap();
    sheet.set_value("C2", 1).unwrap();
    sheet.set_value("C3", 2).unwrap();
    sheet.set_value("D1", "Label").unwrap();
    sheet.remove("D2").unwrap();
    sheet
        .set_formula("A4", "MAX(Sales[Amount])-MIN(Sales[Amount])")
        .unwrap();
    sheet
        .set_formula("B4", "SUBTOTAL(109,Sales[Twice])")
        .unwrap();
    sheet
        .set_formula("C4", "SUBTOTAL(103,Sales[Quantity])")
        .unwrap();
    sheet.set_value("D4", "Grand & total").unwrap();
    book.recalculate().unwrap();
    let sheet = book.sheet(0).unwrap();
    let totals = [
        ("A4", CellValue::Number(4.)),
        ("B4", CellValue::Number(20.)),
        ("C4", CellValue::Number(2.)),
        ("D4", CellValue::Text("Grand & total".into())),
    ];
    for (address, expected) in &totals {
        assert_eq!(&sheet.get(*address).unwrap().unwrap().value, expected);
    }
    let table = &sheet.tables()[0];
    let amount = &table.columns[0];
    assert_eq!(amount.totals_function, Some(TotalsRowFunction::Custom));
    let formula = amount.totals_formula.as_ref().unwrap();
    assert_eq!(formula.array, Some(false));
    assert_eq!(formula.text, "MAX(Sales[Amount])-MIN(Sales[Amount])");
    assert_eq!(
        table.columns[1].totals_function,
        Some(TotalsRowFunction::Sum)
    );
    assert_eq!(
        table.columns[2].totals_function,
        Some(TotalsRowFunction::Count)
    );
    assert_eq!(
        table.columns[3].totals_label.as_deref(),
        Some("Grand & total")
    );

    let xlsx = write_xlsx_to_buffer(&book).unwrap();
    let mut package = zip::ZipArchive::new(Cursor::new(&xlsx)).unwrap();
    let mut xml = String::new();
    package
        .by_name("xl/tables/table1.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains(r#"totalsRowFunction="custom"><totalsRowFormula array="0">MAX(Sales[Amount])-MIN(Sales[Amount])</totalsRowFormula>"#));
    assert!(xml.contains(r#"name="Twice" totalsRowFunction="sum""#));
    assert!(xml.contains(r#"name="Quantity" totalsRowFunction="count""#));
    assert!(xml.contains(r#"name="Label" totalsRowLabel="Grand &amp; total""#));

    for mut restored in [
        read_workbook_bytes::<Workbook>(&xlsx).unwrap(),
        Workbook::restore_snapshot()
            .from_bytes(&book.save_snapshot().to_buffer().unwrap())
            .unwrap()
            .into_evaluation(Default::default())
            .unwrap()
            .evaluation
            .into_workbook(),
    ] {
        let reopened = restored.sheet(0).unwrap();
        assert_eq!(reopened.tables(), sheet.tables());
        for (address, expected) in &totals {
            assert_eq!(&reopened.get(*address).unwrap().unwrap().value, expected);
        }
        restored.sheet_mut(0).unwrap().set_value("A3", 11).unwrap();
        restored.recalculate().unwrap();
        assert_eq!(
            restored.stored_cell("Data", "A4").unwrap().unwrap().value,
            CellValue::Number(8.)
        );
    }
}

#[test]
fn worksheet_defined_name_and_table_formulas_share_storage_encoding() {
    let source = "LET(rate,2,LET(rate,rate+1,SUM(H1#,TAKE({4;5},1),_xlfn.TAKE({6;7},1))+rate))";
    let stored = concat!(
        "_xlfn.LET(_xlpm.rate,2,_xlfn.LET(_xlpm.rate,_xlpm.rate+1,",
        "SUM(_xlfn.ANCHORARRAY(H1),_xlfn.TAKE({4;5},1),_xlfn.TAKE({6;7},1))+_xlpm.rate))",
    );
    let input = rewrite_table(|xml| {
        xml.replace(
            r#"<tableColumn id="2" name="Twice"/>"#,
            &format!(
                concat!(
                    r#"<tableColumn id="2" name="Twice" totalsRowFunction="custom">"#,
                    "<calculatedColumnFormula>{0}</calculatedColumnFormula>",
                    "<totalsRowFormula>{0}</totalsRowFormula></tableColumn>",
                ),
                source,
            ),
        )
    });
    let mut book = read_workbook_bytes::<Workbook>(&input).unwrap();
    book.define_name("SharedEncoding", source, None).unwrap();
    book.sheet_mut(0)
        .unwrap()
        .set_formula("H5", source)
        .unwrap();

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut package = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    for (path, expected) in [
        ("xl/worksheets/sheet1.xml", format!("<f>{stored}</f>")),
        (
            "xl/workbook.xml",
            format!(r#"<definedName name="SharedEncoding">{stored}</definedName>"#),
        ),
        (
            "xl/tables/table1.xml",
            format!("<calculatedColumnFormula>{stored}</calculatedColumnFormula>"),
        ),
        (
            "xl/tables/table1.xml",
            format!("<totalsRowFormula>{stored}</totalsRowFormula>"),
        ),
    ] {
        let mut xml = String::new();
        package
            .by_name(path)
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(&expected), "{path}: {xml}");
    }

    let reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
    let sheet = reopened.sheet(0).unwrap();
    let column = &sheet.tables()[0].columns[1];
    assert_eq!(
        sheet.get("H5").unwrap().unwrap().formula.as_deref(),
        Some(stored)
    );
    assert_eq!(
        reopened.defined_name("SharedEncoding", 0).unwrap().formula,
        stored
    );
    assert_eq!(column.calculated_formula.as_ref().unwrap().text, stored);
    assert_eq!(column.totals_formula.as_ref().unwrap().text, stored);
}

#[test]
fn table_formulas_use_excel_function_spellings_and_preserve_other_sources() {
    use poirot::model::CellValue;

    let opaque = "Sales[[#Headers],[#Totals],[Amount]]";
    let opaque_with_equals = "=Sales[[#Headers],[#Totals],[Amount]]";
    for (calculated, total, stored_calculated, stored_total) in [
        (
            "BASE(15,16)",
            "BASE(8,2)",
            "_xlfn.BASE(15,16)",
            "_xlfn.BASE(8,2)",
        ),
        (
            "_xlfn.BASE(15,16)",
            "_xlfn.BASE(8,2)",
            "_xlfn.BASE(15,16)",
            "_xlfn.BASE(8,2)",
        ),
        ("SUM(1, 2)", "SUM(3, 4)", "SUM(1, 2)", "SUM(3, 4)"),
        (opaque, opaque, opaque, opaque),
        ("=SUM(1, 2)", "=", "=SUM(1, 2)", "="),
        (opaque_with_equals, "==", opaque_with_equals, "=="),
        (
            "=BASE(15,16)",
            "=BASE(8,2)",
            "_xlfn.BASE(15,16)",
            "_xlfn.BASE(8,2)",
        ),
    ] {
        let input = rewrite_table(|xml| {
            xml.replace(
                r#"<tableColumn id="2" name="Twice"/>"#,
                &format!(
                    concat!(
                        r#"<tableColumn id="2" name="Twice" totalsRowFunction="custom">"#,
                        "<calculatedColumnFormula>{}</calculatedColumnFormula>",
                        "<totalsRowFormula>{}</totalsRowFormula></tableColumn>",
                    ),
                    calculated, total
                ),
            )
        });
        let book = read_workbook_bytes::<Workbook>(&input).unwrap();
        let bytes = write_xlsx_to_buffer(&book).unwrap();
        let mut package = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let mut xml = String::new();
        package
            .by_name("xl/tables/table1.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains(&format!(
            "<calculatedColumnFormula>{stored_calculated}</calculatedColumnFormula>"
        )));
        assert!(xml.contains(&format!(
            "<totalsRowFormula>{stored_total}</totalsRowFormula>"
        )));

        let mut reopened = read_workbook_bytes::<Workbook>(&bytes).unwrap();
        let sheet = reopened.sheet_mut(0).unwrap();
        let column = &sheet.tables()[0].columns[1];
        let calculated = &column.calculated_formula.as_ref().unwrap().text;
        let total = &column.totals_formula.as_ref().unwrap().text;
        assert_eq!(calculated, stored_calculated);
        assert_eq!(total, stored_total);
        if stored_calculated == "_xlfn.BASE(15,16)" {
            let calculated = calculated.clone();
            let total = total.clone();
            sheet.set_formula("B2", calculated).unwrap();
            sheet.set_formula("B4", total).unwrap();
            reopened.recalculate().unwrap();
            let sheet = reopened.sheet(0).unwrap();
            assert_eq!(
                sheet.get("B2").unwrap().unwrap().value,
                CellValue::Text("F".into())
            );
            assert_eq!(
                sheet.get("B4").unwrap().unwrap().value,
                CellValue::Text("1000".into())
            );
        }
    }
}

#[test]
fn invalid_totals_modes_and_duplicate_formulas_are_rejected() {
    for totals in [
        r#"totalsRowFunction="median"><totalsRowFormula>1</totalsRowFormula>"#,
        r#"totalsRowFunction="custom"><totalsRowFormula>1</totalsRowFormula><totalsRowFormula>2</totalsRowFormula>"#,
    ] {
        let input = rewrite_table(|xml| {
            xml.replace(
                r#"<tableColumn id="1" name="Amount"/>"#,
                &format!(r#"<tableColumn id="1" name="Amount" {totals}</tableColumn>"#),
            )
        });
        assert!(matches!(
            read_workbook_bytes::<Workbook>(&input),
            Err(IoError::Model(
                poirot_io::ModelError::InvalidWorksheetTable { .. }
            ))
        ));
    }
}

#[test]
fn totals_definition_text_counts_toward_the_export_source_limit() {
    use poirot_io::{ExportLimitError, WriteOptions, plan_xlsx_export};

    let baseline = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let max_source_bytes = plan_xlsx_export(&baseline, WriteOptions::default())
        .unwrap()
        .source_bytes();
    let payload = "x".repeat(512);
    for column in [
        format!(r#"<tableColumn id="1" name="Amount" totalsRowLabel="{payload}"/>"#),
        format!(
            r#"<tableColumn id="1" name="Amount" totalsRowFunction="custom"><totalsRowFormula>"{payload}"</totalsRowFormula></tableColumn>"#
        ),
    ] {
        let input =
            rewrite_table(|xml| xml.replace(r#"<tableColumn id="1" name="Amount"/>"#, &column));
        let book = read_workbook_bytes::<Workbook>(&input).unwrap();
        assert!(matches!(
            plan_xlsx_export(
                &book,
                WriteOptions {
                    max_source_bytes,
                    ..Default::default()
                }
            ),
            Err(IoError::Limit(ExportLimitError::SourceBytes { .. }))
        ));
    }
}

#[test]
fn table_calculations_intersect_scalar_operators_and_reject_spills() {
    use poirot::calculation::{Evaluation, EvaluationContext};
    use poirot::model::{CellError, CellValue};

    // The published calculated-column example multiplies values from the current row:
    // https://support.microsoft.com/en-us/excel/using-structured-references-with-excel-tables
    // Excel returns #SPILL! for an array formula anchored inside a table:
    // https://support.microsoft.com/en-us/excel/how-to-correct-a-spill-error
    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let sheet = book.sheet_mut(0).unwrap();
    sheet.set_formula("B2", "[Amount]*2").unwrap();
    sheet.set_formula("B3", "Sales[Amount]*2").unwrap();
    sheet.set_formula("D5", "SEQUENCE(1,2)").unwrap();
    // MS-OI29500 §3.2.3.1.1 makes empty brackets equivalent to [#Data].
    sheet.set_formula("G1", "SUM(Sales[])").unwrap();
    sheet
        .set_formula("G2", r#"SUM(INDIRECT("Sales[]"))"#)
        .unwrap();

    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut direct = Evaluation::with_workbook(read_workbook_bytes::<Workbook>(&bytes).unwrap())
        .build()
        .unwrap();
    let mut scenario = book.overlay().build().unwrap();
    let context = EvaluationContext::default();
    let cell = |address: &str| scenario.target(address).unwrap();
    let (first, second, child, outside, outside_child, all_data, indirect_data, input) = (
        cell("Data!B2"),
        cell("Data!B3"),
        cell("Data!C2"),
        cell("Data!D5"),
        cell("Data!E5"),
        cell("Data!G1"),
        cell("Data!G2"),
        cell("Data!A2"),
    );
    let cases = [
        (first, CellValue::Number(6.)),
        (second, CellValue::Number(14.)),
        (child, CellValue::Blank),
        (outside, CellValue::Number(1.)),
        (outside_child, CellValue::Number(2.)),
        (all_data, CellValue::Number(30.)),
        (indirect_data, CellValue::Number(30.)),
    ];
    let mut incremental = scenario.evaluation(&context).unwrap();
    for (target, expected) in cases {
        assert_eq!(direct.cell(target).unwrap(), expected);
        assert_eq!(incremental.cell(target).unwrap(), expected);
    }

    scenario.set_formula(first, "SEQUENCE(1,2)").unwrap();
    let mut eval = scenario.evaluation(&context).unwrap();
    assert_eq!(eval.cell(child).unwrap(), CellValue::Blank);
    assert_eq!(
        eval.cell(first).unwrap(),
        CellValue::Error(CellError::Spill)
    );

    scenario.set_formula(first, "SEQUENCE(1,1)").unwrap();
    let mut eval = scenario.evaluation(&context).unwrap();
    assert_eq!(eval.cell(first).unwrap(), CellValue::Number(1.));
    assert_eq!(eval.cell(child).unwrap(), CellValue::Blank);

    scenario.set_formula(first, "SUM([Amount])").unwrap();
    scenario.set_value(input, 5.).unwrap();
    let mut eval = scenario.evaluation(&context).unwrap();
    assert_eq!(eval.cell(first).unwrap(), CellValue::Number(12.));
    assert_eq!(eval.cell(second).unwrap(), CellValue::Number(14.));
}

#[test]
fn unrelated_scalar_formulas_skip_table_context_lookups() {
    use poirot::eval::{EvaluationOutcome, run_formula};
    use poirot::model::{CellAddress, CellValue};
    use poirot_io::data::{WorkbookRecord, WorkbookSink};

    let mut book = read_workbook_bytes::<Workbook>(FIXTURE).unwrap();
    let template = book.sheet(0).unwrap().tables()[0].clone();
    for id in 2..=8 {
        let mut table = template.clone();
        table.id = id;
        table.name = None;
        table.display_name = format!("PeerTable{id}");
        table.first = CellAddress::new(id * 4, 0).unwrap();
        table.last = CellAddress::new(id * 4 + 3, 1).unwrap();
        book.record(WorkbookRecord::Table(table)).unwrap();
    }
    for (formula, expected) in [("1", 1.), ("A2+1", 4.), ("SUM(A2*2)", 6.)] {
        let outcome = run_formula(
            &book,
            0,
            "H2".parse().unwrap(),
            formula,
            Default::default(),
            Default::default(),
        );
        let EvaluationOutcome::Complete { value, usage } = outcome else {
            panic!("{formula}: {outcome:?}");
        };
        assert_eq!(value, CellValue::Number(expected), "{formula}");
        assert_eq!(usage.namespace_entries, 0, "{formula}");
    }
}

#[test]
fn numeric_custom_table_filters_survive_xlsx_and_snapshots_and_recover_subtotals() {
    use poirot::model::{CellValue, RowVisibility, TableFilterOperator};

    // Original SpreadsheetML; comparison and AND/OR semantics follow ECMA-376
    // customFilters and Microsoft's SUBTOTAL documentation:
    // https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.customfilters
    // https://support.microsoft.com/en-us/excel/functions/subtotal-function
    for (and, hidden_rows, totals) in [
        (true, [true, false, true], [15., 15.]),
        (false, [false, true, false], [30., 30.]),
    ] {
        let filters = if and {
            r#"<customFilters and="1"><customFilter operator="greaterThan" val="10"/><customFilter operator="lessThan" val="20"/></customFilters>"#
        } else {
            r#"<customFilters and="0"><customFilter operator="lessThanOrEqual" val="10"/><customFilter operator="greaterThanOrEqual" val="20"/></customFilters>"#
        };
        let table = rewrite_table(|xml| {
            xml.replace("<tableColumns", &format!(r#"<autoFilter ref="A1:B4"><filterColumn colId="0">{filters}</filterColumn></autoFilter><tableColumns"#)).replace(r#"ref="A1:B4""#, r#"ref="A1:B5""#)
        });
        let input = rewrite_package_parts(&table, |name, xml| {
            if name != "xl/worksheets/sheet1.xml" {
                return None;
            }
            let start = xml.find("<sheetData>").unwrap();
            let end = xml.find("</sheetData>").unwrap();
            let rows = format!(
                r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Amount</t></is></c><c r="B1" t="inlineStr"><is><t>Twice</t></is></c><c r="D1"><f>SUBTOTAL(9,Sales[Amount])</f></c></row><row r="2" hidden="{}"><c r="A2"><v>5</v></c><c r="D2"><f>SUBTOTAL(109,Sales[Amount])</f></c></row><row r="3" hidden="{}"><c r="A3"><v>15</v></c></row><row r="4" hidden="{}"><c r="A4"><v>25</v></c></row><row r="5"/></sheetData>"#,
                u8::from(hidden_rows[0]),
                u8::from(hidden_rows[1]),
                u8::from(hidden_rows[2])
            );
            Some(format!(
                "{}{rows}{}",
                &xml[..start],
                &xml[end + "</sheetData>".len()..]
            ))
        });
        let mut book = read_workbook_bytes::<Workbook>(&input).unwrap();
        let custom = book.sheet(0).unwrap().tables()[0]
            .auto_filter
            .as_ref()
            .unwrap()
            .columns[0]
            .custom_filters
            .as_ref()
            .unwrap();
        assert_eq!(custom.and, Some(and));
        assert_eq!(custom.filters.len(), 2);
        assert_eq!(
            custom.filters[0].operator,
            Some(if and {
                TableFilterOperator::GreaterThan
            } else {
                TableFilterOperator::LessThanOrEqual
            })
        );
        let saved_tables = book.sheet(0).unwrap().tables().to_vec();
        for pass in 0..3 {
            assert_eq!(book.sheet(0).unwrap().tables(), saved_tables);
            for (index, hidden) in hidden_rows.iter().enumerate() {
                assert_eq!(
                    book.sheet(0).unwrap().row_visibility(index as u32 + 1),
                    RowVisibility {
                        manually_hidden: false,
                        filtered_out: *hidden
                    }
                );
            }
            book.recalculate().unwrap();
            for (address, expected) in ["D1", "D2"].into_iter().zip(totals) {
                assert_eq!(
                    book.stored_cell("Data", address).unwrap().unwrap().value,
                    CellValue::Number(expected)
                );
            }
            book = if pass == 0 {
                let bytes = write_xlsx_to_buffer(&book).unwrap();
                let mut package = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
                let mut xml = String::new();
                package
                    .by_name("xl/tables/table1.xml")
                    .unwrap()
                    .read_to_string(&mut xml)
                    .unwrap();
                assert!(xml.contains(filters), "{xml}");
                read_workbook_bytes::<Workbook>(&bytes).unwrap()
            } else {
                Workbook::restore_snapshot()
                    .from_bytes(&book.save_snapshot().to_buffer().unwrap())
                    .unwrap()
                    .into_evaluation(Default::default())
                    .unwrap()
                    .evaluation
                    .into_workbook()
            };
        }
    }
}

#[test]
fn unsupported_custom_filters_warn_without_preserving_partial_criteria() {
    for filters in [
        r#"<customFilters><customFilter operator="equal" val="text*"/></customFilters>"#,
        r#"<customFilters><customFilter operator="mystery" val="10"/></customFilters>"#,
        r#"<customFilters><customFilter val="1"/><customFilter val="2"/><customFilter val="3"/></customFilters>"#,
        r#"<customFilters><customFilter val="1" extra="x"/></customFilters>"#,
    ] {
        let input = rewrite_table(|xml| {
            xml.replace("<tableColumns", &format!(r#"<autoFilter ref="A1:B3"><filterColumn colId="0">{filters}</filterColumn></autoFilter><tableColumns"#))
        });
        let book = read_workbook_bytes::<Workbook>(&input).unwrap();
        assert!(
            book.sheet(0).unwrap().tables()[0]
                .auto_filter
                .as_ref()
                .unwrap()
                .columns[0]
                .custom_filters
                .is_none()
        );
        assert!(
            book.file_metadata
                .unwrap()
                .import_warnings
                .iter()
                .any(|warning| warning.kind == poirot_io::ImportDiagnosticKind::RepresentationLoss)
        );
    }
}

#[test]
fn custom_filter_recovery_leaves_unprovable_hidden_rows_manual() {
    use poirot::model::RowVisibility;
    let table = rewrite_table(|xml| {
        xml.replace("<tableColumns", r#"<autoFilter ref="A1:B5"><filterColumn colId="0"><customFilters><customFilter operator="greaterThan" val="10"/></customFilters></filterColumn></autoFilter><tableColumns"#).replace(r#"ref="A1:B4""#, r#"ref="A1:B6""#)
    });
    let input = rewrite_package_parts(&table, |name, xml| {
        if name != "xl/worksheets/sheet1.xml" {
            return None;
        }
        let start = xml.find("<sheetData>").unwrap();
        let end = xml.find("</sheetData>").unwrap();
        let rows = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Amount</t></is></c><c r="B1" t="inlineStr"><is><t>Twice</t></is></c></row><row r="2" hidden="1"><c r="A2"><v>15</v></c></row><row r="3" hidden="1"><c r="A3" t="inlineStr"><is><t>5</t></is></c></row><row r="4" hidden="1"><c r="A4"><f>5</f></c></row><row r="5" hidden="1"/><row r="6" hidden="1"><c r="A6"><v>5</v></c></row></sheetData>"#;
        Some(format!(
            "{}{rows}{}",
            &xml[..start],
            &xml[end + "</sheetData>".len()..]
        ))
    });
    let book = read_workbook_bytes::<Workbook>(&input).unwrap();
    for row in 1..=5 {
        assert_eq!(
            book.sheet(0).unwrap().row_visibility(row),
            RowVisibility {
                manually_hidden: true,
                filtered_out: false
            }
        );
    }
}
