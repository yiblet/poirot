use poirot::Workbook;
use poirot::files::delimited::{
    DelimitedError, DelimitedFormat, read_bytes_into, read_into, write, write_to_buffer,
};
use poirot_io::{
    CellAddress, CellError, CellValue, ExcelText, ExportLimitError, FileFormat, IoError,
    IoOperation, MAX_COLUMNS, MAX_ROWS, ModelError, ReadIntoError, ReadOptions,
    WorkbookFeatureError, WriteOptions, read_workbook_bytes,
};

#[test]
fn csv_import_preserves_literal_text_quotes_and_sparse_empty_fields() {
    // Quoting and escaped quotes follow RFC 4180 §2.
    // https://www.rfc-editor.org/rfc/rfc4180.html#section-2
    let bytes = "\u{feff}id,message,presence,formula\r\n0012,\"東京, \"\"north\"\"\r\nsouth\",\"\",=A1+B1\n\n  spaced  ,,\r100".as_bytes();
    let mut book = Workbook::new();
    read_bytes_into(
        bytes,
        DelimitedFormat::Csv,
        ReadOptions::default(),
        &mut book,
    )
    .unwrap();
    assert_eq!(book.sheets().len(), 1);
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.name(), "Data");
    assert_eq!(sheet.row_indices().collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
    assert_eq!(sheet.row(2).unwrap().cells().count(), 0);
    for (address, text) in [
        ("A1", "id"),
        ("A2", "0012"),
        ("B2", "東京, \"north\"\r\nsouth"),
        ("C2", ""),
        ("D2", "=A1+B1"),
        ("A4", "  spaced  "),
        ("A5", "100"),
    ] {
        let cell = sheet.get(address).unwrap().unwrap();
        assert_eq!(cell.value, CellValue::Text(text.into()), "{address}");
        assert!(cell.formula.is_none(), "{address}");
        assert_eq!(cell.style, Default::default(), "{address}");
    }
    assert!(sheet.get("B4").unwrap().is_none());
    assert!(sheet.get("C4").unwrap().is_none());
    let metadata = book.file_metadata.unwrap();
    assert_eq!(metadata.format, FileFormat::Csv);
    assert!(metadata.import_warnings.is_empty());
}

#[test]
fn tabular_export_uses_selected_sheet_saved_values_and_quoted_text() {
    let mut book = Workbook::new();
    book.add_sheet("Ignored")
        .unwrap()
        .set_value("A1", "wrong sheet")
        .unwrap();
    let sheet = book.add_sheet("Values").unwrap();
    sheet.set_value("A1", "\u{feff}001").unwrap();
    sheet
        .set_formula_with_cached_value("C1", "1+1", CellValue::Number(19.5))
        .unwrap();
    sheet.set_value("A3", "東\t京\n\"west\"").unwrap();
    sheet.set_value("B3", "").unwrap();
    sheet.set_value("C3", true).unwrap();
    sheet
        .set_value("D3", CellValue::Error(CellError::NA))
        .unwrap();
    sheet
        .set_value("A4", CellValue::TextUtf16(ExcelText::from("😀")))
        .unwrap();
    sheet.create_row(4).unwrap();

    let bytes = write_to_buffer(&book, 1, DelimitedFormat::Tsv, WriteOptions::default()).unwrap();
    assert_eq!(
        std::str::from_utf8(&bytes).unwrap(),
        "\"\u{feff}001\"\t\t19.5\r\n\r\n\"東\t京\n\"\"west\"\"\"\t\"\"\tTRUE\t#N/A\r\n😀\r\n\r\n"
    );

    let mut parsed = Workbook::new();
    read_bytes_into(
        &bytes,
        DelimitedFormat::Tsv,
        ReadOptions::default(),
        &mut parsed,
    )
    .unwrap();
    let sheet = parsed.sheet(0).unwrap();
    assert_eq!(sheet.row_indices().count(), 5);
    assert_eq!(
        sheet.get("A1").unwrap().unwrap().value,
        CellValue::Text("\u{feff}001".into())
    );
    assert!(sheet.get("B1").unwrap().is_none());
    assert_eq!(
        sheet.get("C1").unwrap().unwrap().value,
        CellValue::Text("19.5".into())
    );
    assert_eq!(
        sheet.get("B3").unwrap().unwrap().value,
        CellValue::Text("".into())
    );
    assert_eq!(parsed.file_metadata.unwrap().format, FileFormat::Tsv);

    let csv = write_to_buffer(&book, 1, DelimitedFormat::Csv, WriteOptions::default()).unwrap();
    assert_eq!(
        std::str::from_utf8(&csv).unwrap(),
        "\"\u{feff}001\",,19.5\r\n\r\n\"東\t京\n\"\"west\"\"\",\"\",TRUE,#N/A\r\n😀\r\n\r\n"
    );
}

