/// Failure in an XML, ZIP, or UTF-8 codec used by package execution.
#[derive(Debug, thiserror::Error)]
pub enum XmlCodecError {
    /// XML parser rejected input.
    #[error("XML parser failed")]
    Parse(#[from] quick_xml::Error),
    /// XML attribute parser rejected input.
    #[error("XML attribute parser failed")]
    Attribute(#[from] quick_xml::events::attributes::AttrError),
    /// XML entity decoder rejected input.
    #[error("XML entity decoder failed")]
    Escape(#[from] quick_xml::escape::EscapeError),
    /// ZIP reader or writer rejected the package.
    #[error("ZIP codec failed")]
    Zip(#[from] zip::result::ZipError),
    /// XML writer failed.
    #[error("XML writer IO failed")]
    Write(#[from] std::io::Error),
    /// XML attribute contains malformed character references.
    #[error("XML attribute normalization failed")]
    Normalize(#[from] quick_xml::encoding::EncodingError),
    /// SpreadsheetML element has no closing tag.
    #[error("truncated SpreadsheetML element")]
    TruncatedSpreadsheetElement,
    /// Content following the workbook root violates XML's document structure.
    #[error("unexpected XML content after the workbook root")]
    UnexpectedWorkbookDocumentTail,
    /// Content following the worksheet root violates XML's document structure.
    #[error("unexpected XML content after the worksheet root")]
    UnexpectedWorksheetDocumentTail,
    /// A simple SpreadsheetML text element contains child markup.
    #[error("unexpected XML content inside SpreadsheetML text element {element}")]
    UnexpectedSpreadsheetTextContent {
        /// Qualified name of the text element.
        element: String,
    },
    /// An entity reference in SpreadsheetML text is not predefined by XML.
    #[error("unknown XML entity {name:?} in SpreadsheetML text")]
    UnknownSpreadsheetTextEntity {
        /// Referenced entity name without delimiters.
        name: String,
    },
    /// Numeric cell value cannot be decoded.
    #[error("invalid SpreadsheetML number")]
    Number(#[source] std::num::ParseFloatError),
    /// Integer-valued XML attribute cannot be decoded.
    #[error("invalid XML integer attribute")]
    Integer(#[from] std::num::ParseIntError),
}
