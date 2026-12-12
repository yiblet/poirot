//! Date-aware rectangular operands for irregular coupons and French depreciation.
use crate::eval::adapters::elementwise::{
    self, Broadcast, Kernel, MemberContext, NumericParameter, NumericSignature, Variadic,
};
use crate::eval::functions::registry::FinancialFunction;
use crate::eval::host::CallHost;
use crate::eval::limits::EvaluationReasonError::IrregularFinancialCalculationExceedsItsWorkEnvelope as IRREGULAR_LIMIT;
use crate::eval::values::{FunctionResult, Value};
use crate::model::CellValue::Number;
use crate::model::{CellAddress, CellValue};
use poirot_functions::coercion::date_time::CalendarEpoch;
use poirot_functions::financial::{
    odd::{self as kernel, Amortization, OddFirst, OddLast},
    securities::{Basis, Day, Frequency},
};

/// Adapts irregular-coupon and amortization functions to broadcast execution.
/// It converts date and numeric parameters under the workbook epoch before calling independent financial algorithms.
struct OddKernel {
    function: FinancialFunction,
    epoch: CalendarEpoch,
}

impl Kernel for OddKernel {
    type Signature = Variadic<Broadcast>;

    fn apply(
        &self,
        context: &mut MemberContext<'_, '_, '_>,
        arguments: &Self::Signature,
    ) -> FunctionResult<CellValue> {
        use FinancialFunction::{Amordegrc, Amorlinc, Oddfprice, Oddfyield, Oddlprice};
        let function = self.function;
        let epoch = self.epoch;
        let amortization = matches!(function, Amordegrc | Amorlinc);
        let parameters: &[NumericParameter] = if amortization {
            &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ]
        } else if matches!(function, Oddfprice | Oddfyield) {
            &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required().integer_choices(&[1, 2, 4]),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ]
        } else {
            &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required().integer_choices(&[1, 2, 4]),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ]
        };
        let values = if amortization {
            NumericSignature::new(parameters).numbers_roles(
                context,
                [
                    arguments.get(1),
                    arguments.get(2),
                    arguments.get(0),
                    arguments.get(3),
                    arguments.get(4),
                    arguments.get(5),
                    arguments.get(6),
                ],
            )?
        } else {
            arguments.numbers(context, parameters)?
        };
        let host = &mut *context.host;
        let date = |index| -> FunctionResult<Day> {
            Day::from_serial(values.get(index)?, epoch).map_err(Into::into)
        };
        let value = if matches!(function, Amordegrc | Amorlinc) {
            let purchased = date(0)?;
            let first = date(1)?;
            let cost = values.get(2)?;
            let salvage = values.get(3)?;
            let period = values.get(4)?;
            let rate = values.get(5)?;
            let basis = Basis::from_number(values.get(6)?)?;
            kernel::amortization(
                cost,
                purchased,
                first,
                salvage,
                period,
                rate,
                basis,
                if function == Amorlinc {
                    Amortization::Linear
                } else {
                    Amortization::Declining
                },
                |work| host.charge_work(work),
            )
            .map_err(|e| super::dispatch::calculation_error(host, e, IRREGULAR_LIMIT))?
        } else {
            let settlement = date(0)?;
            let maturity = date(1)?;
            let issue = date(2)?;
            let first = if matches!(function, Oddfprice | Oddfyield) {
                Some(date(3)?)
            } else {
                None
            };
            let start = if first.is_some() { 4 } else { 3 };
            let rate = values.get(start)?;
            let value = values.get(start + 1)?;
            let redemption = values.get(start + 2)?;
            let frequency = Frequency::from_number(values.get(start + 3)?)?;
            let basis = Basis::from_number(values.get(start + 4)?)?;
            if let Some(first) = first {
                let bond = OddFirst::new(
                    settlement,
                    maturity,
                    issue,
                    first,
                    rate,
                    redemption,
                    frequency,
                    basis,
                    |work| host.charge_work(work),
                )
                .map_err(|e| super::dispatch::calculation_error(host, e, IRREGULAR_LIMIT))?;
                if function == Oddfprice {
                    bond.price(value)?
                } else {
                    bond.yield_rate(value, |work| host.charge_work(work))
                        .map_err(|e| super::dispatch::calculation_error(host, e, IRREGULAR_LIMIT))?
                }
            } else {
                let bond = OddLast::new(
                    settlement,
                    maturity,
                    issue,
                    rate,
                    redemption,
                    frequency,
                    basis,
                    |work| host.charge_work(work),
                )
                .map_err(|e| super::dispatch::calculation_error(host, e, IRREGULAR_LIMIT))?;
                if function == Oddlprice {
                    bond.price(value)?
                } else {
                    bond.yield_rate(value)?
                }
            }
        };
        Ok(Number(value))
    }
}

/// Coerce rectangular inputs, retain date context reads, and publish lifted numerical results.
pub(super) fn execute(
    host: &mut CallHost<'_, '_>,
    address: CellAddress,
    function: FinancialFunction,
) -> FunctionResult<Value> {
    let epoch = crate::eval::host::ContextReads::new(host).calendar_epoch();
    elementwise::execute(host, address, OddKernel { function, epoch })
}
