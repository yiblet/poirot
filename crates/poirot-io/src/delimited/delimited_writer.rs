use super::delimited_error::DelimitedError;
use super::delimited_format::DelimitedFormat;
use crate::data::{CellValueRef, SheetSource, WorkbookSource};
use crate::{AllocationError, CellAddress, ExportLimitError, IoError, TextRef, WriteOptions};
use std::{fs, path::Path};

/// Encode one sheet's stored scalar values as UTF-8 delimited text.
///
/// Select the sheet by zero-based index. Each row ends with CRLF. Missing and
/// blank cells become empty fields. Empty text is quoted. Text with a separator,
/// quote, or line break is quoted and internal quotes are doubled. Interior
/// and explicitly present empty rows are emitted. Trailing fields without a
/// stored cell are omitted.
///
/// A formula contributes its saved scalar value. The export excludes styling and
/// other workbook metadata. Exact UTF-16 text with unpaired surrogates returns
/// [`DelimitedError::InvalidText`]. Only [`WriteOptions::max_output_bytes`] applies.
pub fn write_to_buffer(
    workbook: &impl WorkbookSource,
    sheet_index: usize,
    format: DelimitedFormat,
    options: WriteOptions,
) -> Result<Vec<u8>, IoError> {
    let sheet = workbook
        .sheets()
        .nth(sheet_index)
        .ok_or(DelimitedError::MissingSheet { index: sheet_index })?;
    let mut writer = DelimitedWriter {
        output: Vec::new(),
        separator: format.separator() as u8,
        limit: options.max_output_bytes,
    };

    let mut last_row = None;
    for (row, _) in sheet.rows() {
        CellAddress::new(row, 0)?;
        last_row = last_row.max(Some(row));
    }

    let mut row = 0;
    let mut column = 0;
    let mut previous = None;
    for (address, cell) in sheet.cells() {
        address.validate()?;
        if previous.is_some_and(|previous| address <= previous) {
            return Err(DelimitedError::CellOrder { address }.into());
        }
        if row < address.row {
            writer.end_rows(address.row - row)?;
            row = address.row;
            column = 0;
        }
        // SAFETY: Ordered addresses and the row reset guarantee address.col >= column.
        writer.separators(address.col - column)?;
        column = address.col;
        writer.value(address, cell.value)?;
        previous = Some(address);
        last_row = last_row.max(Some(row));
    }

    if let Some(last_row) = last_row {
        // SAFETY: The largest row includes the current row once any cell has been
        // written, and every row was validated against the spreadsheet grid.
        writer.end_rows(last_row - row + 1)?;
    }
    Ok(writer.output)
}

/// Serialize one sheet and write the completed bytes to a file.
pub fn write(
    workbook: &impl WorkbookSource,
    sheet_index: usize,
    format: DelimitedFormat,
    path: impl AsRef<Path>,
    options: WriteOptions,
) -> Result<(), IoError> {
    fs::write(
        path,
        write_to_buffer(workbook, sheet_index, format, options)?,
    )?;
    Ok(())
}

/// Accumulate serialized text while checking the output byte limit before allocation.
struct DelimitedWriter {
    output: Vec<u8>,
    separator: u8,
    limit: u64,
}

impl DelimitedWriter {
    fn value(&mut self, address: CellAddress, value: CellValueRef<'_>) -> Result<(), IoError> {
        match value {
            CellValueRef::Blank => Ok(()),
            CellValueRef::Number(value) => self.field(&value.to_string()),
            CellValueRef::Boolean(value) => self.field(if value { "TRUE" } else { "FALSE" }),
            CellValueRef::Error(error) => self.field(&error.to_string()),
            CellValueRef::Text(text) => {
                if let TextRef::Utf16(_) = text {
                    let bytes = text
                        .utf8_len()
                        .map_err(|_| DelimitedError::InvalidText { address })?;
                    self.check_size(bytes)?;
                }
                let text = text
                    .to_utf8()
                    .map_err(|_| DelimitedError::InvalidText { address })?;
                self.field(&text)
            }
        }
    }

    fn field(&mut self, text: &str) -> Result<(), IoError> {
        let separator = char::from(self.separator);
        let quoted = text.is_empty()
            || text.starts_with('\u{feff}')
            || text.contains([separator, '"', '\r', '\n']);
        if quoted {
            let extra = text
                .len()
                .checked_add(text.bytes().filter(|&byte| byte == b'"').count())
                .and_then(|size| size.checked_add(2))
                .ok_or(IoError::Limit(ExportLimitError::ExportPackageSizeOverflow))?;
            self.reserve(extra)?;
            self.output.push(b'"');
            for byte in text.bytes() {
                self.output.push(byte);
                if byte == b'"' {
                    self.output.push(byte);
                }
            }
            self.output.push(b'"');
        } else {
            self.reserve(text.len())?;
            self.output.extend_from_slice(text.as_bytes());
        }
        Ok(())
    }

    fn separators(&mut self, count: u32) -> Result<(), IoError> {
        let size = self.reserve(count as usize)?;
        self.output.resize(size, self.separator);
        Ok(())
    }

    fn end_rows(&mut self, count: u32) -> Result<(), IoError> {
        let size = (count as usize)
            .checked_mul(2)
            .ok_or(IoError::Limit(ExportLimitError::ExportPackageSizeOverflow))?;
        self.reserve(size)?;
        for _ in 0..count {
            self.output.extend_from_slice(b"\r\n");
        }
        Ok(())
    }

    fn check_size(&self, extra: usize) -> Result<usize, IoError> {
        let size = self
            .output
            .len()
            .checked_add(extra)
            .ok_or(IoError::Limit(ExportLimitError::ExportPackageSizeOverflow))?;
        if size as u64 > self.limit {
            return Err(IoError::Limit(ExportLimitError::OutputBytes {
                requested: size as u64,
                limit: self.limit,
            }));
        }
        Ok(size)
    }

    fn reserve(&mut self, extra: usize) -> Result<usize, IoError> {
        let size = self.check_size(extra)?;
        self.output
            .try_reserve(extra)
            .map_err(|source| IoError::Allocation(AllocationError::DelimitedBuffer(source)))?;
        Ok(size)
    }
}
