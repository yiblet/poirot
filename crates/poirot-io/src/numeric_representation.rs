//! Pure finite-only XLSX admission, shared by plan and serializer defenses.
use crate::IoError;
use crate::data::{CellRef, CellValueRef};
use crate::{CellAddress, FiniteNumericRepresentationPolicy, NumericFileFormat, NumericLocation};
/// Finite numeric representation contract enforced by this file adapter.
pub(super) const POLICY: FiniteNumericRepresentationPolicy =
    FiniteNumericRepresentationPolicy::DecimalRoundTripFinite;
/// Validate one source number before target-format serialization.
pub(super) fn check(sheet: &str, address: CellAddress, cell: CellRef<'_>) -> Result<(), IoError> {
    if let CellValueRef::Number(number) = cell.value {
        POLICY
            .check(
                number,
                NumericFileFormat::Xlsx,
                NumericLocation {
                    sheet: sheet.into(),
                    address,
                    formula_cache: cell.formula.is_some(),
                },
            )
            .map_err(IoError::NumericFidelity)?;
    }
    Ok(())
}
