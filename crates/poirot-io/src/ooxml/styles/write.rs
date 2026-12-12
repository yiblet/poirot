//! Canonical style identities and SpreadsheetML stylesheet authoring.
use super::codec::{Token, valid};
use crate::IoError;
use crate::data::SheetSource;
use crate::ooxml::xml::write_event;
use crate::{
    Alignment, Borders, CellStyle, ColorSource, DifferentialFill, FontStyle, PatternFill,
    PatternType, StyleColor, StyleContext, TextRotation, VisualStyle,
};
use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, Event},
};
use std::{collections::HashMap, io::Write, num::NonZeroUsize, sync::Arc};

/// Cheap lookup key for styles that share the same immutable visual payload.
type StyleIdentity<'a> = (Option<&'a str>, Option<*const VisualStyle>);

fn identity(style: &CellStyle) -> StyleIdentity<'_> {
    (
        style.number_format.as_deref(),
        style.visual.as_ref().map(Arc::as_ptr),
    )
}

/// Interned source cell styles used to assign worksheet XF IDs and emit the canonical stylesheet.
/// Entry zero is reserved for the workbook default, and source styles remain borrowed
/// through serialization.
pub(crate) struct StyleExport<'a> {
    styles: Vec<&'a CellStyle>,
    ids: HashMap<&'a CellStyle, usize>,
    identities: HashMap<StyleIdentity<'a>, usize>,
    differentials: Vec<&'a DifferentialFill>,
    differential_ids: HashMap<&'a DifferentialFill, usize>,
}
impl<'a> StyleExport<'a> {
    /// Reserve cell-XF zero for the workbook default, including unstored cells.
    pub(crate) fn new(context: &'a StyleContext) -> Result<Self, IoError> {
        let mut out = Self {
            styles: vec![],
            ids: HashMap::new(),
            identities: HashMap::new(),
            differentials: Vec::new(),
            differential_ids: HashMap::new(),
        };
        out.register(context.default_style())?;
        Ok(out)
    }
    /// Register worksheet styles in source order before serialization.
    pub(crate) fn register_sheet(&mut self, sheet: &'a impl SheetSource) -> Result<(), IoError> {
        if let Some(layout) = sheet.layout() {
            for style in layout.row_styles.values() {
                self.register(style)?;
            }
            for span in &layout.column_styles {
                self.register(&span.style)?;
            }
        }
        for (_, cell) in sheet.cells() {
            if let Some(style) = cell.style {
                self.register(style)?;
            }
        }
        if let Some(rules) = sheet.rules() {
            for fill in rules
                .conditional_formats
                .iter()
                .flat_map(|format| &format.rules)
                .filter_map(|rule| rule.fill.as_ref())
            {
                if self.differential_ids.contains_key(fill) {
                    continue;
                }
                self.differentials.try_reserve(1).map_err(|source| {
                    IoError::Allocation(crate::AllocationError::ExportStyles(source))
                })?;
                self.differential_ids.try_reserve(1).map_err(|source| {
                    IoError::Allocation(crate::AllocationError::ExportStyles(source))
                })?;
                // SAFETY: The successful reservations cover one entry in each collection.
                self.differential_ids.insert(fill, self.differentials.len());
                // SAFETY: The successful reservation covers this additional entry.
                self.differentials.push(fill);
            }
        }
        Ok(())
    }

    /// Resolve a registered differential fill's stylesheet index.
    pub(crate) fn differential_id(&self, fill: &DifferentialFill) -> Result<usize, IoError> {
        self.differential_ids
            .get(fill)
            .copied()
            .ok_or(IoError::Read(
                crate::WorkbookReadError::UnregisteredExportStyle,
            ))
    }

