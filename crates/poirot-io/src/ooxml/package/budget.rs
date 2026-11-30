//! Track the expanded size of generated ZIP entries.
use crate::ExportLimitError;
/// Add a part to the package total, checking both size limits.
pub(super) fn next_total(
    size: u64,
    total: u64,
    options: crate::WriteOptions,
) -> Result<u64, ExportLimitError> {
    let total = total
        .checked_add(size)
        .ok_or(ExportLimitError::ExportPackageSizeOverflow)?;
    if size > options.max_zip_entry_bytes || total > options.max_zip_total_bytes {
        return Err(ExportLimitError::PackageBytes {
            entry_bytes: size,
            entry_limit: options.max_zip_entry_bytes,
            total_bytes: total,
            total_limit: options.max_zip_total_bytes,
        });
    }
    Ok(total)
}
