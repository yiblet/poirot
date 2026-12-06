//! Bounded ZIP output for encoded XLSX parts.

use super::budget::next_total;
use super::entry_writer::EntryWriter;
use crate::ooxml::xml::xml;
use crate::{ExportLimitError, IoError, WriteOptions};
use std::io::{BufWriter, Cursor, Write};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

const XML_COMPRESSION_BUFFER_BYTES: usize = 64 * 1024;

/// ZIP writer that limits the expanded bytes admitted for compression.
pub(in crate::ooxml) struct ExportPackage {
    zip: ZipWriter<Cursor<Vec<u8>>>,
    options: WriteOptions,
    total: u64,
}

impl ExportPackage {
    /// Start a ZIP archive after checking its planned part count.
    pub(in crate::ooxml) fn new(options: WriteOptions, count: usize) -> Result<Self, IoError> {
        if count > options.max_zip_entries {
            return Err(IoError::Limit(ExportLimitError::EntryCount {
                requested: count,
                limit: options.max_zip_entries,
            }));
        }
        Ok(Self {
            zip: ZipWriter::new(Cursor::new(Vec::new())),
            options,
            total: 0,
        })
    }

    fn start_part(&mut self, path: &str) -> Result<(), IoError> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.zip.start_file(path, options).map_err(xml)
    }

    /// Write an already encoded part under the expanded byte limits.
    pub(in crate::ooxml) fn add_bytes(&mut self, path: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.total =
            next_total(bytes.len() as u64, self.total, self.options).map_err(IoError::Limit)?;
        self.start_part(path)?;
        self.zip.write_all(bytes)?;
        Ok(())
    }

    /// Serialize one XML part directly to the buffered ZIP entry.
    pub(in crate::ooxml) fn add_xml(
        &mut self,
        path: &str,
        write: impl FnOnce(&mut dyn Write) -> Result<(), IoError>,
    ) -> Result<(), IoError> {
        self.start_part(path)?;
        // Check quotas on each XML write, then batch the admitted bytes for compression.
        let mut buffer = BufWriter::with_capacity(XML_COMPRESSION_BUFFER_BYTES, &mut self.zip);
        let mut writer = EntryWriter::new(&mut buffer, self.options, self.total);
        let result = write(&mut writer);
        let total = writer.finish(result)?;
        buffer.into_inner().map_err(|error| error.into_error())?;
        self.total = total;
        Ok(())
    }

    /// Finalize the archive and enforce its compressed size limit.
    pub(in crate::ooxml) fn finish(self) -> Result<Vec<u8>, IoError> {
        let output = self.zip.finish().map_err(xml)?.into_inner();
        if output.len() as u64 > self.options.max_output_bytes {
            return Err(IoError::Limit(ExportLimitError::OutputBytes {
                requested: output.len() as u64,
                limit: self.options.max_output_bytes,
            }));
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::ExportPackage;
    use crate::{ExportLimitError, IoError, WriteOptions};

    #[test]
    fn zip_entry_budget_limits_single_pass_xml_output() {
        let mut package = ExportPackage::new(
            WriteOptions {
                max_zip_entry_bytes: 3,
                ..WriteOptions::default()
            },
            1,
        )
        .unwrap();
        let bytes = vec![b'a'; 4];
        let result = package.add_xml("test.xml", move |out| {
            for byte in bytes {
                out.write_all(&[byte])?;
            }
            Ok(())
        });
        assert!(matches!(
            result,
            Err(IoError::Limit(ExportLimitError::PackageBytes {
                entry_bytes: 4,
                entry_limit: 3,
                ..
            }))
        ));
    }
}
