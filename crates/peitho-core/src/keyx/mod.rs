//! Editable Keynote packages from sealed, validated capture and derivation output.
//!
//! [`build`] consumes every retained page in order and returns one diagnostics
//! stream: shared planning/capture, derivation and emission facts first, then
//! Keynote-specific emission facts. Probes use this same entry point.

mod diagnostic;
mod layout;
mod media;
mod model;
mod package;
mod slide;
mod text;

use crate::export::measured::{
    capture::{CaptureDiagnostic, DiagnosticSeverity},
    measure::MeasurementLocation,
    ImageBytes,
};

pub use diagnostic::{
    format_diagnostic_points, AutomaticNumberingLostReason, CellPaddingRaise,
    CellPaddingRaisedToMinimum, CellSide, KeynoteDiagnostic, KeynoteDiagnosticKind,
};
pub use slide::PageEmissionError as KeyxBuildError;

/// One structured fact about the retained content or its Keynote representation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyxDiagnostic {
    Shared(CaptureDiagnostic),
    Keynote(KeynoteDiagnostic),
}

impl KeyxDiagnostic {
    fn from_shared(fact: CaptureDiagnostic) -> Result<Self, KeyxBuildError> {
        use crate::export::measured::capture::DiagnosticKind;
        // These facts are produced only by the pptx emitter. A new producer
        // must deliberately decide its Keynote meaning before crossing here.
        match &fact.kind {
            DiagnosticKind::AdjacentOrderedLists
            | DiagnosticKind::ForbiddenXmlCharacters { .. } => {
                Err(KeyxBuildError::PptxEmitterOnlyDiagnostic {
                    location: fact.location,
                    kind: Box::new(fact.kind),
                })
            }
            DiagnosticKind::UnconfirmedWebfontFamily { .. }
            | DiagnosticKind::NetworkIdleTimeout { .. }
            | DiagnosticKind::ListLevelClamped { .. }
            | DiagnosticKind::UnfilledSlot { .. }
            | DiagnosticKind::RasterizedFragment { .. }
            | DiagnosticKind::RasterizedSlot { .. }
            | DiagnosticKind::HiddenFragment
            | DiagnosticKind::RasterizedTable { .. }
            | DiagnosticKind::Decoration { .. }
            | DiagnosticKind::PlainTextLink { .. }
            | DiagnosticKind::FontFallback { .. }
            | DiagnosticKind::FontVariant { .. }
            | DiagnosticKind::CustomFont { .. }
            | DiagnosticKind::PrivateSystemFont { .. }
            | DiagnosticKind::MissingPageNumber { .. } => Ok(Self::Shared(fact)),
        }
    }

    pub fn location(&self) -> &MeasurementLocation {
        match self {
            Self::Shared(fact) => &fact.location,
            Self::Keynote(fact) => fact.location(),
        }
    }

    pub fn severity(&self) -> DiagnosticSeverity {
        match self {
            Self::Shared(fact) => fact.severity(),
            Self::Keynote(fact) => fact.severity(),
        }
    }
}

/// Package bytes and diagnostics in deterministic stage order. Logical facts
/// retain their first source location across reveal step copies.
#[derive(Debug)]
pub struct KeyxOutput {
    pub bytes: Vec<u8>,
    pub diagnostics: Vec<KeyxDiagnostic>,
}

/// Emit native content and the shared classifier's pictures, backgrounds and
/// hidden-content notes without measuring or classifying content again.
pub fn build(images: &ImageBytes) -> Result<KeyxOutput, KeyxBuildError> {
    let (bytes, shared, keynote) = slide::DeckEmitter::emit_all(images)?;
    let mut diagnostics = shared
        .into_iter()
        .map(KeyxDiagnostic::from_shared)
        .collect::<Result<Vec<_>, _>>()?;
    diagnostics.extend(keynote.into_iter().map(KeyxDiagnostic::Keynote));
    Ok(KeyxOutput { bytes, diagnostics })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::measured::capture::DiagnosticKind;

    #[test]
    fn keyx_rejects_pptx_emitter_only_facts_at_the_shared_boundary() {
        for kind in [
            DiagnosticKind::AdjacentOrderedLists,
            DiagnosticKind::ForbiddenXmlCharacters {
                characters: vec!['\u{000B}'],
            },
        ] {
            let fact = CaptureDiagnostic {
                location: MeasurementLocation::Deck,
                kind: kind.clone(),
            };
            let error = KeyxDiagnostic::from_shared(fact)
                .expect_err("an emitter-only fact crossed the Keynote boundary");
            assert!(
                matches!(&error, KeyxBuildError::PptxEmitterOnlyDiagnostic { kind: actual, location: MeasurementLocation::Deck } if actual.as_ref() == &kind)
            );
            assert!(error.to_string().contains(&format!("{kind:?}")));
            assert!(error.to_string().contains("internal error"));
        }
    }
}

#[cfg(feature = "keyx-test-support")]
#[doc(hidden)]
pub mod test_support;
