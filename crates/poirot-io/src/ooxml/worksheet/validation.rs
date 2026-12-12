//! Decode and write supported worksheet input validation rules.
use crate::ooxml::xml::{MAIN_NS, attr, ns_text, write_event, xml};
use crate::{
    CellAddress, DataValidation, IoError, ModelError, ValidationErrorStyle, ValidationKind,
    ValidationOperator, WorksheetRange,
};
use quick_xml::{
    NsReader, Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
    name::ResolveResult,
};
use std::io::Write;

fn invalid() -> IoError {
    ModelError::InvalidWorksheetRule.into()
}

pub(super) fn flag(element: &BytesStart<'_>, name: &str) -> Result<Option<bool>, IoError> {
    match attr(element, name)?.as_deref() {
        None => Ok(None),
        Some("1" | "true") => Ok(Some(true)),
        Some("0" | "false") => Ok(Some(false)),
        _ => Err(invalid()),
    }
}

pub(super) fn unknown(element: &BytesStart<'_>, allowed: &[&str]) -> Result<bool, IoError> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(xml)?;
        let name = attribute.key.as_ref();
        if name != "xmlns" && !name.starts_with("xmlns:") && !allowed.contains(&name) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn text_attr(element: &BytesStart<'_>, name: &str) -> Result<Option<String>, IoError> {
    attr(element, name)?
        .map(|value| crate::spreadsheet_string::decode_attribute(value, |_| invalid()))
        .transpose()
}

/// Visit known-namespace children and flag foreign extensions that cannot round-trip.
pub(super) fn children<'a>(
    reader: &mut NsReader<&'a [u8]>,
    foreign: &mut bool,
    mut visit: impl FnMut(&mut NsReader<&'a [u8]>, BytesStart<'a>) -> Result<(), IoError>,
) -> Result<(), IoError> {
    loop {
        match reader.read_resolved_event().map_err(xml)? {
            (ResolveResult::Bound(ns), Event::Start(event)) if ns.as_ref() == MAIN_NS => {
                visit(reader, event)?
            }
            (_, Event::Start(event)) => {
                *foreign = true;
                reader.read_to_end(event.name()).map_err(xml)?;
            }
            (_, Event::End(_)) => return Ok(()),
            (_, Event::Eof) => return Err(invalid()),
            _ => {}
        }
    }
}

/// Decode ordered inclusive worksheet rectangles from an OOXML sqref.
pub(super) fn ranges(value: &str) -> Result<Vec<WorksheetRange>, IoError> {
    let mut ranges = Vec::new();
    for range in value.split_whitespace() {
        let (first, last) = range.split_once(':').unwrap_or((range, range));
        ranges.try_reserve(1).map_err(|source| {
            IoError::Allocation(crate::AllocationError::WorksheetRules(source))
        })?;
        // SAFETY: The successful reservation covers this range.
        ranges.push(WorksheetRange {
            first: first.parse::<CellAddress>()?,
            last: last.parse::<CellAddress>()?,
        });
    }
    if ranges.is_empty() {
        return Err(invalid());
    }
    Ok(ranges)
}

