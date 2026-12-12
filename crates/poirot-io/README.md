# poirot-io

Read XLSX and BIFF8 XLS into caller-selected storage, and write fresh XLSX
packages from borrowed records. The `delimited` module reads and writes
single-sheet UTF-8 CSV and TSV. Most applications should use
[poirot](https://docs.rs/poirot), which provides these operations with an editable
workbook, calculation and scenarios. This crate supplies file records and codecs;
it does not calculate formulas.

Implement `data::WorkbookSink` to receive owned records from a file into your
storage or processing pipeline. The decoder resolves shared formulas and saved
array ownership with worksheet-local scratch storage. Supply your sink to
`read_workbook_into` or `read_workbook_bytes_into`.

Implement `data::WorkbookSource` and its `data::SheetSource` for export. Iterate
saved rows and cells in coordinate order, using `data::CellRef` to borrow text,
formula source and presentation from your own layout. The encoder can visit
the source more than once. Poirot's sparse workbook implements both contracts
and accepts import records into an empty workbook.

```rust
use poirot_io::{ReadIntoError, ReadOptions, read_workbook_bytes_into};
use poirot_io::data::{WorkbookRecord, WorkbookSink};
use std::convert::Infallible;

struct CountCells(usize);

impl WorkbookSink for CountCells {
    type Error = Infallible;

    fn record(&mut self, record: WorkbookRecord) -> Result<(), Self::Error> {
        if matches!(record, WorkbookRecord::Cell { .. } | WorkbookRecord::ArrayCell { .. }) {
            self.0 += 1;
        }
        Ok(())
    }
}

fn count(bytes: &[u8]) -> Result<usize, ReadIntoError<Infallible>> {
    let mut count = CountCells(0);
    read_workbook_bytes_into(bytes, ReadOptions::default(), &mut count)?;
    Ok(count.0)
}
```

| Task | Entry point |
| --- | --- |
| Detect and import a file or byte buffer | `read_workbook`, `read_workbook_bytes` |
| Decode into a supplied sink | `read_workbook_into`, `read_workbook_bytes_into` |
| Configure admission, external relationships and quotas | `ReadOptions`, `opc::OpcImportPolicy`, `ResourceBudget`; `read_workbook_with_options`, `read_workbook_bytes_with_options` |
| Export XLSX to a file or byte buffer | `write_xlsx`, `write_xlsx_to_buffer` |
| Exchange single-sheet text | `delimited::read_into`, `delimited::read_bytes_into`, `delimited::write`, `delimited::write_to_buffer` |
| Configure output quotas or inspect an export before execution | `WriteOptions`, `plan_xlsx_export` |
| Inspect fidelity and resource failures | `IoError`, `ImportDiagnostic`, `IoQuotaError` |
| Supply file records and presentation | `data`, `cell`, `styles`, `file_metadata` |

## Preservation and limits

Excel imports retain saved formula values. Workbook metadata reports detected
losses. Imported shared formulas become independent complete strings. Import
skips separate validation of malformed shared ranges and duplicate masters.
Export validates any shared provenance supplied by the caller and writes stored
results to a fresh XLSX package without recalculating.

XLSX supports exact Excel UTF-16 text, names, date systems, saved cache kinds,
fixed array and dynamic spill ownership, sparse rows and ordinary cell presentation.
Supported cell styles include number formats, fonts, pattern fills, four-sided
borders and common alignment. Blank cells can carry styles. Immutable
`VisualStyle` payloads share presentation; `StyleContext`
retains default style, theme bytes and the indexed palette. Colors preserve source
identity rather than promising resolved RGB values.

XLSX retains frozen panes in the primary view, explicit row heights and
column widths, row and column default styles, and merged ranges. Sinks receive these as
`WorkbookRecord::Layout`. Sources return them from `SheetSource::layout`.

Charts, drawings, macros, conditional formatting, gradient fills, diagonal borders,
and unknown formula attributes are not preserved.
Layout rendering is outside this crate's scope. BIFF8 XLS import supports
sparse records, names, formula tokens and exact strings, but does not recover number
formats or visual styles; unsupported formula token families retain saved values
and add warnings. BIFF5 and earlier and encrypted workbooks are refused. XLS is
input-only. See the
[compatibility guide](https://github.com/yiblet/poirot/blob/master/docs/compatibility.md)
for the full preservation contract.

Input byte quotas default to unlimited. Format validation still applies. All
writers default to 32 MiB of output. XLSX also defaults to 32 MiB per expanded
ZIP entry, 128 MiB total expanded bytes and 10,000 entries. The XLSX source-payload
quota defaults to unlimited. Serialization completes before opening an output
file. A filesystem error can still leave a partial file.

Poirot decodes XLSX worksheet records directly from their package parts and
reads BIFF8 XLS. See the package's `LICENSES` directory for upstream notices
and provenance.
