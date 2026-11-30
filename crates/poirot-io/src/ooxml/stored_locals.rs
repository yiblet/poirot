//! XLSX spellings for LET bindings and LAMBDA parameters. Adapted from Poirot's
//! lexical formula export at https://github.com/yiblet/poirot/commit/121f398.

use super::formula::modern_stored_name;
use crate::{AllocationError, IoError};
use poirot_parsing::formula::{Expr, FunctionName, LambdaForm, LetForm, TableColumns};

/// Apply the parameter spellings defined by MS-XLSX 2.2.2.
pub(super) fn rewrite(expression: &mut Expr) -> Result<bool, IoError> {
    // FormulaPrinter refuses trees that exceed this nesting depth.
    rewrite_scoped(expression, &mut Vec::new(), 128)
}

/// Rewrite source in the current lexical environment to the printer's depth limit.
fn rewrite_scoped(
    expression: &mut Expr,
    bindings: &mut Vec<String>,
    depth: usize,
) -> Result<bool, IoError> {
    let Some(depth) = depth.checked_sub(1) else {
        return Ok(false);
    };
    Ok(match expression {
        Expr::Name(name) => encode_use(name, bindings),
        Expr::Unary { operand, .. } => rewrite_scoped(operand, bindings, depth)?,
        Expr::Binary { left, right, .. } => {
            rewrite_scoped(left, bindings, depth)? | rewrite_scoped(right, bindings, depth)?
        }
        Expr::Invoke { callee, args } => {
            rewrite_scoped(callee, bindings, depth)?
                | rewrite_children(args.iter_mut(), bindings, depth)?
        }
        Expr::Array(rows) => rewrite_children(rows.iter_mut().flatten(), bindings, depth)?,
        Expr::Function { name, args }
            if LetForm::matches(name) && LetForm::parse(args).is_some() =>
        {
            let base = bindings.len();
            let mut changed = false;
            if let Some((result, pairs)) = args.split_last_mut() {
                let (pairs, _) = pairs.as_chunks_mut::<2>();
                for [declaration, initializer] in pairs {
                    changed |= rewrite_scoped(initializer, bindings, depth)?;
                    changed |= encode_declaration(declaration, bindings, false)?;
                }
                changed |= rewrite_scoped(result, bindings, depth)?;
            }
            bindings.truncate(base);
            changed
        }
        Expr::Function { name, args }
            if LambdaForm::matches(name) && LambdaForm::parse(args).is_some() =>
        {
            let base = bindings.len();
            let mut changed = false;
            if let Some((body, parameters)) = args.split_last_mut() {
                for parameter in parameters {
                    changed |= encode_declaration(parameter, bindings, true)?;
                }
                changed |= rewrite_scoped(body, bindings, depth)?;
            }
            bindings.truncate(base);
            changed
        }
        Expr::Function { name, args } => {
            let mut changed = false;
            if let FunctionName::Unknown(spelling) = name
                && modern_stored_name(spelling).is_none()
            {
                changed = encode_use(spelling, bindings);
            }
            changed | rewrite_children(args.iter_mut(), bindings, depth)?
        }
        _ => false,
    })
}

fn rewrite_children<'a>(
    children: impl Iterator<Item = &'a mut Expr>,
    bindings: &mut Vec<String>,
    depth: usize,
) -> Result<bool, IoError> {
    let mut changed = false;
    for child in children {
        changed |= rewrite_scoped(child, bindings, depth)?;
    }
    Ok(changed)
}

/// Add one binding after its initializer and encode its declaration.
fn encode_declaration(
    expression: &mut Expr,
    bindings: &mut Vec<String>,
    allow_optional: bool,
) -> Result<bool, IoError> {
    let (local, prefix) = match expression {
        Expr::Name(name) => {
            let local = LetForm::local_name(name);
            if local != name {
                bind(bindings, local)?;
                return Ok(false);
            }
            if allow_optional
                && let Some((prefix, local)) = name.split_once('.')
                && prefix.eq_ignore_ascii_case("_xlop")
            {
                bind(bindings, local)?;
                return Ok(false);
            }
            (name.as_str(), "_xlpm.")
        }
        Expr::Table(table) if allow_optional => match &table.columns {
            TableColumns::One(name) => (name.as_str(), "_xlop."),
            _ => return Ok(false),
        },
        _ => return Ok(false),
    };
    bind(bindings, local)?;
    *expression = Expr::Name(format!("{prefix}{local}"));
    Ok(true)
}

fn bind(bindings: &mut Vec<String>, local: &str) -> Result<(), IoError> {
    bindings
        .try_reserve(1)
        .map_err(|error| IoError::Allocation(AllocationError::FormulaBindings(error)))?;
    // SAFETY: The preceding reservation covers this additional binding.
    bindings.push(local.into());
    Ok(())
}

/// Keep qualified spellings and qualify references resolved in the active scope.
fn encode_use(name: &mut String, bindings: &[String]) -> bool {
    if LetForm::local_name(name) == name
        && bindings
            .iter()
            .rev()
            .any(|local| crate::identifiers::matches(local, name))
    {
        *name = format!("_xlpm.{name}");
        return true;
    }
    false
}
