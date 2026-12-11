use peitho_core::export::measured::test_support::{self, CapturePlanTestExt};
use std::collections::BTreeSet;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use roxmltree::Document;
use sha2::{Digest, Sha256};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

#[path = "support/pptx_fixtures.rs"]
// The shared design fixtures use the core API's existing BuildError return type.
#[allow(clippy::result_large_err)]
mod fixtures;
#[path = "support/pptx_package.rs"]
mod support;

#[path = "support/export_measure.rs"]
// The shared measurement fixtures retain the public BuildError API.
#[allow(clippy::result_large_err)]
mod m;

#[test]
fn pptx_xsd_mixed_shapes_enforce_integer_geometry_cell_order_and_colour() {
    use peitho_core::{export::measured::measure::validate_measurement, pptx::build};
    let deck = m::render(m::MIXED);
    let measured = m::mixed();
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let derived = test_support::derive(&captured).unwrap().0;
    let bytes = build(&m::image_bytes(&derived)).unwrap().bytes;
    support::assert_package_valid(&bytes).unwrap();
    fixtures::save_artifact("xsd-mixed.pptx", &bytes);
    for (tag, attribute, value) in [
        ("off", "x", "1.5"),
        ("ext", "cx", "1.5"),
        ("ext", "cy", "-1"),
        ("gridCol", "w", "1.5"),
        ("tr", "h", "1.5"),
        ("tcPr", "marL", "1.5"),
        ("tcPr", "marT", "1.5"),
        ("tcPr", "marR", "1.5"),
        ("tcPr", "marB", "1.5"),
        ("alpha", "val", "1.5"),
        ("srgbClr", "val", "FFF"),
    ] {
        let invalid = change_part(&bytes, "ppt/slides/slide1.xml", |xml| {
            let doc = Document::parse(xml).unwrap();
            let node = doc.descendants().find(|n| n.has_tag_name(tag)).unwrap();
            let attr = node.attributes().find(|a| a.name() == attribute).unwrap();
            let range = attr.range_value();
            format!("{}{}{}", &xml[..range.start], value, &xml[range.end..])
        });
        support::assert_package_structure(&invalid).unwrap();
        assert!(
            support::assert_package_xsd(&invalid).is_err(),
            "{tag}/@{attribute}={value}"
        );
    }
    let invalid = change_part(&bytes, "ppt/slides/slide1.xml", |xml| {
        let doc = Document::parse(xml).unwrap();
        let cell = doc.descendants().find(|n| n.has_tag_name("tc")).unwrap();
        let body = cell
            .children()
            .find(|n| n.has_tag_name("txBody"))
            .unwrap()
            .range();
        let properties = cell
            .children()
            .find(|n| n.has_tag_name("tcPr"))
            .unwrap()
            .range();
        format!(
            "{}{}{}{}",
            &xml[..body.start],
            &xml[properties.clone()],
            &xml[body],
            &xml[properties.end..]
        )
    });
    assert!(support::assert_package_xsd(&invalid)
        .unwrap_err()
        .contains("slide1.xml"));
}

fn change_part(bytes: &[u8], path: &str, change: impl FnOnce(&str) -> String) -> Vec<u8> {
    change_part_bytes(bytes, path, |content| {
        change(std::str::from_utf8(content).unwrap()).into_bytes()
    })
}

