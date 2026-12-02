use std::collections::BTreeSet;
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;

use roxmltree::Document;
use sha2::{Digest, Sha256};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

#[path = "support/pptx_fixtures.rs"]
// The shared design fixtures use the core API's existing BuildError return type.
#[allow(clippy::result_large_err)]
mod fixtures;
#[path = "support/pptx_package.rs"]
mod support;

fn change_part(bytes: &[u8], path: &str, change: impl FnOnce(&str) -> String) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let mut change = Some(change);
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let mut content = Vec::new();
        part.read_to_end(&mut content).unwrap();
        if part.name() == path {
            content = change.take().unwrap()(std::str::from_utf8(&content).unwrap()).into_bytes();
        }
        writer
            .start_file(part.name(), SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&content).unwrap();
    }
    assert!(change.is_none(), "missing test part: {path}");
    writer.finish().unwrap().into_inner()
}

#[test]
fn pptx_xsd_validates_minimal_package_and_rejects_wrong_order() {
    let bytes = fixtures::minimal_package(true);
    support::assert_package_structure(&bytes).unwrap();
    support::assert_package_xsd(&bytes).unwrap();
    fixtures::save_artifact("xsd-minimal.pptx", &bytes);

    let path = "ppt/presentation.xml";
    let invalid = change_part(&bytes, path, |xml| {
        let document = Document::parse(xml).unwrap();
        let children: Vec<_> = document
            .root_element()
            .children()
            .filter(|node| node.is_element())
            .collect();
        let size = children
            .iter()
            .find(|node| node.has_tag_name("sldSz"))
            .unwrap()
            .range();
        let notes = children
            .iter()
            .find(|node| node.has_tag_name("notesSz"))
            .unwrap()
            .range();
        assert_eq!(size.end, notes.start);
        format!(
            "{}{}{}{}",
            &xml[..size.start],
            &xml[notes.clone()],
            &xml[size],
            &xml[notes.end..]
        )
    });
    // Both documents are well-formed and structurally connected; only XSD
    // sequence validation distinguishes them.
    support::assert_package_structure(&invalid).unwrap();
    let error = support::assert_package_xsd(&invalid).unwrap_err();
    assert!(error.contains(path), "{error}");
    assert!(error.contains("Schemas validity error"), "{error}");
    assert!(error.contains("sldSz"), "{error}");
}

#[test]
fn pptx_design_only_package_is_valid() {
    let bytes = fixtures::design_only_package();
    support::assert_package_structure(&bytes).unwrap();
    support::assert_package_xsd(&bytes).unwrap();
    fixtures::save_artifact("xsd-design-only.pptx", &bytes);
}

#[test]
fn pptx_core_properties_are_literal() {
    let expected = concat!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
        "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" ",
        "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" ",
        "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
        "<dc:creator>Peitho</dc:creator><cp:lastModifiedBy>Peitho</cp:lastModifiedBy>",
        "<dcterms:created xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:created>",
        "<dcterms:modified xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:modified>",
        "</cp:coreProperties>"
    );
    for bytes in [
        fixtures::minimal_package(true),
        fixtures::design_only_package(),
    ] {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut actual = Vec::new();
        archive
            .by_name("docProps/core.xml")
            .unwrap()
            .read_to_end(&mut actual)
            .unwrap();
        assert_eq!(actual, expected.as_bytes());
    }
}

#[test]
fn pptx_xsd_rejects_unrecognized_root_namespaces() {
    let bytes = fixtures::minimal_package(false);
    for (path, namespace, replacement) in [
        (
            "ppt/presentation.xml",
            "http://schemas.openxmlformats.org/presentationml/2006/main",
            "urn:unknown-generated-part",
        ),
        (
            "docProps/core.xml",
            "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
            "urn:unknown-generated-part",
        ),
        (
            "docProps/app.xml",
            "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
            "",
        ),
    ] {
        let invalid = change_part(&bytes, path, |xml| xml.replace(namespace, replacement));
        let error = support::assert_package_xsd(&invalid).unwrap_err();
        assert!(error.contains(path), "{error}");
        assert!(error.contains("unrecognized root namespace"), "{error}");
    }
}

#[test]
fn pptx_xsd_checks_opc_and_drawingml_and_extended_properties() {
    let bytes = fixtures::minimal_package(false);
    for (path, from, to) in [
        (
            "[Content_Types].xml",
            "Extension=\"xml\"",
            "NotExtension=\"xml\"",
        ),
        (
            "_rels/.rels",
            "Target=\"ppt/presentation.xml\"",
            "NotTarget=\"ppt/presentation.xml\"",
        ),
        ("ppt/_rels/presentation.xml.rels", "Id=", "NotId="),
        (
            "ppt/theme/theme1.xml",
            "<a:clrScheme ",
            "<a:clrScheme invalid=\"1\" ",
        ),
        (
            "docProps/app.xml",
            "<Application>",
            "<Application invalid=\"1\">",
        ),
    ] {
        let invalid = change_part(&bytes, path, |xml| {
            assert!(xml.contains(from), "mutation did not match {path}");
            xml.replacen(from, to, 1)
        });
        let error = support::assert_package_xsd(&invalid).unwrap_err();
        assert!(error.contains(path), "{error}");
        assert!(error.contains("Schemas validity error"), "{error}");
    }
}

#[test]
fn pptx_xsd_missing_xmllint_is_a_failure_with_installation_help() {
    // Give only this subprocess an empty PATH; parallel tests keep their
    // environment, and no shell or fake xmllint can hide a missing tool.
    let empty_path = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "pptx_design_only_package_is_valid",
            "--nocapture",
        ])
        .env("PATH", empty_path.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("xmllint"), "{stderr}");
    assert!(stderr.contains("libxml2-utils"), "{stderr}");
    assert!(stderr.contains("/usr/bin/xmllint"), "{stderr}");
}

#[test]
fn pptx_xsd_sha256sums_match_vendored_files() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ooxml-xsd");
    let manifest = std::fs::read_to_string(directory.join("SHA256SUMS")).unwrap();
    let mut recorded = BTreeSet::new();
    for line in manifest.lines() {
        let (expected, path) = line.split_once("  ").expect("sha256sum format");
        assert_eq!(expected.len(), 64, "{path}");
        assert!(
            recorded.insert(path.to_owned()),
            "duplicate checksum: {path}"
        );
        let bytes = std::fs::read(directory.join(path)).unwrap();
        let actual: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(actual, expected, "{path}");
    }
    let actual: BTreeSet<_> = walkdir::WalkDir::new(&directory)
        .into_iter()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_type().is_file() && entry.file_name() != "SHA256SUMS")
        .map(|entry| {
            entry
                .path()
                .strip_prefix(&directory)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/")
        })
        .collect();
    assert!(!recorded.is_empty());
    assert_eq!(recorded, actual, "every vendored file needs a checksum");
}
