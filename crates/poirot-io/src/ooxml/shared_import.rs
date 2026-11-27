//! Worksheet-local resolution of shared-formula followers.
use super::shared_translation::translate;
use super::xml::{attr, xml};
use crate::cell::normalize_formula;
use crate::data::SheetSink;
use crate::{CellAddress, IoError, WorkbookReadError};
use quick_xml::events::BytesStart;
use std::collections::BTreeMap;

/// Master sources and followers pending resolution within a worksheet.
#[derive(Default)]
pub(super) struct SharedImport {
    masters: BTreeMap<u32, (CellAddress, String)>,
    followers: Vec<(CellAddress, u32)>,
}
impl SharedImport {
    /// Classify a shared formula using its worksheet-local index and master range.
    pub(super) fn read(
        &mut self,
        address: CellAddress,
        event: &BytesStart<'_>,
        source: String,
    ) -> Result<Option<String>, IoError> {
        let index = attr(event, "si")?
            .ok_or(IoError::Read(WorkbookReadError::MissingSharedFormulaIndex))?
            .parse::<u32>()
            .map_err(xml)?;
        if attr(event, "ref")?.is_some() {
            let source = normalize_formula(source)?;
            self.masters.insert(index, (address, source.clone()));
            Ok(Some(source))
        } else {
            self.followers.push((address, index));
            Ok(None)
        }
    }

    /// Fill followers once actual master coordinates are known, including forward references.
    pub(super) fn finish(self, sheet: &mut impl SheetSink) -> Result<(), IoError> {
        for (address, index) in self.followers {
            let (master, source) = self
                .masters
                .get(&index)
                .ok_or(IoError::Read(WorkbookReadError::SharedFormulaHasNoMaster))?;
            let cell = sheet
                .get_mut(address)
                .ok_or(IoError::Read(WorkbookReadError::MissingSharedFollower))?;
            cell.formula = Some(translate(source, *master, address));
        }
        Ok(())
    }
}
