use crate::TableFilterOperator;

/// One numeric comparison in a custom AutoFilter.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TableCustomFilter {
    /// Explicit operator; absence means equality.
    pub operator: Option<TableFilterOperator>,
    /// Finite numeric operand in its original lexical form.
    pub value: String,
}
