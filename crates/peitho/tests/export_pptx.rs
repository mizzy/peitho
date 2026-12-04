use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

mod util;

#[allow(dead_code)]
#[path = "../../peitho-core/tests/support/pptx_package.rs"]
mod pptx_package_support;

#[test]
fn export_pptx_missing_chrome_does_not_retain_workspace() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", dir.path().join("missing-chrome"))
        .args(["export", "pptx"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Chrome not found at PEITHO_CHROME_PATH=",
        ))
        .stderr(predicate::str::contains("workspace kept").not());
    assert!(!dir.path().join("deck.pptx").exists());
}

#[cfg(unix)]
#[test]
fn export_pptx_validates_output_before_starting_chrome() {
    use std::os::unix::fs::symlink;
    for output in [
        "deck.md",
        "part.md",
        "css/theme.css",
        "picture.png",
        "fonts/source.woff2",
        "layouts/main.html",
        "syntaxes/crn.sublime-syntax",
        "fonts/nested/out.pptx",
        "fonts",
        "alias.pptx",
        "linked-css/theme.css",
        "linked-fonts/fresh/out.pptx",
    ] {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("deck.md"),
            "# Source\n\n![Picture](picture.png)\n\n---\n<!-- {\"include\":\"part.md\"} -->\n",
        )
        .unwrap();
        fs::write(dir.path().join("part.md"), "# Included\n").unwrap();
        fs::write(dir.path().join("picture.png"), b"resolved image input").unwrap();
        fs::create_dir(dir.path().join("layouts")).unwrap();
        fs::write(dir.path().join("layouts/main.html"), r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="image" accepts="image" arity="0..1"></slot></section>"#).unwrap();
        fs::create_dir(dir.path().join("syntaxes")).unwrap();
        fs::copy(
            util::workspace_root().join("examples/custom-syntax/syntaxes/crn.sublime-syntax"),
            dir.path().join("syntaxes/crn.sublime-syntax"),
        )
        .unwrap();
        fs::create_dir(dir.path().join("css")).unwrap();
        fs::write(
            dir.path().join("css/theme.css"),
            ".peitho-slide { color: black; }",
        )
        .unwrap();
        fs::create_dir_all(dir.path().join("fonts/nested")).unwrap();
        fs::write(dir.path().join("fonts/source.woff2"), b"font input").unwrap();
        symlink("deck.md", dir.path().join("alias.pptx")).unwrap();
        symlink("css", dir.path().join("linked-css")).unwrap();
        symlink("fonts", dir.path().join("linked-fonts")).unwrap();
        let fake = util::fake_chrome(dir.path());
        let before = util::snapshot(dir.path());
        Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", fake)
            .args(["export", "pptx", "deck.md", "-o", output])
            .assert()
            .failure()
            .stderr(predicate::str::contains("output file"))
            .stderr(predicate::str::contains("overlaps build input"));
        assert_eq!(
            util::snapshot(dir.path()),
            before,
            "refused output {output} mutated inputs or started Chrome"
        );
    }

    // The omitted input and output select deck.md and its adjacent deck.pptx.
    // Repeat with an explicit nested input to pin placement beside that input.
    for (input, output) in [
        (None, "deck.pptx"),
        (Some("nested/talk.md"), "nested/talk.pptx"),
    ] {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        let input_path = input.unwrap_or("deck.md");
        fs::write(dir.path().join(input_path), "# Source\n").unwrap();
        symlink(
            if input.is_some() {
                "talk.md"
            } else {
                "deck.md"
            },
            dir.path().join(output),
        )
        .unwrap();
        let fake = util::fake_chrome(dir.path());
        let before = util::snapshot(dir.path());
        let mut command = Command::cargo_bin("peitho").unwrap();
        command
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", fake)
            .args(["export", "pptx"]);
        if let Some(input) = input {
            command.arg(input);
        }
        command
            .assert()
            .failure()
            .stderr(predicate::str::contains("overlaps build input"));
        assert_eq!(util::snapshot(dir.path()), before);
    }
}

#[test]
fn export_pptx_cli_contract() {
    Command::cargo_bin("peitho")
        .unwrap()
        .args(["export", "pptx", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Usage: peitho export pptx [OPTIONS] [INPUT]",
        ))
        .stdout(predicate::str::contains("[default: deck.md]"))
        .stdout(predicate::str::contains("-o, --out <OUT>"))
        .stdout(predicate::str::contains("<INPUT stem>.pptx"));
    for flag in ["--title", "--og-slide", "--base-url", "--scale"] {
        Command::cargo_bin("peitho")
            .unwrap()
            .args(["export", "pptx", flag, "value"])
            .assert()
            .failure()
            .stderr(predicate::str::contains("unexpected argument"));
    }
}

