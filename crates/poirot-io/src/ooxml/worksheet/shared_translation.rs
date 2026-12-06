//! Translate a shared formula's A1 tokens while retaining its source spelling.
use crate::{CellAddress, MAX_COLUMNS, MAX_ROWS};
use poirot_parsing::formula::classified::{CellCoordinates, cell_prefix};

/// A row or column endpoint in a complete whole-axis reference.
enum Axis {
    Column(u32, bool),
    Row(u32, bool),
}

impl Axis {
    fn parse(token: &str) -> Option<Self> {
        let absolute = token.starts_with('$');
        let value = token.strip_prefix('$').unwrap_or(token);
        if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            let one_based = value.bytes().try_fold(0u32, |index, byte| {
                // SAFETY: the preceding all check proves each uppercase byte lies in A..=Z.
                index
                    .checked_mul(26)?
                    .checked_add(u32::from(byte.to_ascii_uppercase() - b'A') + 1)
            })?;
            let index = one_based.checked_sub(1).filter(|&n| n < MAX_COLUMNS)?;
            return Some(Self::Column(index, absolute));
        }
        let one_based = value.parse::<u32>().ok()?;
        let index = one_based.checked_sub(1).filter(|&n| n < MAX_ROWS)?;
        Some(Self::Row(index, absolute))
    }

    fn write(&self, output: &mut String, original: &str, column_delta: i64, row_delta: i64) {
        let (index, absolute, delta, limit) = match *self {
            Self::Column(index, absolute) => (index, absolute, column_delta, MAX_COLUMNS),
            Self::Row(index, absolute) => (index, absolute, row_delta, MAX_ROWS),
        };
        let Some(target) = shift(index, absolute, delta, limit) else {
            output.push_str("#REF!");
            return;
        };
        if target == index {
            output.push_str(original);
        } else if matches!(self, Self::Column(..)) {
            write_column(output, target);
        } else {
            // SAFETY: widening a u32 to u64 leaves room to add one.
            output.push_str(&(u64::from(target) + 1).to_string());
        }
    }
}

/// Apply the follower's displacement to relative references, as described by
/// ECMA-376 Part 1 §18.3.1.40. Formula text can contain unsupported syntax, so
/// recognize reference tokens independently of whole-expression parsing.
/// <https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.spreadsheet.cellformula>
pub(super) fn translate(source: &str, master: CellAddress, follower: CellAddress) -> String {
    // SAFETY: both operands are widened from u32, so their difference fits within i64.
    let column_delta = i64::from(follower.col) - i64::from(master.col);
    // SAFETY: both operands are widened from u32, so their difference fits within i64.
    let row_delta = i64::from(follower.row) - i64::from(master.row);
    let mut output = String::with_capacity(source.len());
    let mut tail = source;
    let mut qualified = false;
    while let Some(first) = tail.chars().next() {
        let follows_qualifier = std::mem::take(&mut qualified);
        if matches!(first, '"' | '\'') {
            let rest = after_quoted(tail, first);
            copy_prefix(&mut output, tail, rest);
            tail = rest;
            continue;
        }
        if first == '[' {
            let rest = after_brackets(tail);
            copy_prefix(&mut output, tail, rest);
            tail = rest;
            continue;
        }
        let (word, rest) = word(tail);
        if word.is_empty() {
            let rest = tail.strip_prefix(first).unwrap_or_default();
            output.push(first);
            qualified = first == '!' || (follows_qualifier && first.is_whitespace());
            tail = rest;
            continue;
        }
        // A range endpoint following a qualifier already belongs to that sheet.
        if !follows_qualifier && let Some(after) = after_sheet_span(rest) {
            copy_prefix(&mut output, tail, after);
            tail = after;
            qualified = true;
            continue;
        }
        if rest.starts_with(['!', '[']) {
            output.push_str(word);
            tail = rest;
            continue;
        }
        if let Some(after) = write_axis_pair(
            &mut output,
            word,
            rest,
            follows_qualifier,
            column_delta,
            row_delta,
        ) {
            tail = after;
            continue;
        }
        if let Some((_, coordinates)) = cell_prefix(tail) {
            write_cell(&mut output, word, coordinates, column_delta, row_delta);
        } else {
            output.push_str(word);
        }
        tail = rest;
    }
    output
}

fn word(source: &str) -> (&str, &str) {
    let end = source
        .find(|c: char| !c.is_alphanumeric() && !matches!(c, '_' | '.' | '$' | '\\'))
        .unwrap_or(source.len());
    // SAFETY: the end is either the byte length or a character boundary from find.
    source.split_at(end)
}

