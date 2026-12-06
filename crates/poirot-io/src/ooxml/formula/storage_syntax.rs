//! Rewrite storage call names and postfix spill syntax in the parsed formula.

use super::function_names::modern_stored_name;
use crate::IoError;
use poirot_parsing::formula::{Expr, LambdaForm, LetForm, UnaryOp};

/// Changes and lexical forms found during the syntax rewrite.
pub(super) struct StorageSyntax {
    pub(super) changed: bool,
    pub(super) has_lexical_forms: bool,
}

impl StorageSyntax {
    /// Rewrite storage-only syntax using a fallibly grown stack of disjoint mutable nodes.
    pub(super) fn rewrite(expression: &mut Expr) -> Result<Self, IoError> {
        let allocation = |source| IoError::Allocation(crate::AllocationError::SpillFormula(source));
        let mut pending = Vec::new();
        pending.try_reserve(1).map_err(allocation)?;
        // SAFETY: try_reserve(1) just succeeded on the empty stack.
        pending.push(expression);
        let mut result = Self {
            changed: false,
            has_lexical_forms: false,
        };
        while let Some(expression) = pending.pop() {
            if let Expr::Function { name, .. } = expression {
                if let Some(stored) = modern_stored_name(name.as_str()) {
                    *name = stored.into();
                    result.changed = true;
                }
                result.has_lexical_forms |= LetForm::matches(name) || LambdaForm::matches(name);
            }
            if matches!(
                expression,
                Expr::Unary {
                    op: UnaryOp::SpillRange,
                    ..
                }
            ) {
                let mut args = Vec::new();
                args.try_reserve_exact(1).map_err(allocation)?;
                let previous = std::mem::replace(expression, Expr::Missing);
                match previous {
                    Expr::Unary { operand, .. } => {
                        // SAFETY: try_reserve_exact(1) succeeded on this empty vector;
                        // no argument was inserted between that reservation and this push.
                        args.push(*operand);
                        *expression = Expr::Function {
                            name: "_xlfn.ANCHORARRAY".into(),
                            args,
                        };
                        result.changed = true;
                    }
                    other => *expression = other,
                }
            }
            let children = match expression {
                Expr::Unary { .. } => 1,
                Expr::Binary { .. } => 2,
                Expr::Function { args, .. } => args.len(),
                Expr::Invoke { args, .. } => args.len().saturating_add(1),
                Expr::Array(rows) => rows
                    .iter()
                    .try_fold(0usize, |count, row| count.checked_add(row.len()))
                    .ok_or({
                        IoError::Unsupported(
                            crate::WorkbookFeatureError::SpillFormulaExportSizeOverflow,
                        )
                    })?,
                _ => 0,
            };
            pending.try_reserve(children).map_err(allocation)?;
            match expression {
                Expr::Unary { operand, .. } => {
                    // SAFETY: try_reserve(children) just reserved this unary node's one child.
                    pending.push(operand.as_mut());
                }
                Expr::Binary { left, right, .. } => {
                    // SAFETY: try_reserve(children) just reserved this binary node's two children.
                    pending.extend([left.as_mut(), right.as_mut()]);
                }
                Expr::Invoke { callee, args } => {
                    // SAFETY: The reservation admitted the unchanged argument count and callee.
                    pending.push(callee.as_mut());
                    pending.extend(args.iter_mut());
                }
                Expr::Function { args, .. } => {
                    // SAFETY: children was args.len(); no arguments or stack entries have
                    // changed since the successful reservation of that many slots.
                    pending.extend(args.iter_mut());
                }
                Expr::Array(rows) => {
                    // SAFETY: children was the checked sum of these unchanged row lengths;
                    // the stack has not changed since reserving that many slots.
                    pending.extend(rows.iter_mut().flatten());
                }
                _ => {}
            }
        }
        Ok(result)
    }
}
