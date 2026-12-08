//! Editable PowerPoint package construction.

pub mod capture;
pub mod design;
pub mod layout;
pub mod links;
mod master;
pub mod measure;
pub mod package;
pub mod slide;

#[cfg(feature = "pptx-test-support")]
#[doc(hidden)]
pub mod test_support;

/// One browser layout unit of tolerance for measured text ends and cross-fragment gaps.
pub(super) const TEXT_END_TOLERANCE_PX: f64 = 1.0 / 64.0;

/// CSS pixels to DrawingML EMU. Exported to the page's cell-frame preflight.
pub const EMU_PER_CSS_PX: f64 = 9525.0;
/// Negative first-line gaps strictly inside this interval round to zero at the
/// measurement seam; TextMeasurement.inspect and finish share this boundary.
pub const CELL_PADDING_ROUNDING_PX: f64 = 1.0 / 32.0;

#[cfg(test)]
mod text_geometry_bindings {
    #[test]
    fn export_bindings_pptxtextgeometry() {
        // ts-rs exports types, so these values use the same test lifecycle and
        // configured export directory, including `cargo test export_bindings`.
        let path = ts_rs::Config::from_env()
            .out_dir()
            .join("../../bindings/PptxTextGeometry.ts");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!(
            "// Generated from peitho-core::pptx. Do not edit manually.\nexport const EMU_PER_CSS_PX = {};\nexport const CELL_PADDING_ROUNDING_PX = {};\n",
            super::EMU_PER_CSS_PX, super::CELL_PADDING_ROUNDING_PX,
        )).unwrap();
    }
}

/// Placeholder kinds that can originate in an HTML slot. Page numbers have a
/// separate measured path and cannot enter slot derivation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotPlaceholderKind {
    Title,
    Body,
    Picture,
}
impl From<SlotPlaceholderKind> for design::PlaceholderKind {
    fn from(kind: SlotPlaceholderKind) -> Self {
        match kind {
            SlotPlaceholderKind::Title => Self::Title,
            SlotPlaceholderKind::Body => Self::Body,
            SlotPlaceholderKind::Picture => Self::Picture,
        }
    }
}

/// Implements the design spec's "Mapping rules": the text-bearing slot named
/// `title` is the title placeholder; other text slots are body placeholders.
/// Image slots are picture placeholders regardless of their name. Derivation
/// and slide emission must use this single authority for slot classification.
pub fn slot_placeholder_kind(
    name: &crate::domain::SlotName,
    accepts: crate::domain::Accepts,
) -> SlotPlaceholderKind {
    use crate::domain::Accepts;
    match accepts {
        Accepts::Image => SlotPlaceholderKind::Picture,
        Accepts::Inline | Accepts::Blocks | Accepts::Text | Accepts::Code | Accepts::List => {
            if name.as_str() == "title" {
                SlotPlaceholderKind::Title
            } else {
                SlotPlaceholderKind::Body
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PptxImageKind {
    Native,
    NeedsCapture {
        reason: measure::FragmentRasterReason,
    },
    /// Formats without native PPTX support require browser conversion.
    ConvertFormat,
}

/// Unsupported Markdown-image extensions have no PPTX interpretation.
pub(crate) fn pptx_kind(src: &crate::domain::ResolvedImagePath) -> Option<PptxImageKind> {
    let extension = std::path::Path::new(src.as_str())
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" => Some(match src.orientation().needs_capture() {
            None => PptxImageKind::Native,
            Some(reason) => PptxImageKind::NeedsCapture { reason },
        }),
        "svg" | "webp" => Some(PptxImageKind::ConvertFormat),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        pptx_kind, slot_placeholder_kind, PptxImageKind, SlotPlaceholderKind as PlaceholderKind,
    };
    use crate::domain::{Accepts, RawImagePath, ResolvedImagePath, SlotName};

    #[test]
    fn page_and_core_geometry_tolerances_are_identical() {
        let page = include_str!("../../../../packages/peitho-present/src/pptxMeasure.ts");
        let expression = page
            .lines()
            .find_map(|line| line.strip_prefix("const GEOMETRY_TOLERANCE_PX = "))
            .expect("page geometry tolerance constant")
            .strip_suffix(';')
            .unwrap();
        let (numerator, denominator) = expression
            .split_once('/')
            .expect("page tolerance is a numeric fraction");
        let page_tolerance =
            numerator.trim().parse::<f64>().unwrap() / denominator.trim().parse::<f64>().unwrap();
        assert_eq!(page_tolerance, super::TEXT_END_TOLERANCE_PX);
    }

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
        let png = include_bytes!("../../tests/fixtures/exif-jpeg/up.png").as_slice();
        let jpeg = include_bytes!("../../tests/fixtures/exif-jpeg/up.jpg").as_slice();
        let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;".as_slice();
        let expected = [
            ("png", Some(png), PptxImageKind::Native),
            ("jpg", Some(jpeg), PptxImageKind::Native),
            ("jpeg", Some(jpeg), PptxImageKind::Native),
            ("gif", Some(gif), PptxImageKind::Native),
            ("svg", None, PptxImageKind::ConvertFormat),
            ("webp", None, PptxImageKind::ConvertFormat),
        ];
        for extension in RawImagePath::SUPPORTED_EXTENSIONS {
            let (_, bytes, kind) = expected
                .iter()
                .find(|(ext, _, _)| ext == extension)
                .unwrap();
            for ext in [extension.to_string(), extension.to_uppercase()] {
                let path = if let Some(bytes) = bytes {
                    ResolvedImagePath::from_hashed_asset(&format!("asset.{ext}"), bytes).unwrap()
                } else {
                    ResolvedImagePath::from_string(format!("assets/test-asset.{ext}"))
                };
                assert_eq!(pptx_kind(&path), Some(kind.clone()));
            }
        }
        for name in ["asset.unknown", "asset"] {
            let unknown = ResolvedImagePath::from_string(format!("assets/test-{name}"));
            assert_eq!(pptx_kind(&unknown), None);
        }
    }
}

