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

use crate::pptx::{
    capture::{CaptureDiagnostic, DiagnosticSeverity},
    measure::MeasurementLocation,
    ImageBytes,
};

pub use diagnostic::{
    AutomaticNumberingLostReason, CellPaddingRaise, CellPaddingRaisedToMinimum, CellSide,
    KeynoteDiagnostic, KeynoteDiagnosticKind,
};
pub use slide::PageEmissionError as KeyxBuildError;

/// One structured fact about the retained content or its Keynote representation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyxDiagnostic {
    Shared(CaptureDiagnostic),
    Keynote(KeynoteDiagnostic),
}

impl KeyxDiagnostic {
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
    Ok(KeyxOutput {
        bytes,
        diagnostics: shared
            .into_iter()
            .map(KeyxDiagnostic::Shared)
            .chain(keynote.into_iter().map(KeyxDiagnostic::Keynote))
            .collect(),
    })
}

#[cfg(feature = "keyx-test-support")]
#[doc(hidden)]
pub mod test_support;