fn after_quoted(mut source: &str, quote: char) -> &str {
    source = source.strip_prefix(quote).unwrap_or_default();
    while let Some((_, after)) = source.split_once(quote) {
        if let Some(rest) = after.strip_prefix(quote) {
            source = rest;
        } else {
            return after;
        }
    }
    ""
}

fn after_brackets(source: &str) -> &str {
    let Some(source) = source.strip_prefix('[') else {
        return source;
    };
    let mut depth = 1usize;
    let mut characters = source.char_indices();
    while let Some((offset, character)) = characters.next() {
        match character {
            // SAFETY: depth cannot exceed the processed byte count of this string.
            '[' => depth += 1,
            ']' => {
                // SAFETY: the scanner starts at an opening bracket and returns at depth zero.
                depth -= 1;
                if depth == 0 {
                    // SAFETY: offset comes from char_indices for an ASCII closing bracket.
                    return &source[offset + 1..];
                }
            }
            '\'' => {
                // In structured column specifiers, a preceding apostrophe escapes a bracket.
                characters.next();
            }
            _ => {}
        }
    }
    ""
}

fn after_sheet_span(source: &str) -> Option<&str> {
    let after_colon = source.strip_prefix(':')?;
    after_sheet_qualifier(after_colon)
}

/// Find the address after a bare, quoted, or external sheet qualifier.
fn after_sheet_qualifier(source: &str) -> Option<&str> {
    let sheet = if source.starts_with('[') {
        after_brackets(source)
    } else {
        source
    };
    let endpoint = if sheet.starts_with('\'') {
        after_quoted(sheet, '\'')
    } else {
        let (token, after) = word(sheet);
        if token.is_empty() {
            return None;
        }
        after
    };
    endpoint.strip_prefix('!')
}

fn write_axis_pair<'a>(
    output: &mut String,
    first: &str,
    after_first: &'a str,
    follows_qualifier: bool,
    column_delta: i64,
    row_delta: i64,
) -> Option<&'a str> {
    let after_colon = after_first.trim_start().strip_prefix(':')?.trim_start();
    let last_source = if follows_qualifier {
        after_sheet_qualifier(after_colon).map_or(after_colon, str::trim_start)
    } else {
        after_colon
    };
    let (last, rest) = word(last_source);
    if rest.starts_with(['!', '[', ':']) {
        return None;
    }
    let left = Axis::parse(first)?;
    let right = Axis::parse(last)?;
    if !matches!(
        (&left, &right),
        (Axis::Column(..), Axis::Column(..)) | (Axis::Row(..), Axis::Row(..))
    ) {
        return None;
    }
    left.write(output, first, column_delta, row_delta);
    copy_prefix(output, after_first, last_source);
    right.write(output, last, column_delta, row_delta);
    Some(rest)
}

fn copy_prefix(output: &mut String, source: &str, suffix: &str) {
    if let Some(prefix) = source
        .len()
        .checked_sub(suffix.len())
        .and_then(|end| source.get(..end))
    {
        output.push_str(prefix);
    }
}

fn shift(index: u32, absolute: bool, delta: i64, limit: u32) -> Option<u32> {
    let value = i64::from(index).checked_add(if absolute { 0 } else { delta })?;
    u32::try_from(value).ok().filter(|&value| value < limit)
}

fn write_cell(
    output: &mut String,
    original: &str,
    at: CellCoordinates,
    column_delta: i64,
    row_delta: i64,
) {
    let Some(col) = shift(at.column, at.column_absolute, column_delta, MAX_COLUMNS) else {
        output.push_str("#REF!");
        return;
    };
    let Some(row) = shift(at.row, at.row_absolute, row_delta, MAX_ROWS) else {
        output.push_str("#REF!");
        return;
    };
    if col == at.column && row == at.row {
        output.push_str(original);
        return;
    }

    let original = original.trim_start_matches('$');
    let boundary = original
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(original.len());
    // SAFETY: boundary comes from find or the byte length, both UTF-8 boundaries.
    let (column, row_part) = original.split_at(boundary);
    if at.column_absolute {
        output.push('$');
    }
    if col == at.column {
        output.push_str(column);
    } else {
        write_column(output, col);
    }
    if row == at.row {
        output.push_str(row_part);
    } else {
        // SAFETY: widening a u32 to u64 leaves room to add one.
        output.push_str(&(u64::from(row) + 1).to_string());
    }
}

fn write_column(output: &mut String, col: u32) {
    if let Some(prefix) = (col / 26).checked_sub(1) {
        write_column(output, prefix);
    }
    // SAFETY: col % 26 is in 0..=25 and adding an ASCII A yields an ASCII letter.
    output.push(char::from(b'A' + (col % 26) as u8));
}
