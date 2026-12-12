//! Segmented SST accounting; totals accumulate while active lookup sizes replace.
use super::checks::{check, u32at};
use super::preflight_error::PreflightError;
use super::record::Record;
use super::resource_budget::ResourceBudget;
use crate::{BiffResource, BiffStructureError, ExcelText};

/// Validated shared-string counts and sizes used to admit backend decoding.
#[derive(Default)]
pub(super) struct SstAccounting {
    /// Per-string storage claims recovered without constructing decoded values.
    pub(super) sizes: Vec<usize>,
    /// Number of shared strings inspected.
    pub(super) strings: usize,
    /// Combined admitted shared-string storage estimate.
    pub(super) string_bytes: usize,
}

/// Budgeted cursor over SST continuation payloads and encoding boundaries.
struct Segments<'a> {
    current: &'a [u8],
    rest: std::slice::Iter<'a, Record<'a>>,
}

impl Segments<'_> {
    fn advance(&mut self) -> bool {
        let Some(record) = self.rest.next() else {
            return false;
        };
        self.current = record.data;
        true
    }

    fn byte(&mut self) -> Result<u8, PreflightError> {
        if self.current.is_empty() && !self.advance() {
            return Err(PreflightError::Malformed(
                BiffStructureError::TruncatedSharedString,
            ));
        }
        let (&b, rest) = self.current.split_first().ok_or(PreflightError::Malformed(
            BiffStructureError::EmptyStringContinuation,
        ))?;
        self.current = rest;
        Ok(b)
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], PreflightError> {
        let mut bytes = [0; N];
        for byte in &mut bytes {
            *byte = self.byte()?;
        }
        Ok(bytes)
    }

    // A continuation inside the character payload starts with a fresh encoding flag.
    fn characters(
        &mut self,
        mut left: usize,
        mut wide: bool,
        mut units: Option<&mut Vec<u16>>,
    ) -> Result<(), PreflightError> {
        while left > 0 {
            if self.current.is_empty() {
                if !self.advance() {
                    return Err(PreflightError::Malformed(
                        BiffStructureError::TruncatedStringCharacters,
                    ));
                }
                wide = self.byte()? & 1 != 0;
            }
            let width = if wide { 2 } else { 1 };
            let take = left.min(self.current.len() / width);
            if take == 0 {
                return Err(PreflightError::Malformed(
                    BiffStructureError::SplitUtf16CodeUnit,
                ));
            }
            // SAFETY: take is at most current.len() / width, and width is 1 or 2.
            let (data, rest) = self.current.split_at(take * width);
            self.current = rest;
            if let Some(units) = &mut units {
                if wide {
                    units.extend(
                        data.as_chunks::<2>()
                            .0
                            .iter()
                            .copied()
                            .map(u16::from_le_bytes),
                    );
                } else {
                    units.extend(data.iter().copied().map(u16::from));
                }
            }
            left -= take;
        }
        Ok(())
    }

    fn skip(&mut self, mut n: usize) -> Result<(), PreflightError> {
        while n > 0 {
            if self.current.is_empty() && !self.advance() {
                return Err(PreflightError::Malformed(
                    BiffStructureError::TruncatedStringExtension,
                ));
            }
            let k = n.min(self.current.len());
            // SAFETY: k is at most the length of current.
            self.current = &self.current[k..];
            n -= k;
        }
        Ok(())
    }
}

