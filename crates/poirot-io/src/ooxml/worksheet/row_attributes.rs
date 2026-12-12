//! Read worksheet row geometry and presentation together.

use crate::ooxml::xml::{attr, xml};
use crate::{CellAddress, IoError, RowHeight, WorkbookReadError, XmlCodecError};
use quick_xml::{XmlVersion, events::BytesStart};

/// Checked row metadata used by the worksheet importer.
pub(super) struct RowAttributes {
    pub(super) number: u32,
    pub(super) height: Option<RowHeight>,
    pub(super) style: Option<usize>,
    pub(super) hidden: bool,
}

impl RowAttributes {
    /// Read geometry and visibility together, retaining error order for invalid metadata.
    pub(super) fn read(event: &BytesStart<'_>, next_row: u32) -> Result<Self, IoError> {
        if let Some(row) = Self::scan(event, next_row) {
            return Ok(row);
        }
        let number = match attr(event, "r")? {
            Some(one_based) => one_based
                .parse::<u32>()
                .map_err(xml)?
                .checked_sub(1)
                .ok_or(IoError::Read(WorkbookReadError::ZeroRowIndex))?,
            None => next_row,
        };
        CellAddress::new(number, 0)?;
        let style = if matches!(attr(event, "customFormat")?.as_deref(), Some("1" | "true")) {
            attr(event, "s")?
                .map(|value| value.parse().map_err(xml))
                .transpose()?
        } else {
            None
        };
        let height = match attr(event, "ht")? {
            Some(value) => Some(RowHeight::new(
                value.parse().map_err(XmlCodecError::Number).map_err(xml)?,
            )?),
            None => None,
        };
        let hidden = matches!(attr(event, "hidden")?.as_deref(), Some("1" | "true"));
        Ok(Self {
            number,
            height,
            style,
            hidden,
        })
    }

    /// Read each relevant first occurrence. Malformed metadata uses the ordered caller path.
    fn scan(event: &BytesStart<'_>, next_row: u32) -> Option<Self> {
        let mut number = None;
        let mut style = None;
        let mut custom_format = None;
        let mut hidden = None;
        let mut height = None;
        for item in event.attributes().with_checks(false) {
            let attribute = item.ok()?;
            match attribute.key.as_ref() {
                "r" if number.is_none() => {
                    let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
                    number = Some(value.parse::<u32>().ok()?.checked_sub(1)?);
                }
                "s" if style.is_none() => {
                    style = Some(
                        attribute
                            .normalized_value(XmlVersion::Implicit1_0)
                            .ok()?
                            .parse::<usize>()
                            .ok()?,
                    );
                }
                "customFormat" if custom_format.is_none() => {
                    let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
                    custom_format = Some(matches!(value.as_ref(), "1" | "true"));
                }
                "ht" if height.is_none() => {
                    let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
                    height = Some(RowHeight::new(value.parse().ok()?).ok()?);
                }
                "hidden" if hidden.is_none() => {
                    let value = attribute.normalized_value(XmlVersion::Implicit1_0).ok()?;
                    hidden = Some(matches!(value.as_ref(), "1" | "true"));
                }
                _ => continue,
            }
            if number.is_some()
                && style.is_some()
                && custom_format.is_some()
                && hidden.is_some()
                && height.is_some()
            {
                break;
            }
        }
        Some(Self {
            number: CellAddress::new(number.unwrap_or(next_row), 0).ok()?.row,
            height,
            style: style.filter(|_| custom_format == Some(true)),
            hidden: hidden.unwrap_or(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::RowAttributes;
    use quick_xml::events::BytesStart;

    #[test]
    fn first_values_and_entities_drive_row_metadata() {
        let row = BytesStart::from_content(
            r#"row ht="12.5" hidden="tru&#101;" s="2" customFormat="1" r="7" r="8""#,
            3,
        );
        let attributes = RowAttributes::scan(&row, 2).unwrap();
        assert_eq!(attributes.number, 6);
        assert_eq!(attributes.height.unwrap().points(), 12.5);
        assert_eq!(attributes.style, Some(2));
        assert!(attributes.hidden);

        let row = BytesStart::from_content(r#"row hidden="0" hidden="1""#, 3);
        let attributes = RowAttributes::scan(&row, 2).unwrap();
        assert_eq!(attributes.number, 2);
        assert_eq!(attributes.style, None);
        assert!(!attributes.hidden);

        let row = BytesStart::from_content(r#"row hidden="&#0;" r="0""#, 3);
        assert!(RowAttributes::scan(&row, 2).is_none());
    }
}
