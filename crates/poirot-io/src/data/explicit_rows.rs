use super::sheet_source::SheetSource;
use crate::{RowHeight, RowVisibility};

/// Merge row presence and height-only rows without expanding the worksheet.
pub(crate) fn explicit_rows(
    sheet: &impl SheetSource,
) -> impl Iterator<Item = (u32, RowVisibility, Option<RowHeight>)> {
    let mut rows = sheet.rows().peekable();
    let mut heights = sheet
        .layout()
        .into_iter()
        .flat_map(|layout| layout.row_heights.iter())
        .peekable();
    std::iter::from_fn(move || {
        let row = rows.peek().map(|(row, _)| *row);
        let height_row = heights.peek().map(|(row, _)| **row);
        let index = match (row, height_row) {
            (Some(row), Some(height_row)) => row.min(height_row),
            (Some(row), None) | (None, Some(row)) => row,
            (None, None) => return None,
        };
        let visibility = rows
            .next_if(|(row, _)| *row == index)
            .map(|(_, visibility)| visibility)
            .unwrap_or_default();
        let height = heights
            .next_if(|(row, _)| **row == index)
            .map(|(_, height)| *height);
        Some((index, visibility, height))
    })
}
