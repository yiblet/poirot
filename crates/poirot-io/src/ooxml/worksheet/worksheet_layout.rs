use crate::ooxml::xml::{attr, children, empty, write_event, xml};
use crate::{
    CellAddress, ColumnStyle, ColumnWidth, FrozenPaneState, FrozenPanes, IoError, MergedRange,
    ModelError,
};
use quick_xml::{
    NsReader, Writer,
    events::{BytesEnd, BytesStart, Event},
};
use std::io::Write;

/// Read frozen panes for workbook view zero and report omitted pane modes or views.
/// <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oe376/bb178944-7838-4a58-9c16-e0c63d428a43>
pub(super) fn read_views(
    reader: &mut NsReader<&[u8]>,
    frozen: &mut Option<FrozenPanes>,
    omitted: &mut bool,
) -> Result<(), IoError> {
    children(reader, |reader, view| {
        if view.local_name().as_ref() != "sheetView" {
            reader.read_to_end(view.name()).map_err(xml)?;
            return Ok(());
        }
        let id = attr(&view, "workbookViewId")?
            .map(|raw| raw.parse::<u32>().map_err(xml))
            .transpose()?
            .unwrap_or_default();
        children(reader, |reader, entry| {
            if entry.local_name().as_ref() == "pane" {
                let state = match attr(&entry, "state")?.as_deref() {
                    Some("frozen") => Some(FrozenPaneState::Frozen),
                    Some("frozenSplit") => Some(FrozenPaneState::FrozenSplit),
                    _ => None,
                };
                if let Some(state) = state.filter(|_| id == 0 && frozen.is_none()) {
                    let columns = split_count(&entry, "xSplit")?;
                    let rows = split_count(&entry, "ySplit")?;
                    let top_left = attr(&entry, "topLeftCell")?
                        .map(|raw| raw.parse::<CellAddress>())
                        .transpose()?;
                    *frozen = Some(FrozenPanes::new(rows, columns, top_left, state)?);
                } else {
                    *omitted = true;
                }
            }
            reader.read_to_end(entry.name()).map_err(xml)?;
            Ok(())
        })
    })
}

/// Frozen counts are whole cells even though the schema uses doubles for movable splits.
fn split_count(pane: &BytesStart<'_>, key: &'static str) -> Result<u32, IoError> {
    let Some(raw) = attr(pane, key)? else {
        return Ok(0);
    };
    let count = raw
        .parse::<f64>()
        .map_err(crate::XmlCodecError::Number)
        .map_err(xml)?;
    if !(0.0..=f64::from(u32::MAX)).contains(&count) || count.fract() != 0.0 {
        return Err(IoError::Read(
            crate::WorkbookReadError::InvalidFrozenPaneCount {
                attribute: key,
                value: raw,
            },
        ));
    }
    Ok(count as u32)
}

/// Decode the optional explicit width of a column span.
/// <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-oi29500/727f4736-6cba-40e3-b4d3-ce319885780e>
pub(super) fn read_column(column: &BytesStart<'_>) -> Result<Option<ColumnWidth>, IoError> {
    let Some(width) = attr(column, "width")? else {
        return Ok(None);
    };
    let width = width
        .parse()
        .map_err(crate::XmlCodecError::Number)
        .map_err(xml)?;
    let endpoint = |property: &'static str| -> Result<u32, IoError> {
        attr(column, property)?
            .map(|raw| raw.parse::<u32>().map_err(xml))
            .transpose()?
            .and_then(|value| value.checked_sub(1))
            .ok_or(ModelError::InvalidZeroBasedColumn.into())
    };
    Ok(Some(ColumnWidth::new(
        endpoint("min")?,
        endpoint("max")?,
        width,
    )?))
}

/// Decode one merge rectangle without visiting any of its cells.
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.mergecell>
pub(super) fn read_merge(merge: &BytesStart<'_>) -> Result<MergedRange, IoError> {
    let reference = attr(merge, "ref")?.unwrap_or_default();
    let (first, last) = reference
        .split_once(':')
        .unwrap_or((&reference, &reference));
    Ok(MergedRange::new(first.parse()?, last.parse()?)?)
}

