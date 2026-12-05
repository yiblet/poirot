//! One bounded execution lifetime borrowing an overlay's source, compiler and cache.
use super::changes::result_change;
use super::incremental::Overlay;
use super::output;
use super::overlay_error::OverlayError;
use crate::eval::config::EvaluationContext;
use crate::eval::coordinates::EvaluationTarget;
use crate::eval::limits::{CapabilityId, EvaluationError, EvaluationReasonError};
use crate::eval::reuse::{Cache, Cached, Key, Reads};
use crate::eval::session::CellEvaluator;
use crate::model::{CellValue, Workbook, WorkbookChange};
use std::borrow::Borrow;
use std::cell::RefCell;
use std::sync::Arc;

/// A fresh evaluation shares memoized dependencies and budgets across its output calls.
/// Each successful call publishes its complete batch. A failed call publishes no new
/// results and poisons this instance; create a new evaluation to retry.
pub struct OverlayEvaluation<'a> {
    pub(super) session: crate::eval::session::Session<'a>,
    pub(super) cache: &'a RefCell<Cache>,
    pub(super) completed: crate::eval::coordinates::CellSet,
    spill_resets: std::collections::BTreeSet<Key>,
    failure: Option<EvaluationError>,
    pub(super) retention: crate::eval::limits::MemoRetentionLimits,
}

impl<'a> OverlayEvaluation<'a> {
    /// Start a bounded execution and invalidate results stale for its context.
    pub(super) fn new<W: Borrow<Workbook>>(
        overlay: &'a mut Overlay<'_, W>,
        context: &'a EvaluationContext,
    ) -> Result<Self, OverlayError> {
        Self::configured(overlay, context, true)
    }

    /// Validate retained admission and start a cycle with independently selected profiling.
    pub(super) fn configured<W: Borrow<Workbook>>(
        overlay: &'a mut Overlay<'_, W>,
        context: &'a EvaluationContext,
        profiling: bool,
    ) -> Result<Self, OverlayError> {
        let meter = crate::eval::limits::BudgetMeter::configured(context.limits.into(), profiling)?
            .with_optional_limits(context.limits);
        let retained = overlay.cache.get_mut();
        if retained.len() > context.retention.cells
            || retained.retained_bytes > context.retention.bytes
        {
            return Err(EvaluationError::MemoRetentionLimit {
                limits: context.retention,
                consumed: crate::eval::limits::MemoRetentionUsage {
                    cells: retained.len(),
                    bytes: retained.retained_bytes,
                },
                requested: Default::default(),
                target: None,
            }
            .into());
        }
        retained.begin(context.key());
        let mut session = overlay.source.session(context, meter);
        session.reuse.overlay_reads = Some(Reads::default());
        session.reuse.overlay_cache = Some(&overlay.cache);
        Ok(Self {
            session,
            cache: &overlay.cache,
            completed: Default::default(),
            spill_resets: Default::default(),
            failure: None,
            retention: context.retention,
        })
    }

    /// Evaluate one output and atomically retain its successful dependency batch.
    pub fn cell(&mut self, target: EvaluationTarget) -> Result<CellValue, EvaluationError> {
        self.perform(|session| CellEvaluator::new(session).cell(target.sheet, target.address))
    }

    /// Return requested outputs in caller order, including duplicates. Dependencies
    /// share this evaluation's memo; writeback is atomic across this entire list.
    pub fn outputs(
        &mut self,
        targets: &[EvaluationTarget],
    ) -> Result<Vec<crate::eval::values::CellEvaluation>, EvaluationError> {
        self.perform(|session| output::outputs::<true>(session, targets))
    }

    /// Evaluate all effective stored cells, plus any materialized spill children.
    /// Implicit blanks outside the sparse workbook are never expanded.
    pub fn all(&mut self) -> Result<Vec<crate::eval::values::CellEvaluation>, EvaluationError> {
        self.perform(output::all)
    }

    /// Memoized values in this instance, including dependency and spill results.
    /// Authored literals read directly by range consumers need no memo entry.
    pub fn values(&self) -> impl Iterator<Item = (EvaluationTarget, &CellValue)> {
        self.session
            .state
            .runtime
            .memo
            .cache
            .iter()
            .map(|(&(sheet, address), value)| (EvaluationTarget { sheet, address }, value))
    }

