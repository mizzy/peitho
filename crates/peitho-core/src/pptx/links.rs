//! The shared PPTX link decision, before relationship-target encoding.

use url::{ParseError, Url};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    External(Url),
    PlainText(PlainTextReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainTextReason {
    Relative,
    UnsupportedScheme,
}

/// Only HTTP(S), mailto and tel URLs become PPTX hyperlinks. Relative references
/// and unsupported schemes stay plain text; malformed absolute URLs remain errors.
pub fn classify_link(href: &str) -> Result<LinkTarget, ParseError> {
    match Url::parse(href) {
        Ok(url) if matches!(url.scheme(), "http" | "https" | "mailto" | "tel") => {
            Ok(LinkTarget::External(url))
        }
        Ok(_) => Ok(LinkTarget::PlainText(PlainTextReason::UnsupportedScheme)),
        Err(ParseError::RelativeUrlWithoutBase) => {
            Ok(LinkTarget::PlainText(PlainTextReason::Relative))
        }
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
            assert_eq!(
                classify_link(href).unwrap(),
                LinkTarget::PlainText(PlainTextReason::Relative)
            );
        }
        for href in [
            "http://example.com/",
            "https://example.com/#part",
            "HTTPS://example.com/",
            "mailto:a@example.com",
            "tel:123",
        ] {
            assert!(matches!(
                classify_link(href).unwrap(),
                LinkTarget::External(_)
            ));
        }
        for href in ["http://[", "https://[", "https://example.com:invalid"] {
            assert!(classify_link(href).is_err(), "{href}");
        }
    }

    #[test]
    fn unsupported_absolute_schemes_are_plain_text() {
        for href in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "file:///tmp/deck.md",
            "data:text/plain,deck",
            "C:/path",
            "custom:target",
            "ftp://example.com/deck",
        ] {
            assert_eq!(
                classify_link(href).unwrap(),
                LinkTarget::PlainText(PlainTextReason::UnsupportedScheme),
                "{href}"
            );
        }
    }
}
