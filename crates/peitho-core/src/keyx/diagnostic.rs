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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutomaticNumberingLostReason {
    Prefix,
    NotPhysicalNumber {
        current: String,
        physical_position: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeynoteDiagnosticKind {
    CellPaddingRaisedToMinimum(CellPaddingRaisedToMinimum),
    /// A derived automatic number was emitted as its exact measured literal.
    AutomaticNumberingLost(AutomaticNumberingLostReason),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeynoteDiagnostic {
    location: MeasurementLocation,
    kind: KeynoteDiagnosticKind,
}

impl KeynoteDiagnostic {
    pub(super) fn automatic_numbering_lost(
        location: MeasurementLocation,
        reason: AutomaticNumberingLostReason,
    ) -> Self {
        Self {
            location,
            kind: KeynoteDiagnosticKind::AutomaticNumberingLost(reason),
        }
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
            | KeynoteDiagnosticKind::AutomaticNumberingLost(_) => DiagnosticSeverity::Note,
        }
    }
}

/// A mandatory cell-construction sink scoped to one derived table fragment.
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
        if !sides.is_empty() {
            self.diagnostics.push(KeynoteDiagnostic {
                location: self.location.clone(),
                kind: KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(
                    CellPaddingRaisedToMinimum { row, column, sides },
                ),
            });
        }
    }
}