    /// Return execution counters accumulated across this instance's output calls.
    pub fn usage(&self) -> &crate::eval::limits::RunUsage {
        &self.session.state.runtime.run_usage
    }

    /// Export completed results and spill cleanup as owned workbook cache changes.
    pub fn result_changes(&self) -> Result<Vec<WorkbookChange>, EvaluationError> {
        let cache = self
            .cache
            .try_borrow()
            .map_err(|_| EvaluationError::StalePlan)?;
        let mut completed = self.completed.iter().copied().collect::<Vec<_>>();
        completed.sort_unstable();
        Ok(self
            .spill_resets
            .iter()
            .map(|&(sheet, anchor)| WorkbookChange::ClearSpillCache { sheet, anchor })
            .chain(completed.into_iter().filter_map(|key| {
                let entry = cache.get(key)?;
                evaluated_change(
                    crate::eval::inputs::EffectiveWorkbook::new(
                        self.session.sources.workbook,
                        self.session.sources.inputs,
                    ),
                    key,
                    &entry.value,
                    entry.dependencies.spill,
                )
            }))
            .collect())
    }

    /// Consume this evaluation and export its completed cache changes.
    pub fn into_result_changes(self) -> Result<Vec<WorkbookChange>, EvaluationError> {
        self.result_changes()
    }

    /// Finish execution and report accumulated work and any operational failure.
    pub fn finish(mut self) -> crate::eval::run::RunReport<()> {
        crate::eval::run::RunReport {
            execution: std::mem::take(&mut self.session.state.runtime.run_usage),
            outcome: self
                .session
                .state
                .runtime
                .budget
                .take()
                .outcome(self.failure.map_or(Ok(()), Err)),
        }
    }

    fn perform<T>(
        &mut self,
        evaluate: impl FnOnce(&mut crate::eval::session::Session<'a>) -> Result<T, EvaluationError>,
    ) -> Result<T, EvaluationError> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        // Move rather than clone the retained index. Only a successfully published
        // dependency batch may return it to the overlay; aborted work is discarded.
        self.session.state.runtime.lookup_prefixes = std::mem::take(
            &mut self
                .cache
                .try_borrow_mut()
                .map_err(|_| EvaluationError::StalePlan)?
                .lookup_prefixes,
        );
        let limit = self.session.state.runtime.budget.limits.materialized_values;
        self.session.state.runtime.lookup_prefixes.admit(limit);
        let result = evaluate(&mut self.session).and_then(|value| {
            self.publish()?;
            self.cache
                .try_borrow_mut()
                .map_err(|_| EvaluationError::StalePlan)?
                .lookup_prefixes = std::mem::take(&mut self.session.state.runtime.lookup_prefixes);
            Ok(value)
        });
        if let Err(failure) = &result {
            self.failure = Some(failure.clone());
        }
        result
    }

