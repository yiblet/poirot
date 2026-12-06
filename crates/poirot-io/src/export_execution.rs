//! XLSX serializer execution and write-after-success filesystem egress.
use crate::data::WorkbookSource;
use crate::{IoError, WriteOptions, plan_xlsx_export};
use std::{fs, path::Path};

/// Writes XLSX with explicit writer budgets; no recalculation is performed.
pub fn write_xlsx_to_buffer_with_options(
    workbook: &impl WorkbookSource,
    options: WriteOptions,
) -> Result<Vec<u8>, IoError> {
    plan_xlsx_export(workbook, options)?.execute()
}
/// Uses the documented [`WriteOptions::default`] compatibility policy.
pub fn write_xlsx_to_buffer(workbook: &impl WorkbookSource) -> Result<Vec<u8>, IoError> {
    write_xlsx_to_buffer_with_options(workbook, WriteOptions::default())
}
/// Plan and serialize XLSX before writing the completed bytes to a file.
pub fn write_xlsx(workbook: &impl WorkbookSource, path: impl AsRef<Path>) -> Result<(), IoError> {
    fs::write(path, write_xlsx_to_buffer(workbook)?)?;
    Ok(())
}

/// Writes the destination only after serialization and all budget checks succeed.
pub fn write_xlsx_with_options(
    workbook: &impl WorkbookSource,
    path: impl AsRef<Path>,
    options: WriteOptions,
) -> Result<(), IoError> {
    fs::write(path, write_xlsx_to_buffer_with_options(workbook, options)?)?;
    Ok(())
}
