use super::{cashflow, euro, modern, odd, scalar, securities};
use crate::eval::adapters::elementwise;
use crate::eval::functions::registry::{FinancialFunction, FunctionId};
use crate::eval::host::CallHost;
use crate::eval::limits::{CapabilityId, EvalResult, EvaluationReasonError};
use crate::eval::session::Session;
use crate::eval::values::{FunctionError, VALUE_ERROR, Value, err, function_value};
use crate::eval::vm::ArgumentsRef;
use crate::model::CellAddress;
use poirot_functions::financial::FinancialCalculationError;

/// Dispatch financial identities through shared typed-kernel execution.
pub(in crate::eval) fn execute_function(
    session: &mut Session<'_>,
    sheet: usize,
    address: CellAddress,
    function: FinancialFunction,
    args: ArgumentsRef<'_>,
) -> EvalResult<Value> {
    if !FunctionId::Financial(function)
        .descriptor()
        .arity
        .accepts(args.len())
    {
        return Ok(err(VALUE_ERROR));
    }
    use FinancialFunction::{
        Accrint, Accrintm, Amordegrc, Amorlinc, Coupdaybs, Coupdays, Coupdaysnc, Coupncd, Coupnum,
        Couppcd, Cumipmt, Cumprinc, Db, Ddb, Disc, Dollar, DollarDe, DollarFr, Duration, Effect,
        Euroconvert, Fixed, Fv, Fvschedule, Intrate, Ipmt, Irr, Ispmt, Mduration, Mirr, Nominal,
        Nper, Npv, Oddfprice, Oddfyield, Oddlprice, Oddlyield, Pduration, Pmt, Ppmt, Price,
        Pricedisc, Pricemat, Pv, Rate, Received, Rri, Sln, Syd, Tbilleq, Tbillprice, Tbillyield,
        Vdb, Xirr, Xnpv, Yield, Yielddisc, Yieldmat,
    };
    let mut host = CallHost::new_array(session, sheet, address, args, args.len());
    let result = match function {
        Euroconvert => elementwise::execute(&mut host, address, euro::EuroKernel),
        Fv | Pv | Pmt | Nper | Ipmt | Ppmt | Rate | DollarDe | DollarFr | Fixed | Dollar => {
            elementwise::execute(&mut host, address, scalar::ScalarFinance(function))
        }
        Npv | Irr | Mirr => cashflow::execute(&mut host, address, function),
        Amordegrc | Amorlinc | Oddfprice | Oddfyield | Oddlprice | Oddlyield => {
            odd::execute(&mut host, address, function)
        }
        Accrint | Accrintm | Coupdaybs | Coupdays | Coupdaysnc | Coupncd | Coupnum | Couppcd
        | Disc | Duration | Intrate | Mduration | Price | Pricedisc | Pricemat | Received
        | Tbilleq | Tbillprice | Tbillyield | Yield | Yielddisc | Yieldmat => {
            securities::execute(&mut host, address, function)
        }
        Cumipmt | Cumprinc | Db | Ddb | Effect | Fvschedule | Ispmt | Nominal | Pduration | Rri
        | Sln | Syd | Vdb | Xirr | Xnpv => modern::execute(&mut host, address, function),
    };
    function_value(result)
}

/// Preserve each financial calculation's limit diagnosis alongside kernel failures.
pub(super) fn calculation_error<E: Into<FunctionError>>(
    host: &CallHost<'_, '_>,
    error: FinancialCalculationError<E>,
    limit: EvaluationReasonError,
) -> FunctionError {
    match error {
        FinancialCalculationError::Spreadsheet(error) => error.into(),
        FinancialCalculationError::Operational(error) => error.into(),
        FinancialCalculationError::ComputationalLimit => {
            host.unsupported(CapabilityId::FunctionAdapter, limit)
        }
    }
}
