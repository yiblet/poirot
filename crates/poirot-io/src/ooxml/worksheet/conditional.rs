//! Formula-based conditional formatting and differential-fill references.
use super::validation::{children, flag, range_text, ranges, unknown};
use crate::ooxml::styles::{ImportedStyles, StyleExport};
use crate::ooxml::xml::{attr, ns_text, write_event, xml};
use crate::{ConditionalFormat, ConditionalRule, IoError, ModelError};
use quick_xml::{
    NsReader, Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};
use std::io::Write;

fn invalid() -> IoError {
    ModelError::InvalidWorksheetRule.into()
}

/// Decode one range group, discarding it when any rule is unsupported.
pub(super) fn read(
    reader: &mut NsReader<&[u8]>,
    root: &BytesStart<'_>,
    styles: &ImportedStyles,
) -> Result<Option<ConditionalFormat>, IoError> {
    let mut lost = unknown(root, &["sqref"])?;
    let mut format = ConditionalFormat {
        ranges: ranges(&attr(root, "sqref")?.ok_or_else(invalid)?)?,
        rules: Vec::new(),
    };
    let mut foreign = false;
    children(reader, &mut foreign, |reader, element| {
        if element.local_name().as_ref() != "cfRule" {
            lost = true;
            reader.read_to_end(element.name()).map_err(xml)?;
            return Ok(());
        }
        let mut unsupported = unknown(&element, &["type", "priority", "stopIfTrue", "dxfId"])?;
        unsupported |= attr(&element, "type")?.as_deref() != Some("expression");
        let priority = attr(&element, "priority")?
            .ok_or_else(invalid)?
            .parse::<u32>()
            .map_err(|_| invalid())?;
        let stop_if_true = flag(&element, "stopIfTrue")?;
        let fill = match attr(&element, "dxfId")? {
            Some(index) => {
                let index = index.parse::<usize>().map_err(|_| invalid())?;
                let value = styles.differential(index).cloned();
                unsupported |= value.is_none();
                value
            }
            None => None,
        };
        let mut formula = None;
        let mut foreign_rule = false;
        children(reader, &mut foreign_rule, |reader, child| {
            if child.local_name().as_ref() != "formula" || formula.is_some() {
                unsupported = true;
                reader.read_to_end(child.name()).map_err(xml)?;
            } else {
                unsupported |= unknown(&child, &[])?;
                formula = Some(ns_text(reader, child.name())?);
            }
            Ok(())
        })?;
        unsupported |= foreign_rule;
        if let Some(formula) = formula.filter(|formula| !formula.is_empty()) {
            format.rules.try_reserve(1).map_err(|source| {
                IoError::Allocation(crate::AllocationError::WorksheetRules(source))
            })?;
            // SAFETY: The successful reservation covers this rule.
            format.rules.push(ConditionalRule {
                formula,
                priority,
                stop_if_true,
                fill,
            });
        } else {
            unsupported = true;
        }
        lost |= unsupported;
        Ok(())
    })?;
    if foreign || lost || format.rules.is_empty() {
        return Ok(None);
    }
    Ok(Some(format))
}

/// Emit expression rules using the stylesheet's differential-fill identities.
pub(super) fn write(
    writer: &mut Writer<impl Write>,
    formats: &[ConditionalFormat],
    styles: &StyleExport<'_>,
) -> Result<(), IoError> {
    for format in formats {
        let reference = range_text(&format.ranges);
        let mut root = BytesStart::new("conditionalFormatting");
        root.push_attribute(("sqref", reference.as_str()));
        write_event(writer, Event::Start(root))?;
        for rule in &format.rules {
            let priority = rule.priority.to_string();
            let dxf = rule
                .fill
                .as_ref()
                .map(|fill| styles.differential_id(fill).map(|id| id.to_string()))
                .transpose()?;
            let mut node = BytesStart::new("cfRule");
            node.push_attribute(("type", "expression"));
            node.push_attribute(("priority", priority.as_str()));
            if let Some(value) = rule.stop_if_true {
                node.push_attribute(("stopIfTrue", if value { "1" } else { "0" }));
            }
            if let Some(id) = &dxf {
                node.push_attribute(("dxfId", id.as_str()));
            }
            write_event(writer, Event::Start(node))?;
            write_event(writer, Event::Start(BytesStart::new("formula")))?;
            let formula = crate::ooxml::formula::stored_formula(&rule.formula)?;
            write_event(writer, Event::Text(BytesText::new(&formula)))?;
            write_event(writer, Event::End(BytesEnd::new("formula")))?;
            write_event(writer, Event::End(BytesEnd::new("cfRule")))?;
        }
        write_event(writer, Event::End(BytesEnd::new("conditionalFormatting")))?;
    }
    Ok(())
}
