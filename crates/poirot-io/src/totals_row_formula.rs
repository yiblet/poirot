/// An authored table-column total formula stored in the table definition.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TotalsRowFormula {
    /// Formula text, independent of the formula stored in the worksheet cell.
    pub text: String,
    /// Whether the file explicitly describes an array-style formula.
    pub array: Option<bool>,
}
