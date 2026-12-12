//! Fixed-rate euro conversion using typed broadcast argument roles.
use crate::eval::adapters::elementwise::{
    Broadcast, Kernel, MemberContext, NumericParameter, NumericSignature, Optional,
};
use crate::eval::host::ArgumentCoercion;
use crate::eval::values::{FunctionResult, VALUE_ERROR};
use crate::model::CellValue;
use crate::model::CellValue::{Error, Number};
use poirot_functions::financial::euro::{EuroCurrency, euro_convert};

/// Admit a three-letter ISO currency code from one broadcast member.
fn currency(
    context: &mut MemberContext<'_, '_, '_>,
    role: &Broadcast,
) -> FunctionResult<EuroCurrency> {
    let operand = role.read(context)?;
    if let Error(error) = operand.value {
        return Err(error.into());
    }
    let text = operand.value.text_ref().ok_or(VALUE_ERROR)?;
    if text.len_units() != 3 {
        return Err(VALUE_ERROR.into());
    }
    EuroCurrency::parse(&ArgumentCoercion::new(context.host).project_text(text)?)
        .ok_or(VALUE_ERROR.into())
}

/// EUROCONVERT kernel that broadcasts amounts, currency codes, and precision options together.
/// It converts those distinct roles before applying the independent euro conversion rules.
pub(super) struct EuroKernel;

impl Kernel for EuroKernel {
    type Signature = (
        Broadcast,
        Broadcast,
        Broadcast,
        Optional<Broadcast>,
        Optional<Broadcast>,
    );

    fn apply(
        &self,
        context: &mut MemberContext<'_, '_, '_>,
        arguments: &Self::Signature,
    ) -> FunctionResult<CellValue> {
        let number = NumericSignature::new(&[NumericParameter::required()])
            .numbers_roles(context, [Some(arguments.0)])?
            .get(0)?;
        let source = currency(context, &arguments.1)?;
        let target = currency(context, &arguments.2)?;
        let full = NumericSignature::new(&[NumericParameter::boolean_default(false)])
            .numbers_roles(context, [arguments.3.0])?
            .get(0)?
            != 0.0;
        let triangulation = if let Some(role) = arguments.4.0 {
            if role.read(context)?.missing {
                None
            } else {
                Some(
                    NumericSignature::new(&[NumericParameter::required()])
                        .numbers_roles(context, [Some(role)])?
                        .get(0)?,
                )
            }
        } else {
            None
        };
        euro_convert(number, source, target, full, triangulation)
            .map(Number)
            .map_err(Into::into)
    }
}
