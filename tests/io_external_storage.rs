use poirot::Workbook;
use poirot_io::data::{
    CellRef, CellValueRef, SheetSource, WorkbookRecord, WorkbookSink, WorkbookSource,
};
use poirot_io::{
    CellAddress, CellValue, FileFormat, IoError, ModelError, ReadIntoError, ReadOptions,
    TableFilterColumn, TableFilterValues, TextRef, WorkbookFeatureError, WorksheetAutoFilter,
    WorksheetLayout, read_workbook_bytes_into, read_workbook_into, write_xlsx_to_buffer,
};
use std::path::Path;

struct ExternalSheet {
    labels: Vec<String>,
    layout: Option<WorksheetLayout>,
    auto_filter: Option<WorksheetAutoFilter>,
}

impl SheetSource for ExternalSheet {
    fn name(&self) -> &str {
        "Labels"
    }

    fn layout(&self) -> Option<&WorksheetLayout> {
        self.layout.as_ref()
    }

    fn auto_filter(&self) -> Option<&WorksheetAutoFilter> {
        self.auto_filter.as_ref()
    }

    fn cells(&self) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
        self.labels.iter().enumerate().map(|(row, text)| {
            (
                CellAddress::new(row as u32, 0).unwrap(),
                CellRef::new(CellValueRef::Text(TextRef::Utf8(text))),
            )
        })
    }
}

struct ExternalBook(ExternalSheet);

impl WorkbookSource for ExternalBook {
    type Sheet = ExternalSheet;

    fn sheets(&self) -> impl ExactSizeIterator<Item = &ExternalSheet> {
        std::iter::once(&self.0)
    }
}

struct LabelSink {
    prefix: &'static str,
    max_cells: usize,
    labels: Vec<String>,
    format: Option<FileFormat>,
    layout: Option<WorksheetLayout>,
    auto_filter: Option<WorksheetAutoFilter>,
}

impl WorkbookSink for LabelSink {
    type Error = CellAddress;

    fn record(&mut self, record: WorkbookRecord) -> Result<(), Self::Error> {
        match record {
            WorkbookRecord::Cell { address, cell } => {
                if self.labels.len() == self.max_cells {
                    return Err(address);
                }
                if let Some(text) = cell.value.text_ref() {
                    self.labels
                        .push(format!("{}{}", self.prefix, text.to_utf8().unwrap()));
                }
            }
            WorkbookRecord::Layout(layout) => self.layout = Some(layout),
            WorkbookRecord::AutoFilter(filter) => self.auto_filter = Some(filter),
            WorkbookRecord::FileMetadata(metadata) => self.format = Some(metadata.format),
            _ => {}
        }
        Ok(())
    }
}

#[test]
fn foreign_cells_roundtrip_into_a_configured_sink() {
    let layout = WorksheetLayout {
        row_heights: [(19, poirot_io::RowHeight::new(20.0).unwrap())].into(),
        ..Default::default()
    };
    let filter = WorksheetAutoFilter {
        first: "A1".parse().unwrap(),
        last: "A3".parse().unwrap(),
        columns: vec![TableFilterColumn {
            index: 0,
            custom_filters: None,
            hidden_button: None,
            show_button: None,
            filters: Some(TableFilterValues {
                blank: Some(true),
                values: vec!["_xD83D_\r<&".into()],
            }),
        }],
    };
    let book = ExternalBook(ExternalSheet {
        layout: Some(layout.clone()),
        auto_filter: Some(filter.clone()),
        labels: vec!["first & <1>".into(), "second 😺".into(), "_xD83D_\r".into()],
    });
    let bytes = write_xlsx_to_buffer(&book).unwrap();
    let mut sink = LabelSink {
        prefix: "saved: ",
        max_cells: 3,
        labels: Vec::new(),
        format: None,
        layout: None,
        auto_filter: None,
    };
    read_workbook_bytes_into(&bytes, ReadOptions::default(), &mut sink).unwrap();
    assert_eq!(
        sink.labels,
        ["saved: first & <1>", "saved: second 😺", "saved: _xD83D_\r"]
    );
    assert_eq!(sink.format, Some(FileFormat::Xlsx));
    assert_eq!(sink.layout, Some(layout));
    assert_eq!(sink.auto_filter, Some(filter));
}

