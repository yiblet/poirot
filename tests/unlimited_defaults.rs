//! Defaults disable runtime policy caps while explicit limits remain enforceable.
use poirot::calculation::EvaluationContext;
use poirot::eval::{EvaluationBudgets, MemoRetentionLimits};

#[test]
fn runtime_and_retention_defaults_are_unlimited_but_depth_remains_structural() {
    let budgets = EvaluationBudgets::default();
    assert_eq!(budgets.run_work, u64::MAX);
    assert_eq!(budgets.cell_work, u64::MAX);
    assert_eq!(budgets.materialized_values, usize::MAX);
    assert_eq!(budgets.text_bytes, usize::MAX);
    assert_eq!(budgets.wildcard_states, u64::MAX);
    assert_eq!(budgets.depth, 128);
    assert_eq!(
        MemoRetentionLimits::default(),
        MemoRetentionLimits {
            cells: usize::MAX,
            bytes: usize::MAX
        }
    );
    assert_eq!(EvaluationContext::default().limits, budgets.into());
}
