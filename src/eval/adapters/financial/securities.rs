//! Date-aware rectangular lifting for documented security calculations.
use crate::eval::adapters::elementwise::{
    self, Broadcast, Kernel, MemberContext, NumericParameter, Variadic,
};
use crate::eval::functions::registry::FinancialFunction;
use crate::eval::host::CallHost;
use crate::eval::limits::EvaluationReasonError;
use crate::eval::values::{FunctionResult, VALUE_ERROR, Value};
use crate::model::CellValue::Number;
use crate::model::{CellAddress, CellValue};
use poirot_functions::coercion::date_time::CalendarEpoch;
use poirot_functions::financial::securities::{
    self as kernel, Basis, Bond, Day, DiscountOperation as Discount, Frequency,
    MaturityOperation as Maturity, TreasuryOperation as Treasury,
};

/// Adapts coupon, bond, and other security functions to shared broadcast execution.
/// The workbook epoch and parameter table supply date conversion and validated frequency or basis choices.
struct SecurityKernel {
    function: FinancialFunction,
    epoch: CalendarEpoch,
}

impl Kernel for SecurityKernel {
    type Signature = Variadic<Broadcast>;

    fn apply(
        &self,
        context: &mut MemberContext<'_, '_, '_>,
        arguments: &Self::Signature,
    ) -> FunctionResult<CellValue> {
        use FinancialFunction::{
            Accrint, Accrintm, Coupdaybs, Coupdays, Coupdaysnc, Coupncd, Coupnum, Couppcd, Disc,
            Duration, Intrate, Mduration, Price, Pricedisc, Pricemat, Received, Tbilleq,
            Tbillprice, Tbillyield, Yield, Yielddisc, Yieldmat,
        };
        let function = self.function;
        let epoch = self.epoch;
        let parameters: &[NumericParameter] = match function {
            Coupdaybs | Coupdays | Coupdaysnc | Coupncd | Coupnum | Couppcd => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required().integer_choices(&[1, 2, 4]),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ],
            Price | Yield => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required().integer_choices(&[1, 2, 4]),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ],
            Duration | Mduration => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::required().integer_choices(&[1, 2, 4]),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ],
            Accrint => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::constant(1000.0),
                NumericParameter::required().integer_choices(&[1, 2, 4]),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
                NumericParameter::boolean_default(true),
            ],
            Accrintm => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::constant(1000.0),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ],
            Pricemat | Yieldmat => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ],
            Tbilleq | Tbillprice | Tbillyield => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
            ],
            Disc | Intrate | Pricedisc | Received | Yielddisc => &[
                NumericParameter::calendar_date(),
                NumericParameter::calendar_date(),
                NumericParameter::required(),
                NumericParameter::required(),
                NumericParameter::constant(0.0).integer_choices(&[0, 1, 2, 3, 4]),
            ],
            _ => return Err(VALUE_ERROR.into()),
        };
        let values = arguments.numbers(context, parameters)?;
        let host = &mut *context.host;
        let first = Day::from_serial(values.get(0)?, epoch)?;
        let second = Day::from_serial(values.get(1)?, epoch)?;
        let n = |index| values.get(index);
        let value = match function {
            Coupdaybs | Coupdays | Coupdaysnc | Coupncd | Coupnum | Couppcd => {
                let frequency = Frequency::from_number(n(2)?)?;
                let basis = Basis::from_number(n(3)?)?;
                let period = kernel::coupon_period(first, second, frequency, basis)?;
                match function {
                    Coupdaybs => period.accrued,
                    Coupdays => period.denominator,
                    Coupdaysnc => period.remaining,
                    Coupncd => period.next.serial(epoch),
                    Coupnum => f64::from(period.count),
                    _ => period.previous.serial(epoch),
                }
            }
            Price | Yield | Duration | Mduration => {
                let rate = n(2)?;
                let value = n(3)?;
                let duration = matches!(function, Duration | Mduration);
                let redemption = if duration { 100.0 } else { n(4)? };
                let frequency = Frequency::from_number(n(if duration { 4 } else { 5 })?)?;
                let basis = Basis::from_number(n(if duration { 5 } else { 6 })?)?;
                let bond = Bond::new(first, second, rate, redemption, frequency, basis)?;
                match function {
                    Price => bond.price(value)?,
                    Duration => bond.duration(value)?,
                    Mduration => bond.modified_duration(value)?,
                    _ => bond
                        .yield_rate(value, |work| host.charge_work(work))
                        .map_err(|error| {
                            super::dispatch::calculation_error(
                                host,
                                error,
                                EvaluationReasonError::BondYieldExceedsItsNumericalEnvelope,
                            )
                        })?,
                }
            }
            Accrint => {
                let settlement = Day::from_serial(values.get(2)?, epoch)?;
                let rate = values.get(3)?;
                let par = values.get(4)?;
                let frequency = Frequency::from_number(values.get(5)?)?;
                let basis = Basis::from_number(values.get(6)?)?;
                let from_issue = values.get(7)? != 0.0;
                kernel::accrued_interest(
                    first,
                    second,
                    settlement,
                    rate,
                    par,
                    frequency,
                    basis,
                    from_issue,
                    |work| host.charge_work(work),
                )
                .map_err(|error| {
                    super::dispatch::calculation_error(
                        host,
                        error,
                        EvaluationReasonError::AccruedInterestExceedsItsQuasiCouponEnvelope,
                    )
                })?
            }
            Accrintm => kernel::accrued_at_maturity(
                first,
                second,
                n(2)?,
                n(3)?,
                Basis::from_number(n(4)?)?,
            )?,
            Pricemat | Yieldmat => {
                let issue = Day::from_serial(values.get(2)?, epoch)?;
                let rate = values.get(3)?;
                let value = values.get(4)?;
                let basis = Basis::from_number(values.get(5)?)?;
                kernel::maturity_security(
                    first,
                    second,
                    issue,
                    rate,
                    value,
                    basis,
                    if function == Pricemat {
                        Maturity::Price
                    } else {
                        Maturity::Yield
                    },
                )?
            }
            Tbilleq | Tbillprice | Tbillyield => kernel::treasury(
                first,
                second,
                n(2)?,
                match function {
                    Tbilleq => Treasury::Equivalent,
                    Tbillprice => Treasury::Price,
                    _ => Treasury::Yield,
                },
            )?,
            Disc | Intrate | Pricedisc | Received | Yielddisc => kernel::discount(
                first,
                second,
                n(2)?,
                n(3)?,
                Basis::from_number(n(4)?)?,
                match function {
                    Disc => Discount::Discount,
                    Pricedisc => Discount::Price,
                    Received => Discount::Received,
                    _ => Discount::Yield,
                },
            )?,
            _ => return Err(VALUE_ERROR.into()),
        };
        Ok(Number(value))
    }
}

/// Coerce security inputs, publish lifted outputs and retain operational work failures.
pub(super) fn execute(
    host: &mut CallHost<'_, '_>,
    address: CellAddress,
    function: FinancialFunction,
) -> FunctionResult<Value> {
    let epoch = crate::eval::host::ContextReads::new(host).calendar_epoch();
    elementwise::execute(host, address, SecurityKernel { function, epoch })
}
