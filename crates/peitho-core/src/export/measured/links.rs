//! Shared link decisions and relationship-target encoding for editable exports.

use url::{ParseError, Url};

/// External targets must pass the closed scheme allowlist.
///
/// ```compile_fail,E0308
/// use peitho_core::export::measured::links::LinkTarget;
/// let url = url::Url::parse("javascript:alert(1)").unwrap();
/// let _ = LinkTarget::External(url);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    External(ExternalUrl),
    PlainText(PlainTextReason),
}

/// An immutable URL admitted by [`classify_link`].
///
/// ```compile_fail,E0423
/// use peitho_core::export::measured::links::ExternalUrl;
/// let _ = ExternalUrl(url::Url::parse("javascript:alert(1)").unwrap());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalUrl(Url);

impl ExternalUrl {
    pub fn url(&self) -> &Url {
        &self.0
    }

    /// Convert once at the relationship boundary. URL parsing owns scheme and
    /// authority normalization; OPC encoding preserves the host and port.
    pub fn relationship_target(&self) -> RelationshipTarget {
        use url::Position;
        let mut encoded = self.0[..Position::BeforeUsername].to_owned();
        let userinfo = &self.0[Position::BeforeUsername..Position::BeforeHost];
        if let Some(userinfo) = userinfo.strip_suffix('@') {
            encode_component(&mut encoded, userinfo, b":");
            encoded.push('@');
        }
        encoded.push_str(&self.0[Position::BeforeHost..Position::BeforePath]);
        encode_component(&mut encoded, self.0.path(), b":@/");
        if let Some(query) = self.0.query() {
            encoded.push('?');
            encode_component(&mut encoded, query, b":@/?");
        }
        if let Some(fragment) = self.0.fragment() {
            encoded.push('#');
            encode_component(&mut encoded, fragment, b":@/?");
        }
        RelationshipTarget(encoded)
    }
}

/// RFC 3986 sections 2.2–3.5: each component admits unreserved, sub-delims,
/// valid percent escapes and only its own extra delimiters. url has already
/// percent-encoded UTF-8; neither those escapes nor the authority are rewritten.
fn encode_component(encoded: &mut String, component: &str, extra: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for (index, byte) in component.bytes().enumerate() {
        if byte.is_ascii_alphanumeric()
            || b"-._~!$&'()*+,;=".contains(&byte)
            || extra.contains(&byte)
            || (byte == b'%' && valid_percent_escape(component, index))
        {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
}

fn valid_percent_escape(text: &str, index: usize) -> bool {
    text.as_bytes()
        .get(index + 1..index + 3)
        .is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
}

/// An allowed external URL encoded for an OPC relationship's `xs:anyURI`.
/// Only a classified [`ExternalUrl`] can construct this value.
///
/// ```compile_fail
/// use peitho_core::export::measured::links::RelationshipTarget;
/// let _ = RelationshipTarget("javascript:alert(1)".into());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationshipTarget(String);
impl RelationshipTarget {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlainTextReason {
    Relative,
    UnsupportedScheme,
}

/// Only HTTP(S), mailto and tel URLs become editable hyperlinks. Relative references
/// and unsupported schemes stay plain text; malformed absolute URLs remain errors.
pub fn classify_link(href: &str) -> Result<LinkTarget, ParseError> {
    match Url::parse(href) {
        Ok(url) if matches!(url.scheme(), "http" | "https" | "mailto" | "tel") => {
            Ok(LinkTarget::External(ExternalUrl(url)))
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
    fn relationship_targets_repair_invalid_percent_escapes_in_userinfo_and_path() {
        // URL parsing preserves malformed percent escapes in userinfo.
        assert_eq!(
            Url::parse("https://us%er@example.com/a").unwrap().as_str(),
            "https://us%er@example.com/a"
        );
        for (raw, expected) in [
            (
                "https://us%er@example.com/a",
                "https://us%25er@example.com/a",
            ),
            ("https://u:p%@example.com/a", "https://u:p%25@example.com/a"),
            (
                "https://user%41@example.com/a",
                "https://user%41@example.com/a",
            ),
            ("https://u%az@example.com/a", "https://u%25az@example.com/a"),
            ("https://u%@example.com/a", "https://u%25@example.com/a"),
            ("https://example.com/%az", "https://example.com/%25az"),
            ("https://example.com/a%", "https://example.com/a%25"),
            (
                "https://u%az:p%@[::1]:8080/a%",
                "https://u%25az:p%25@[::1]:8080/a%25",
            ),
        ] {
            let LinkTarget::External(url) = classify_link(raw).unwrap() else {
                panic!("external URL: {raw}");
            };
            assert_eq!(url.relationship_target().as_str(), expected, "{raw}");
        }
    }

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
