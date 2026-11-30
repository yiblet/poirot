//! Encode Excel's stored lexical declarations and references.

use crate::IoError;
use poirot_parsing::formula::{
    CommonFunction, Expr, LambdaForm, LetForm, ParseError, ParseReasonError, TableColumns,
};

/// Apply XLSX parameter names while preserving lexical binding and shadowing.
///
/// MS-XLSX §2.2.2 defines stored parameter names and optional parameters:
/// <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/3d025add-118d-4413-9856-ab65712ec1b0>.
/// Excel 2024 LET storage was independently observed at
/// <https://www.helpaso.net/course/e_function/logical/let/>. No upstream code or tests were reused.
pub(super) fn rewrite(expression: &mut Expr) -> Result<bool, IoError> {
    visit(expression, &mut Vec::new(), 0)
}

/// Visit formula syntax with bindings visible only in their lexical scope.
fn visit(expression: &mut Expr, names: &mut Vec<String>, depth: usize) -> Result<bool, IoError> {
    // Match the depth accepted by the formula printer.
    if depth >= 128 {
        return Err(IoError::Formula(ParseError {
            position: 0,
            reason: ParseReasonError::PrinterLimit { depth, nodes: 0 },
        }));
    }
    let depth = depth + 1;
    let mut changed = false;
    match expression {
        Expr::Name(name) => changed = rewrite_use(name, names),
        Expr::Function { name, args }
            if LetForm::matches(name) && LetForm::parse(args).is_some() =>
        {
            let base = names.len();
            if let Some((result, pairs)) = args.split_last_mut() {
                for pair in pairs.as_chunks_mut::<2>().0 {
                    if let [Expr::Name(name), initializer] = pair {
                        changed |= visit(initializer, names, depth)?;
                        changed |= declare(name, names)?;
                    }
                }
                changed |= visit(result, names, depth)?;
            }
            names.truncate(base);
        }
        Expr::Function { name, args }
            if LambdaForm::matches(name) && LambdaForm::parse(args).is_some() =>
        {
            let base = names.len();
            if let Some((body, parameters)) = args.split_last_mut() {
                for parameter in parameters {
                    changed |= lambda_parameter(parameter, names)?;
                }
                changed |= visit(body, names, depth)?;
            }
            names.truncate(base);
        }
        Expr::Function { name, args } => {
            let spelling = name.as_str();
            if CommonFunction::parse(spelling).is_none()
                && !spelling.starts_with("_xlfn.")
                && needs_parameter_prefix(spelling, names)
            {
                *name = format!("_xlpm.{spelling}").into();
                changed = true;
            }
            for argument in args {
                changed |= visit(argument, names, depth)?;
            }
        }
        Expr::Invoke { callee, args } => {
            changed |= visit(callee, names, depth)?;
            for argument in args {
                changed |= visit(argument, names, depth)?;
            }
        }
        Expr::Unary { operand, .. } => changed |= visit(operand, names, depth)?,
        Expr::Binary { left, right, .. } => {
            changed |= visit(left, names, depth)?;
            changed |= visit(right, names, depth)?;
        }
        Expr::Array(rows) => {
            for member in rows.iter_mut().flatten() {
                changed |= visit(member, names, depth)?;
            }
        }
        _ => {}
    }
    Ok(changed)
}

/// Save one LAMBDA declaration and retain ordinary parameter references in its body.
fn lambda_parameter(parameter: &mut Expr, names: &mut Vec<String>) -> Result<bool, IoError> {
    match parameter {
        Expr::Name(name) => {
            let prefix = name
                .split_once('.')
                .filter(|(prefix, _)| prefix.eq_ignore_ascii_case("_xlop"));
            if let Some((_, local)) = prefix {
                remember(names, local)?;
                Ok(false)
            } else {
                declare(name, names)
            }
        }
        Expr::Table(table) => {
            let TableColumns::One(name) = &table.columns else {
                return Ok(false);
            };
            remember(names, name)?;
            *parameter = Expr::Name(format!("_xlop.{name}"));
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Save a required declaration and add its normalized name to the scope.
fn declare(name: &mut String, names: &mut Vec<String>) -> Result<bool, IoError> {
    let local = LetForm::local_name(name);
    remember(names, local)?;
    if local == name {
        *name = format!("_xlpm.{local}");
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Retain a binding name for lookup by its descendants.
fn remember(names: &mut Vec<String>, name: &str) -> Result<(), IoError> {
    names
        .try_reserve(1)
        .map_err(|error| IoError::Allocation(crate::AllocationError::SpillFormula(error)))?;
    // SAFETY: The reservation just admitted one additional name.
    names.push(name.to_owned());
    Ok(())
}

/// Whether a use names a binding and still needs its storage prefix.
fn needs_parameter_prefix(name: &str, names: &[String]) -> bool {
    LetForm::local_name(name) == name
        && names
            .iter()
            .rev()
            .any(|candidate| crate::identifiers::matches(candidate, name))
}

/// Encode a reference to an active binding.
fn rewrite_use(name: &mut String, names: &[String]) -> bool {
    if needs_parameter_prefix(name, names) {
        *name = format!("_xlpm.{name}");
        true
    } else {
        false
    }
}
