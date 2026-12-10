//! Editable PowerPoint package construction.

pub mod layout;
mod master;
pub mod package;
pub mod slide;

#[cfg(feature = "export-test-support")]
#[doc(hidden)]
pub mod test_support;

use crate::export::measured::{capture, ImageBytes};

/// Package bytes and all export diagnostics, in deterministic stage order:
/// planning/capture, derivation, then emission. The CLI can render this as is.
#[derive(Debug)]
pub struct PptxOutput {
    pub bytes: Vec<u8>,
    pub diagnostics: Vec<capture::CaptureDiagnostic>,
}

#[derive(Debug)]
pub enum PackageBuildError {
    Design(crate::BuildError),
    Slide(slide::SlideEmissionError),
    Package(zip::result::ZipError),
}
impl std::fmt::Display for PackageBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Design(e) => e.fmt(f),
            Self::Slide(e) => e.fmt(f),
            Self::Package(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for PackageBuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Design(e) => e,
            Self::Slide(e) => e,
            Self::Package(e) => e,
        })
    }
}

/// Build design and slides from one derivation within one package scope.
/// Pages and inherited placeholders cannot be paired across separate designs.
pub fn build(images: &ImageBytes) -> Result<PptxOutput, PackageBuildError> {
    let input = images.emission_input();
    layout::build(input.design(), |mut package, parts| {
        let build = || {
            let mut emitter = slide::SlideEmitter::default();
            for (layout_id, page) in input.pages() {
                let layout = parts.layout(layout_id);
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
            let diagnostics = input.diagnostics_with(emitter.into_diagnostics());
            Ok(PptxOutput { bytes, diagnostics })
        };
        Ok(build())
    })
    .map_err(PackageBuildError::Design)?
}
