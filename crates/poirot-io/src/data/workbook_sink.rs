use super::workbook_record::WorkbookRecord;

/// Receives decoded workbook records for caller-selected storage.
///
/// Processing stops at the first codec or sink error. A sink can have received
/// earlier records when import fails.
pub trait WorkbookSink {
    /// Error returned by the caller's storage or processing.
    type Error;
    /// Receive one decoded record in workbook order.
    fn record(&mut self, record: WorkbookRecord) -> Result<(), Self::Error>;
}
