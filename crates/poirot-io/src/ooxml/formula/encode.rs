//! Encode source formula text for any SpreadsheetML formula record.

use super::storage_syntax::StorageSyntax;
use super::stored_locals::StoredLocals;
use crate::IoError;
use poirot_parsing::formula::{FormulaPrinter, parse_formula};
use std::borrow::Cow;

/// Encode modern functions, lexical bindings and postfix spills for XLSX storage.
/// Format evidence: rust_xlsxwriter 0.101.0 Formula documentation, section
/// "The Spilled Range Operator #" and its future-function table:
/// <https://docs.rs/rust_xlsxwriter/0.101.0/rust_xlsxwriter/struct.Formula.html>
/// This is writer-author format documentation, not Microsoft normative proof.
/// No upstream implementation or tests were copied or adapted.
/// Unchanged formulas borrow the complete source.
pub(crate) fn stored_formula(source: &str) -> Result<Cow<'_, str>, IoError> {
    let unchanged = Cow::Borrowed(source);
    // Only calls and postfix spill references can require storage spelling.
    if !source.contains(['(', '#']) {
        return Ok(unchanged);
    }
    let Ok(mut expression) = parse_formula(source) else {
        // Existing export accepts formulas beyond Poirot's executable grammar.
        return Ok(unchanged);
    };
    let syntax = StorageSyntax::rewrite(&mut expression)?;
    let bindings_changed = syntax.has_lexical_forms && StoredLocals::rewrite(&mut expression)?;
    if !syntax.changed && !bindings_changed {
        return Ok(unchanged);
    }
    FormulaPrinter::print(&expression)
        .map(Cow::Owned)
        .map_err(IoError::Formula)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_formula_borrows_its_source_and_modern_calls_still_rewrite() {
        assert!(matches!(
            stored_formula("=A1*$B$2"),
            Ok(Cow::Borrowed("=A1*$B$2"))
        ));
        assert_eq!(
            stored_formula("=filter(A1:A2,B1:B2)").unwrap(),
            "_xlfn._xlws.FILTER(A1:A2,B1:B2)"
        );
    }
    #[test]
    fn only_spill_syntax_is_rewritten_and_literals_are_preserved() {
        assert_eq!(
            stored_formula("SUM('Quoted sheet'!A1#)+LEN(\"A1#\")").unwrap(),
            "SUM(_xlfn.ANCHORARRAY('Quoted sheet'!A1))+LEN(\"A1#\")"
        );
        assert_eq!(stored_formula("=\"A1#\"").unwrap(), "=\"A1#\"");
        assert_eq!(
            stored_formula("SUM(A1#,(B1#))").unwrap(),
            "SUM(_xlfn.ANCHORARRAY(A1),_xlfn.ANCHORARRAY(B1))"
        );
    }
    #[test]
    fn flat_postfix_chains_reach_the_existing_bounded_printer_without_recursive_rewrite() {
        // Pratt parsing does not recurse for a postfix chain. The mutable stack
        // visits it safely, and the existing printer rejects its excessive depth.
        let formula = format!("A1{}", "#".repeat(512));
        assert!(parse_formula(&formula).is_ok());
        assert!(matches!(stored_formula(&formula), Err(IoError::Formula(_))));
    }
    #[test]
    fn deep_formula_with_stored_lexical_names_is_preserved_without_printing() {
        let formula = format!("{}_xlfn.LET(_xlpm.rate,2,_xlpm.rate)", "1+".repeat(160));
        assert!(parse_formula(&formula).is_ok());
        assert!(matches!(
            stored_formula(&formula).unwrap(),
            Cow::Borrowed(source) if source == formula
        ));
    }

    #[test]
    fn deep_ordinary_formula_with_hash_literal_is_preserved_without_printing() {
        let formula = format!("{}LEN(\"#\")", "1+".repeat(512));
        assert!(parse_formula(&formula).is_ok());
        assert_eq!(stored_formula(&formula).unwrap(), formula);
    }

    #[test]
    fn only_deep_lexical_sources_that_need_rewriting_reach_the_printer_limit() {
        use poirot_parsing::formula::ParseReasonError;

        let additions = "+1".repeat(150);
        let mixed = format!("_xlfn.LET(_xlpm.x,1,x{additions})");
        let qualified = format!("_xlfn.LET(_xlpm.x,1,_xlpm.x{additions})");
        let ordinary = format!("SUM(1{additions})");
        assert!(matches!(
            stored_formula(&mixed),
            Err(IoError::Formula(error)) if matches!(error.reason, ParseReasonError::PrinterLimit { depth: 128, .. })
        ));
        for formula in [&qualified, &ordinary] {
            assert!(
                matches!(stored_formula(formula), Ok(Cow::Borrowed(source)) if source == formula)
            );
        }
    }
}
