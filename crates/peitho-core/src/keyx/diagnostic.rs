//! Keynote-only facts observed while emitting the checked derivation.

use crate::pptx::measure::MeasurementLocation;

#[cfg(feature = "keyx-test-support")]
use crate::pptx::capture::DiagnosticSeverity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellSide {
    Left,
    Top,
    Right,
    Bottom,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellPaddingRaise {
    side: CellSide,
    /// Twice the increase in EMU; preserves half-EMU insets from odd stroke widths.
    amount_twice_emu: u64,
}

impl CellPaddingRaise {
    pub(super) fn from_twice_emu(side: CellSide, amount_twice_emu: u64) -> Self {
        Self {
            side,
            amount_twice_emu,
        }
    }
}

#[cfg(feature = "keyx-test-support")]
impl CellPaddingRaise {
    pub fn side(&self) -> CellSide {
        self.side
    }

    /// Increase in the grid-edge-to-text distance, in EMU (including half EMU).
    pub fn amount_emu(&self) -> f64 {
        self.amount_twice_emu as f64 / 2.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellPaddingRaisedToMinimum {
    row: usize,
    column: usize,
    sides: Vec<CellPaddingRaise>,
}

#[cfg(feature = "keyx-test-support")]
impl CellPaddingRaisedToMinimum {
    /// One-based row within the fragment's table.
    pub fn row(&self) -> usize {
        self.row
    }

    /// One-based column within the fragment's table.
    pub fn column(&self) -> usize {
        self.column
    }

    pub fn sides(&self) -> &[CellPaddingRaise] {
        &self.sides
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomaticNumberingLostReason {
    Prefix,
    LineBreakInNumberText,
    /// Deck-wide guard for any Field whose current text is not its physical
    /// position. Unreachable in today's sealed pipeline: validate_measurement
    /// requires the logical slide's index + 1, and decks with step copies reach
    /// emission with Literal numbers instead of Fields.
    NotPhysicalNumber,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeynoteDiagnosticKind {
    CellPaddingRaisedToMinimum(CellPaddingRaisedToMinimum),
    /// One deck-level fact per reason for Fields emitted as measured literals.
    AutomaticNumberingLost {
        reason: AutomaticNumberingLostReason,
        pages: usize,
        first: MeasurementLocation,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeynoteDiagnostic {
    location: MeasurementLocation,
    kind: KeynoteDiagnosticKind,
}

impl KeynoteDiagnostic {
    pub(super) fn record_automatic_numbering_lost(
        diagnostics: &mut Vec<Self>,
        location: MeasurementLocation,
        reason: AutomaticNumberingLostReason,
    ) {
        for diagnostic in diagnostics.iter_mut() {
            if let KeynoteDiagnosticKind::AutomaticNumberingLost {
                reason: existing,
                pages,
                ..
            } = &mut diagnostic.kind
            {
                if *existing == reason {
                    *pages += 1;
                    return;
                }
            }
        }
        diagnostics.push(Self {
            location: MeasurementLocation::Deck,
            kind: KeynoteDiagnosticKind::AutomaticNumberingLost {
                reason,
                pages: 1,
                first: location,
            },
        });
    }
}

#[cfg(feature = "keyx-test-support")]
impl KeynoteDiagnostic {
    pub fn location(&self) -> &MeasurementLocation {
        &self.location
    }

    pub fn kind(&self) -> &KeynoteDiagnosticKind {
        &self.kind
    }

    pub fn severity(&self) -> DiagnosticSeverity {
        match self.kind {
            KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(_)
            | KeynoteDiagnosticKind::AutomaticNumberingLost { .. } => DiagnosticSeverity::Note,
        }
    }
}

// The shared key is local to pptx::capture::deduplicate_diagnostics. Keep this
// equivalent key pinned against that deduplicator with the same test input.
#[derive(PartialEq, Eq)]
enum LogicalLocation<'a> {
    Deck,
    Page(&'a str),
    PageNumber(&'a str),
    NotesBody(&'a str),
    Slot(&'a str, &'a str),
    Fragment(&'a str, &'a str, &'a str),
}

impl<'a> From<&'a MeasurementLocation> for LogicalLocation<'a> {
    fn from(location: &'a MeasurementLocation) -> Self {
        match location {
            MeasurementLocation::Deck => Self::Deck,
            MeasurementLocation::Page { key, .. } => Self::Page(key),
            MeasurementLocation::PageNumber { key, .. } => Self::PageNumber(key),
            MeasurementLocation::NotesBody { key, .. } => Self::NotesBody(key),
            MeasurementLocation::Slot { key, slot, .. } => Self::Slot(key, slot),
            MeasurementLocation::Fragment {
                key,
                slot,
                fragment,
                ..
            } => Self::Fragment(key, slot, fragment),
        }
    }
}

/// A mandatory cell-construction sink retaining each logical fact's first occurrence.
pub(super) struct CellPaddingCollector<'a> {
    location: &'a MeasurementLocation,
    diagnostics: &'a mut Vec<KeynoteDiagnostic>,
}

impl<'a> CellPaddingCollector<'a> {
    pub(super) fn new(
        location: &'a MeasurementLocation,
        diagnostics: &'a mut Vec<KeynoteDiagnostic>,
    ) -> Self {
        Self {
            location,
            diagnostics,
        }
    }

    pub(super) fn record(&mut self, row: usize, column: usize, sides: Vec<CellPaddingRaise>) {
        if sides.is_empty() {
            return;
        }
        let kind = KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(CellPaddingRaisedToMinimum {
            row,
            column,
            sides,
        });
        let location = LogicalLocation::from(self.location);
        if self
            .diagnostics
            .iter()
            .any(|fact| fact.kind == kind && LogicalLocation::from(&fact.location) == location)
        {
            return;
        }
        self.diagnostics.push(KeynoteDiagnostic {
            location: self.location.clone(),
            kind,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyx_padding_identity_matches_shared_diagnostics_and_keeps_first_context() {
        use crate::pptx::{
            capture::{CaptureDiagnostic, DiagnosticKind},
            test_support::deduplicate_diagnostics,
        };

        fn locations(key: &str, step: usize, line: Option<usize>) -> Vec<MeasurementLocation> {
            let mut locations = vec![
                MeasurementLocation::Deck,
                MeasurementLocation::Page {
                    key: key.into(),
                    step,
                },
                MeasurementLocation::PageNumber {
                    key: key.into(),
                    step,
                },
                MeasurementLocation::NotesBody {
                    key: key.into(),
                    step,
                },
            ];
            locations.extend(["body", "aside"].map(|slot| MeasurementLocation::Slot {
                key: key.into(),
                step,
                slot: slot.into(),
            }));
            locations.extend(
                [("body", "body:0"), ("body", "body:1"), ("aside", "body:0")].map(
                    |(slot, fragment)| MeasurementLocation::Fragment {
                        key: key.into(),
                        step,
                        slot: slot.into(),
                        fragment: fragment.into(),
                        line,
                    },
                ),
            );
            locations
        }

        let mut input = locations("first", 1, Some(10));
        input.extend(locations("first", 0, Some(20)));
        input.extend(locations("first", 2, None));
        input.extend(locations("second", 0, Some(10)));
        let mut padding = Vec::new();
        let mut shared = Vec::new();
        for location in &input {
            CellPaddingCollector::new(location, &mut padding).record(
                1,
                1,
                vec![CellPaddingRaise::from_twice_emu(CellSide::Left, 100)],
            );
            shared.push(CaptureDiagnostic {
                location: location.clone(),
                kind: DiagnosticKind::HiddenFragment,
            });
        }
        deduplicate_diagnostics(&mut shared);
        let mut expected = locations("first", 1, Some(10));
        expected.extend(locations("second", 0, Some(10)).into_iter().skip(1));
        assert_eq!(
            shared.iter().map(|fact| &fact.location).collect::<Vec<_>>(),
            expected.iter().collect::<Vec<_>>()
        );
        assert_eq!(
            padding
                .iter()
                .map(|fact| &fact.location)
                .collect::<Vec<_>>(),
            shared.iter().map(|fact| &fact.location).collect::<Vec<_>>()
        );
    }

    #[test]
    fn keyx_automatic_numbering_losses_aggregate_per_deck_and_reason() {
        let mut diagnostics = Vec::new();
        let reasons = [
            AutomaticNumberingLostReason::Prefix,
            AutomaticNumberingLostReason::LineBreakInNumberText,
            AutomaticNumberingLostReason::NotPhysicalNumber,
        ];
        let first = MeasurementLocation::PageNumber {
            key: "first".into(),
            step: 0,
        };
        for key in ["first", "last"] {
            for reason in reasons {
                KeynoteDiagnostic::record_automatic_numbering_lost(
                    &mut diagnostics,
                    MeasurementLocation::PageNumber {
                        key: key.into(),
                        step: 0,
                    },
                    reason,
                );
            }
        }
        assert_eq!(diagnostics.len(), reasons.len());
        for (diagnostic, reason) in diagnostics.iter().zip(reasons) {
            assert_eq!(diagnostic.location, MeasurementLocation::Deck);
            assert_eq!(
                diagnostic.kind,
                KeynoteDiagnosticKind::AutomaticNumberingLost {
                    reason,
                    pages: 2,
                    first: first.clone(),
                }
            );
        }
    }
}
