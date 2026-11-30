/// Excel's configured aggregation for a table column's totals row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TotalsRowFunction {
    /// An explicitly disabled aggregate.
    None,
    /// Average of numeric values.
    Average,
    /// Count of nonblank values.
    Count,
    /// Count of numeric values.
    CountNumbers,
    /// Largest numeric value.
    Max,
    /// Smallest numeric value.
    Min,
    /// Sum of numeric values.
    Sum,
    /// Sample standard deviation.
    StandardDeviation,
    /// Sample variance.
    Variance,
    /// An authored totals-row formula.
    Custom,
}
