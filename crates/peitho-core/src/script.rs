/// Characters belonging to neither font script: variation selectors and joiners.
///
/// This is the set skipped inline by `pptx::capture::collect_characters`.
/// Wire that attested function to this helper at its next attested change;
/// the parity test exercises its real font probe plan in the meantime.
pub(crate) fn script_neutral(character: char) -> bool {
    matches!(character, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' | '\u{200c}' | '\u{200d}')
}

#[cfg(test)]
#[path = "script_tests.rs"]
mod tests;
