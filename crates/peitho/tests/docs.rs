use assert_cmd::Command;
use peitho::labels::{render_pptx_diagnostic, LabelStyle};
use peitho_core::export::measured::{
    capture::{CaptureDiagnostic, DiagnosticKind, ExportDecorationKind},
    links::PlainTextReason,
    measure::{MeasurementLocation, TableRasterReason},
};
use predicates::str::{contains, starts_with};

#[test]
fn docs_command_smoke() {
    Command::cargo_bin("peitho")
        .unwrap()
        .arg("docs")
        .assert()
        .success()
        .stdout(contains("peitho docs <topic>"));

    let topic = Command::cargo_bin("peitho")
        .unwrap()
        .args(["docs", "getting-started"])
        .assert()
        .success()
        .stdout(starts_with("# "));
    let topic_stdout = String::from_utf8(topic.get_output().stdout.clone()).unwrap();
    assert!(!topic_stdout.ends_with("\n\n"));

    Command::cargo_bin("peitho")
        .unwrap()
        .args(["docs", "--all"])
        .assert()
        .success()
        .stdout(contains(topic_stdout));

    Command::cargo_bin("peitho")
        .unwrap()
        .args(["docs", "missing"])
        .assert()
        .failure()
        .stderr(contains("invalid value 'missing' for '[TOPIC]'"));
}

#[test]
fn docs_cli_describes_editable_pptx_export() {
    let mut cli = Command::cargo_bin("peitho")
        .unwrap()
        .args(["docs", "cli"])
        .assert()
        .success()
        .stdout(contains("peitho export pptx"))
        .stdout(contains(
            "With `final` (the default) each slide is one PowerPoint slide, fully\nrevealed",
        ))
        .stdout(contains(
            "With `steps`, a slide with N steps becomes N + 1\nPowerPoint slides.",
        ))
        .stdout(contains(
            "every page number in such a deck is written as literal text. Reorder\nor delete slides and those numbers do not renumber.",
        ));

    for kind in [
        DiagnosticKind::CustomFont {
            family: "Inter".into(),
        },
        DiagnosticKind::RasterizedTable {
            reason: TableRasterReason::ConflictingCellBorders,
        },
        DiagnosticKind::Decoration {
            kind: ExportDecorationKind::ClipText,
            detail: None,
        },
        DiagnosticKind::PlainTextLink {
            href: "#appendix".into(),
            reason: PlainTextReason::Relative,
        },
        DiagnosticKind::RasterizedFragment { reason: None },
    ] {
        let diagnostic = CaptureDiagnostic {
            location: MeasurementLocation::Deck,
            kind,
        };
        let rendered = render_pptx_diagnostic(&diagnostic, LabelStyle::PLAIN);
        cli = cli.stdout(contains(rendered.split_once(": deck: ").unwrap().1));
    }

    Command::cargo_bin("peitho")
        .unwrap()
        .args(["docs", "layouts"])
        .assert()
        .success()
        .stdout(contains("## Layouts and PowerPoint export"));
}