fn change_part_bytes(bytes: &[u8], path: &str, change: impl FnOnce(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let mut change = Some(change);
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let mut content = Vec::new();
        part.read_to_end(&mut content).unwrap();
        if part.name() == path {
            content = change.take().unwrap()(&content);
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
    support::assert_package_valid(&bytes).unwrap();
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
    assert!(error.contains("--schema transitional/pml.xsd"), "{error}");
    let combined = support::assert_package_valid(&invalid).unwrap_err();
    assert!(combined.contains("Schemas validity error"), "{combined}");
}

#[test]
fn pptx_design_only_package_is_valid() {
    let bytes = fixtures::design_only_package();
    support::assert_package_valid(&bytes).unwrap();
    fixtures::save_artifact("xsd-design-only.pptx", &bytes);
}

#[test]
fn pptx_core_properties_are_literal() {
    for bytes in [
        fixtures::minimal_package(true),
        fixtures::design_only_package(),
    ] {
        support::assert_package_valid(&bytes).unwrap();
        let path = "docProps/core.xml";
        let invalid = change_part(&bytes, path, |xml| {
            assert!(xml.contains("<dc:creator>Peitho</dc:creator>"));
            xml.replacen("Peitho", "Peithx", 1)
        });
        let error = support::assert_package_xsd(&invalid).unwrap_err();
        assert!(error.contains(path), "{error}");
        assert!(
            error.contains("core properties differ from the expected literal"),
            "{error}"
        );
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
fn pptx_xsd_rejects_wordprocessingml_root_parts() {
    let path = "ppt/presentation.xml";
    let bytes = change_part(&fixtures::minimal_package(false), path, |_| {
        "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body/></w:document>".into()
    });
    let error = support::assert_package_xsd(&bytes).unwrap_err();
    assert!(error.contains(path), "{error}");
    assert!(error.contains("unrecognized root namespace"), "{error}");
}

#[test]
fn pptx_xsd_catalog_only_displaces_the_system_catalog() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ooxml-xsd");
    let xml = std::fs::read_to_string(directory.join("catalog.xml")).unwrap();
    let document = Document::parse(&xml).unwrap();
    let root = document.root_element();
    assert!(root.has_tag_name(("urn:oasis:names:tc:entity:xmlns:xml:catalog", "catalog")));
    assert_eq!(root.children().filter(|node| node.is_element()).count(), 0);
}

fn copied_schema_tree() -> tempfile::TempDir {
    let vendor_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ooxml-xsd");
    let copied = tempfile::Builder::new()
        .prefix("pptx schemas ")
        .tempdir()
        .unwrap();
    for entry in walkdir::WalkDir::new(&vendor_root) {
        let entry = entry.unwrap();
        let destination = copied
            .path()
            .join(entry.path().strip_prefix(&vendor_root).unwrap());
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(destination).unwrap();
        } else {
            std::fs::copy(entry.path(), destination).unwrap();
        }
    }
    copied
}

#[test]
fn pptx_xsd_rejects_successful_xmllint_with_a_missing_import_warning() {
    let copied = copied_schema_tree();
    let bytes = fixtures::minimal_package(true);
    support::assert_package_valid_with(&bytes, copied.path()).unwrap();
    std::fs::remove_file(copied.path().join("transitional/dml-chart.xsd")).unwrap();
    let error = support::assert_package_xsd_with(&bytes, copied.path()).unwrap_err();
    assert!(error.contains("ppt/presentation.xml"), "{error}");
    assert!(error.contains("Skipping the import"), "{error}");
    assert!(error.contains("exit status: 0"), "{error}");
}

// A POSIX proxy checks the actual argv/environment before delegating to the
// native macOS/Linux xmllint. A missing --nonet cannot trigger a network wait.
#[cfg(unix)]
#[test]
fn pptx_xsd_passes_nonet_and_displaces_the_inherited_catalog() {
    use std::os::unix::fs::PermissionsExt;
    if let Some(root) = std::env::var_os("PEITHO_TEST_XSD_REMOTE_ROOT") {
        let error = support::assert_package_xsd_with(
            &fixtures::minimal_package(false),
            &PathBuf::from(root),
        )
        .unwrap_err();
        // Refusal wording varies across libxml2 versions, so assert only the
        // version-independent "Skipping the import" diagnostic.
        assert!(error.contains("Skipping the import"), "{error}");
        return;
    }
    let real_xmllint = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|directory| directory.join("xmllint"))
        .find(|path| {
            path.is_file()
                && std::fs::metadata(path)
                    .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
        })
        .expect("xmllint must be installed on PATH (Ubuntu: install libxml2-utils)")
        .canonicalize()
        .unwrap();
    let copied = copied_schema_tree();
    let pml = copied.path().join("transitional/pml.xsd");
    let schema = std::fs::read_to_string(&pml).unwrap();
    let from = "schemaLocation=\"shared-relationshipReference.xsd\"";
    assert!(schema.contains(from));
    std::fs::write(
        pml,
        schema.replacen(
            from,
            "schemaLocation=\"http://127.0.0.1:9/peitho-relationships.xsd\"",
            1,
        ),
    )
    .unwrap();
    let proxy = tempfile::tempdir().unwrap();
    let executable = proxy.path().join("xmllint");
    std::fs::write(
        &executable,
        r#"#!/bin/sh
pptx_nonet=0
for pptx_arg do
  if [ "$pptx_arg" = '--nonet' ]; then pptx_nonet=1; fi
done
if [ "$pptx_nonet" != 1 ]; then
  printf 'missing --nonet\n' >&2
  exit 64
fi
if [ "$XML_CATALOG_FILES" != "$PEITHO_TEST_XSD_EXPECTED_CATALOG" ]; then
  printf 'wrong XML_CATALOG_FILES\n' >&2
  exit 65
fi
printf 'checked\n' >> "$PEITHO_TEST_XSD_COMMAND_LOG"
exec "$PEITHO_TEST_REAL_XMLLINT" "$@"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    let catalog = url::Url::from_file_path(copied.path().join("catalog.xml")).unwrap();
    let command_log = proxy.path().join("commands.log");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "pptx_xsd_passes_nonet_and_displaces_the_inherited_catalog",
            "--nocapture",
        ])
        .env("PATH", proxy.path())
        .env(
            "XML_CATALOG_FILES",
            "file:///must-not-inherit-this-catalog.xml",
        )
        .env("PEITHO_TEST_XSD_REMOTE_ROOT", copied.path())
        .env("PEITHO_TEST_XSD_EXPECTED_CATALOG", catalog.as_str())
        .env("PEITHO_TEST_XSD_COMMAND_LOG", &command_log)
        .env("PEITHO_TEST_REAL_XMLLINT", real_xmllint)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!std::fs::read_to_string(command_log).unwrap().is_empty());
}