/// Complete native assets and retained notes bound to one derivation's pages.
/// Core derives all pages and selects the native fragments; the caller only
/// reads the resolved paths it is given. Build takes no independently supplied
/// measurement, derivation, image map or notes.
///
/// ```compile_fail
/// use peitho_core::pptx::{ImageBytes, measure::FontResolvedMeasurement, capture::PlannedCapture};
/// fn skip_capture(measurement: &FontResolvedMeasurement<'_>, capture: &PlannedCapture<'_>) {
///     let _ = ImageBytes::load(measurement, |_| Ok(vec![]));
/// }
/// ```
///
/// ```no_run
/// use peitho_core::pptx::{ImageBytes, measure::FontResolvedMeasurement, capture::PlannedCapture};
/// fn skip_capture(measurement: &FontResolvedMeasurement<'_>, capture: &PlannedCapture<'_>) {
///     let _ = ImageBytes::load(capture, |_| Ok(vec![]));
/// }
/// ```
///
/// ```compile_fail
/// use peitho_core::pptx::ImageBytes;
/// fn mix_images(a: &mut ImageBytes, b: ImageBytes) {
///     a.pages = b.pages;
/// }
/// ```
///
/// ```no_run
/// use peitho_core::pptx::ImageBytes;
/// fn mix_images(a: &mut ImageBytes, b: ImageBytes) {
///     *a = b;
/// }
/// ```
#[derive(Clone, Debug)]
pub struct ImageBytes {
    derived: layout::DerivedLayouts,
    pages: Vec<layout::PageOverrides<std::sync::Arc<NativeImage>>>,
}

#[derive(Clone, Debug)]
pub(crate) struct NativeImage {
    bytes: Vec<u8>,
    kind: package::MediaKind,
}
impl NativeImage {
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub(crate) fn kind(&self) -> package::MediaKind {
        self.kind
    }
}

#[derive(Debug)]
pub enum InvalidImageBytes {
    Read {
        location: measure::MeasurementLocation,
        source: crate::ResolvedImagePath,
        error: std::io::Error,
    },
    UnsupportedSignature {
        location: measure::MeasurementLocation,
        source: crate::ResolvedImagePath,
    },
}
impl std::fmt::Display for InvalidImageBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read {
                location,
                source,
                error,
            } => write!(
                f,
                "{location}: reading resolved image '{}': {error}",
                source.as_str()
            ),
            Self::UnsupportedSignature { location, source } => write!(
                f,
                "{location}: resolved image '{}' has no supported PNG, JPEG or GIF signature; convert the file to PNG, JPEG or GIF, or give it its real extension so it is captured as an image",
                source.as_str()
            ),
        }
    }
}
impl std::error::Error for InvalidImageBytes {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { error, .. } => Some(error),
            Self::UnsupportedSignature { .. } => None,
        }
    }
}

