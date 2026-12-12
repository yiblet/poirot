//! Reference union, range and intersection operators.

use crate::eval::limits::{BudgetMeter, EvalResult, WorkKind};
use crate::eval::session::Session;
use crate::eval::values::{Area, AreaKind, ReferenceAreas, SignedArea, VALUE_ERROR, Value, err};
use crate::model::CellError::{Null, Ref};
use crate::model::CellValue::Error;
use poirot_parsing::formula::BinaryOp;

/// Applies reference operators to physical or signed reference operands.
pub(in crate::eval) struct ReferenceOperators<'s> {
    budget: &'s mut BudgetMeter,
}

impl<'s> ReferenceOperators<'s> {
    /// Borrow the session whose budget reference operators charge.
    pub(in crate::eval) fn new(session: &'s mut Session<'_>) -> Self {
        Self {
            budget: &mut session.state.runtime.budget,
        }
    }

    /// Execute physical reference union, range, or intersection operations.
    pub(in crate::eval) fn references(
        &mut self,
        op: BinaryOp,
        left: Value,
        right: Value,
    ) -> EvalResult<Value> {
        if let Value::Scalar(Error(error)) | Value::SelectedScalar(Error(error), _) = &left {
            return Ok(err(*error));
        }
        if let Value::Scalar(Error(error)) | Value::SelectedScalar(Error(error), _) = &right {
            return Ok(err(*error));
        }
        if matches!(left, Value::SignedRefs(_)) || matches!(right, Value::SignedRefs(_)) {
            return self.signed_references(op, left, right);
        }
        let (left, right) = match (left, right) {
            (
                Value::Refs(left) | Value::SheetSpan(left),
                Value::Refs(right) | Value::SheetSpan(right),
            ) => (left, right),
            _ => return Ok(err(VALUE_ERROR)),
        };
        match op {
            BinaryOp::Union => {
                self.budget
                    .allocation(left.len().saturating_add(right.len()))?;
                Ok(Value::Refs(left.into_iter().chain(right).collect()))
            }
            BinaryOp::Range => {
                let (Some(mut envelope), Some(right_first)) =
                    (left.first().copied(), right.first().copied())
                else {
                    return Ok(err(Ref));
                };
                if right_first.sheet != envelope.sheet {
                    return Ok(err(Ref));
                }
                // Each operand contributes its full bounds, including every union
                // member. No cell values are needed to construct this reference.
                for area in left.iter().skip(1).chain(right.iter().skip(1)) {
                    self.budget.charge(WorkKind::ReferencePair, 1)?;
                    if area.sheet != envelope.sheet {
                        return Ok(err(Ref));
                    }
                    envelope.r0 = envelope.r0.min(area.r0);
                    envelope.r1 = envelope.r1.max(area.r1);
                    envelope.c0 = envelope.c0.min(area.c0);
                    envelope.c1 = envelope.c1.max(area.c1);
                }
                self.budget.allocation(1)?;
                Ok(Value::Refs(ReferenceAreas::One(Area {
                    kind: AreaKind::Area,
                    sheet: envelope.sheet,
                    r0: envelope.r0.min(right_first.r0),
                    r1: envelope.r1.max(right_first.r1),
                    c0: envelope.c0.min(right_first.c0),
                    c1: envelope.c1.max(right_first.c1),
                })))
            }
            BinaryOp::Intersection => self.intersections(
                &left,
                &right,
                |a, b| {
                    let area = Area {
                        kind: AreaKind::Area,
                        sheet: a.sheet,
                        r0: a.r0.max(b.r0),
                        r1: a.r1.min(b.r1),
                        c0: a.c0.max(b.c0),
                        c1: a.c1.min(b.c1),
                    };
                    (a.sheet == b.sheet && area.r0 <= area.r1 && area.c0 <= area.c1).then_some(area)
                },
                |areas| Value::Refs(areas.into()),
            ),
            _ => Ok(err(Ref)),
        }
    }

    /// Project ordinary or signed references into signed areas.
    fn signed_areas(&mut self, value: Value) -> EvalResult<Option<Vec<SignedArea>>> {
        Ok(match value {
            Value::SignedRefs(areas) => Some(areas),
            Value::Refs(areas) | Value::SheetSpan(areas) => {
                self.budget.allocation(areas.len())?;
                Some(areas.into_iter().map(SignedArea::from_unsigned).collect())
            }
            _ => None,
        })
    }

    /// Execute union, range, or intersection while retaining signed geometry.
    fn signed_references(&mut self, op: BinaryOp, left: Value, right: Value) -> EvalResult<Value> {
        let (Some(left), Some(right)) = (self.signed_areas(left)?, self.signed_areas(right)?)
        else {
            return Ok(err(VALUE_ERROR));
        };
        match op {
            BinaryOp::Union => {
                self.budget
                    .allocation(left.len().saturating_add(right.len()))?;
                Ok(Value::SignedRefs(left.into_iter().chain(right).collect()))
            }
            BinaryOp::Range => {
                let (Some(mut envelope), Some(right_first)) =
                    (left.first().copied(), right.first().copied())
                else {
                    return Ok(err(Ref));
                };
                if right_first.sheet != envelope.sheet {
                    return Ok(err(Ref));
                }
                for area in left.iter().skip(1).chain(right.iter().skip(1)) {
                    self.budget.charge(WorkKind::ReferencePair, 1)?;
                    if area.sheet != envelope.sheet {
                        return Ok(err(Ref));
                    }
                    envelope.r0 = envelope.r0.min(area.r0);
                    envelope.r1 = envelope.r1.max(area.r1);
                    envelope.c0 = envelope.c0.min(area.c0);
                    envelope.c1 = envelope.c1.max(area.c1);
                }
                self.budget.allocation(1)?;
                Ok(Value::SignedRefs(vec![envelope.source_bounds(
                    (
                        envelope.r0.min(right_first.r0),
                        envelope.r1.max(right_first.r1),
                    ),
                    (
                        envelope.c0.min(right_first.c0),
                        envelope.c1.max(right_first.c1),
                    ),
                )]))
            }
            BinaryOp::Intersection => self.intersections(
                &left,
                &right,
                |a, b| {
                    let rows = (a.r0.max(b.r0), a.r1.min(b.r1));
                    let cols = (a.c0.max(b.c0), a.c1.min(b.c1));
                    (a.sheet == b.sheet && rows.0 <= rows.1 && cols.0 <= cols.1)
                        .then(|| a.source_bounds(rows, cols))
                },
                Value::SignedRefs,
            ),
            _ => Ok(err(Ref)),
        }
    }

    fn intersections<T: Copy>(
        &mut self,
        left: &[T],
        right: &[T],
        intersect: impl Fn(T, T) -> Option<T>,
        publish: impl FnOnce(Vec<T>) -> Value,
    ) -> EvalResult<Value> {
        let mut output = Vec::new();
        for &a in left {
            for &b in right {
                self.budget.charge(WorkKind::ReferencePair, 1)?;
                if let Some(area) = intersect(a, b) {
                    self.budget
                        .check_allocation(output.len().saturating_add(1))?;
                    self.budget.charge(WorkKind::Materialization, 1)?;
                    output.push(area);
                }
            }
        }
        Ok(if output.is_empty() {
            err(Null)
        } else {
            publish(output)
        })
    }
}
