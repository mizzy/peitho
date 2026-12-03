//! Editable PowerPoint package construction.

pub mod capture;
pub mod design;
pub mod layout;
pub mod links;
mod master;
pub mod measure;
pub mod package;

/// Implements the design spec's "Mapping rules": the text-bearing slot named
/// `title` is the title placeholder; other text slots are body placeholders.
/// Image slots are picture placeholders regardless of their name. Derivation
/// and slide emission must use this single authority for slot classification.
pub fn slot_placeholder_kind(
    name: &crate::domain::SlotName,
    accepts: crate::domain::Accepts,
) -> design::PlaceholderKind {
    use crate::domain::Accepts;
    match accepts {
        Accepts::Image => design::PlaceholderKind::Picture,
        Accepts::Inline | Accepts::Blocks | Accepts::Text | Accepts::Code | Accepts::List => {
            if name.as_str() == "title" {
                design::PlaceholderKind::Title
            } else {
                design::PlaceholderKind::Body
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PptxImageKind {
    Native(package::MediaKind),
    NeedsCapture,
}

/// Unsupported Markdown-image extensions have no PPTX interpretation.
pub(crate) fn pptx_kind(src: &crate::domain::ResolvedImagePath) -> Option<PptxImageKind> {
    let extension = std::path::Path::new(src.as_str())
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" => Some(PptxImageKind::Native(package::MediaKind::Png)),
        "jpg" | "jpeg" => Some(PptxImageKind::Native(package::MediaKind::Jpeg)),
        "gif" => Some(PptxImageKind::Native(package::MediaKind::Gif)),
        "svg" | "webp" => Some(PptxImageKind::NeedsCapture),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        design::PlaceholderKind, package::MediaKind, pptx_kind, slot_placeholder_kind,
        PptxImageKind,
    };
    use crate::domain::{Accepts, RawImagePath, ResolvedImagePath, SlotName};

    #[test]
    fn slot_placeholder_classification_follows_name_and_contract() {
        for accepts in [
            Accepts::Inline,
            Accepts::Blocks,
            Accepts::Text,
            Accepts::Code,
            Accepts::List,
            Accepts::Image,
        ] {
            for name in ["title", "subtitle", "title-extra", "image"] {
                let expected = match (accepts, name) {
                    (Accepts::Image, _) => PlaceholderKind::Picture,
                    (_, "title") => PlaceholderKind::Title,
                    _ => PlaceholderKind::Body,
                };
                assert_eq!(
                    slot_placeholder_kind(&SlotName::new(name).unwrap(), accepts),
                    expected
                );
            }
        }
    }

    #[test]
    fn pptx_image_accessor_covers_every_supported_extension() {
        let expected = [
            ("png", PptxImageKind::Native(MediaKind::Png)),
            ("jpg", PptxImageKind::Native(MediaKind::Jpeg)),
            ("jpeg", PptxImageKind::Native(MediaKind::Jpeg)),
            ("gif", PptxImageKind::Native(MediaKind::Gif)),
            ("svg", PptxImageKind::NeedsCapture),
            ("webp", PptxImageKind::NeedsCapture),
        ];
        for extension in RawImagePath::SUPPORTED_EXTENSIONS {
            let kind = expected.iter().find(|(ext, _)| ext == extension).unwrap().1;
            for ext in [extension.to_string(), extension.to_uppercase()] {
                let path = ResolvedImagePath::from_hashed_asset(
                    "0123456789abcdef",
                    &format!("asset.{ext}"),
                )
                .unwrap();
                assert_eq!(pptx_kind(&path), Some(kind));
            }
        }
        for name in ["asset.unknown", "asset"] {
            let unknown = ResolvedImagePath::from_hashed_asset("0123456789abcdef", name).unwrap();
            assert_eq!(pptx_kind(&unknown), None);
        }
    }
}
