//! Diagnostic records for import fidelity.
use crate::NamedRange;
use crate::{ImportDiagnostic, ImportDiagnosticKind};

/// Report identifier spellings outside supported comparison fidelity.
pub(super) fn identifier_warnings<'a>(
    sheets: impl Iterator<Item = &'a str> + Clone,
    names: &[NamedRange],
    warnings: &mut Vec<ImportDiagnostic>,
) {
    use crate::identifiers::{IdentifierComparison, compare};
    for (index, sheet) in sheets.clone().enumerate() {
        for previous in sheets.clone().take(index) {
            if compare(previous, sheet) == IdentifierComparison::UnsupportedMapping {
                warnings.push(ImportDiagnostic { kind: ImportDiagnosticKind::IdentifierIdentity, detail: format!("unsupported identifier comparison: sheets {:?} and {:?}; raw spelling preserved", previous, sheet) });
            }
        }
    }
    for (index, name) in names.iter().enumerate() {
        for previous in names.iter().take(index) {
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
            "XLSX charts, macros, drawings, unsupported conditional formats and validations, links and opaque records are not preserved; ordinary cell styles retain the supported typed subset"
        }
        crate::FileFormat::Xls => {
            "XLS charts, macros, drawings, rich styles, validations, links, merge layout and opaque records are not preserved"
        }
        crate::FileFormat::Csv | crate::FileFormat::Tsv => return Vec::new(),
    };
    vec![ImportDiagnostic {
        kind: ImportDiagnosticKind::OmittedFeatures,
        detail: detail.into(),
    }]
}
