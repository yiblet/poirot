//! Shared checked lexical mappings for ordinary SpreadsheetML style records.
use super::super::xml::attr;
use crate::IoError;
use crate::{
    BorderLine, ColorSource, FontFamily, FontScheme, HorizontalAlignment, IndexedColor,
    PatternType, ReadingOrder, StyleColor, ThemeColor, Tint, Underline, VerticalAlignment,
};
use quick_xml::events::BytesStart;

/// Exact OOXML token mapping for a supported named choice.
pub(super) trait Token: Sized {
    /// Decode an exact supported OOXML token.
    fn parse(value: &str) -> Result<Self, IoError>;
    /// Return the canonical OOXML spelling.
    fn token(&self) -> &'static str;
}
macro_rules! tokens {
    ($kind:ident { $($variant:ident => $name:literal),* $(,)? }) => {
        impl Token for $kind {
            fn parse(value: &str) -> Result<Self, IoError> {
                match value { $($name => Ok(Self::$variant),)* _ => Err(invalid(value)) }
            }
            fn token(&self) -> &'static str {
                match self { $(Self::$variant => $name,)* }
            }
        }
    };
}
tokens! { PatternType { None => "none", Solid => "solid", MediumGray => "mediumGray", DarkGray => "darkGray", LightGray => "lightGray", DarkHorizontal => "darkHorizontal", DarkVertical => "darkVertical", DarkDown => "darkDown", DarkUp => "darkUp", DarkGrid => "darkGrid", DarkTrellis => "darkTrellis", LightHorizontal => "lightHorizontal", LightVertical => "lightVertical", LightDown => "lightDown", LightUp => "lightUp", LightGrid => "lightGrid", LightTrellis => "lightTrellis", Gray125 => "gray125", Gray0625 => "gray0625" } }
tokens! { BorderLine { Hair => "hair", Thin => "thin", Medium => "medium", Thick => "thick", Dotted => "dotted", Dashed => "dashed", DashDot => "dashDot", DashDotDot => "dashDotDot", Double => "double", MediumDashed => "mediumDashed", MediumDashDot => "mediumDashDot", MediumDashDotDot => "mediumDashDotDot", SlantDashDot => "slantDashDot" } }
tokens! { HorizontalAlignment { General => "general", Left => "left", Center => "center", Right => "right", Fill => "fill", Justify => "justify", CenterContinuous => "centerContinuous", Distributed => "distributed" } }
tokens! { VerticalAlignment { Top => "top", Center => "center", Bottom => "bottom", Justify => "justify", Distributed => "distributed" } }
tokens! { FontScheme { None => "none", Major => "major", Minor => "minor" } }
tokens! { Underline { Single => "single", Double => "double" } }
tokens! { FontFamily { NotApplicable => "0", Roman => "1", Swiss => "2", Modern => "3", Script => "4", Decorative => "5" } }
tokens! { ReadingOrder { Context => "0", LeftToRight => "1", RightToLeft => "2" } }
tokens! { ThemeColor { Light1 => "0", Dark1 => "1", Light2 => "2", Dark2 => "3", Accent1 => "4", Accent2 => "5", Accent3 => "6", Accent4 => "7", Accent5 => "8", Accent6 => "9", Hyperlink => "10", FollowedHyperlink => "11" } }

/// Reject a malformed supported style value.
pub(super) fn invalid(value: impl Into<String>) -> IoError {
    IoError::Style(crate::StyleDecodeError::InvalidToken {
        input: value.into(),
    })
}
/// Parse a present XML boolean, retaining the element's specified default.
pub(super) fn boolean(e: &BytesStart<'_>, name: &str, default: bool) -> Result<bool, IoError> {
    parse_boolean(attr(e, name)?.as_deref(), default)
}

/// Check an optional normalized boolean with the element's specified default.
pub(super) fn parse_boolean(value: Option<&str>, default: bool) -> Result<bool, IoError> {
    match value {
        None => Ok(default),
        Some("1" | "true") => Ok(true),
        Some("0" | "false") => Ok(false),
        Some(v) => Err(invalid(v)),
    }
}
/// Parse an optional typed attribute without truncation.
pub(super) fn number<T: std::str::FromStr>(
    e: &BytesStart<'_>,
    name: &str,
) -> Result<Option<T>, IoError> {
    parse_number(attr(e, name)?.as_deref())
}

/// Check an optional normalized number without truncation.
pub(super) fn parse_number<T: std::str::FromStr>(
    value: Option<&str>,
) -> Result<Option<T>, IoError> {
    value
        .map(|text| text.parse().map_err(|_| invalid(text)))
        .transpose()
}
/// Parse an optional enumerated attribute.
pub(super) fn choice<T: Token>(e: &BytesStart<'_>, name: &str) -> Result<Option<T>, IoError> {
    attr(e, name)?.map(|v| T::parse(&v)).transpose()
}
/// Decode exact eight-digit ARGB bytes.
pub(super) fn argb(value: &str) -> Result<[u8; 4], IoError> {
    if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(value));
    }
    Ok(u32::from_str_radix(value, 16)
        .map_err(|_| invalid(value))?
        .to_be_bytes())
}
/// Decode one color identity, refusing ambiguous source attributes.
pub(super) fn color(e: &BytesStart<'_>) -> Result<StyleColor, IoError> {
    let mut sources = Vec::new();
    if let Some(v) = attr(e, "rgb")? {
        sources.push(ColorSource::Argb(argb(&v)?));
    }
    if let Some(v) = choice(e, "theme")? {
        sources.push(ColorSource::Theme(v));
    }
    if let Some(v) = number(e, "indexed")? {
        sources.push(ColorSource::Indexed(IndexedColor::new(v)?));
    }
    if attr(e, "auto")?.is_some() && boolean(e, "auto", false)? {
        sources.push(ColorSource::Automatic);
    }
    if sources.len() != 1 {
        return Err(IoError::Style(
            crate::StyleDecodeError::ColorRequiresOneSource,
        ));
    }
    Ok(StyleColor {
        source: sources
            .pop()
            .ok_or(IoError::Style(crate::StyleDecodeError::MissingColor))?,
        tint: number(e, "tint")?.map(Tint::new).transpose()?,
    })
}

/// Reject source strings that XML 1.0 cannot represent.
pub(super) fn valid(value: &str) -> Result<(), IoError> {
    if crate::xml_character::first_forbidden(value).is_some() {
        return Err(IoError::Unsupported(
            crate::WorkbookFeatureError::StyleStringContainsInvalidXmlCharacter,
        ));
    }
    Ok(())
}

/// Map a supported builtin number-format ID to its format spelling.
pub(super) fn builtin_number_format(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "m/d/yy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yy h:mm",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}
