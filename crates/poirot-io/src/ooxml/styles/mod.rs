//! Checked direct cell-XF decoding and canonical style-table serialization.
//! Depends on: modeled styles and shared XML primitives.

mod codec;
mod read;
mod write;

pub(crate) use read::{read_styles, validate_theme};
pub(crate) use write::StyleExport;