    fn publish(&mut self) -> Result<(), EvaluationError> {
        let publication = self.session.state.runtime.preparation.publication()?;
        let reads = self
            .session
            .reuse
            .overlay_reads
            .as_mut()
            .ok_or(EvaluationError::StalePlan)?;
        reads.flush();
        let mut fresh_results = std::mem::take(&mut reads.fresh_results);
        let mut completed = std::mem::take(&mut reads.completed);
        let mut resets = Vec::new();
        for &key in publication.pending_cells() {
            let role = publication.role(key);
            let owner = role.owner(key.1);
            if owner.is_some_and(|owner| fresh_results.contains(&(key.0, owner))) {
                fresh_results.insert(key);
            }
            if matches!(role, crate::eval::reuse::SpillRole::Anchor { .. }) {
                stage_spill_reset(&mut resets, key)?;
            }
            completed.insert(key);
        }
        let effective = crate::eval::inputs::EffectiveWorkbook::new(
            self.session.sources.workbook,
            self.session.sources.inputs,
        );
        let mut staged = Vec::new();
        for key in fresh_results.drain() {
            let Some(value) = self.session.state.runtime.memo.cache.get(&key) else {
                continue;
            };
            let source = effective.cell(key.0, key.1);
            // Ordinary literals need no retained copy. Empty coordinates with
            // ownership-query guards retain values for downstream change cutoffs.
            if !reads
                .traces
                .get(&key)
                .is_some_and(|trace| !trace.spill_ranges.is_empty())
                && !publication.contains(key)
                && source.is_none_or(|cell| cell.formula.is_none())
                && source.map_or(matches!(value, CellValue::Blank), |cell| {
                    crate::eval::ports::same_result_identity(&cell.value, value)
                })
            {
                continue;
            }
            let mut dependencies = if reads.validated.remove(&key) {
                self.cache
                    .try_borrow()
                    .map_err(|_| EvaluationError::StalePlan)?
                    .retained(key)
                    .ok_or(EvaluationError::StalePlan)?
                    .dependencies
                    .clone()
            } else {
                Box::new(reads.traces.remove(&key).unwrap_or_default())
            };
            dependencies.spill = publication.role(key);
            if let crate::eval::reuse::SpillRole::Child { anchor } = dependencies.spill {
                dependencies.cells.push((key.0, anchor));
            }
            dependencies.cells.sort_unstable();
            dependencies.cells.dedup();
            // A membership guard already invalidates every value in its rectangle.
            // Do not store millions of redundant point reverse edges for dense scans.
            dependencies
                .cells
                .retain(|&(sheet, at)| !dependencies.ranges.iter().any(|r| r.contains(sheet, at)));
            let entry = Cached {
                version: 0,
                validity: crate::eval::reuse::Validity::Clean,
                value: Arc::new(value.clone()),
                dependencies,
            };
            staged.push((key, entry));
            if source.is_some_and(|cell| cell.formula.is_some()) {
                stage_spill_reset(&mut resets, key)?;
            }
            completed.insert(key);
        }
        self.cache
            .try_borrow_mut()
            .map_err(|_| EvaluationError::StalePlan)?
            .commit(
                staged,
                self.retention,
                self.session.state.runtime.stack.consumer,
                resets.iter().copied(),
            )?;
        if self.completed.is_empty() {
            // The first committed batch already owns the unique completion set.
            std::mem::swap(&mut self.completed, &mut completed);
        } else {
            self.completed.extend(completed.drain());
        }
        self.spill_resets.extend(resets);
        // Retain only empty publication buffers after a successful atomic commit.
        // An error still discards the local batch and poisons this evaluation.
        reads.fresh_results = fresh_results;
        reads.completed = completed;
        self.session
            .state
            .runtime
            .preparation
            .acknowledge_publication();

        Ok(())
    }
}

/// Stage one spill reset before the cache commits the output batch.
fn stage_spill_reset(resets: &mut Vec<Key>, key: Key) -> Result<(), EvaluationError> {
    resets.try_reserve(1).map_err(|source| {
        EvaluationError::reservation(
            CapabilityId::FunctionAdapter,
            Some(EvaluationTarget {
                sheet: key.0,
                address: key.1,
            }),
            EvaluationReasonError::CellExecutionBookkeepingAllocationFailed,
            source,
        )
    })?;
    // SAFETY: The successful reservation provides one reset slot.
    resets.push(key);
    Ok(())
}

/// Build a guarded cache write, preserving spill ownership when present.
pub(super) fn evaluated_change(
    effective: crate::eval::inputs::EffectiveWorkbook<'_>,
    key: Key,
    value: &CellValue,
    spill: crate::eval::reuse::SpillRole,
) -> Option<WorkbookChange> {
    if let crate::eval::reuse::SpillRole::Child { anchor } = spill {
        let formula = effective.cell(key.0, anchor)?.formula.as_ref()?.clone();
        return Some(WorkbookChange::SetSpillCachedValue {
            sheet: key.0,
            address: key.1,
            anchor,
            expected_formula: formula,

            value: value.clone(),
        });
    }
    if let crate::eval::reuse::SpillRole::Anchor { last } = spill {
        return Some(WorkbookChange::SetSpillAnchorCachedValue {
            sheet: key.0,
            anchor: key.1,
            last,
            expected_formula: effective.cell(key.0, key.1)?.formula.as_ref()?.clone(),
            value: value.clone(),
        });
    }
    result_change(effective.cell(key.0, key.1), key, value)
}
