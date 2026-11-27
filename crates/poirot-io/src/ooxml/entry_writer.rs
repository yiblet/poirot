//! Count and limit the bytes written to one expanded ZIP entry.
use super::budget::next_total;
use crate::{ExportLimitError, IoError, WriteOptions};
use std::io::{self, Write};

/// Guard actual entry bytes when XML is serialized after its sizing pass.
pub(super) struct EntryWriter<W> {
    writer: W,
    options: WriteOptions,
    entry_bytes: u64,
    prior_total: u64,
    limit_error: Option<ExportLimitError>,
}

impl<W> EntryWriter<W> {
    /// Begin a new entry after previously admitted parts.
    pub(super) fn new(writer: W, options: WriteOptions, prior_total: u64) -> Self {
        Self {
            writer,
            options,
            entry_bytes: 0,
            prior_total,
            limit_error: None,
        }
    }

    /// Return the updated total or recover the typed limit failure from the write call.
    pub(super) fn finish(self, result: Result<(), IoError>) -> Result<u64, IoError> {
        if let Some(limit) = self.limit_error {
            return Err(IoError::Limit(limit));
        }
        result?;
        next_total(self.entry_bytes, self.prior_total, self.options).map_err(IoError::Limit)
    }

    fn checked_size(&self, bytes: &[u8]) -> Result<u64, ExportLimitError> {
        let expanded = self
            .entry_bytes
            .checked_add(bytes.len() as u64)
            .ok_or(ExportLimitError::ExportPackageSizeOverflow)?;
        next_total(expanded, self.prior_total, self.options)?;
        Ok(expanded)
    }
}

impl<W: Write> Write for EntryWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let size = match self.checked_size(bytes) {
            Ok(size) => size,
            Err(limit) => {
                self.limit_error = Some(limit.clone());
                return Err(io::Error::other(limit));
            }
        };
        self.writer.write_all(bytes)?;
        self.entry_bytes = size;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}
