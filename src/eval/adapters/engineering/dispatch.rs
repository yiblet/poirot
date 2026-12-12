use super::{modern_complex, modern_radix, modern_special};
use crate::eval::functions::registry::{EngineeringFunction, FunctionId};
use crate::eval::host::CallHost;
use crate::eval::limits::EvalResult;
use crate::eval::session::Session;
use crate::eval::values::function_value;
use crate::eval::values::{VALUE_ERROR, Value, err};
use crate::eval::vm::ArgumentsRef;
use crate::model::CellAddress;

/// Dispatch modern engineering operations to typed scalar and collection kernels.
pub(in crate::eval) fn execute_function(
    session: &mut Session<'_>,
    sheet: usize,
    address: CellAddress,
    function: EngineeringFunction,
    arguments: ArgumentsRef<'_>,
) -> EvalResult<Value> {
    if !FunctionId::Engineering(function)
        .descriptor()
        .arity
        .accepts(arguments.len())
    {
        return Ok(err(VALUE_ERROR));
    }
    let mut host = CallHost::new_array(session, sheet, address, arguments, arguments.len());
    let result = if modern_special::handles(function) {
        crate::eval::adapters::elementwise::execute(
            &mut host,
            address,
            modern_special::Special(function),
        )
    } else if modern_radix::handles(function) {
        modern_radix::execute(&mut host, address, function)
    } else {
        modern_complex::execute(&mut host, address, function)
    };
    function_value(result)
}
