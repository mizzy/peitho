//! Native media facts shared by editable exports.

/// The supported image content types and their canonical extensions.
///
/// Formats requiring conversion or a fallback belong to the picture emitter:
///
/// ```compile_fail
/// use peitho_core::export::measured::media::MediaKind;
/// let _ = MediaKind::Svg;
/// ```
///
/// ```compile_fail
/// use peitho_core::export::measured::media::MediaKind;
/// let _ = MediaKind::Webp;
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Png,
    Jpeg,
    Gif,
}

impl MediaKind {
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
        }
    }

    pub(crate) fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct NativeImage {
    bytes: Vec<u8>,
    kind: MediaKind,
}
impl NativeImage {
    pub(super) fn new(bytes: Vec<u8>, kind: MediaKind) -> Self {
        Self { bytes, kind }
    }
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn kind(&self) -> MediaKind {
        self.kind
    }
}
