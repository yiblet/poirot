use super::interface::{CallContext, FunctionAdapter, FunctionParameters, FunctionValue};
use super::{
    criteria, database, dates, engineering, financial, information, logical, math, matrix,
    reference, search, statistics, text,
};
use crate::eval::functions::registry::{FUNCTION_DESCRIPTORS, FunctionDescriptor, FunctionId};

macro_rules! family_adapter {
    ($adapter:ident, $variant:ident, $execute:path) => {
        #[doc = concat!("Registers and executes the ", stringify!($variant), " builtin family. Other handler families remain available to later adapters in a composed registry.")]
        #[derive(Clone, Copy, Debug, Default)]
        pub struct $adapter;
        impl FunctionAdapter for $adapter {
            fn functions(&self) -> impl Iterator<Item = &'static FunctionDescriptor> {
                FUNCTION_DESCRIPTORS
                    .iter()
                    .filter(|entry| matches!(entry.handler, FunctionId::$variant(_)))
            }
            fn supports(&self, function: FunctionId) -> bool {
                matches!(function, FunctionId::$variant(_))
            }
            fn execute(
                &self,
                context: &mut CallContext<'_, '_>,
                handler: FunctionId,
                parameters: FunctionParameters<'_>,
            ) -> Option<Result<FunctionValue, crate::eval::limits::EvaluationError>> {
                let FunctionId::$variant(function) = handler else {
                    return None;
                };
                Some($execute(
                    context.session,
                    context.target.sheet,
                    context.target.address,
                    function,
                    parameters.0,
                ).map(FunctionValue))
            }
        }
    };
}

family_adapter!(DateAdapter, Date, dates::execution::execute);

family_adapter!(LogicalAdapter, Logical, logical::execution::execute);

family_adapter!(
    StatisticsAdapter,
    Statistics,
    statistics::execution::execute
);

family_adapter!(ReferenceAdapter, Reference, reference::execute);

family_adapter!(SearchAdapter, Search, search::execute);

family_adapter!(
    InformationAdapter,
    Information,
    information::execution::execute
);

family_adapter!(MathAdapter, Math, math::execution::execute);

family_adapter!(TextAdapter, Text, text::execution::execute_function);

family_adapter!(FinancialAdapter, Financial, financial::execute_function);

family_adapter!(
    EngineeringAdapter,
    Engineering,
    engineering::execute_function
);

family_adapter!(MatrixAdapter, Matrix, matrix::execute);

family_adapter!(CriteriaAdapter, Criteria, criteria::execute);

family_adapter!(DatabaseAdapter, Database, database::execute);