#[test]
fn pptx_package_xml_declarations_require_utf8_encoding() {
    let bytes = fixtures::minimal_package(false);
    let path = "ppt/slides/slide1.xml";
    for whitespace in [" ", "\t", "\n", "\r"] {
        let invalid = change_part(&bytes, path, |xml| {
            assert!(xml.contains("Inherited title"));
            let (_, body) = xml.split_once("?>").unwrap();
            format!(
                "<?xml{whitespace}version='1.0' encoding='ISO-8859-1'?>{}",
                body.replacen("Inherited title", "Café", 1)
            )
        });
        for error in [
            support::assert_package_structure(&invalid).unwrap_err(),
            support::assert_package_xsd(&invalid).unwrap_err(),
            support::assert_package_valid(&invalid).unwrap_err(),
        ] {
            assert!(error.contains(path), "{error}");
            assert!(error.contains("encoding must be UTF-8"), "{error}");
            assert!(error.contains("ISO-8859-1"), "{error}");
        }
    }
    for declaration in [
        "<?xml version='1.0' encoding = 'uTf-8'?>",
        "<?xml\tversion='1.0' encoding='UTF-8'?>",
        "<?xml\nversion='1.0' encoding='utf-8'?>",
        "\u{feff}<?xml version='1.0' encoding='utf-8'?>",
        "<?xml version='1.0'?>",
        "",
    ] {
        let valid = change_part(&bytes, path, |xml| {
            let (_, body) = xml.split_once("?>").unwrap();
            format!("{declaration}{body}")
        });
        support::assert_package_valid(&valid).unwrap();
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ooxml-xsd");
    support::assert_package_valid_with(&bytes, &root).unwrap();
}

#[cfg(unix)]
#[test]
fn pptx_xsd_rejects_nonzero_exit_even_with_exact_success_stderr() {
    use std::os::unix::fs::PermissionsExt;
    if std::env::var_os("PEITHO_TEST_XSD_NONZERO_EXIT").is_some() {
        let error = support::assert_package_xsd(&fixtures::design_only_package()).unwrap_err();
        assert!(error.contains("exit status: 7"), "{error}");
        assert!(error.contains("validates\n"), "{error}");
        return;
    }
    let proxy = tempfile::tempdir().unwrap();
    let executable = proxy.path().join("xmllint");
    std::fs::write(
        &executable,
        r#"#!/bin/sh
for pptx_arg do pptx_part=$pptx_arg; done
printf '%s validates\n' "$pptx_part" >&2
exit 7
"#,
    )
    .unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "pptx_xsd_rejects_nonzero_exit_even_with_exact_success_stderr",
            "--nocapture",
        ])
        .env("PATH", proxy.path())
        .env("PEITHO_TEST_XSD_NONZERO_EXIT", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn pptx_xsd_invalid_content_types_without_media_default_keep_binary_media() {
    for failure in ["namespace", "schema"] {
        let invalid = change_part(
            &fixtures::minimal_package(false),
            "[Content_Types].xml",
            |xml| {
                let document = Document::parse(xml).unwrap();
                let png = document
                    .root_element()
                    .children()
                    .find(|node| node.attribute("Extension") == Some("png"))
                    .unwrap();
                let mut changed = xml.to_owned();
                changed.replace_range(png.range(), "");
                if failure == "namespace" {
                    changed.replace(
                        "http://schemas.openxmlformats.org/package/2006/content-types",
                        "urn:unknown-content-types",
                    )
                } else {
                    changed.replacen("<Types ", "<Types invalid=\"1\" ", 1)
                }
            },
        );
        let error = support::assert_package_xsd(&invalid).unwrap_err();
        assert!(error.contains("[Content_Types].xml"), "{error}");
        assert!(
            error.contains(if failure == "namespace" {
                "unrecognized root namespace"
            } else {
                "Schemas validity error"
            }),
            "{error}"
        );
        assert!(
            !error.contains("ppt/media/image1.png"),
            "{failure}: {error}"
        );
    }
}

#[test]
fn pptx_xsd_reports_schema_and_extraction_failures_together() {
    let valid = "<p:presentationPr xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>";
    let invalid = "<p:presentationPr xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\" invalid=\"1\"/>";
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, xml) in [
        ("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" invalid=\"1\"/>"),
        ("ppt/slides", valid),
        ("ppt/slides/slide1.xml", valid),
        ("ppt/zz-invalid.xml", invalid),
    ] {
        writer.start_file(name, SimpleFileOptions::default()).unwrap();
        writer.write_all(xml.as_bytes()).unwrap();
    }
    let bytes = writer.finish().unwrap().into_inner();
    let error = support::assert_package_xsd(&bytes).unwrap_err();
    assert!(error.contains("[Content_Types].xml: xmllint"), "{error}");
    assert!(error.contains("Schemas validity error"), "{error}");
    assert!(
        error.contains("ppt/slides/slide1.xml: cannot extract XML part"),
        "{error}"
    );
    assert!(error.contains("ppt/zz-invalid.xml: xmllint"), "{error}");
}