#[test]
fn delimited_empty_input_and_final_line_end_have_distinct_row_presence() {
    for (bytes, rows) in [
        (b"".as_slice(), 0),
        (b"\r\n".as_slice(), 1),
        (b"x\r\n".as_slice(), 1),
        (b"x\r\n\r\n".as_slice(), 2),
    ] {
        let mut book = Workbook::new();
        read_bytes_into(
            bytes,
            DelimitedFormat::Csv,
            ReadOptions::default(),
            &mut book,
        )
        .unwrap();
        assert_eq!(book.sheet(0).unwrap().row_indices().count(), rows);
        assert_eq!(
            write_to_buffer(&book, 0, DelimitedFormat::Csv, WriteOptions::default()).unwrap(),
            bytes
        );
    }
}

#[test]
fn delimited_malformed_fields_and_grid_limits_are_typed() {
    let b2 = CellAddress::new(1, 1).unwrap();
    for (source, expected) in [
        (
            b"a,b\r\nx,un\"quoted".as_slice(),
            DelimitedError::UnexpectedQuote { address: b2 },
        ),
        (
            b"a,b\r\nx,\"open".as_slice(),
            DelimitedError::UnclosedQuote { address: b2 },
        ),
        (
            b"a,b\r\nx,\"closed\" extra".as_slice(),
            DelimitedError::TrailingFieldData { address: b2 },
        ),
    ] {
        let result = read_bytes_into(
            source,
            DelimitedFormat::Csv,
            ReadOptions::default(),
            &mut Workbook::new(),
        );
        assert!(matches!(
            result,
            Err(ReadIntoError::Codec(IoError::Delimited(error)))
                if error == expected
        ));
    }
    assert!(matches!(
        read_bytes_into(
            b"\xff",
            DelimitedFormat::Csv,
            ReadOptions::default(),
            &mut Workbook::new()
        ),
        Err(ReadIntoError::Codec(IoError::Delimited(
            DelimitedError::Utf8(_)
        )))
    ));
    assert!(matches!(
        read_bytes_into(
            &vec![b','; MAX_COLUMNS as usize],
            DelimitedFormat::Csv,
            ReadOptions::default(),
            &mut Workbook::new()
        ),
        Err(ReadIntoError::Codec(IoError::Model(
            ModelError::InvalidCellCoordinates {
                row: 0,
                column: MAX_COLUMNS
            }
        )))
    ));
    assert!(matches!(
        read_workbook_bytes::<Workbook>(b"a,b"),
        Err(IoError::Unsupported(
            WorkbookFeatureError::UnsupportedFileSignature
        ))
    ));
}

#[test]
fn delimited_buffer_and_file_quotas_preserve_typed_operations() {
    let limited = ReadOptions::default().max_input_bytes(2);
    let mut book = Workbook::new();
    assert!(matches!(
        read_bytes_into(b"a,b", DelimitedFormat::Csv, limited, &mut book),
        Err(ReadIntoError::Codec(IoError::Quota(error)))
            if error.operation == IoOperation::InputBuffer && error.requested == 3
    ));
    assert!(book.sheets().is_empty());

    let path = std::env::temp_dir().join(format!("poirot-delimited-{}.csv", std::process::id()));
    let sheet = book.add_sheet("Sparse").unwrap();
    sheet
        .set_value(CellAddress::new(MAX_ROWS - 1, 0).unwrap(), "end")
        .unwrap();
    let too_small = WriteOptions {
        max_output_bytes: 20,
        ..Default::default()
    };
    std::fs::write(&path, b"a,b").unwrap();
    assert!(matches!(
        write(&book, 0, DelimitedFormat::Csv, &path, too_small),
        Err(IoError::Limit(ExportLimitError::OutputBytes {
            limit: 20,
            ..
        }))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"a,b");
    assert!(matches!(
        read_into(&path, DelimitedFormat::Csv, limited, &mut Workbook::new()),
        Err(ReadIntoError::Codec(IoError::Quota(error)))
            if error.operation == (IoOperation::File { path: path.clone() })
    ));

    let mut book = Workbook::new();
    read_into(
        &path,
        DelimitedFormat::Csv,
        ReadOptions::default(),
        &mut book,
    )
    .unwrap();
    write(
        &book,
        0,
        DelimitedFormat::Tsv,
        &path,
        WriteOptions::default(),
    )
    .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"a\tb\r\n");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn delimited_export_refuses_a_missing_sheet_or_unpaired_surrogate() {
    let mut book = Workbook::new();
    assert!(matches!(
        write_to_buffer(&book, 0, DelimitedFormat::Csv, WriteOptions::default()),
        Err(IoError::Delimited(DelimitedError::MissingSheet {
            index: 0
        }))
    ));
    book.add_sheet("Data")
        .unwrap()
        .set_value(
            "A1",
            CellValue::TextUtf16(ExcelText::from_units(vec![0xd800])),
        )
        .unwrap();
    assert!(matches!(
        write_to_buffer(&book, 0, DelimitedFormat::Csv, WriteOptions::default()),
        Err(IoError::Delimited(DelimitedError::InvalidText { address })) if address == "A1".parse().unwrap()
    ));
}
