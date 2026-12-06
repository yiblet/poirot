//! Shared serialization of worksheet, defined-name and table formula text.
//! Depends on: formula syntax, identifier comparison and I/O diagnostics.

mod encode;
mod function_names;
mod storage_syntax;
mod stored_locals;

pub(crate) use encode::stored_formula;