#[test]
fn pptx_xsd_relative_schema_root_diagnostic_includes_the_given_path() {
    let schema_root = Path::new("relative/schema-root");
    let error = support::assert_package_xsd_with(&fixtures::design_only_package(), schema_root)
        .unwrap_err();
    assert!(error.contains("relative/schema-root"), "{error}");
    assert!(error.contains("schema root must be absolute"), "{error}");
}

#[test]
fn pptx_xsd_reports_schema_namespace_and_parse_failures_together() {
    for content_types in [
        "<Types",
        "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" invalid=\"1\"/>",
    ] {
        let bytes = change_part(&fixtures::minimal_package(false), "[Content_Types].xml", |_| {
            content_types.into()
        });
        let bytes = change_part(&bytes, "docProps/app.xml", |_| "<unknown xmlns=\"urn:unknown\"/>".into());
        let bytes = change_part(&bytes, "ppt/slides/slide1.xml", |_| "<broken".into());
        let bytes = change_part(&bytes, "ppt/theme/theme2.xml", |xml| {
            xml.replacen("<a:clrScheme ", "<a:clrScheme invalid=\"1\" ", 1)
        });
        let error = support::assert_package_xsd(&bytes).unwrap_err();
        for path in ["[Content_Types].xml", "docProps/app.xml", "ppt/slides/slide1.xml", "ppt/theme/theme2.xml"] {
            assert!(error.contains(path), "missing {path}: {error}");
        }
        assert!(error.contains("Schemas validity error"), "{error}");
        assert!(error.contains("unrecognized root namespace"), "{error}");
        assert!(!error.contains("ppt/media/image1.png"), "binary media must not become a parse failure: {error}");
    }
}

#[test]
fn pptx_xsd_reports_missing_content_types_and_other_bad_parts() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file("docProps/app.xml", SimpleFileOptions::default())
        .unwrap();
    writer
        .write_all(b"<unknown xmlns=\"urn:unknown\"/>")
        .unwrap();
    let bytes = writer.finish().unwrap().into_inner();
    let error = support::assert_package_xsd(&bytes).unwrap_err();
    assert!(
        error.contains("missing XML part: [Content_Types].xml"),
        "{error}"
    );
    assert!(error.contains("docProps/app.xml"), "{error}");
    assert!(error.contains("unrecognized root namespace"), "{error}");
}

