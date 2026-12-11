//! Compare the shared rule with real PPTX notes parts without changing attested code.

use crate::export_measure_test_support as m;

use std::io::{Cursor, Read};

use peitho_core::{
    export::measured::{
        measure::validate_measurement, test_support::CapturePlanTestExt, ImageBytes,
    },
    pptx,
};

const CASES: &[(&str, &[&str])] = &[
    ("", &[""]),
    ("single line", &["single line"]),
    ("a\r\nb", &["a", "b"]),
    ("a\rb", &["a", "b"]),
    ("a\nb", &["a", "b"]),
    ("a\n\nb", &["a", "", "b"]),
    ("\n", &["", ""]),
    ("\r\n", &["", ""]),
    ("a\n", &["a", ""]),
    ("a\r\n", &["a", ""]),
    ("\n\na", &["", "", "a"]),
    ("\r", &["", ""]),
    ("a\r\n\rb", &["a", "", "b"]),
    ("a\r\n\r", &["a", "", ""]),
    ("\r\n\r", &["", "", ""]),
    ("日本語 😀 e\u{301}", &["日本語 😀 e\u{301}"]),
];

#[test]
fn shared_note_paragraphs_preserve_every_boundary() {
    for &(note, expected) in CASES {
        assert_eq!(super::paragraphs(note), expected, "{note:?}");
    }
}

#[test]
fn shared_note_paragraphs_match_real_powerpoint_emission() -> Result<(), Box<dyn std::error::Error>>
{
    for &(note, _) in CASES {
        // The parser trims each comment body and discards empty comments, so an
        // empty note and outer blank paragraphs cannot reach either emitter.
        // Also wrap each case: every corpus boundary then survives inside a
        // retained note and is compared through the real PPTX package writer.
        // Markdown's HTML event normalizes CRLF, but retains lone CR.
        let parsed_body = match note {
            "a\r\nb" => "a\nb",
            "\r\n" => "\n",
            "a\r\n" => "a\n",
            "a\r\n\rb" => "a\n\rb",
            "a\r\n\r" => "a\n\r",
            "\r\n\r" => "\n\r",
            _ => note,
        };
        for (body, expected_body) in [
            (note.to_owned(), parsed_body.to_owned()),
            (
                format!("start|{note}|end"),
                format!("start|{parsed_body}|end"),
            ),
        ] {
            let source = format!("# splitter\n\n<!--{body}-->\n");
            let deck = m::render(&source);
            let measurement = m::measurement(vec![m::page("splitter", 0, vec![], vec![])]);
            let plan = peitho_core::export::measured::test_support::capture_plan(
                validate_measurement(&deck, &measurement)?,
                1.0,
            )?;
            let mut results = m::capture_results(&plan);
            for background in results.backgrounds.values_mut() {
                background.diagnostics.clear();
            }
            let captured = plan.complete(results)?;
            let (derived, _) = peitho_core::export::measured::test_support::derive(&captured)?;
            let retained = derived.pages()[0].notes();
            let expected = (!expected_body.trim().is_empty()).then(|| expected_body.trim());
            assert_eq!(retained, expected, "parser reachability for {body:?}");
            let output = pptx::build(&ImageBytes::load(&captured, m::read_image_bytes)?)?;
            let mut zip = zip::ZipArchive::new(Cursor::new(output.bytes))?;
            let part = zip.by_name("ppt/notesSlides/notesSlide1.xml");
            let Some(retained) = retained else {
                assert!(part.is_err(), "empty comments must not create a notes part");
                continue;
            };
            let mut xml = String::new();
            part?.read_to_string(&mut xml)?;
            let doc = roxmltree::Document::parse(&xml)?;
            const DML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
            let texts: Vec<String> = doc
                .descendants()
                .filter(|node| node.has_tag_name((DML, "p")))
                .map(|paragraph| {
                    paragraph
                        .descendants()
                        .filter(|node| node.has_tag_name((DML, "t")))
                        .filter_map(|node| node.text())
                        .collect()
                })
                .collect();
            assert_eq!(texts, super::paragraphs(retained), "{body:?}");
        }
    }
    Ok(())
}