#[cfg(unix)]
#[test]
fn export_pptx_shallow_asset_roots_allow_output_and_failure_preserves_existing_file() {
    use std::os::unix::fs::PermissionsExt;
    for output in ["deck.pptx", "nested/handout.pptx"] {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join("nested")).unwrap();
        fs::write(
            dir.path().join("deck.md"),
            "---\nlayouts: .\ncss: .\nsyntaxes: .\n---\n# Source\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("main.html"),
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        )
        .unwrap();
        fs::write(
            dir.path().join("theme.css"),
            ".peitho-slide { color: black; }",
        )
        .unwrap();
        fs::copy(
            util::workspace_root().join("examples/custom-syntax/syntaxes/crn.sublime-syntax"),
            dir.path().join("crn.sublime-syntax"),
        )
        .unwrap();
        fs::write(dir.path().join(output), b"previous presentation\0\xff").unwrap();
        fs::set_permissions(dir.path().join(output), fs::Permissions::from_mode(0o640)).unwrap();
        let fake = util::fake_chrome(dir.path());
        let before = util::snapshot(dir.path());
        let result = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", fake)
            .args(["export", "pptx", "deck.md", "--out", output])
            .assert()
            .failure()
            .stderr(predicate::str::contains("Chrome PPTX export failed"))
            .stderr(predicate::str::contains("caused by:"))
            .stderr(predicate::str::contains(
                "before publishing DevToolsActivePort",
            ))
            .stderr(predicate::str::contains("stderr: fake Chrome failure"))
            .stderr(predicate::str::contains("pptx-measure.html"))
            .stderr(predicate::str::contains("workspace kept at"));
        assert!(dir.path().join("chrome-started").is_file());
        fs::remove_file(dir.path().join("chrome-started")).unwrap();
        assert_eq!(util::snapshot(dir.path()), before);
        assert_eq!(
            fs::metadata(dir.path().join(output))
                .unwrap()
                .permissions()
                .mode()
                & 0o7777,
            0o640,
            "failed export changed the existing output's permission bits"
        );
        util::remove_retained_workspace(&String::from_utf8_lossy(&result.get_output().stderr));
    }
}

fn package_xml(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .filter_map(|index| {
            let mut part = zip.by_index(index).unwrap();
            let name = part.name().to_owned();
            if !name.ends_with(".xml") {
                return None;
            }
            let mut text = String::new();
            part.read_to_string(&mut text).unwrap();
            Some((name, text))
        })
        .collect()
}

fn slides(parts: &BTreeMap<String, String>) -> impl Iterator<Item = &str> {
    parts
        .iter()
        .filter(|(path, _)| path.starts_with("ppt/slides/slide") && path.ends_with(".xml"))
        .map(|(_, xml)| xml.as_str())
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_minimal_smoke() {
    let chrome = util::test_chrome_path().expect("Chrome is required for PPTX smoke test");
    let dir = tempdir().unwrap();
    let output = dir.path().join("minimal.pptx");
    // fs::write uses 0666 & !umask. Creating a sibling measures the inherited
    // umask without changing this test process's global umask.
    #[cfg(unix)]
    let expected_mode = {
        use std::os::unix::fs::PermissionsExt;
        let sibling = dir.path().join("mode-reference");
        fs::write(&sibling, []).unwrap();
        fs::metadata(sibling).unwrap().permissions().mode() & 0o777
    };
    Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(util::workspace_root().join("examples/minimal/deck.md"))
        .arg("-o")
        .arg(&output)
        .assert()
        .success()
        .stdout(predicate::str::contains("exported 3 slide(s)"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            expected_mode
        );
    }
    let bytes = fs::read(output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    assert_eq!(slides(&parts).count(), 3);
    assert!(slides(&parts).any(|xml| {
        let doc = roxmltree::Document::parse(xml).unwrap();
        doc.descendants().any(|node| {
            node.has_tag_name(("http://schemas.openxmlformats.org/drawingml/2006/main", "t"))
                && node.text() == Some("Peitho Architecture")
        })
    }));
    assert!(slides(&parts).any(|xml| xml.contains("<p:ph")));
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_steps_report_each_diagnostic_once_with_page_and_slot() {
    let chrome = util::test_chrome_path().expect("Chrome is required for PPTX diagnostics test");
    let dir = tempdir().unwrap();
    let output = dir.path().join("steps.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(
            util::workspace_root()
                .join("crates/peitho/tests/fixtures/pptx-links-numbers-notes/deck.md"),
        )
        .arg("-o")
        .arg(&output)
        .assert()
        .success()
        .stdout(predicate::str::contains("exported 4 slide(s)"));
    let messages = format!(
        "{}{}",
        String::from_utf8_lossy(&result.get_output().stdout),
        String::from_utf8_lossy(&result.get_output().stderr),
    );
    let diagnostics: Vec<_> = messages
        .lines()
        .filter(|line| line.starts_with("note: ") || line.starts_with("warning: "))
        .collect();
    assert!(!diagnostics.is_empty(), "{messages}");
    let unique: std::collections::BTreeSet<_> = diagnostics.iter().copied().collect();
    assert_eq!(
        unique.len(),
        diagnostics.len(),
        "duplicate diagnostics: {messages}"
    );
    for target in [
        "../deck",
        "#local",
        "custom:target",
        "../table",
        "#table",
        "../list",
        "#list",
    ] {
        let matching: Vec<_> = diagnostics
            .iter()
            .filter(|line| line.contains(target))
            .collect();
        assert_eq!(matching.len(), 1, "{target}: {messages}");
        assert!(
            matching[0].contains("links") && matching[0].contains("body"),
            "{}",
            matching[0]
        );
    }
    assert_eq!(slides(&package_xml(&fs::read(output).unwrap())).count(), 4);
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_public_filtering_retains_skipped_slides() {
    let chrome = util::test_chrome_path().expect("Chrome is required for PPTX filtering test");
    let dir = tempdir().unwrap();
    let input = dir.path().join("deck.md");
    fs::write(&input, "# Published\n\n---\n<!-- {\"draft\":true} -->\n# Draft\n\n---\n<!-- {\"present_only\":true} -->\n# Live only\n\n---\n<!-- {\"skip\":true} -->\n# Skipped\n").unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(&input)
        .assert()
        .success()
        .stdout(predicate::str::contains("exported 2 slide(s)"));
    let parts = package_xml(&fs::read(input.with_extension("pptx")).unwrap());
    assert_eq!(slides(&parts).count(), 2);
    let text = slides(&parts).collect::<String>();
    assert!(text.contains("Published") && text.contains("Skipped"));
    assert!(!text.contains("Draft") && !text.contains("Live only"));
}