#[test]
fn pptx_xsd_does_not_skip_unknown_xml_with_an_undeclared_media_extension() {
    let bytes = change_part(
        &fixtures::minimal_package(false),
        "[Content_Types].xml",
        |xml| {
            let document = Document::parse(xml).unwrap();
            let png_default = document
                .root_element()
                .children()
                .find(|node| node.attribute("Extension") == Some("png"))
                .unwrap();
            let mut changed = xml.to_owned();
            changed.replace_range(png_default.range(), "");
            changed
        },
    );
    let path = "ppt/media/image1.png";
    let bytes = change_part_bytes(&bytes, path, |_| {
        b"<unknown xmlns=\"urn:unknown\"/>".to_vec()
    });
    let error = support::assert_package_xsd(&bytes).unwrap_err();
    assert!(error.contains(path), "{error}");
    assert!(error.contains("unrecognized root namespace"), "{error}");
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
    verify_schema_checksums(&directory).unwrap();
}

fn is_upstream_schema(path: &str) -> bool {
    let Some((directory, filename)) = path.split_once('/') else {
        return false;
    };
    matches!(directory, "transitional" | "opc")
        && !filename.contains('/')
        && filename.ends_with(".xsd")
}

fn verify_schema_checksums(directory: &Path) -> Result<(), String> {
    let manifest =
        std::fs::read_to_string(directory.join("SHA256SUMS")).map_err(|error| error.to_string())?;
    let mut recorded = BTreeSet::new();
    for line in manifest.lines() {
        let (expected, path) = line.split_once("  ").ok_or("invalid sha256sum format")?;
        if !is_upstream_schema(path) || expected.len() != 64 || !recorded.insert(path.to_owned()) {
            return Err(format!("invalid or duplicate checksum: {path}"));
        }
        let bytes =
            std::fs::read(directory.join(path)).map_err(|error| format!("{path}: {error}"))?;
        let actual: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if actual != expected {
            return Err(format!("checksum mismatch: {path}"));
        }
    }
    let mut actual = BTreeSet::new();
    for subdirectory in ["transitional", "opc"] {
        let entries = std::fs::read_dir(directory.join(subdirectory))
            .map_err(|error| format!("{subdirectory}: {error}"))?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = format!("{subdirectory}/{}", entry.file_name().to_string_lossy());
            if is_upstream_schema(&path)
                && entry
                    .file_type()
                    .map_err(|error| error.to_string())?
                    .is_file()
            {
                actual.insert(path);
            }
        }
    }
    if recorded.is_empty() || recorded != actual {
        return Err(format!(
            "checksum inventory mismatch: recorded {recorded:?}, actual {actual:?}"
        ));
    }
    Ok(())
}

fn checksum_fixture() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let mut manifest = String::new();
    for (path, bytes) in [
        ("transitional/example.xsd", b"transitional".as_slice()),
        ("opc/example.xsd", b"opc".as_slice()),
    ] {
        let path_on_disk = directory.path().join(path);
        std::fs::create_dir_all(path_on_disk.parent().unwrap()).unwrap();
        std::fs::write(path_on_disk, bytes).unwrap();
        let digest: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        manifest.push_str(&format!("{digest}  {path}\n"));
    }
    std::fs::write(directory.path().join("SHA256SUMS"), manifest).unwrap();
    directory
}

#[test]
fn pptx_xsd_checksums_ignore_local_metadata_and_untracked_files() {
    let directory = checksum_fixture();
    for path in [
        ".DS_Store",
        "transitional/.DS_Store",
        "transitional/.example.xsd.swp",
        "README.md",
        "catalog.xml",
        "LICENSE-ECMA.txt",
        ".gitattributes",
    ] {
        std::fs::write(directory.path().join(path), "local data").unwrap();
    }
    verify_schema_checksums(directory.path()).unwrap();
}

#[test]
fn pptx_xsd_checksums_reject_changed_missing_and_unlisted_schemas() {
    for mutation in ["changed", "missing", "unlisted"] {
        let directory = checksum_fixture();
        let path = if mutation == "unlisted" {
            "transitional/unlisted.xsd"
        } else {
            "transitional/example.xsd"
        };
        if mutation == "missing" {
            std::fs::remove_file(directory.path().join(path)).unwrap();
        } else {
            std::fs::write(directory.path().join(path), "changed bytes").unwrap();
        }
        let error = verify_schema_checksums(directory.path()).unwrap_err();
        assert!(error.contains(path), "{mutation}: {error}");
    }
}