/// Decode the same record chain admitted by preflight, preserving UTF-16 units.
pub(in crate::xls) fn decode_sst(
    rs: &[Record<'_>],
    budget: ResourceBudget,
) -> Result<Vec<ExcelText>, PreflightError> {
    let mut strings = Vec::new();
    SstAccounting::default().scan(rs, budget, Some(&mut strings))?;
    Ok(strings)
}

impl SstAccounting {
    /// Inspect framing and resource claims, optionally collecting decoded strings.
    pub(super) fn scan(
        &mut self,
        rs: &[Record<'_>],
        budget: ResourceBudget,
        mut output: Option<&mut Vec<ExcelText>>,
    ) -> Result<(), PreflightError> {
        self.sizes.clear();
        let (missing, truncated) = if output.is_some() {
            (
                BiffStructureError::MissingSst,
                BiffStructureError::TruncatedSstCounts,
            )
        } else {
            (
                BiffStructureError::MissingSstRecord,
                BiffStructureError::TruncatedInteger,
            )
        };
        let (first, rest) = rs.split_first().ok_or(PreflightError::Malformed(missing))?;
        let first = first.data;
        let unique = u32at(first, 4).map_err(|_| PreflightError::Malformed(truncated))? as usize;
        check(
            BiffResource::SstUniqueStringClaim,
            unique as u64,
            budget.max_strings as u64,
        )?;
        check(
            BiffResource::SstContinuationRecords,
            rest.len() as u64,
            budget.max_continuations as u64,
        )?;
        let mut cursor = Segments {
            current: first.get(8..).ok_or(PreflightError::Malformed(
                BiffStructureError::TruncatedSstCounts,
            ))?,
            rest: rest.iter(),
        };
        // Account for actual strings through the record chain, preserving the
        // historical tolerance for inaccurate SST counts.
        loop {
            if cursor.current.is_empty() {
                if !cursor.advance() {
                    break;
                }
                if cursor.current.is_empty() {
                    continue;
                }
            }
            let chars = usize::from(u16::from_le_bytes(cursor.bytes()?));
            let flags = cursor.byte()?;
            check(
                BiffResource::SharedStringCharacters,
                chars as u64,
                budget.max_string_chars as u64,
            )?;
            let runs = if flags & 8 != 0 {
                usize::from(u16::from_le_bytes(cursor.bytes()?))
            } else {
                0
            };
            let ext = if flags & 4 != 0 {
                u32::from_le_bytes(cursor.bytes()?) as usize
            } else {
                0
            };
            check(
                BiffResource::StringExtensionBytes,
                ext as u64,
                budget.max_string_bytes as u64,
            )?;
            let mut units = output.as_ref().map(|_| Vec::with_capacity(chars));
            cursor.characters(chars, flags & 1 != 0, units.as_mut())?;
            cursor.skip(runs * 4)?;
            cursor.skip(ext)?;
            let bytes = chars * 4;
            self.account(bytes, budget)?;
            if let (Some(strings), Some(units)) = (&mut output, units) {
                strings.push(ExcelText::from_units(units));
            } else {
                self.sizes.push(bytes);
            }
        }
        Ok(())
    }

    fn account(&mut self, bytes: usize, budget: ResourceBudget) -> Result<(), PreflightError> {
        self.strings = self.strings.saturating_add(1);
        check(
            BiffResource::DecodedStrings,
            self.strings as u64,
            budget.max_strings as u64,
        )?;
        self.string_bytes =
            self.string_bytes
                .checked_add(bytes)
                .ok_or(PreflightError::Representation(
                    crate::BiffRepresentationError::DecodedStringBytesOverflow,
                ))?;
        check(
            BiffResource::DecodedStringBytes,
            self.string_bytes as u64,
            budget.max_string_bytes as u64,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_tables_replace_sizes_and_accumulate_limits() {
        let record = Record {
            id: 0xfc,
            at: 0,
            data: &[1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 65],
        };
        let mut plan = SstAccounting::default();
        let budget = ResourceBudget {
            max_string_bytes: 8,
            ..ResourceBudget::default()
        };
        plan.scan(&[record], budget, None).unwrap();
        plan.scan(&[record], budget, None).unwrap();
        assert_eq!(plan.sizes, [4]);
        assert_eq!((plan.strings, plan.string_bytes), (2, 8));
        assert!(matches!(
            plan.scan(&[record], budget, None),
            Err(PreflightError::Resource {
                resource: BiffResource::DecodedStringBytes,
                requested: 12,
                limit: 8
            })
        ));
    }

    #[test]
    fn both_passes_reject_a_partial_wide_character() {
        let record = Record {
            id: 0xfc,
            at: 0,
            data: &[1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 65],
        };
        let budget = ResourceBudget::default();
        for result in [
            SstAccounting::default().scan(&[record], budget, None),
            decode_sst(&[record], budget).map(drop),
        ] {
            assert!(matches!(
                result,
                Err(PreflightError::Malformed(
                    BiffStructureError::SplitUtf16CodeUnit
                ))
            ));
        }
    }

    #[test]
    fn raw_sst_units_and_compression_switch_do_not_repair_surrogates() {
        let first = [3, 0, 0, 0, 3, 0, 0, 0, 2, 0, 1, 0x3d, 0xd8];
        let next = [1, 0, 0xde, 1, 0, 1, 0x3d, 0xd8, 1, 0, 0, 65];
        let rs = [
            Record {
                id: 0xfc,
                at: 0,
                data: &first,
            },
            Record {
                id: 0x3c,
                at: 18,
                data: &next,
            },
        ];
        let strings = decode_sst(&rs, ResourceBudget::default()).unwrap();
        assert_eq!(strings[0].units(), &[0xd83d, 0xde00]);
        assert_eq!(strings[1].units(), &[0xd83d]);
        assert_eq!(strings[2].units(), &[65]);
        let budget = ResourceBudget {
            max_string_chars: 1,
            ..ResourceBudget::default()
        };
        assert!(matches!(
            decode_sst(&rs, budget),
            Err(PreflightError::Resource {
                resource: BiffResource::SharedStringCharacters,
                ..
            })
        ));
    }
}