#[test]
fn sink_format_and_quota_errors_remain_distinct() {
    let source = ExternalBook(ExternalSheet {
        labels: vec!["stored".into()],
        layout: None,
        auto_filter: None,
    });
    let bytes = write_xlsx_to_buffer(&source).unwrap();
    let mut sink = LabelSink {
        prefix: "",
        max_cells: 0,
        labels: Vec::new(),
        format: None,
        layout: None,
        auto_filter: None,
    };
    let err = read_workbook_bytes_into(&bytes, ReadOptions::default(), &mut sink).unwrap_err();
    assert!(matches!(err, ReadIntoError::Sink(address) if address.to_string() == "A1"));
    assert_eq!(sink.format, None);
    let err = read_workbook_bytes_into(b"invalid", ReadOptions::default(), &mut sink).unwrap_err();
    assert!(matches!(
        err,
        ReadIntoError::Codec(IoError::Unsupported(
            WorkbookFeatureError::UnsupportedFileSignature
        ))
    ));
    let limited = ReadOptions::default().max_input_bytes(1);
    let err = read_workbook_bytes_into(&bytes, limited, &mut sink).unwrap_err();
    assert!(matches!(
        err,
        ReadIntoError::Codec(IoError::Quota(quota))
            if quota.resource == poirot_io::IoResource::InputBytes
                && quota.operation == poirot_io::IoOperation::InputBuffer
                && quota.limit == 1
                && quota.requested == bytes.len() as u64
    ));
    assert!(sink.labels.is_empty());
    assert_eq!(sink.format, None);
}

#[test]
fn biff8_file_import_uses_the_same_sink_records() {
    let mut sink = LabelSink {
        prefix: "",
        max_cells: usize::MAX,
        labels: Vec::new(),
        format: None,
        layout: None,
        auto_filter: None,
    };
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("crates/poirot-io/tests/fixtures/poi-StringFormulas.xls");
    read_workbook_into(source, ReadOptions::default(), &mut sink).unwrap();
    assert_eq!(sink.format, Some(FileFormat::Xls));
    assert!(!sink.labels.is_empty());
}

#[test]
fn importing_into_a_populated_poirot_workbook_preserves_its_records() {
    let source = ExternalBook(ExternalSheet {
        labels: vec!["incoming".into()],
        layout: None,
        auto_filter: None,
    });
    let bytes = write_xlsx_to_buffer(&source).unwrap();
    let mut book = Workbook::new();
    book.add_sheet("Existing")
        .unwrap()
        .set_value("A1", 12.)
        .unwrap();
    let before = book.clone();
    let err = read_workbook_bytes_into(&bytes, ReadOptions::default(), &mut book).unwrap_err();
    assert!(matches!(
        err,
        ReadIntoError::Sink(ModelError::ImportTargetNotEmpty)
    ));
    assert_eq!(book, before);
    assert_eq!(
        book.stored_cell("Existing", "A1").unwrap().unwrap().value,
        CellValue::Number(12.)
    );
}

