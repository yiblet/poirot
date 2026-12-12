//! Family-owned statistical dispatch over checked host execution.
use crate::eval::functions::registry::{FunctionId, StatisticsFunction};
use crate::eval::host::CallHost;
use crate::eval::limits::EvalResult;
use crate::eval::session::Session;
use crate::eval::values::{VALUE_ERROR, Value, err, function_value};
use crate::eval::vm::ArgumentsRef;
use crate::model::CellAddress;

/// Dispatch statistical calls to typed scalar, sample, or aggregate strategies.
pub(in crate::eval) fn execute(
    session: &mut Session<'_>,
    s: usize,
    at: CellAddress,
    function: StatisticsFunction,
    args: ArgumentsRef<'_>,
) -> EvalResult<Value> {
    use StatisticsFunction::{
        Average, Count, CountA, CountBlank, Max, Median, Min, Product, Stdev, StdevP, Sum, SumSq,
        Var, VarP,
    };
    if matches!(
        function,
        Sum | Average
            | Count
            | CountA
            | CountBlank
            | Min
            | Max
            | Product
            | SumSq
            | Stdev
            | StdevP
            | Var
            | VarP
            | Median
    ) {
        return super::aggregate::execute(session, s, at, function, args);
    }
    if !FunctionId::Statistics(function)
        .descriptor()
        .arity
        .accepts(args.len())
    {
        return Ok(err(VALUE_ERROR));
    }
    let mut host = CallHost::new_array(session, s, at, args, args.len());
    let result = if super::ets::handles(function) {
        super::ets::execute(&mut host, at, function)
    } else if super::sample::handles(function) {
        super::sample::execute(&mut host, at, function)
    } else if super::modern::handles(function) {
        crate::eval::adapters::elementwise::execute(
            &mut host,
            at,
            super::modern::Distribution(function),
        )
    } else {
        super::typed::execute(&mut host, at, function)
    };
    function_value(result)
}
