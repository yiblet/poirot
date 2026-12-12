//! Prepare and write a worksheet and its associated cell data.
use super::cell_cache::CellCache;
use super::cell_encoding::CellEncoding;
use super::cell_formula::CellFormula;
use super::cell_xml::write_cells;
use super::shared::{SharedCell, SharedExport};
use super::worksheet_layout::{write_columns, write_merges, write_views};
use crate::CellAddress;
use crate::data::{CellRef, SheetSource};
use crate::ooxml::styles::StyleExport;
use crate::ooxml::xml::{MAIN_NS, empty, write_event, xml_writer};
use crate::{IoError, SavedArrayKind};
use quick_xml::events::{BytesEnd, BytesStart, Event};
use std::{borrow::Cow, collections::BTreeMap, io::Write};

/// A worksheet and its prepared formula and range metadata for XML authoring.
pub(in crate::ooxml) struct WorksheetExport<'a, S: SheetSource> {
    sheet: &'a S,
    shared: SharedExport,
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
            shared: SharedExport::new(sheet, &spills)?,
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
        let filter_active = filter.is_some_and(|filter| {
            filter
                .columns
                .iter()
                .any(|column| column.filters.is_some() || column.custom_filters.is_some())
        });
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
            write_columns(
                &mut writer,
                &layout.column_widths,
                &layout.column_styles,
                styles,
            )?;
        }
        write_event(&mut writer, Event::Start(BytesStart::new("sheetData")))?;
        write_cells(&mut writer, self.sheet, styles, |address, cell| {
            self.project_cell(address, cell, styles)
        })?;
        write_event(&mut writer, Event::End(BytesEnd::new("sheetData")))?;
        if let Some(filter) = filter {
            crate::ooxml::table::write_filter(
                &mut writer,
                Some((filter.first, filter.last)),
                &filter.columns,
            )?;
        }
        if let Some(layout) = layout {
            write_merges(&mut writer, &layout.merged_ranges)?;
        }
        if let Some(rules) = self.sheet.rules() {
            super::conditional::write(&mut writer, &rules.conditional_formats, styles)?;
            super::validation::write(&mut writer, &rules.validations)?;
        }
        crate::ooxml::package::write_table_parts(&mut writer, self.sheet.tables())?;
        write_event(&mut writer, Event::End(BytesEnd::new("worksheet")))
    }

    /// Resolve cell-wide style, formula and cache decisions before authoring its XML.
    fn project_cell<'s>(
        &'s self,
        address: CellAddress,
        cell: CellRef<'s>,
        styles: &StyleExport<'_>,
    ) -> Result<CellEncoding<'s>, IoError> {
        address.validate()?;
        let layout = self.sheet.layout();
        let origin = layout.and_then(|layout| layout.cell_style_origins.get(&address));
        let inherited = match (origin, cell.style) {
            (Some(crate::CellStyleOrigin::Inherited(original)), Some(style)) => original == style,
            (Some(crate::CellStyleOrigin::Inherited(_)), None) => false,
            _ => false,
        };
        let explicit = matches!(origin, Some(crate::CellStyleOrigin::Explicit))
            || matches!(origin, Some(crate::CellStyleOrigin::Inherited(_))) && !inherited;
        let style_id = if explicit {
            Some(
                cell.style
                    .map(|style| styles.explicit_id(style))
                    .transpose()?
                    .unwrap_or(0),
            )
        } else if inherited {
            None
        } else {
            styles.cell_id(cell.style)?.map(|id| id.get())
        };
        let last = self.spills.get(&address).copied();
        let dynamic_metadata =
            last.is_some() && self.sheet.saved_array_kind(address) != Some(SavedArrayKind::Fixed);
        let formula = cell.formula.map(|text| {
            let text = self
                .stored_formulas
                .get(&address)
                .map_or(text, String::as_str)
                .trim_start_matches('=');
            if let Some(last) = last {
                return CellFormula::Array { last, text };
            }
            match self.shared.get(address) {
                Some(&SharedCell::Master { index, first, last }) => CellFormula::SharedMaster {
                    index,
                    first,
                    last,
                    text,
                },
                Some(&SharedCell::Follower { index }) => CellFormula::SharedFollower { index },
                None => CellFormula::Ordinary(text),
            }
        });
        let cache = CellCache::project(cell.value, formula.is_some())?;
        Ok(CellEncoding {
            address,
            style_id,
            dynamic_metadata,
            formula,
            cache,
        })
    }
}
