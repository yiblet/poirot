use super::delimited_error::DelimitedError;
use super::delimited_format::DelimitedFormat;
use crate::data::{WorkbookRecord, WorkbookSink};
use crate::import_conversion::{admit_input_buffer, read_bytes};
use crate::{
    AllocationError, Cell, CellAddress, CellValue, FileMetadata, IoError, ReadIntoError,
    ReadOptions,
};
use std::{borrow::Cow, path::Path};

/// Read one explicitly selected UTF-8 text format from a file into a workbook sink.
///
/// The input byte limit in [`ReadOptions`] applies. See [`read_bytes_into`] for field handling.
pub fn read_into<S: WorkbookSink>(
    path: impl AsRef<Path>,
    format: DelimitedFormat,
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    read_bytes_into(&read_bytes(path.as_ref(), options)?, format, options, sink)
}

/// Read delimited UTF-8 bytes into one sheet named `Data`.
///
/// Accepts an optional UTF-8 BOM and CRLF, LF, or CR line endings. A trailing line
/// ending closes the current row. Blank lines create rows and an empty input has
/// zero rows. Quoted fields preserve embedded separators and line breaks, and
/// two quotes inside a quoted field decode as one quote. An unquoted empty
/// field has no cell. A quoted empty field is stored as empty text. Every other
/// field is stored as literal text, including the first row.
///
/// Only the input byte limit in [`ReadOptions`] applies. Syntax and grid errors
/// may occur after the sink has received records.
pub fn read_bytes_into<S: WorkbookSink>(
    bytes: &[u8],
    format: DelimitedFormat,
    options: ReadOptions,
    sink: &mut S,
) -> Result<(), ReadIntoError<S::Error>> {
    admit_input_buffer(bytes, options)?;
    let source = std::str::from_utf8(bytes)
        .map_err(DelimitedError::Utf8)
        .map_err(IoError::from)?;
    let mut source = source.strip_prefix('\u{feff}').unwrap_or(source);
    sink.record(WorkbookRecord::Workbook {
        date_system: Default::default(),
        styles: Default::default(),
    })
    .map_err(ReadIntoError::Sink)?;
    sink.record(WorkbookRecord::Sheet {
        name: "Data".into(),
        presentation: Default::default(),
    })
    .map_err(ReadIntoError::Sink)?;

    let mut row = 0;
    while !source.is_empty() {
        CellAddress::new(row, 0).map_err(IoError::from)?;
        sink.record(WorkbookRecord::Row {
            index: row,
            visibility: Default::default(),
        })
        .map_err(ReadIntoError::Sink)?;
        source = read_row(source, row, format.separator(), sink)?;
        // SAFETY: CellAddress::new checked the row against the spreadsheet grid.
        row += 1;
    }

    sink.record(WorkbookRecord::FileMetadata(FileMetadata {
        format: format.provenance(),
        import_warnings: Vec::new(),
    }))
    .map_err(ReadIntoError::Sink)
}

fn read_row<'a, S: WorkbookSink>(
    mut source: &'a str,
    row: u32,
    separator: char,
    sink: &mut S,
) -> Result<&'a str, ReadIntoError<S::Error>> {
    let mut column = 0;
    loop {
        let address = CellAddress::new(row, column).map_err(IoError::from)?;
        let (field, rest) = read_field(source, separator, address)?;
        if let Some(field) = field {
            sink.record(WorkbookRecord::Cell {
                address,
                cell: Cell::new(CellValue::Text(field.into_owned())),
            })
            .map_err(ReadIntoError::Sink)?;
        }
        if let Some(next) = rest.strip_prefix(separator) {
            source = next;
            // SAFETY: CellAddress::new checked the column against the spreadsheet grid.
            column += 1;
        } else {
            return Ok(rest
                .strip_prefix("\r\n")
                .or_else(|| rest.strip_prefix(['\r', '\n']))
                .unwrap_or(rest));
        }
    }
}

fn read_field(
    source: &str,
    separator: char,
    address: CellAddress,
) -> Result<(Option<Cow<'_, str>>, &str), IoError> {
    if let Some(source) = source.strip_prefix('"') {
        let (field, rest) = read_quoted_field(source, address)?;
        if !rest.is_empty() && !rest.starts_with([separator, '\r', '\n']) {
            return Err(DelimitedError::TrailingFieldData { address }.into());
        }
        return Ok((Some(field), rest));
    }
    let boundary = source
        .find([separator, '\r', '\n', '"'])
        .unwrap_or(source.len());
    // SAFETY: str::find returns a character boundary and the fallback is the full length.
    let (field, rest) = source.split_at(boundary);
    if rest.starts_with('"') {
        return Err(DelimitedError::UnexpectedQuote { address }.into());
    }
    Ok(((!field.is_empty()).then_some(Cow::Borrowed(field)), rest))
}

// The quoting rules follow RFC 4180 §2.
// https://www.rfc-editor.org/rfc/rfc4180.html#section-2
fn read_quoted_field(
    mut source: &str,
    address: CellAddress,
) -> Result<(Cow<'_, str>, &str), IoError> {
    let mut decoded = String::new();
    loop {
        let (part, rest) = source
            .split_once('"')
            .ok_or(DelimitedError::UnclosedQuote { address })?;
        if let Some(next) = rest.strip_prefix('"') {
            append(&mut decoded, part)?;
            append(&mut decoded, "\"")?;
            source = next;
        } else if decoded.is_empty() {
            return Ok((Cow::Borrowed(part), rest));
        } else {
            append(&mut decoded, part)?;
            return Ok((Cow::Owned(decoded), rest));
        }
    }
}

fn append(target: &mut String, part: &str) -> Result<(), IoError> {
    target
        .try_reserve(part.len())
        .map_err(|source| IoError::Allocation(AllocationError::DelimitedBuffer(source)))?;
    target.push_str(part);
    Ok(())
}
