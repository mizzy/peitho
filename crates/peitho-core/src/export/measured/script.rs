/// Characters belonging to neither font script: variation selectors and joiners.
///
/// Capture font probes and Keynote run classification use this single set.
pub(crate) fn script_neutral(character: char) -> bool {
    matches!(character, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' | '\u{200c}' | '\u{200d}')
}

/// The single Latin / East Asian character classification, shared with the Keynote exporter (#867).
pub(crate) fn east_asian(character: char) -> bool {
    matches!(character, '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{a4cf}' | '\u{a960}'..='\u{a97f}'
        | '\u{ac00}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff01}'..='\u{ffef}' | '\u{16fe0}'..='\u{18dff}'
        | '\u{1aff0}'..='\u{1b2ff}' | '\u{1f200}'..='\u{1f2ff}' | '\u{20000}'..='\u{323af}')
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
