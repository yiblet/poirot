/// Find the first character forbidden by XML 1.0 (section 2.2, `Char`).
pub(crate) fn first_forbidden(value: &str) -> Option<char> {
    value.chars().find(|&character| {
        !matches!(character, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
    })
}