    /// Intern one source style, retaining the first ID for equivalent styles.
    fn register(&mut self, style: &'a CellStyle) -> Result<(), IoError> {
        let identity = identity(style);
        if self.identities.contains_key(&identity) || self.ids.contains_key(style) {
            return Ok(());
        }
        self.styles
            .try_reserve(1)
            .map_err(|source| IoError::Allocation(crate::AllocationError::ExportStyles(source)))?;
        self.ids
            .try_reserve(1)
            .map_err(|source| IoError::Allocation(crate::AllocationError::ExportStyles(source)))?;
        self.identities
            .try_reserve(1)
            .map_err(|source| IoError::Allocation(crate::AllocationError::ExportStyles(source)))?;
        self.ids.insert(style, self.styles.len());
        self.identities.insert(identity, self.styles.len());
        self.styles.push(style);
        Ok(())
    }
    /// Resolve a cell's registered XF attribute, omitting the workbook default.
    pub(crate) fn cell_id(
        &self,
        style: Option<&CellStyle>,
    ) -> Result<Option<NonZeroUsize>, IoError> {
        let Some(style) = style else {
            return Ok(None);
        };
        let key = identity(style);
        if self
            .styles
            .first()
            .is_some_and(|default| identity(default) == key)
        {
            return Ok(None);
        }
        self.identities
            .get(&key)
            .or_else(|| self.ids.get(style))
            .map(|&id| NonZeroUsize::new(id))
            .ok_or(IoError::Read(
                crate::WorkbookReadError::UnregisteredExportStyle,
            ))
    }
    /// Resolve any registered style, retaining XF zero when explicitly selected.
    pub(crate) fn explicit_id(&self, style: &CellStyle) -> Result<usize, IoError> {
        let key = identity(style);
        self.identities
            .get(&key)
            .or_else(|| self.ids.get(style))
            .copied()
            .ok_or(IoError::Read(
                crate::WorkbookReadError::UnregisteredExportStyle,
            ))
    }
    /// Serialize a canonical stylesheet to the output sink.
    pub(crate) fn execute<W: Write>(
        &self,
        output: W,
        context: &StyleContext,
    ) -> Result<W, IoError> {
        let mut w = Writer::new(output);
        start(
            &mut w,
            "styleSheet",
            &[(
                "xmlns",
                "http://schemas.openxmlformats.org/spreadsheetml/2006/main".into(),
            )],
        )?;
        let numbered = self
            .styles
            .iter()
            .filter(|s| s.number_format.is_some())
            .count();
        start(&mut w, "numFmts", &[("count", numbered.to_string())])?;
        for (i, s) in self.styles.iter().enumerate() {
            if let Some(code) = &s.number_format {
                empty(
                    &mut w,
                    "numFmt",
                    &[
                        ("numFmtId", format_id(i)?),
                        ("formatCode", code.to_string()),
                    ],
                )?;
            }
        }
        end(&mut w, "numFmts")?;
        start(&mut w, "fonts", &[("count", offset(self.styles.len(), 1)?)])?;
        font(&mut w, &FontStyle::default())?;
        for s in &self.styles {
            font(
                &mut w,
                &s.visual
                    .as_deref()
                    .and_then(|v| v.font.as_ref())
                    .cloned()
                    .unwrap_or_default(),
            )?;
        }
        end(&mut w, "fonts")?;
        start(&mut w, "fills", &[("count", offset(self.styles.len(), 2)?)])?;
        fill(&mut w, None)?;
        fill(
            &mut w,
            Some(&PatternFill {
                pattern: PatternType::Gray125,
                foreground: None,
                background: None,
            }),
        )?;
        for s in &self.styles {
            fill(&mut w, s.visual.as_deref().and_then(|v| v.fill.as_ref()))?;
        }
        end(&mut w, "fills")?;
        start(
            &mut w,
            "borders",
            &[("count", offset(self.styles.len(), 1)?)],
        )?;
        borders(&mut w, None)?;
        for s in &self.styles {
            borders(&mut w, s.visual.as_deref().and_then(|v| v.borders.as_ref()))?;
        }
        end(&mut w, "borders")?;
        start(&mut w, "cellStyleXfs", &[("count", "1".into())])?;
        empty(
            &mut w,
            "xf",
            &[
                ("numFmtId", "0".into()),
                ("fontId", "0".into()),
                ("fillId", "0".into()),
                ("borderId", "0".into()),
            ],
        )?;
        end(&mut w, "cellStyleXfs")?;
        start(
            &mut w,
            "cellXfs",
            &[("count", self.styles.len().to_string())],
        )?;
        for (i, s) in self.styles.iter().enumerate() {
            let visual = s.visual.as_deref();
            start(
                &mut w,
                "xf",
                &[
                    (
                        "numFmtId",
                        if s.number_format.is_some() {
                            format_id(i)?
                        } else {
                            "0".into()
                        },
                    ),
                    (
                        "fontId",
                        if visual.and_then(|v| v.font.as_ref()).is_some() {
                            offset(i, 1)?
                        } else {
                            "0".into()
                        },
                    ),
                    (
                        "fillId",
                        if visual.and_then(|v| v.fill.as_ref()).is_some() {
                            offset(i, 2)?
                        } else {
                            "0".into()
                        },
                    ),
                    (
                        "borderId",
                        if visual.and_then(|v| v.borders.as_ref()).is_some() {
                            offset(i, 1)?
                        } else {
                            "0".into()
                        },
                    ),
                    ("xfId", "0".into()),
                    ("applyFont", "1".into()),
                    ("applyFill", "1".into()),
                    ("applyBorder", "1".into()),
                    ("applyNumberFormat", "1".into()),
                    ("applyAlignment", "1".into()),
                ],
            )?;
            if let Some(a) = visual.and_then(|v| v.alignment.as_ref()) {
                alignment(&mut w, a)?;
            }
            end(&mut w, "xf")?;
        }
        end(&mut w, "cellXfs")?;
        start(&mut w, "cellStyles", &[("count", "1".into())])?;
        empty(
            &mut w,
            "cellStyle",
            &[
                ("name", "Normal".into()),
                ("xfId", "0".into()),
                ("builtinId", "0".into()),
            ],
        )?;
        end(&mut w, "cellStyles")?;
        if !self.differentials.is_empty() {
            start(
                &mut w,
                "dxfs",
                &[("count", self.differentials.len().to_string())],
            )?;
            for fill in &self.differentials {
                start(&mut w, "dxf", &[])?;
                differential_fill(&mut w, fill)?;
                end(&mut w, "dxf")?;
            }
            end(&mut w, "dxfs")?;
        }
        if !context.indexed_palette().is_empty() {
            start(&mut w, "colors", &[])?;
            start(&mut w, "indexedColors", &[])?;
            for c in context.indexed_palette() {
                empty(&mut w, "rgbColor", &[("rgb", hex(*c))])?;
            }
            end(&mut w, "indexedColors")?;
            end(&mut w, "colors")?;
        }
        end(&mut w, "styleSheet")?;
        Ok(w.into_inner())
    }
}
/// Add a component offset within OOXML's unsigned 32-bit index domain.
fn offset(index: usize, extra: u32) -> Result<String, IoError> {
    u32::try_from(index)
        .map_err(|_| IoError::Limit(crate::ExportLimitError::StyleIndexOverflow))?
        .checked_add(extra)
        .map(|n| n.to_string())
        .ok_or(IoError::Limit(crate::ExportLimitError::StyleIndexOverflow))
}
/// Generate checked custom number-format IDs outside the built-in range.
fn format_id(i: usize) -> Result<String, IoError> {
    u32::try_from(i)
        .map_err(|_| IoError::Limit(crate::ExportLimitError::NumberFormatIdOverflow))?
        .checked_add(164)
        .map(|i| i.to_string())
        .ok_or(IoError::Limit(
            crate::ExportLimitError::NumberFormatIdOverflow,
        ))
}
/// Write a style tag with escaped and checked attribute values.
fn tag<W: Write>(
    w: &mut Writer<W>,
    name: &str,
    attrs: &[(&str, String)],
    is_empty: bool,
) -> Result<(), IoError> {
    let mut e = BytesStart::new(name);
    for (key, value) in attrs {
        valid(value)?;
        e.push_attribute((*key, value.as_str()));
    }
    write_event(
        w,
        if is_empty {
            Event::Empty(e)
        } else {
            Event::Start(e)
        },
    )
}
/// Open an element with safe attributes.
fn start<W: Write>(w: &mut Writer<W>, name: &str, attrs: &[(&str, String)]) -> Result<(), IoError> {
    tag(w, name, attrs, false)
}
/// Write an empty element with safe attributes.
fn empty<W: Write>(w: &mut Writer<W>, name: &str, attrs: &[(&str, String)]) -> Result<(), IoError> {
    tag(w, name, attrs, true)
}
/// Close a known element.
fn end<W: Write>(w: &mut Writer<W>, name: &str) -> Result<(), IoError> {
    write_event(w, Event::End(BytesEnd::new(name)))
}
/// Write a scalar font child.
fn val<W: Write>(w: &mut Writer<W>, name: &str, value: impl ToString) -> Result<(), IoError> {
    empty(w, name, &[("val", value.to_string())])
}
/// Format bytes without losing the alpha channel.
fn hex([a, r, g, b]: [u8; 4]) -> String {
    format!("{a:02X}{r:02X}{g:02X}{b:02X}")
}
/// Preserve exact color source identity and tint.
fn color<W: Write>(w: &mut Writer<W>, name: &str, c: StyleColor) -> Result<(), IoError> {
    let mut attrs = vec![match c.source {
        ColorSource::Argb(v) => ("rgb", hex(v)),
        ColorSource::Theme(v) => ("theme", v.token().into()),
        ColorSource::Indexed(v) => ("indexed", v.get().to_string()),
        ColorSource::Automatic => ("auto", "1".into()),
    }];
    if let Some(t) = c.tint {
        attrs.push(("tint", t.get().to_string()));
    }
    empty(w, name, &attrs)
}
/// Serialize one complete direct font record.
fn font<W: Write>(w: &mut Writer<W>, f: &FontStyle) -> Result<(), IoError> {
    start(w, "font", &[])?;
    if let Some(v) = &f.name {
        val(w, "name", v)?;
    }
    if let Some(v) = f.size {
        val(w, "sz", v.get())?;
    }
    for (name, on) in [("b", f.bold), ("i", f.italic), ("strike", f.strike)] {
        if on {
            empty(w, name, &[])?;
        }
    }
    if let Some(v) = f.underline {
        val(w, "u", v.token())?;
    }
    if let Some(v) = f.color {
        color(w, "color", v)?;
    }
    if let Some(v) = f.scheme {
        val(w, "scheme", v.token())?;
    }
    if let Some(v) = f.family {
        val(w, "family", v.token())?;
    }
    if let Some(v) = f.charset {
        val(w, "charset", v)?;
    }
    end(w, "font")
}
/// Serialize the ordinary pattern fill subset.
fn fill<W: Write>(w: &mut Writer<W>, f: Option<&PatternFill>) -> Result<(), IoError> {
    start(w, "fill", &[])?;
    start(
        w,
        "patternFill",
        &[(
            "patternType",
            f.map_or("none", |f| f.pattern.token()).into(),
        )],
    )?;
    if let Some(f) = f {
        if let Some(v) = f.foreground {
            color(w, "fgColor", v)?;
        }
        if let Some(v) = f.background {
            color(w, "bgColor", v)?;
        }
    }
    end(w, "patternFill")?;
    end(w, "fill")
}