/// Format worksheet rectangles for an OOXML sqref attribute.
pub(super) fn range_text(ranges: &[WorksheetRange]) -> String {
    ranges
        .iter()
        .map(|range| {
            if range.first == range.last {
                range.first.to_string()
            } else {
                format!("{}:{}", range.first, range.last)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Read supported rules, marking any omitted features for diagnostics.
pub(super) fn read(
    reader: &mut NsReader<&[u8]>,
    root: &BytesStart<'_>,
    omitted: &mut bool,
) -> Result<Vec<DataValidation>, IoError> {
    let mut output = Vec::new();
    let mut count = 0usize;
    let unsupported_root = unknown(root, &["count"])?;
    *omitted |= unsupported_root;
    let mut foreign_root = false;
    children(reader, &mut foreign_root, |reader, element| {
        if element.local_name().as_ref() != "dataValidation" {
            *omitted = true;
            reader.read_to_end(element.name()).map_err(xml)?;
            return Ok(());
        }
        count = count.checked_add(1).ok_or_else(invalid)?;
        let mut lost = unknown(
            &element,
            &[
                "sqref",
                "type",
                "operator",
                "errorStyle",
                "allowBlank",
                "showDropDown",
                "showInputMessage",
                "showErrorMessage",
                "promptTitle",
                "prompt",
                "errorTitle",
                "error",
            ],
        )?;
        let kind = match attr(&element, "type")?.as_deref() {
            None => None,
            Some("none") => Some(ValidationKind::None),
            Some("whole") => Some(ValidationKind::Whole),
            Some("decimal") => Some(ValidationKind::Decimal),
            Some("list") => Some(ValidationKind::List),
            Some("date") => Some(ValidationKind::Date),
            Some("time") => Some(ValidationKind::Time),
            Some("textLength") => Some(ValidationKind::TextLength),
            Some("custom") => Some(ValidationKind::Custom),
            _ => {
                lost = true;
                None
            }
        };
        let operator = match attr(&element, "operator")?.as_deref() {
            None => None,
            Some("between") => Some(ValidationOperator::Between),
            Some("notBetween") => Some(ValidationOperator::NotBetween),
            Some("equal") => Some(ValidationOperator::Equal),
            Some("notEqual") => Some(ValidationOperator::NotEqual),
            Some("lessThan") => Some(ValidationOperator::LessThan),
            Some("lessThanOrEqual") => Some(ValidationOperator::LessThanOrEqual),
            Some("greaterThan") => Some(ValidationOperator::GreaterThan),
            Some("greaterThanOrEqual") => Some(ValidationOperator::GreaterThanOrEqual),
            _ => {
                lost = true;
                None
            }
        };
        let error_style = match attr(&element, "errorStyle")?.as_deref() {
            None => None,
            Some("stop") => Some(ValidationErrorStyle::Stop),
            Some("warning") => Some(ValidationErrorStyle::Warning),
            Some("information") => Some(ValidationErrorStyle::Information),
            _ => {
                lost = true;
                None
            }
        };
        let ranges = ranges(&attr(&element, "sqref")?.ok_or_else(invalid)?)?;
        let mut rule = DataValidation {
            ranges,
            kind,
            operator,
            error_style,
            allow_blank: flag(&element, "allowBlank")?,
            show_drop_down: flag(&element, "showDropDown")?,
            show_input_message: flag(&element, "showInputMessage")?,
            show_error_message: flag(&element, "showErrorMessage")?,
            prompt_title: text_attr(&element, "promptTitle")?,
            prompt: text_attr(&element, "prompt")?,
            error_title: text_attr(&element, "errorTitle")?,
            error: text_attr(&element, "error")?,
            formula1: None,
            formula2: None,
        };
        let mut foreign_rule = false;
        children(reader, &mut foreign_rule, |reader, child| {
            let slot = match child.local_name().as_ref() {
                "formula1" => Some(&mut rule.formula1),
                "formula2" => Some(&mut rule.formula2),
                _ => None,
            };
            if let Some(slot) = slot {
                if slot.is_some() {
                    return Err(invalid());
                }
                lost |= unknown(&child, &[])?;
                *slot = Some(ns_text(reader, child.name())?);
            } else {
                lost = true;
                reader.read_to_end(child.name()).map_err(xml)?;
            }
            Ok(())
        })?;
        lost |= foreign_rule;
        rule.validate()?;
        if lost {
            *omitted = true;
        } else {
            output.try_reserve(1).map_err(|source| {
                IoError::Allocation(crate::AllocationError::WorksheetRules(source))
            })?;
            // SAFETY: The successful reservation covers this validation rule.
            output.push(rule);
        }
        Ok(())
    })?;
    *omitted |= foreign_root;
    if attr(root, "count")?
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| invalid())?
        .is_some_and(|expected| expected != count)
    {
        return Err(invalid());
    }
    if unsupported_root || foreign_root {
        output.clear();
    }
    Ok(output)
}

/// Write supported validation records with XML-escaped text and attributes.
pub(super) fn write(
    writer: &mut Writer<impl Write>,
    rules: &[DataValidation],
) -> Result<(), IoError> {
    if rules.is_empty() {
        return Ok(());
    }
    let count = rules.len().to_string();
    let mut root = BytesStart::new("dataValidations");
    root.push_attribute(("count", count.as_str()));
    write_event(writer, Event::Start(root))?;
    for rule in rules {
        rule.validate()?;
        let mut node = BytesStart::new("dataValidation");
        let ranges = range_text(&rule.ranges);
        node.push_attribute(("sqref", ranges.as_str()));
        if let Some(kind) = rule.kind {
            node.push_attribute((
                "type",
                match kind {
                    ValidationKind::None => "none",
                    ValidationKind::Whole => "whole",
                    ValidationKind::Decimal => "decimal",
                    ValidationKind::List => "list",
                    ValidationKind::Date => "date",
                    ValidationKind::Time => "time",
                    ValidationKind::TextLength => "textLength",
                    ValidationKind::Custom => "custom",
                },
            ));
        }
        if let Some(op) = rule.operator {
            node.push_attribute((
                "operator",
                match op {
                    ValidationOperator::Between => "between",
                    ValidationOperator::NotBetween => "notBetween",
                    ValidationOperator::Equal => "equal",
                    ValidationOperator::NotEqual => "notEqual",
                    ValidationOperator::LessThan => "lessThan",
                    ValidationOperator::LessThanOrEqual => "lessThanOrEqual",
                    ValidationOperator::GreaterThan => "greaterThan",
                    ValidationOperator::GreaterThanOrEqual => "greaterThanOrEqual",
                },
            ));
        }
        if let Some(style) = rule.error_style {
            node.push_attribute((
                "errorStyle",
                match style {
                    ValidationErrorStyle::Stop => "stop",
                    ValidationErrorStyle::Warning => "warning",
                    ValidationErrorStyle::Information => "information",
                },
            ));
        }
        for (name, value) in [
            ("allowBlank", rule.allow_blank),
            ("showDropDown", rule.show_drop_down),
            ("showInputMessage", rule.show_input_message),
            ("showErrorMessage", rule.show_error_message),
        ] {
            if let Some(value) = value {
                node.push_attribute((name, if value { "1" } else { "0" }));
            }
        }
        for (name, value) in [
            ("promptTitle", &rule.prompt_title),
            ("prompt", &rule.prompt),
            ("errorTitle", &rule.error_title),
            ("error", &rule.error),
        ] {
            if let Some(value) = value {
                node.push_attribute((name, crate::spreadsheet_string::encode_attribute(value)));
            }
        }
        write_event(writer, Event::Start(node))?;
        for (name, formula) in [("formula1", &rule.formula1), ("formula2", &rule.formula2)] {
            if let Some(formula) = formula {
                write_event(writer, Event::Start(BytesStart::new(name)))?;
                let formula = crate::ooxml::formula::stored_formula(formula)?;
                write_event(writer, Event::Text(BytesText::new(&formula)))?;
                write_event(writer, Event::End(BytesEnd::new(name)))?;
            }
        }
        write_event(writer, Event::End(BytesEnd::new("dataValidation")))?;
    }
    write_event(writer, Event::End(BytesEnd::new("dataValidations")))
}
