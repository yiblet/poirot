//! Prepare and write a worksheet and its associated cell data.
use super::cell_encoding::write_cells;
use super::worksheet_layout::{write_columns, write_merges, write_views};
use crate::CellAddress;
use crate::IoError;
use crate::data::SheetSource;
use crate::ooxml::styles::StyleExport;
use crate::ooxml::xml::{MAIN_NS, empty, write_event, xml_writer};
use quick_xml::events::{BytesEnd, BytesStart, Event};
use std::{borrow::Cow, collections::BTreeMap, io::Write};

/// A worksheet and its prepared formula and range metadata for XML authoring.
pub(in crate::ooxml) struct WorksheetExport<'a, S: SheetSource> {
    sheet: &'a S,
    shared: super::shared::SharedExport,
    spills: BTreeMap<CellAddress, CellAddress>,
    stored_formulas: BTreeMap<CellAddress, String>,
    dimension: String,
    active: bool,
}

impl<'a, S: SheetSource> WorksheetExport<'a, S> {
    /// Prepare checked range and formula metadata for worksheet serialization.
    pub(in crate::ooxml) fn new(sheet: &'a S, active: bool) -> Result<Self, IoError> {
        let mut bounds: Option<(CellAddress, CellAddress)> = None;
        let mut include = |address: CellAddress| {
            bounds = Some(bounds.map_or((address, address), |(first, last)| {
                (
                    CellAddress {
                        row: first.row.min(address.row),
                        col: first.col.min(address.col),
                    },
                    CellAddress {
                        row: last.row.max(address.row),
                        col: last.col.max(address.col),
                    },
                )
            }));
        };
        let mut stored_formulas = BTreeMap::new();
        for (address, cell) in sheet.cells() {
            address.validate()?;
            if let Some(formula) = cell.formula
                && let Cow::Owned(rewritten) = crate::ooxml::formula::stored_formula(formula)?
            {
                stored_formulas.insert(address, rewritten);
            }
            include(address);
        }
        if let Some(layout) = sheet.layout() {
            for range in &layout.merged_ranges {
                include(range.first());
                include(range.last());
            }
        }
        let dimension = match bounds {
            Some((first, last)) if first != last => format!("{first}:{last}"),
            Some((first, _)) => first.to_string(),
            None => "A1".into(),
        };
        let spills = crate::ooxml::spill::bounds(sheet)?;
        Ok(Self {
            sheet,
            shared: super::shared::SharedExport::new(sheet, &spills)?,
            spills,
            stored_formulas,
            dimension,
            active,
        })
    }

    /// Emit the worksheet and its canonical saved cells.
    pub(in crate::ooxml) fn write(
        &self,
        output: impl Write,
        styles: &StyleExport<'_>,
    ) -> Result<(), IoError> {
        let mut writer = xml_writer(output)?;
        let mut root = BytesStart::new("worksheet");
        root.push_attribute(("xmlns", MAIN_NS));
        write_event(&mut writer, Event::Start(root))?;

        let filter = self.sheet.auto_filter();
        let filter_active = filter
            .is_some_and(|filter| filter.columns.iter().any(|column| column.filters.is_some()));
        let mut properties = BytesStart::new("sheetPr");
        if filter_active {
            properties.push_attribute(("filterMode", "1"));
        }
        if let Some([r, g, b]) = self.sheet.presentation().tab_color {
            write_event(&mut writer, Event::Start(properties))?;
            let color = format!("FF{r:02X}{g:02X}{b:02X}");
            empty(&mut writer, "tabColor", &[("rgb", &color)])?;
            write_event(&mut writer, Event::End(BytesEnd::new("sheetPr")))?;
        } else if filter_active {
            write_event(&mut writer, Event::Empty(properties))?;
        }
        empty(&mut writer, "dimension", &[("ref", &self.dimension)])?;
        let layout = self.sheet.layout();
        write_views(
            &mut writer,
            self.active,
            layout.and_then(|layout| layout.frozen_panes),
        )?;
        empty(&mut writer, "sheetFormatPr", &[("defaultRowHeight", "15")])?;
        if let Some(layout) = layout {
            write_columns(&mut writer, &layout.column_widths)?;
        }
        write_event(&mut writer, Event::Start(BytesStart::new("sheetData")))?;
        write_cells(
            &mut writer,
            self.sheet,
            styles,
            &self.shared,
            &self.spills,
            &self.stored_formulas,
        )?;
        write_event(&mut writer, Event::End(BytesEnd::new("sheetData")))?;
        if let Some(filter) = filter {
            crate::ooxml::table_export::write_filter(
                &mut writer,
                Some((filter.first, filter.last)),
                &filter.columns,
            )?;
        }
        if let Some(layout) = layout {
            write_merges(&mut writer, &layout.merged_ranges)?;
        }
        crate::ooxml::table_export::write_parts(&mut writer, self.sheet.tables())?;
        write_event(&mut writer, Event::End(BytesEnd::new("worksheet")))
    }
}