/// Write only the explicitly present conditional-format fill properties.
fn differential_fill<W: Write>(w: &mut Writer<W>, fill: &DifferentialFill) -> Result<(), IoError> {
    start(w, "fill", &[])?;
    let attrs = fill
        .pattern
        .map(|pattern| vec![("patternType", pattern.token().into())])
        .unwrap_or_default();
    start(w, "patternFill", &attrs)?;
    if let Some(value) = fill.foreground {
        color(w, "fgColor", value)?;
    }
    if let Some(value) = fill.background {
        color(w, "bgColor", value)?;
    }
    end(w, "patternFill")?;
    end(w, "fill")
}
/// Serialize independent edge records with independently identified colors.
fn borders<W: Write>(w: &mut Writer<W>, b: Option<&Borders>) -> Result<(), IoError> {
    start(w, "border", &[])?;
    if let Some(b) = b {
        for (name, side) in [
            ("left", &b.left),
            ("right", &b.right),
            ("top", &b.top),
            ("bottom", &b.bottom),
        ] {
            if let Some(s) = side {
                let attrs = s
                    .line
                    .map(|v| vec![("style", v.token().into())])
                    .unwrap_or_default();
                start(w, name, &attrs)?;
                if let Some(v) = s.color {
                    color(w, "color", v)?;
                }
                end(w, name)?;
            }
        }
    }
    end(w, "border")
}
/// Serialize common text layout with the OOXML rotation encoding.
fn alignment<W: Write>(w: &mut Writer<W>, a: &Alignment) -> Result<(), IoError> {
    let mut attrs = vec![
        ("wrapText", u8::from(a.wrap_text).to_string()),
        ("shrinkToFit", u8::from(a.shrink_to_fit).to_string()),
        ("indent", a.indent.to_string()),
    ];
    if let Some(v) = a.horizontal {
        attrs.push(("horizontal", v.token().into()));
    }
    if let Some(v) = a.vertical {
        attrs.push(("vertical", v.token().into()));
    }
    if let Some(v) = a.reading_order {
        attrs.push(("readingOrder", v.token().into()));
    }
    if let Some(v) = a.rotation {
        attrs.push((
            "textRotation",
            match v {
                TextRotation::Stacked => 255,
                TextRotation::Degrees(v) => {
                    if v.get() < 0 {
                        90 - v.get()
                    } else {
                        v.get()
                    }
                }
            }
            .to_string(),
        ));
    }
    empty(w, "alignment", &attrs)
}

