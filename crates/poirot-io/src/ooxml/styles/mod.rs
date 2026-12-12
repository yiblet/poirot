//! Checked direct cell-XF decoding and canonical style-table serialization.
//! Depends on: modeled styles and shared XML primitives.

mod codec;
mod component_ids;
mod imported_styles;
mod metadata_xml;
mod read;
mod write;

pub(crate) use imported_styles::ImportedStyles;
pub(crate) use read::{read_styles, validate_theme};
pub(crate) use write::StyleExport;
