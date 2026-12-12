use super::sheet_source::SheetSource;
use crate::{RowHeight, RowVisibility};

/// Merge row presence, height and style records without expanding the worksheet.
pub(crate) fn explicit_rows(
    sheet: &impl SheetSource,
) -> impl Iterator<Item = (u32, RowVisibility, Option<RowHeight>)> {
    let mut rows = sheet.rows().peekable();
    let mut heights = sheet
        .layout()
        .into_iter()
        .flat_map(|layout| layout.row_heights.iter())
        .peekable();
    let mut styles = sheet
        .layout()
        .into_iter()
        .flat_map(|layout| layout.row_styles.keys())
        .peekable();
    std::iter::from_fn(move || {
        let row = rows.peek().map(|(row, _)| *row);
        let height_row = heights.peek().map(|(row, _)| **row);
        let style_row = styles.peek().map(|row| **row);
        let index = [row, height_row, style_row].into_iter().flatten().min()?;
        let _ = styles.next_if(|row| **row == index);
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