#[cfg(test)]
mod tests {
    use super::{Arc, CellStyle, StyleContext, StyleExport, VisualStyle};

    #[test]
    fn style_ids_preserve_number_formats_and_deduplicate_distinct_allocations() {
        let visual = Arc::new(VisualStyle::default());
        let integer = CellStyle {
            number_format: Some("0".into()),
            visual: Some(Arc::clone(&visual)),
        };
        let decimal = CellStyle {
            number_format: Some("0.00".into()),
            visual: Some(visual),
        };
        let equal_decimal = CellStyle {
            visual: Some(Arc::new(VisualStyle::default())),
            ..decimal.clone()
        };
        let context = StyleContext::default();
        let mut styles = StyleExport::new(&context).unwrap();
        for style in [&integer, &decimal, &equal_decimal] {
            styles.register(style).unwrap();
        }
        assert_ne!(
            styles.cell_id(Some(&integer)).unwrap(),
            styles.cell_id(Some(&decimal)).unwrap()
        );
        assert_eq!(
            styles.cell_id(Some(&equal_decimal)).unwrap(),
            styles.cell_id(Some(&decimal)).unwrap()
        );
        assert_eq!(styles.cell_id(Some(&CellStyle::default())).unwrap(), None);
        assert_eq!(styles.cell_id(None).unwrap(), None);
        assert_eq!(styles.styles.len(), 3);
    }
}