#[test]
fn pptx_relationship_targets_follow_component_grammar_and_validate_as_any_uri() {
    use peitho_core::export::measured::links::{classify_link, LinkTarget};

    let mut probes: Vec<(String, String)> = m::URL_PROBES
        .iter()
        .map(|(raw, expected)| ((*raw).into(), (*expected).into()))
        .collect();
    for (character, encoded) in [
        ("[", "%5B"),
        ("]", "%5D"),
        ("%", "%25"),
        ("|", "%7C"),
        ("^", "%5E"),
        ("`", "%60"),
        ("{", "%7B"),
        ("}", "%7D"),
        (" ", "%20"),
        ("\"", "%22"),
        ("<", "%3C"),
        (">", "%3E"),
    ] {
        for (prefix, suffix) in [
            ("https://a", "b@example.com/"),
            ("https://u:a", "b@example.com/"),
            ("https://example.com/a", "b"),
            ("mailto:a", "b@example.com"),
            ("tel:+1a", "b"),
            ("https://example.com/?a", "b"),
            ("https://example.com/#a", "b"),
        ] {
            probes.push((
                format!("{prefix}{character}{suffix}"),
                format!("{prefix}{encoded}{suffix}"),
            ));
        }
    }
    for (raw, expected) in [
        ("mailto:a b@example.com?subject=x y", "mailto:a%20b@example.com?subject=x%20y"),
        ("tel:+1 234", "tel:+1%20234"),
        ("mailto:a#b#c", "mailto:a#b%23c"),
        ("https://u%az:p%@[::1]:8080/a%", "https://u%25az:p%25@[::1]:8080/a%25"),
        ("https://example.com/a%2fb?q=%4a#%5b", "https://example.com/a%2fb?q=%4a#%5b"),
        ("mailto:a%2fb?subject=%4a#%5b", "mailto:a%2fb?subject=%4a#%5b"),
        ("https://a-._~!$&'()*+,;=:b@example.com/a-._~!$&'()*+,;=:@/b?c-._~!$&()*+,;=:@/?d#e-._~!$&'()*+,;=:@/?f", "https://a-._~!$&'()*+,%3B%3D:b@example.com/a-._~!$&'()*+,;=:@/b?c-._~!$&()*+,;=:@/?d#e-._~!$&'()*+,;=:@/?f"),
        ("mailto:a-._~!$&'()*+,;=:@/b?c-._~!$&'()*+,;=:@/?d#e-._~!$&'()*+,;=:@/?f", "mailto:a-._~!$&'()*+,;=:@/b?c-._~!$&'()*+,;=:@/?d#e-._~!$&'()*+,;=:@/?f"),
    ] {
        probes.push((raw.into(), expected.into()));
    }
    for (prefix, suffix) in [
        ("mailto:a", "b@example.com"),
        ("tel:+1a", "b"),
        ("https://example.com/?a", "b"),
        ("https://example.com/#a", "b"),
    ] {
        probes.push((
            format!("{prefix}\\{suffix}"),
            format!("{prefix}%5C{suffix}"),
        ));
    }
    // url percent-encodes UTF-8 in every component, including opaque paths;
    // it also normalizes scheme/host. Relationship encoding preserves that result.
    for (raw, normalized) in [
        (
            "HTTPS://usér:páss@EXAMPLE.COM:8080/é?q=é#é",
            "https://us%C3%A9r:p%C3%A1ss@example.com:8080/%C3%A9?q=%C3%A9#%C3%A9",
        ),
        (
            "mailto:é@example.com?subject=é#é",
            "mailto:%C3%A9@example.com?subject=%C3%A9#%C3%A9",
        ),
        (
            "https://例え.テスト/é",
            "https://xn--r8jz45g.xn--zckzah/%C3%A9",
        ),
        ("tel:+1é", "tel:+1%C3%A9"),
    ] {
        assert_eq!(url::Url::parse(raw).unwrap().as_str(), normalized, "{raw}");
        probes.push((raw.into(), normalized.into()));
    }

    let mut relationships = String::new();
    for (index, (raw, expected)) in probes.into_iter().enumerate() {
        let LinkTarget::External(url) = classify_link(&raw).unwrap() else {
            panic!("expected external URL: {raw}");
        };
        let target = url.relationship_target();
        assert_eq!(target.as_str(), expected, "{raw}");
        let target = html_escape::encode_double_quoted_attribute(target.as_str());
        relationships.push_str(&format!("<Relationship Id=\"uriProbe{index}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{target}\" TargetMode=\"External\"/>"));
    }
    let bytes = change_part(
        &fixtures::minimal_package(false),
        "ppt/slides/_rels/slide1.xml.rels",
        |xml| {
            let end = xml.rfind("</Relationships>").unwrap();
            format!("{}{relationships}{}", &xml[..end], &xml[end..])
        },
    );
    // Every table entry becomes a Target validated as xs:anyURI by the vendored
    // opc-relationships.xsd, using the existing offline xmllint support.
    support::assert_package_xsd(&bytes).unwrap();
}

