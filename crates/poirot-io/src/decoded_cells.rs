//! Diagnostic records for import fidelity.
use crate::data::{SheetSource, WorkbookSource};
use crate::{ImportDiagnostic, ImportDiagnosticKind};

/// Report identifier spellings outside supported comparison fidelity.
pub(super) fn identifier_warnings(
    workbook: &impl WorkbookSource,
    warnings: &mut Vec<ImportDiagnostic>,
) {
    use crate::identifiers::{IdentifierComparison, compare};
    for (index, sheet) in workbook.sheets().iter().enumerate() {
        // SAFETY: index comes from enumerating the same unchanged collection, so its prefix is in bounds.
        for previous in &workbook.sheets()[..index] {
            if compare(previous.name(), sheet.name()) == IdentifierComparison::UnsupportedMapping {
                warnings.push(ImportDiagnostic { kind: ImportDiagnosticKind::IdentifierIdentity, detail: format!("unsupported identifier comparison: sheets {:?} and {:?}; raw spelling preserved", previous.name(), sheet.name()) });
            }
        }
    }
    for (index, name) in workbook.named_ranges().iter().enumerate() {
        // SAFETY: index comes from enumerating the same unchanged collection, so its prefix is in bounds.
        for previous in &workbook.named_ranges()[..index] {
            if previous.sheet_scope == name.sheet_scope {
                match compare(&previous.name, &name.name) {
                    IdentifierComparison::Different => {},
                    comparison => warnings.push(ImportDiagnostic { kind: ImportDiagnosticKind::IdentifierIdentity, detail: format!("imported defined-name identity {comparison:?}: {:?} and {:?}, scope {:?}; raw spelling preserved", previous.name, name.name, name.sheet_scope) }),
                }
            }
        }
    }
}
/// Collect source features whose decoding cannot preserve full fidelity.
pub(super) fn fidelity_warnings(format: crate::FileFormat) -> Vec<ImportDiagnostic> {
    let detail = match format {
        crate::FileFormat::Xlsx => {
            "XLSX charts, macros, drawings, conditional formats, validations, links, merge layout and opaque records are not preserved; ordinary cell styles retain the supported typed subset"
        }
        crate::FileFormat::Xls => {
            "XLS charts, macros, drawings, rich styles, validations, links, merge layout and opaque records are not preserved"
        }
    };
    vec![ImportDiagnostic {
        kind: ImportDiagnosticKind::OmittedFeatures,
        detail: detail.into(),
    }]
}
