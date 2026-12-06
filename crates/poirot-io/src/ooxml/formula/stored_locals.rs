//! Encode Excel's stored lexical declarations and references.

use super::function_names::modern_stored_name;
use crate::{AllocationError, IoError};
use poirot_parsing::formula::{CommonFunction, Expr, LambdaForm, LetForm, TableColumns};

/// Iterative storage rewrite in the formula's active lexical scope.
pub(super) struct StoredLocals<'expr> {
    pending: Vec<Work<'expr>>,
    bindings: Vec<String>,
    changed: bool,
}

/// Ordered visits, declaration activation and scope exit for one tree.
enum Work<'expr> {
    Visit(&'expr mut Expr),
    Declare(&'expr mut Expr, bool),
    Restore(usize),
}

impl<'expr> StoredLocals<'expr> {
    /// Apply XLSX parameter names while preserving lexical binding and shadowing.
    /// MS-XLSX §2.2.2 defines stored parameter names and optional parameters:
    /// <https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/3d025add-118d-4413-9856-ab65712ec1b0>.
    /// Excel 2024 LET storage was independently observed at
    /// <https://www.helpaso.net/course/e_function/logical/let/>. No upstream code or tests were reused.
    pub(super) fn rewrite(expression: &'expr mut Expr) -> Result<bool, IoError> {
        let mut state = Self {
            pending: Vec::new(),
            bindings: Vec::new(),
            changed: false,
        };
        state.push(Work::Visit(expression))?;
        while let Some(work) = state.pending.pop() {
            match work {
                Work::Visit(expression) => state.visit(expression)?,
                Work::Declare(declaration, optional) => state.declare(declaration, optional)?,
                Work::Restore(base) => state.bindings.truncate(base),
            }
        }
        Ok(state.changed)
    }

    fn push(&mut self, work: Work<'expr>) -> Result<(), IoError> {
        self.pending.try_reserve(1).map_err(allocation)?;
        // SAFETY: The preceding reservation covers this additional visit.
        self.pending.push(work);
        Ok(())
    }

    /// Schedule sibling visits so the last-in, first-out stack preserves source order.
    fn visit_children(
        &mut self,
        children: impl DoubleEndedIterator<Item = &'expr mut Expr>,
    ) -> Result<(), IoError> {
        for child in children.rev() {
            self.push(Work::Visit(child))?;
        }
        Ok(())
    }

    fn visit(&mut self, expression: &'expr mut Expr) -> Result<(), IoError> {
        match expression {
            Expr::Name(name) => self.encode_use(name),
            Expr::Unary { operand, .. } => self.push(Work::Visit(operand))?,
            Expr::Binary { left, right, .. } => {
                self.push(Work::Visit(right))?;
                self.push(Work::Visit(left))?;
            }
            Expr::Invoke { callee, args } => {
                self.visit_children(args.iter_mut())?;
                self.push(Work::Visit(callee))?;
            }
            Expr::Array(rows) => self.visit_children(rows.iter_mut().flatten())?,
            Expr::Function { name, args } => {
                if LetForm::matches(name) && LetForm::parse(args).is_some() {
                    let Some((result, pairs)) = args.split_last_mut() else {
                        return Ok(());
                    };
                    self.push(Work::Restore(self.bindings.len()))?;
                    self.push(Work::Visit(result))?;
                    let (pairs, _) = pairs.as_chunks_mut::<2>();
                    for [declaration, initializer] in pairs.iter_mut().rev() {
                        self.push(Work::Declare(declaration, false))?;
                        self.push(Work::Visit(initializer))?;
                    }
                } else if LambdaForm::matches(name) && LambdaForm::parse(args).is_some() {
                    let Some((body, parameters)) = args.split_last_mut() else {
                        return Ok(());
                    };
                    self.push(Work::Restore(self.bindings.len()))?;
                    self.push(Work::Visit(body))?;
                    for declaration in parameters.iter_mut().rev() {
                        self.push(Work::Declare(declaration, true))?;
                    }
                } else {
                    let spelling = name.as_str();
                    if CommonFunction::parse(spelling).is_none()
                        && modern_stored_name(spelling).is_none()
                        && !spelling.starts_with("_xlfn.")
                        && self.needs_parameter_prefix(spelling)
                    {
                        *name = format!("_xlpm.{spelling}").into();
                        self.changed = true;
                    }
                    self.visit_children(args.iter_mut())?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Add one binding after its initializer and encode its declaration.
    fn declare(&mut self, expression: &mut Expr, allow_optional: bool) -> Result<(), IoError> {
        let (local, prefix) = match expression {
            Expr::Name(name) => {
                let local = LetForm::local_name(name);
                if local != name {
                    return self.bind(local);
                }
                if allow_optional
                    && let Some((prefix, local)) = name.split_once('.')
                    && prefix.eq_ignore_ascii_case("_xlop")
                {
                    return self.bind(local);
                }
                (name.as_str(), "_xlpm.")
            }
            Expr::Table(table) if allow_optional => match &table.columns {
                TableColumns::One(name) => (name.as_str(), "_xlop."),
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        self.bind(local)?;
        *expression = Expr::Name(format!("{prefix}{local}"));
        self.changed = true;
        Ok(())
    }

    fn bind(&mut self, local: &str) -> Result<(), IoError> {
        self.bindings.try_reserve(1).map_err(allocation)?;
        // SAFETY: The preceding reservation covers this additional binding.
        self.bindings.push(local.into());
        Ok(())
    }

    /// Keep qualified spellings and qualify references resolved in the active scope.
    fn encode_use(&mut self, name: &mut String) {
        if self.needs_parameter_prefix(name) {
            *name = format!("_xlpm.{name}");
            self.changed = true;
        }
    }

    fn needs_parameter_prefix(&self, name: &str) -> bool {
        LetForm::local_name(name) == name
            && self
                .bindings
                .iter()
                .rev()
                .any(|local| crate::identifiers::matches(local, name))
    }
}

fn allocation(error: std::collections::TryReserveError) -> IoError {
    IoError::Allocation(AllocationError::FormulaBindings(error))
}