#[test]
fn external_sources_validate_array_geometry_and_cell_formulas() {
    struct Source {
        cell: Option<CellRef<'static>>,
        child: Option<CellRef<'static>>,
        extents: Vec<(CellAddress, CellAddress)>,
    }

    impl SheetSource for Source {
        fn name(&self) -> &str {
            "Data"
        }

        fn cells(&self) -> impl Iterator<Item = (CellAddress, CellRef<'_>)> {
            self.cell
                .into_iter()
                .map(|cell| ("B2".parse().unwrap(), cell))
                .chain(
                    self.child
                        .into_iter()
                        .map(|cell| ("C2".parse().unwrap(), cell)),
                )
        }

        fn spill_extents(&self) -> impl Iterator<Item = (CellAddress, CellAddress)> {
            self.extents.iter().copied()
        }

        fn spill_owner(&self, address: CellAddress) -> Option<CellAddress> {
            (self.child.is_some() && address == "C2".parse().unwrap())
                .then(|| "B2".parse().unwrap())
        }
    }

    impl WorkbookSource for Source {
        type Sheet = Self;

        fn sheets(&self) -> impl ExactSizeIterator<Item = &Self> {
            std::iter::once(self)
        }
    }

    let anchor = "B2".parse().unwrap();
    let last = "C3".parse().unwrap();
    let literal = CellRef::new(CellValueRef::Number(2.0));
    let formula = CellRef {
        formula: Some("SEQUENCE(2,2)"),
        ..literal
    };
    for (cell, extents) in [
        (None, vec![(anchor, last)]),
        (Some(literal), vec![(anchor, last)]),
        (Some(formula), vec![(anchor, "A3".parse().unwrap())]),
        (Some(formula), vec![(anchor, "C1".parse().unwrap())]),
        (Some(formula), vec![(anchor, last), (anchor, last)]),
    ] {
        assert!(matches!(
            write_xlsx_to_buffer(&Source { cell, child: None, extents }),
            Err(IoError::Model(ModelError::InvalidSpillExtent { anchor: rejected, .. }))
                if rejected == anchor
        ));
    }
    for (source_text, child) in [("", None), (" = ", None), ("=  =", Some(literal))] {
        let source = Source {
            cell: Some(CellRef {
                formula: Some(source_text),
                ..literal
            }),
            child,
            extents: vec![],
        };
        assert!(matches!(
            write_xlsx_to_buffer(&source),
            Err(IoError::Model(ModelError::EmptyFormula))
        ));
    }

    let child = "C2".parse().unwrap();
    let mut valid = Source {
        cell: Some(formula),
        child: Some(formula),
        extents: vec![(anchor, last)],
    };
    assert!(matches!(
        write_xlsx_to_buffer(&valid),
        Err(IoError::Unsupported(WorkbookFeatureError::AuthoredSpillContent {
            address: rejected,
            ..
        })) if rejected == child
    ));
    valid.child = Some(literal);
    let bytes = write_xlsx_to_buffer(&valid).unwrap();
    let book = Workbook::from_bytes(&bytes).unwrap();
    let sheet = book.sheet(0).unwrap();
    assert_eq!(sheet.spill_extent(anchor), Some(last));
    assert_eq!(sheet.spill_owner(child), Some(anchor));
}

#[test]
fn delimited_interchange_accepts_foreign_source_and_sink() {
    use poirot_io::WriteOptions;
    use poirot_io::delimited::{DelimitedFormat, read_bytes_into, write_to_buffer};

    let book = ExternalBook(ExternalSheet {
        labels: vec!["007".into(), "north, south".into()],
        layout: None,
        auto_filter: None,
    });
    let bytes = write_to_buffer(&book, 0, DelimitedFormat::Csv, WriteOptions::default()).unwrap();
    assert_eq!(bytes, b"007\r\n\"north, south\"\r\n");
    let mut sink = LabelSink {
        prefix: "row: ",
        max_cells: 1,
        labels: Vec::new(),
        format: None,
        layout: None,
        auto_filter: None,
    };
    assert!(matches!(
        read_bytes_into(&bytes, DelimitedFormat::Csv, ReadOptions::default(), &mut sink),
        Err(ReadIntoError::Sink(address)) if address == "A2".parse().unwrap()
    ));
    sink.max_cells = 2;
    sink.labels.clear();
    read_bytes_into(
        &bytes,
        DelimitedFormat::Csv,
        ReadOptions::default(),
        &mut sink,
    )
    .unwrap();
    assert_eq!(sink.labels, ["row: 007", "row: north, south"]);
    assert_eq!(sink.format, Some(FileFormat::Csv));
}