/// Write a primary sheet view and optional frozen pane.
pub(super) fn write_views(
    writer: &mut Writer<impl Write>,
    active: bool,
    frozen: Option<FrozenPanes>,
) -> Result<(), IoError> {
    write_event(writer, Event::Start(BytesStart::new("sheetViews")))?;
    let mut view = BytesStart::new("sheetView");
    view.push_attribute(("workbookViewId", "0"));
    if active {
        view.push_attribute(("tabSelected", "1"));
    }
    if let Some(panes) = frozen {
        write_event(writer, Event::Start(view))?;
        let mut pane = BytesStart::new("pane");
        let (x, y) = (panes.columns().to_string(), panes.rows().to_string());
        if panes.columns() != 0 {
            pane.push_attribute(("xSplit", x.as_str()));
        }
        if panes.rows() != 0 {
            pane.push_attribute(("ySplit", y.as_str()));
        }
        let top_left = panes.top_left().to_string();
        pane.push_attribute(("topLeftCell", top_left.as_str()));
        let active_pane = match (panes.rows() != 0, panes.columns() != 0) {
            (true, true) => "bottomRight",
            (true, false) => "bottomLeft",
            (false, _) => "topRight",
        };
        pane.push_attribute(("activePane", active_pane));
        pane.push_attribute((
            "state",
            match panes.state() {
                FrozenPaneState::Frozen => "frozen",
                FrozenPaneState::FrozenSplit => "frozenSplit",
            },
        ));
        write_event(writer, Event::Empty(pane))?;
        empty(
            writer,
            "selection",
            &[
                ("pane", active_pane),
                ("activeCell", &top_left),
                ("sqref", &top_left),
            ],
        )?;
        write_event(writer, Event::End(BytesEnd::new("sheetView")))?;
    } else {
        write_event(writer, Event::Empty(view))?;
    }
    write_event(writer, Event::End(BytesEnd::new("sheetViews")))
}

/// Write disjoint spans combining independently stored widths and default styles.
pub(super) fn write_columns(
    writer: &mut Writer<impl Write>,
    widths: &[ColumnWidth],
    styles: &[ColumnStyle],
    style_export: &crate::ooxml::styles::StyleExport<'_>,
) -> Result<(), IoError> {
    if widths.is_empty() && styles.is_empty() {
        return Ok(());
    }
    let mut boundaries = std::collections::BTreeSet::new();
    for width in widths {
        boundaries.insert(width.first());
        boundaries.insert(width.last().saturating_add(1));
    }
    for style in styles {
        boundaries.insert(style.first);
        boundaries.insert(style.last.saturating_add(1));
    }
    let mut endpoints = boundaries.into_iter();
    let Some(mut first) = endpoints.next() else {
        return Ok(());
    };
    let mut width_iter = widths.iter().peekable();
    let mut style_iter = styles.iter().peekable();
    write_event(writer, Event::Start(BytesStart::new("cols")))?;
    for end in endpoints {
        while width_iter.peek().is_some_and(|width| width.last() < first) {
            let _ = width_iter.next();
        }
        while style_iter.peek().is_some_and(|style| style.last < first) {
            let _ = style_iter.next();
        }
        let width = width_iter
            .peek()
            .filter(|width| width.first() <= first && first <= width.last());
        let style = style_iter
            .peek()
            .filter(|style| style.first <= first && first <= style.last);
        if width.is_some() || style.is_some() {
            let min = first.saturating_add(1).to_string();
            let max = end.to_string();
            let width_value = width.map(|width| width.width().to_string());
            let style_value = style
                .map(|style| style_export.explicit_id(&style.style))
                .transpose()?
                .map(|id| id.to_string());
            let mut node = BytesStart::new("col");
            node.push_attribute(("min", min.as_str()));
            node.push_attribute(("max", max.as_str()));
            if let Some(width) = &width_value {
                node.push_attribute(("width", width.as_str()));
                node.push_attribute(("customWidth", "1"));
            }
            if let Some(style) = &style_value {
                node.push_attribute(("style", style.as_str()));
            }
            write_event(writer, Event::Empty(node))?;
        }
        first = end;
    }
    write_event(writer, Event::End(BytesEnd::new("cols")))
}

/// Write merge rectangles after sheetData.
pub(super) fn write_merges(
    writer: &mut Writer<impl Write>,
    ranges: &[MergedRange],
) -> Result<(), IoError> {
    if ranges.is_empty() {
        return Ok(());
    }
    let mut merges = BytesStart::new("mergeCells");
    let count = ranges.len().to_string();
    merges.push_attribute(("count", count.as_str()));
    write_event(writer, Event::Start(merges))?;
    for &range in ranges {
        let reference = format!("{}:{}", range.first(), range.last());
        empty(writer, "mergeCell", &[("ref", &reference)])?;
    }
    write_event(writer, Event::End(BytesEnd::new("mergeCells")))
}