impl ImageBytes {
    pub(crate) fn emission_input(&self) -> EmissionInput<'_> {
        EmissionInput { images: self }
    }

    pub fn load(
        capture: &capture::PlannedCapture<'_>,
        read: impl FnMut(&crate::ResolvedImagePath) -> std::io::Result<Vec<u8>>,
    ) -> Result<Self, PackageBuildError> {
        let derived = layout::derive(capture).map_err(PackageBuildError::Derivation)?;
        Self::load_derived(derived, read).map_err(PackageBuildError::Image)
    }

    fn load_derived(
        derived: layout::DerivedLayouts,
        mut read: impl FnMut(&crate::ResolvedImagePath) -> std::io::Result<Vec<u8>>,
    ) -> Result<Self, InvalidImageBytes> {
        let mut images = std::collections::BTreeMap::<String, std::sync::Arc<NativeImage>>::new();
        let mut load = |src: &crate::ResolvedImagePath, location: &measure::MeasurementLocation| {
            if let Some(image) = images.get(src.as_str()) {
                return Ok(image.clone());
            }
            let bytes = read(src).map_err(|error| InvalidImageBytes::Read {
                location: location.clone(),
                source: src.clone(),
                error,
            })?;
            // The shared classifier has already selected native pictures using
            // the resolved image facts. Validated bytes decide package media kind.
            let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                package::MediaKind::Png
            } else if bytes.starts_with(b"\xff\xd8\xff") {
                package::MediaKind::Jpeg
            } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
                package::MediaKind::Gif
            } else {
                return Err(InvalidImageBytes::UnsupportedSignature {
                    location: location.clone(),
                    source: src.clone(),
                });
            };
            let image = std::sync::Arc::new(NativeImage { bytes, kind });
            images.insert(src.as_str().to_owned(), image.clone());
            Ok(image)
        };
        let pages = derived
            .pages()
            .iter()
            .map(|page| page.load_images(&mut load))
            .collect::<Result<_, _>>()?;
        Ok(Self { derived, pages })
    }
}

pub(crate) struct EmissionInput<'a> {
    images: &'a ImageBytes,
}

impl<'a> EmissionInput<'a> {
    pub(crate) fn design(&self) -> &'a design::DesignInput {
        self.images.derived.design()
    }

    pub(crate) fn pages(
        &self,
    ) -> impl ExactSizeIterator<
        Item = (
            design::LayoutId,
            &'a layout::PageOverrides<std::sync::Arc<NativeImage>>,
        ),
    > {
        self.images
            .pages
            .iter()
            .map(|page| (page.layout_id(), page))
    }

    pub(crate) fn diagnostics_with(
        &self,
        emission: Vec<capture::CaptureDiagnostic>,
    ) -> Vec<capture::CaptureDiagnostic> {
        let mut diagnostics = self.images.derived.diagnostics().to_vec();
        diagnostics.extend(emission);
        capture::deduplicate_diagnostics(&mut diagnostics);
        diagnostics
    }
}

/// Package bytes and all export diagnostics, in deterministic stage order:
/// planning/capture, derivation, then emission. The CLI can render this as is.
#[derive(Debug)]
pub struct PptxOutput {
    pub bytes: Vec<u8>,
    pub diagnostics: Vec<capture::CaptureDiagnostic>,
}

#[derive(Debug)]
pub enum PackageBuildError {
    Derivation(layout::LayoutDerivationError),
    Image(InvalidImageBytes),
    Design(crate::BuildError),
    Slide(slide::SlideEmissionError),
    Package(zip::result::ZipError),
}
impl std::fmt::Display for PackageBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Derivation(e) => e.fmt(f),
            Self::Image(e) => e.fmt(f),
            Self::Design(e) => e.fmt(f),
            Self::Slide(e) => e.fmt(f),
            Self::Package(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for PackageBuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Derivation(e) => e,
            Self::Image(e) => e,
            Self::Design(e) => e,
            Self::Slide(e) => e,
            Self::Package(e) => e,
        })
    }
}

/// Build design and slides from one derivation within one package scope.
/// Pages and inherited placeholders cannot be paired across separate designs.
pub fn build(images: &ImageBytes) -> Result<PptxOutput, PackageBuildError> {
    let derived = &images.derived;
    design::build(derived.design(), |mut package, parts| {
        let build = || {
            let mut emitter = slide::SlideEmitter::default();
            for page in &images.pages {
                let layout = parts.layout(page.layout_id());
                emitter
                    .emit(
                        &mut package,
                        layout,
                        page,
                        &parts.notes_body_reference_xml(),
                    )
                    .map_err(PackageBuildError::Slide)?;
            }
            let bytes = package.finish().map_err(PackageBuildError::Package)?;
            let diagnostics = images
                .emission_input()
                .diagnostics_with(emitter.into_diagnostics());
            Ok(PptxOutput { bytes, diagnostics })
        };
        Ok(build())
    })
    .map_err(PackageBuildError::Design)?
}
