//! The shared PPTX link decision, before relationship-target encoding.

use url::{ParseError, Url};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    External(Url),
    PlainText,
}

/// Relative and fragment-only references have no PPTX target. Malformed
/// absolute URLs remain errors rather than silently losing their links.
pub fn classify_link(href: &str) -> Result<LinkTarget, ParseError> {
    match Url::parse(href) {
        Ok(url) => Ok(LinkTarget::External(url)),
        Err(ParseError::RelativeUrlWithoutBase) => Ok(LinkTarget::PlainText),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_links_and_plain_text_references_share_one_decision() {
        for href in [
            "",
            "#part",
            "../deck",
            "/deck",
            "//example.com/deck",
            "?q=deck",
        ] {
            assert_eq!(classify_link(href).unwrap(), LinkTarget::PlainText);
        }
        for href in [
            "https://example.com/#part",
            "mailto:a@example.com",
            "tel:123",
            "custom:target",
        ] {
            assert!(matches!(
                classify_link(href).unwrap(),
                LinkTarget::External(_)
            ));
        }
        assert!(classify_link("https://[").is_err());
    }
}