#[test]
fn pptx_xsd_links_numbers_notes_enforce_field_ids_order_and_text_bodies() {
    use peitho_core::{export::measured::measure::validate_measurement, pptx::build};
    let deck = m::render(&m::links_numbers_notes_source(false));
    let measured = m::links_numbers_notes(false);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured).unwrap(),
        1.0,
    )
    .unwrap();
    let results = m::capture_results(&plan);
    let captured = plan.complete(results).unwrap();
    let derived = test_support::derive(&captured).unwrap().0;
    let bytes = build(&m::image_bytes(&derived)).unwrap().bytes;
    support::assert_package_valid(&bytes).unwrap();
    fixtures::save_artifact("xsd-links-numbers-notes.pptx", &bytes);
    let invalid_authority = change_part(&bytes, "ppt/slides/_rels/slide1.xml.rels", |xml| {
        xml.replace(
            "https://[::1]:8080/a%5B1%5D",
            "https://%5B::1%5D:8080/a%5B1%5D",
        )
    });
    assert!(support::assert_package_xsd(&invalid_authority).is_err());
    for id in [
        "7D01B867-1873-4EE1-85C6-786748B35920",
        "{7d01b867-1873-4ee1-85c6-786748b35920}",
    ] {
        let invalid = change_part(&bytes, "ppt/slides/slide1.xml", |xml| {
            xml.replace("{7D01B867-1873-4EE1-85C6-786748B35920}", id)
        });
        assert!(support::assert_package_xsd(&invalid).is_err());
    }
    let invalid = change_part(&bytes, "ppt/slides/slide1.xml", |xml| {
        xml.replace("<a:rPr/><a:pPr/>", "<a:pPr/><a:rPr/>")
    });
    assert!(support::assert_package_xsd(&invalid).is_err());
    let invalid = change_part(&bytes, "ppt/slides/slide1.xml", |xml| {
        let doc = Document::parse(xml).unwrap();
        let properties = doc
            .descendants()
            .find(|n| {
                n.has_tag_name("rPr")
                    && n.children().any(|n| n.has_tag_name("hlinkClick"))
                    && n.children().any(|n| n.has_tag_name("highlight"))
            })
            .unwrap();
        let highlight = properties
            .children()
            .find(|n| n.has_tag_name("highlight"))
            .unwrap()
            .range();
        let end = properties.range().end - "</a:rPr>".len();
        format!(
            "{}{}{}{}",
            &xml[..highlight.start],
            &xml[highlight.end..end],
            &xml[highlight],
            &xml[end..]
        )
    });
    assert!(support::assert_package_xsd(&invalid).is_err());
    let empty_notes = change_part(&bytes, "ppt/notesSlides/notesSlide1.xml", |xml| {
        let doc = Document::parse(xml).unwrap();
        let body = doc
            .descendants()
            .find(|n| n.has_tag_name("txBody"))
            .unwrap();
        let paragraphs: Vec<_> = body.children().filter(|n| n.has_tag_name("p")).collect();
        let start = paragraphs.first().unwrap().range().start;
        let end = paragraphs.last().unwrap().range().end;
        format!("{}<a:p/>{}", &xml[..start], &xml[end..])
    });
    support::assert_package_valid(&empty_notes).unwrap();
    let invalid = change_part(&empty_notes, "ppt/notesSlides/notesSlide1.xml", |xml| {
        xml.replace("<a:p/>", "")
    });
    assert!(support::assert_package_xsd(&invalid).is_err());
}
