use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use assert_cmd::{assert::OutputAssertExt, Command};
use peitho_core::manifest::{Manifest, ManifestSlide};
use predicates::prelude::*;
use tempfile::tempdir;

mod util;

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_warns_once_for_missing_stylesheet_import_and_succeeds() {
    let Some(chrome) = util::test_chrome_path() else {
        println!("skipping missing stylesheet import test: Chrome not found");
        return;
    };
    let dir = tempdir().unwrap();
    util::copy_deck_dir(&util::workspace_root().join("examples/keynote"), dir.path());
    fs::write(
        dir.path().join("css/00-missing.css"),
        r#"@import url("fonts/missing/index.css") layer(fonts);"#,
    )
    .unwrap();

    let output = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .output()
        .unwrap();
    util::remove_retained_workspace_if_failed(&output);
    output.assert()
        .success()
        .stderr(predicate::str::contains(
            "warning: 00-missing.css imports \"fonts/missing/index.css\", which is not a file in the output; browsers ignore it and the PowerPoint and Keynote exports skip it",
        ).count(1));
    assert!(fs::read(dir.path().join("deck.pptx"))
        .unwrap()
        .starts_with(b"PK"));
}

#[path = "util/pptx_visual.rs"]
mod pptx_visual;

#[test]
#[ignore = "requires the pinned renderer; run scripts/pptx-e2e.sh cargo test -p peitho --test export_pptx pptx_visual_fidelity_and_regression -- --ignored --exact --test-threads=1"]
fn pptx_visual_fidelity_and_regression() {
    pptx_visual::run();
}

#[allow(clippy::result_large_err)]
#[path = "../../peitho-core/tests/support/export_measure.rs"]
mod measurement_fixtures;

#[allow(dead_code)]
#[path = "../../peitho-core/tests/support/pptx_package.rs"]
mod pptx_package_support;

use pptx_package_support::package_parts;

#[path = "../../peitho-core/tests/support/embed_card_cache_key.rs"]
mod embed_card_cache_key;
#[path = "../../peitho-core/tests/support/generic_oembed_cache_key.rs"]
mod generic_oembed_cache_key;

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
            .assert();
        let stderr = String::from_utf8_lossy(&result.get_output().stderr);
        let log = fs::read(util::retained_workspace(&stderr).join("chrome-stderr.log"));
        util::remove_retained_workspace(&stderr);
        assert_eq!(log.unwrap(), b"fake Chrome failure\n");
        result
            .failure()
            .stderr(predicate::str::contains("Chrome PPTX export failed"))
            .stderr(predicate::str::contains("caused by:"))
            .stderr(predicate::str::contains(
                "before publishing DevToolsActivePort",
            ))
            .stderr(predicate::str::contains("fake Chrome failure").not())
            .stderr(predicate::str::contains("stderr:").not())
            .stderr(predicate::str::contains("chrome-stderr.log"))
            .stderr(predicate::str::contains("export-measure.html"))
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
    }
}

fn package_xml(bytes: &[u8]) -> BTreeMap<String, String> {
    package_parts(bytes)
        .unwrap()
        .into_iter()
        .filter(|(name, _)| name.ends_with(".xml") || name.ends_with(".rels"))
        .map(|(name, content)| (name, String::from_utf8(content).unwrap()))
        .collect()
}

fn package_differences(expected: &[u8], actual: &[u8]) -> String {
    let expected_parts = package_parts(expected).unwrap();
    let actual_parts = package_parts(actual).unwrap();
    let names: BTreeSet<_> = expected_parts.keys().chain(actual_parts.keys()).collect();
    let mut differences = Vec::new();
    for name in names {
        let (expected, actual) = (expected_parts.get(name), actual_parts.get(name));
        if expected == actual {
            continue;
        }
        let (Some(expected), Some(actual)) = (expected, actual) else {
            differences.push(format!(
                "{name}: final length={:?}, steps length={:?}",
                expected.map(Vec::len),
                actual.map(Vec::len)
            ));
            continue;
        };
        let offset = expected
            .iter()
            .zip(actual)
            .position(|(a, b)| a != b)
            .unwrap_or(expected.len().min(actual.len()));
        differences.push(format!(
            "{name}: final length={}, steps length={}, first differing byte={offset}",
            expected.len(),
            actual.len()
        ));
        if name.ends_with(".xml") || name.ends_with(".rels") {
            let nearby = |bytes: &[u8]| {
                String::from_utf8_lossy(
                    &bytes[offset.saturating_sub(80)..bytes.len().min(offset + 160)],
                )
                .into_owned()
            };
            differences.push(format!(
                "  final near difference: {:?}\n  steps near difference: {:?}",
                nearby(expected),
                nearby(actual)
            ));
        }
    }
    if differences.is_empty() {
        differences.push("entry payloads match; ZIP metadata or compression differs".into());
    }
    let offset = expected.iter().zip(actual).position(|(a, b)| a != b);
    format!(
        "final length={}, steps length={}, first differing ZIP byte={offset:?}; differing parts:\n{}",
        expected.len(),
        actual.len(),
        differences.join("\n")
    )
}

fn slides(parts: &BTreeMap<String, String>) -> impl Iterator<Item = &str> {
    let mut slides: Vec<_> = parts
        .iter()
        .filter_map(|(path, xml)| {
            let number = path
                .strip_prefix("ppt/slides/slide")?
                .strip_suffix(".xml")?
                .parse::<usize>()
                .ok()?;
            Some((number, xml.as_str()))
        })
        .collect();
    slides.sort_unstable_by_key(|(number, _)| *number);
    slides.into_iter().map(|(_, xml)| xml)
}

#[test]
fn slides_are_returned_in_presentation_order() {
    let parts = BTreeMap::from([
        ("ppt/slides/slide1.xml".into(), "first".into()),
        ("ppt/slides/slide10.xml".into(), "tenth".into()),
        ("ppt/slides/slide2.xml".into(), "second".into()),
        ("ppt/slides/_rels/slide1.xml.rels".into(), "rels".into()),
    ]);
    assert_eq!(
        slides(&parts).collect::<Vec<_>>(),
        ["first", "second", "tenth"]
    );
}

const MATRIX_ROWS: &[(&str, &str)] = &[
    ("minimal", "examples/minimal/deck.md"),
    ("two-column", "examples/two-column/deck.md"),
    ("code-emphasis", "examples/code-emphasis/deck.md"),
    ("math", "examples/math/deck.md"),
    ("image-showcase", "examples/image-showcase/deck.md"),
    ("footnotes", "examples/footnotes/deck.md"),
    ("incremental-reveal", "examples/incremental-reveal/deck.md"),
    (
        "notes",
        "crates/peitho/tests/fixtures/export-measure/notes.md",
    ),
    (
        "mixed",
        "crates/peitho/tests/fixtures/export-measure/mixed.md",
    ),
    (
        "cards",
        "crates/peitho/tests/fixtures/export-measure/cards.md",
    ),
];

fn matrix_pages<'a>(manifest: &'a Manifest, mode: &str) -> Vec<(usize, &'a ManifestSlide)> {
    manifest
        .slides()
        .iter()
        .enumerate()
        .flat_map(|(index, slide)| {
            let count = if mode == "steps" {
                slide.reveal_steps() + 1
            } else {
                1
            };
            std::iter::repeat_n((index + 1, slide), count)
        })
        .collect()
}

fn with_frontmatter_setting(source: &str, key: &str, value: &str) -> String {
    let (settings, body) = source.strip_prefix("---\n").map_or(("", source), |source| {
        source
            .split_once("\n---\n")
            .expect("fixture frontmatter closes")
    });
    let mut settings: Vec<_> = settings
        .lines()
        .filter(|line| !line.starts_with(&format!("{key}:")))
        .collect();
    let setting = format!("{key}: {value}");
    settings.push(&setting);
    format!("---\n{}\n---\n{body}", settings.join("\n"))
}

fn matrix_deck(source: &str) -> tempfile::TempDir {
    let source = util::workspace_root().join(source);
    let dir = tempdir().unwrap();
    util::copy_deck_dir(source.parent().unwrap(), dir.path());
    let mut markdown = with_frontmatter_setting(
        &fs::read_to_string(&source).unwrap(),
        "public_reveal",
        "final",
    );
    if source.ends_with("incremental-reveal/deck.md") {
        // This example has no numbering by default; exercise literal logical
        // numbers on its step copies without changing the authored example.
        markdown = with_frontmatter_setting(&markdown, "page_numbers", "current");
    }
    fs::write(dir.path().join("deck.md"), markdown).unwrap();
    if source.ends_with("cards.md") {
        seed_matrix_card_caches(dir.path());
    }
    dir
}

fn seed_matrix_card_caches(root: &Path) {
    let fixtures = util::workspace_root().join("crates/peitho-core/tests/fixtures");
    let cache = root.join(".peitho/embeds-cache");
    fs::create_dir_all(&cache).unwrap();
    for (key, extension, fixture) in [
        (
            embed_card_cache_key::PINNED_BUILTIN_EMBED_CARD_CACHE_KEY,
            "json",
            "x-oembed-response.json",
        ),
        (
            generic_oembed_cache_key::PINNED_GENERIC_OEMBED_JSON_CACHE_KEY,
            "json",
            "youtube-oembed-response.json",
        ),
        (
            generic_oembed_cache_key::PINNED_GENERIC_OEMBED_THUMBNAIL_CACHE_KEY,
            "jpg",
            "youtube-thumbnail.jpg",
        ),
    ] {
        fs::copy(
            fixtures.join(fixture),
            cache.join(format!("{key}.{extension}")),
        )
        .unwrap();
    }
}

fn build_matrix_manifest(root: &Path) -> Manifest {
    fs::create_dir_all(root.join("empty-bin")).unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(root)
        // Prove that every row builds without curl, external renderers, or a
        // Chrome embed screenshot. PPTX capture itself uses real Chrome later.
        .env("PATH", root.join("empty-bin"))
        .env("PEITHO_CHROME_PATH", root.join("missing-chrome"))
        .timeout(Duration::from_secs(30))
        .args(["build", "deck.md", "--out", "matrix-dist"])
        .assert()
        .success();
    serde_json::from_slice(&fs::read(root.join("matrix-dist/manifest.json")).unwrap()).unwrap()
}

#[test]
fn export_pptx_fixture_matrix_decks_build_offline() {
    // Existing build/render suites cover the examples. Only these three new
    // authored fixtures need another build; all three also pin the empty-PATH
    // property, including cache-only cards and built-in math.
    for &(name, source) in MATRIX_ROWS
        .iter()
        .filter(|(name, _)| matches!(*name, "notes" | "mixed" | "cards"))
    {
        let dir = matrix_deck(source);
        let manifest = build_matrix_manifest(dir.path());
        if name == "notes" {
            assert_eq!(manifest.slides().len(), 3);
            assert!(manifest
                .slides()
                .iter()
                .any(|s| s.key().as_str() == "skipped" && s.skip()));
            assert_eq!(
                manifest.slides().iter().filter(|s| s.has_notes()).count(),
                2
            );
        }
        if name == "cards" {
            assert_local_card_html(dir.path());
        }
    }
}

fn assert_local_card_html(root: &Path) {
    let slide_dir = root.join("matrix-dist/slides");
    let html: String = fs::read_dir(slide_dir)
        .unwrap()
        .map(|entry| fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    for marker in [
        "peitho-embed-card__tweet-text",
        "peitho-generic-embed-card__thumbnail",
        "Rick Astley",
    ] {
        assert!(
            html.contains(marker),
            "missing cached card content: {marker}"
        );
    }
    for remote in ["<iframe", "<script", "src=\"http:", "src=\"https:"] {
        assert!(
            !html.contains(remote),
            "network-capable card HTML: {remote}"
        );
    }
}

#[cfg(unix)]
fn forbid_matrix_curl(command: &mut Command, root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let bin = root.join("network-guard");
    fs::create_dir_all(&bin).unwrap();
    let curl = bin.join("curl");
    fs::write(&curl, "#!/bin/sh\nprintf called > curl-called\nexit 97\n").unwrap();
    fs::set_permissions(curl, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![bin];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    command.env("PATH", std::env::join_paths(paths).unwrap());
}

// Both structural and visual E2E use this export path and the same row table.
fn export_matrix(root: &Path, chrome: &Path, context: &str, kind: &str) -> (Vec<u8>, String) {
    let output = format!("matrix.{kind}");
    let mut command = Command::cargo_bin("peitho").unwrap();
    command
        .current_dir(root)
        .env("PEITHO_CHROME_PATH", chrome)
        .timeout(Duration::from_secs(120))
        .args(["export", kind, "deck.md", "-o", &output]);
    #[cfg(unix)]
    forbid_matrix_curl(&mut command, root);
    let result = command.output().unwrap_or_else(|error| {
        panic!(
            "{context}: cannot run {kind} export: {error}; command={command:?}; root={}",
            root.display()
        )
    });
    let stderr = String::from_utf8_lossy(&result.stderr).into_owned();
    if let Some(destination) = std::env::var_os("PPTX_ARTIFACT_DIR") {
        fs::create_dir_all(&destination).unwrap();
        fs::write(
            Path::new(&destination).join(format!("{context}-export-{kind}.log")),
            format!(
                "status={}\nstdout:\n{}\nstderr:\n{stderr}",
                result.status,
                String::from_utf8_lossy(&result.stdout)
            ),
        )
        .unwrap();
    }
    util::remove_retained_workspace_if_failed(&result);
    assert!(
        result.status.success(),
        "{context}: {kind} export failed with {}\nstdout:\n{}\nstderr:\n{stderr}",
        result.status,
        String::from_utf8_lossy(&result.stdout),
    );
    let path = root.join(output);
    let bytes = fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "{context}: {kind} export returned {} but cannot read {}: {error}\nstdout:\n{}\nstderr:\n{stderr}",
            result.status,
            path.display(),
            String::from_utf8_lossy(&result.stdout)
        )
    });
    if let Some(destination) = std::env::var_os("PPTX_ARTIFACT_DIR") {
        fs::write(
            Path::new(&destination).join(format!("{context}.{kind}")),
            &bytes,
        )
        .unwrap();
    }
    (bytes, stderr)
}

#[test]
#[ignore = "requires real Chrome and xmllint; 20 exports, all inputs and card caches are local"]
fn export_pptx_fixture_matrix() {
    let chrome = util::test_chrome_path().expect("Chrome is required for the PPTX fixture matrix");
    let schema_root = util::workspace_root().join("crates/peitho-core/tests/ooxml-xsd");
    for &(name, source) in MATRIX_ROWS {
        let dir = matrix_deck(source);
        let manifest = build_matrix_manifest(dir.path());
        let has_steps = manifest.slides().iter().any(|s| s.reveal_steps() != 0);
        let caches =
            (name == "cards").then(|| util::snapshot(&dir.path().join(".peitho/embeds-cache")));
        let mut final_bytes = None;
        for mode in ["final", "steps"] {
            let context = format!("{name}-{mode}");
            eprintln!("PPTX matrix: {context}");
            let markdown = fs::read_to_string(dir.path().join("deck.md")).unwrap();
            fs::write(
                dir.path().join("deck.md"),
                with_frontmatter_setting(&markdown, "public_reveal", mode),
            )
            .unwrap();
            let (bytes, stderr) = export_matrix(dir.path(), &chrome, &context, "pptx");
            if !has_steps {
                if mode == "final" {
                    final_bytes = Some(bytes.clone());
                } else {
                    // measurement_pages selects step 0 in both modes without
                    // reveals; Package::finish fixes ZIP metadata and ordering.
                    let expected = final_bytes.as_ref().unwrap();
                    assert!(
                        expected == &bytes,
                        "{name}: without reveal steps, final and steps packages must be byte-identical\n{}",
                        package_differences(expected, &bytes)
                    );
                }
            }
            pptx_package_support::assert_package_valid_with(&bytes, &schema_root)
                .unwrap_or_else(|error| panic!("{context}: {error}"));
            let parts = package_xml(&bytes);
            assert_eq!(
                slides(&parts).count(),
                matrix_pages(&manifest, mode).len(),
                "{context}"
            );
            assert_matrix_features(name, mode, &manifest, &bytes, &parts);
            assert_matrix_notes_diagnostics(name, mode, &context, &stderr);
            assert!(
                !dir.path().join("curl-called").exists(),
                "{context}: called curl"
            );
            if let Some(caches) = &caches {
                assert_eq!(
                    &util::snapshot(&dir.path().join(".peitho/embeds-cache")),
                    caches
                );
            }
        }
    }
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_titled_code_box_matches_untitled_in_the_chrome_matrix() {
    let chrome =
        util::test_chrome_path().expect("Chrome is required for the rounded code box matrix");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(dir.path().join("layouts/main.html"),
        r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="code" accepts="code" arity="1"></slot></section>"#).unwrap();
    fs::write(dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n<!-- {\"key\":\"untitled\"} -->\n# Code\n\n```rust\nfn main() {}\n```\n\n---\n\n<!-- {\"key\":\"titled\"} -->\n# Code\n\n```rust title=\"main.rs\"\nfn main() {}\n```\n").unwrap();
    // Both pre boxes occupy the same slide coordinates. The native caption
    // has its own line above the titled pre and owns no background paint.
    for (radius, border, adjustment) in [(12, 4, 6410), (1, 4, 0), (12, 0, 7500)] {
        fs::write(dir.path().join("css/theme.css"), format!(
            ".peitho-slide {{ position:relative; box-sizing:border-box; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:white; color:black; font:24px/32px monospace; }} h1 {{ position:absolute; left:80px; top:40px; margin:0; font:inherit; }} .code-block {{ margin:0; width:1120px; height:360px; }} .code-title {{ position:absolute; left:80px; top:160px; margin:0; opacity:1; }} pre {{ position:absolute; box-sizing:border-box; left:80px; top:200px; width:1120px; height:160px; margin:0; padding:24px; background:rgb(240,240,240); border:{border}px solid rgba(1,2,3,0.5); border-radius:{radius}px; font:inherit; }} code {{ font:inherit; }}"
        )).unwrap();
        for mode in ["final", "steps"] {
            let source = fs::read_to_string(dir.path().join("deck.md")).unwrap();
            fs::write(
                dir.path().join("deck.md"),
                with_frontmatter_setting(&source, "public_reveal", mode),
            )
            .unwrap();
            let context = format!("rounded-code-{radius}-{border}-{mode}");
            let (bytes, stderr) = export_matrix(dir.path(), &chrome, &context, "pptx");
            pptx_package_support::assert_package_valid_with(
                &bytes,
                &util::workspace_root().join("crates/peitho-core/tests/ooxml-xsd"),
            )
            .unwrap();
            let parts = package_xml(&bytes);
            let slides: Vec<_> = slides(&parts).collect();
            assert_eq!(slides.len(), 2);
            let mut properties = Vec::new();
            for slide in slides {
                let doc = roxmltree::Document::parse(slide).unwrap();
                assert!(
                    !doc.descendants().any(|n| n.has_tag_name("bg")),
                    "{context}: {slide}"
                );
                let decorations: Vec<_> = doc
                    .descendants()
                    .filter(|n| {
                        n.has_tag_name("sp")
                            && n.descendants().any(|c| {
                                c.has_tag_name("cNvPr")
                                    && c.attribute("name")
                                        .is_some_and(|name| name.starts_with("Decoration "))
                            })
                    })
                    .collect();
                assert_eq!(decorations.len(), 1, "{context}: {slide}");
                let shape = decorations[0];
                let geometry = shape
                    .descendants()
                    .find(|n| n.has_tag_name("prstGeom"))
                    .unwrap();
                assert_eq!(geometry.attribute("prst"), Some("roundRect"));
                let expected = format!("val {adjustment}");
                assert!(geometry.descendants().any(
                    |n| n.has_tag_name("gd") && n.attribute("fmla") == Some(expected.as_str())
                ));
                let properties_node = shape.children().find(|n| n.has_tag_name("spPr")).unwrap();
                properties.push(slide[properties_node.range()].to_owned());
            }
            // Includes the frame, solid fill, stroke and corner adjustment.
            assert_eq!(properties[0], properties[1], "{context}");
            assert!(
                !stderr.contains("remains in the background"),
                "{context}: {stderr}"
            );
        }
    }
}

fn drawing_text(node: roxmltree::Node<'_, '_>) -> String {
    node.descendants()
        .filter(|n| n.has_tag_name(("http://schemas.openxmlformats.org/drawingml/2006/main", "t")))
        .filter_map(|n| n.text())
        .collect()
}

fn text_shape<'a, 'input>(
    doc: &'a roxmltree::Document<'input>,
    name: &str,
) -> roxmltree::Node<'a, 'input> {
    doc.descendants()
        .find(|node| {
            node.has_tag_name("sp")
                && node
                    .descendants()
                    .any(|n| n.has_tag_name("cNvPr") && n.attribute("name") == Some(name))
        })
        .unwrap()
}

fn relationship_target(parts: &BTreeMap<String, String>, relationships: &str, id: &str) -> String {
    let doc = roxmltree::Document::parse(&parts[relationships]).unwrap();
    doc.descendants()
        .find(|n| n.attribute("Id") == Some(id))
        .unwrap()
        .attribute("Target")
        .unwrap()
        .to_owned()
}

fn picture_part(
    parts: &BTreeMap<String, String>,
    picture: roxmltree::Node<'_, '_>,
    slide: usize,
) -> String {
    let blip = picture
        .descendants()
        .find(|n| n.has_tag_name("blip"))
        .unwrap();
    let id = blip
        .attribute((
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "embed",
        ))
        .unwrap();
    let target = relationship_target(
        parts,
        &format!("ppt/slides/_rels/slide{slide}.xml.rels"),
        id,
    );
    format!("ppt/{}", target.strip_prefix("../").unwrap())
}

fn picture_bytes(
    bytes: &[u8],
    parts: &BTreeMap<String, String>,
    picture: roxmltree::Node<'_, '_>,
    slide: usize,
) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut entry = zip.by_name(&picture_part(parts, picture, slide)).unwrap();
    let mut content = Vec::new();
    entry.read_to_end(&mut content).unwrap();
    content
}

fn assert_matrix_notes_diagnostics(name: &str, mode: &str, context: &str, stderr: &str) {
    if matches!(name, "notes" | "mixed" | "cards") {
        let note = |key, slot, fragment, line, message| {
            format!(
                "note: slide '{key}' step 0, slot '{slot}', fragment '{fragment}' at source line {line}: {message}"
            )
        };
        let raster = "content is rasterized as a picture";
        // matrix_deck adds public_reveal to frontmatter, shifting source lines by one.
        let (key, step, line) = match name {
            "notes" => ("notes", usize::from(mode == "final"), 8),
            "mixed" => ("mixed", 0, 8),
            "cards" => ("x-card", 0, 7),
            _ => unreachable!(),
        };
        let mut expected = vec![format!(
            "warning: slide '{key}' step {step}, slot 'title', fragment 'title:0' at source line {line}: font \"Inter\" is not embedded; recipients without it will see substitution and different line breaks"
        )];
        if name == "mixed" {
            for message in [
                "link \"../matrix\" is kept as plain text",
                "link \"#matrix\" is kept as plain text",
                "link \"custom:matrix\" uses a scheme a pptx hyperlink does not support and is kept as plain text",
            ] {
                expected.push(note("mixed", "body", "body:4", 25, message));
            }
            expected.push(note("mixed", "body", "body:2", 18, raster));
            for (fragment, line) in [("image:0", 41), ("image:1", 43)] {
                expected.push(note("conversions", "image", fragment, line, raster));
            }
        } else {
            if name == "cards" {
                for (key, line) in [("x-card", 9), ("generic-card", 17)] {
                    expected.push(note(key, "body", "body:0", line, raster));
                }
            }
            for slot in ["code", "image"] {
                expected.push(format!(
                    "note: deck: layout \"layout\", slot {slot:?}: no slide fills this slot; no placeholder is created"
                ));
            }
        }
        let mut actual: Vec<_> = stderr
            .lines()
            .filter(|line| line.starts_with("note:") || line.starts_with("warning:"))
            .collect();
        expected.sort_unstable();
        actual.sort_unstable();
        assert_eq!(
            actual,
            expected,
            "{context}: unexpected diagnostics\nactual diagnostics:\n{}",
            actual.join("\n")
        );
        return;
    }

    // Example decks may gain diagnostics; each expected note must still occur once.
    let note_once = |key: &str, slot: &str, fragment: &str, message: &str| {
        assert_eq!(
            stderr
                .lines()
                .filter(|line| {
                    line.starts_with("note:")
                        && line.contains(&format!("slide '{key}' step "))
                        && line.contains(&format!(", slot '{slot}', fragment '{fragment}'"))
                        && line.ends_with(message)
                })
                .count(),
            1,
            "{context}: expected one note for {key}/{slot}/{fragment}: {message}\nactual stderr:\n{stderr}"
        );
    };
    let raster = "content is rasterized as a picture";
    if name == "math" {
        for key in ["build-time-math", "matrices", "limits"] {
            note_once(key, "body", "body:1", raster);
        }
    }
}

fn assert_matrix_card_pixels(context: &str, index: usize, raster: &RasterPixels) {
    let placement = (raster.left, raster.top, raster.width, raster.height);
    let dimensions = (raster.info.width, raster.info.height);
    if index == 0 {
        // Only the cached tweet body uses this colour; the author, border and
        // empty card cannot supply it. Report its full bounds as well as the
        // sampling-window count if font or layout differences move the text.
        let mut ink = 0;
        let mut total = 0;
        let mut bounds = None;
        for y in 0..raster.info.height {
            for x in 0..raster.info.width {
                if raster.on_white_at_pixel(x, y) != [139, 36, 89] {
                    continue;
                }
                let x = x as i32 + (raster.left * 2.0).round() as i32;
                let y = y as i32 + (raster.top * 2.0).round() as i32;
                total += 1;
                ink += usize::from((200..1880).contains(&x) && (312..520).contains(&y));
                let b = bounds.get_or_insert((x, y, x + 1, y + 1));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
            }
        }
        assert!(
            ink > 100,
            "{context}: cached X tweet text colour #8b2459: actual pixels in device window (200,312)..(1880,520)={ink}, expected >100; total pixels={total}, device bbox={bounds:?}, placement={placement:?}, PNG={dimensions:?}, scale=2"
        );
    } else {
        // The image content starts at (100,132): slide padding (80,112),
        // card border + padding (19), then the thumbnail's one-pixel border.
        // These samples are from the pinned 480x360 YouTube thumbnail, scaled
        // into its 160x120 CSS-pixel content box. Allow JPEG resampling noise.
        let samples = [
            (120, 192, [59, 72, 107]),
            (180, 192, [173, 121, 125]),
            (220, 162, [162, 140, 178]),
        ]
        .map(|(x, y, expected)| {
            (
                x,
                y,
                raster.on_white_at_device_pixel(x * 2, y * 2),
                expected,
            )
        });
        for (x, y, actual, expected) in samples {
            assert!(
                actual
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 30),
                "{context}: cached generic thumbnail at CSS ({x},{y}): actual={actual:?}, expected={expected:?}, channel tolerance=30; all samples (x,y,actual,expected)={samples:?}, placement={placement:?}, PNG={dimensions:?}, scale=2"
            );
        }
    }
}

fn assert_matrix_features(
    name: &str,
    mode: &str,
    manifest: &Manifest,
    bytes: &[u8],
    parts: &BTreeMap<String, String>,
) {
    let slide_xml: Vec<_> = slides(parts).collect();
    let text: String = slide_xml
        .iter()
        .map(|xml| drawing_text(roxmltree::Document::parse(xml).unwrap().root()))
        .collect();
    let expected_text: &[&str] = match name {
        "minimal" => &["Peitho Architecture", "Convention Mapping", "Distribution"],
        "two-column" => &[
            "Convention mapping alone cannot pick",
            "A Markdown-native extension",
        ],
        "code-emphasis" => &[
            "Stepping Through a Function",
            "let session",
            "Labels Stay With Their Blocks",
        ],
        "math" => &["Build-time Math", "Matrices", "Limits"],
        "image-showcase" => &["Image Showcase"],
        "footnotes" => &[
            "The same label keeps the same number",
            "Numbering follows first-reference order",
            "Footnote bodies support inline Markdown",
        ],
        "incremental-reveal" => &[
            "Incremental Reveal",
            "Nested evidence travels with its parent",
            "Static Slide for Contrast",
        ],
        "notes" => &[
            "Public notes",
            "MATRIX_SKIPPED_BODY",
            "Public slide without notes",
        ],
        "mixed" => &[
            "Mixed slot",
            "Matrix cell",
            "matrix_code",
            "Matrix nested list",
            "Matrix external",
            "Matrix relative",
            "Matrix fragment",
            "Matrix unsupported",
        ],
        "cards" => &["Cached X card", "Cached generic card"],
        _ => panic!("unknown matrix row {name}"),
    };
    for expected in expected_text {
        assert!(
            text.contains(expected),
            "{name}-{mode}: missing editable text {expected:?}: {text}"
        );
    }
    if matches!(name, "math" | "image-showcase" | "cards") {
        for (index, xml) in slide_xml.iter().enumerate() {
            let doc = roxmltree::Document::parse(xml).unwrap();
            let pictures: Vec<_> = doc
                .descendants()
                .filter(|n| n.has_tag_name("pic"))
                .collect();
            assert_eq!(pictures.len(), 1, "{name}-{mode}: slide {}", index + 1);
            let target = picture_part(parts, pictures[0], index + 1);
            assert!(
                target.starts_with("ppt/media/") && target.ends_with(".png"),
                "{target}"
            );
            if name != "image-showcase" {
                let raster = raster_pixels(bytes, parts, pictures[0], index + 1);
                if name == "cards" {
                    assert_matrix_card_pixels(&format!("{name}-{mode}"), index, &raster);
                    continue;
                }
                let channels = raster.info.color_type.samples();
                assert!(
                    raster
                        .pixels
                        .chunks(channels)
                        .any(|pixel| (channels == 3 || pixel[3] != 0) && pixel[..3] != [255; 3]),
                    "{name}: picture must contain ink"
                );
            }
        }
    }
    if matches!(name, "incremental-reveal" | "notes" | "mixed") {
        // Layout derivation switches the whole deck to literals only when a
        // nonfinal page exists; final exports retain physical slidenum fields.
        let literal = mode == "steps" && manifest.slides().iter().any(|s| s.reveal_steps() != 0);
        for (xml, (number, _)) in slide_xml.iter().zip(matrix_pages(manifest, mode)) {
            let doc = roxmltree::Document::parse(xml).unwrap();
            let shape = doc
                .descendants()
                .find(|n| {
                    n.has_tag_name("sp")
                        && n.descendants()
                            .any(|p| p.has_tag_name("ph") && p.attribute("type") == Some("sldNum"))
                })
                .unwrap_or_else(|| {
                    panic!("{name}-{mode}: page {number} has no slide-number shape; actual slide XML:\n{xml}")
                });
            let number_xml = &xml[shape.range()];
            let fields: Vec<_> = shape
                .descendants()
                .filter(|n| n.has_tag_name("fld"))
                .collect();
            if literal {
                assert!(
                    fields.is_empty(),
                    "{name}-{mode}: page {number} needs a literal logical number, actual number shape:\n{number_xml}"
                );
            } else {
                assert_eq!(
                    fields.len(),
                    1,
                    "{name}-{mode}: page {number} needs a number field, actual number shape:\n{number_xml}"
                );
                assert_eq!(
                    fields[0].attribute("type"),
                    Some("slidenum"),
                    "{name}-{mode}: page {number}, actual number shape:\n{number_xml}"
                );
                assert_eq!(
                    drawing_text(fields[0]),
                    number.to_string(),
                    "{name}-{mode}: page {number}, actual number shape:\n{number_xml}"
                );
            }
            assert_eq!(
                drawing_text(shape),
                number.to_string(),
                "{name}-{mode}: page {number}, actual number shape:\n{number_xml}"
            );
        }
    }
    if name == "notes" {
        assert_matrix_notes(mode, manifest, bytes, parts);
    }
    if name == "mixed" {
        assert_matrix_mixed(&format!("{name}-{mode}"), bytes, parts);
    }
}

fn assert_matrix_notes(
    mode: &str,
    manifest: &Manifest,
    bytes: &[u8],
    parts: &BTreeMap<String, String>,
) {
    let mut expected_notes = 0;
    for (index, (_, slide)) in matrix_pages(manifest, mode).iter().enumerate() {
        let rels = roxmltree::Document::parse(
            &parts[&format!("ppt/slides/_rels/slide{}.xml.rels", index + 1)],
        )
        .unwrap();
        let notes = rels.descendants().find(|n| {
            n.attribute("Type")
                .is_some_and(|t| t.ends_with("/notesSlide"))
        });
        assert_eq!(
            notes.is_some(),
            slide.has_notes(),
            "{} step copy {}",
            slide.key().as_str(),
            index + 1
        );
        if let Some(notes) = notes {
            expected_notes += 1;
            let target = format!(
                "ppt/{}",
                notes
                    .attribute("Target")
                    .unwrap()
                    .strip_prefix("../")
                    .unwrap()
            );
            let doc = roxmltree::Document::parse(&parts[&target]).unwrap();
            let paragraphs: Vec<String> = doc
                .descendants()
                .filter(|n| n.has_tag_name("p"))
                .map(drawing_text)
                .collect();
            assert_eq!(
                paragraphs,
                if slide.key().as_str() == "notes" {
                    vec![
                        "Matrix speaker paragraph one.",
                        "",
                        "Matrix speaker paragraph three.",
                    ]
                } else {
                    vec!["Matrix skipped speaker notes."]
                }
            );
        }
    }
    assert_eq!(
        parts
            .keys()
            .filter(|p| p.starts_with("ppt/notesSlides/notesSlide") && p.ends_with(".xml"))
            .count(),
        expected_notes
    );
    for (part, content) in package_parts(bytes).unwrap() {
        for private in [
            "MATRIX_PRESENT_ONLY_TITLE",
            "MATRIX_PRESENT_ONLY_BODY",
            "MATRIX_PRESENT_ONLY_NOTES",
        ] {
            assert!(
                !content
                    .windows(private.len())
                    .any(|window| window == private.as_bytes()),
                "{private} leaked into {part}"
            );
        }
    }
    assert!(slides(parts)
        .all(|xml| !xml.contains("Matrix speaker") && !xml.contains("Matrix skipped speaker")));
}

fn assert_matrix_mixed(context: &str, bytes: &[u8], parts: &BTreeMap<String, String>) {
    let xml = &parts["ppt/slides/slide1.xml"];
    let doc = roxmltree::Document::parse(xml).unwrap();
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("tbl")).count(),
        1
    );
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
        2,
        "one math raster within body plus one native image"
    );
    assert!(
        doc.descendants()
            .any(|n| n.has_tag_name("pPr") && n.attribute("lvl") == Some("1")),
        "nested list level"
    );
    let decorated = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("p") && drawing_text(*n) == "Editable highlight, underline, and strike."
        })
        .unwrap_or_else(|| {
            panic!(
                "{context}: missing decoration paragraph; actual paragraphs: {:?}",
                doc.descendants()
                    .filter(|n| n.has_tag_name("p"))
                    .map(drawing_text)
                    .collect::<Vec<_>>()
            )
        });
    let runs: Vec<_> = decorated
        .children()
        .filter(|n| n.has_tag_name("r"))
        .collect();
    assert_eq!(
        runs.iter().map(|n| drawing_text(*n)).collect::<Vec<_>>(),
        [
            "Editable ",
            "highlight",
            ", ",
            "underline",
            ", and ",
            "strike",
            "."
        ],
        "{context}: decoration runs, actual paragraph XML:\n{}",
        &xml[decorated.range()]
    );
    for run in runs {
        let text = drawing_text(run);
        let properties = run.children().find(|n| n.has_tag_name("rPr"));
        assert_eq!(
            properties.and_then(|n| n.attribute("u")),
            (text == "underline").then_some("sng"),
            "{context}: underline property of {text:?}, actual run XML:\n{}",
            &xml[run.range()]
        );
        assert_eq!(
            properties.and_then(|n| n.attribute("strike")),
            (text == "strike").then_some("sngStrike"),
            "{context}: strike property of {text:?}, actual run XML:\n{}",
            &xml[run.range()]
        );
        let highlight = properties.and_then(|n| n.children().find(|n| n.has_tag_name("highlight")));
        assert_eq!(
            highlight.is_some(),
            text == "highlight",
            "{context}: highlight property of {text:?}, actual run XML:\n{}",
            &xml[run.range()]
        );
        if let Some(highlight) = highlight {
            let colour = highlight.children().find(|n| n.is_element()).unwrap();
            assert!(colour.has_tag_name("srgbClr"), "{context}: {highlight:?}");
            assert_eq!(
                colour.attribute("val"),
                Some("FFF099"),
                "{context}: highlight property of {text:?}, actual run XML:\n{}",
                &xml[run.range()]
            );
        }
    }
    assert!(
        doc.descendants().any(|n| n.has_tag_name("sp")
            && n.descendants()
                .any(|n| n.has_tag_name("prstGeom") && n.attribute("prst") == Some("roundRect"))),
        "editable code box"
    );
    let rels = roxmltree::Document::parse(&parts["ppt/slides/_rels/slide1.xml.rels"]).unwrap();
    let hyperlinks: Vec<_> = rels
        .descendants()
        .filter(|n| {
            n.attribute("Type")
                .is_some_and(|t| t.ends_with("/hyperlink"))
        })
        .collect();
    assert_eq!(hyperlinks.len(), 1);
    assert_eq!(
        hyperlinks[0].attribute("Target"),
        Some("https://example.com/matrix")
    );
    let native = doc
        .descendants()
        .find(|n| {
            n.has_tag_name("pic")
                && n.descendants()
                    .any(|p| p.has_tag_name("ph") && p.attribute("type") == Some("pic"))
        })
        .unwrap();
    assert_eq!(
        picture_bytes(bytes, parts, native, 1),
        include_bytes!("fixtures/export-measure/native.png"),
        "{context}: the native image must retain its authored media bytes; part={}",
        picture_part(parts, native, 1)
    );
    let conversions = roxmltree::Document::parse(&parts["ppt/slides/slide2.xml"]).unwrap();
    let pictures: Vec<_> = conversions
        .descendants()
        .filter(|n| n.has_tag_name("pic"))
        .collect();
    assert_eq!(pictures.len(), 2, "SVG and WebP each need a PNG picture");
    for (index, picture) in pictures.into_iter().enumerate() {
        let raster = raster_pixels(bytes, parts, picture, 2);
        let (width, height) = (raster.info.width, raster.info.height);
        let placement = (raster.left, raster.top, raster.width, raster.height);
        let part = picture_part(parts, picture, 2);
        assert!(width >= 8 && height >= 8,
            "{context}: converted image {index} is too small to sample: PNG={width}x{height}, placement={placement:?}, part={part}");
        let corner = raster.on_white_at_pixel(width / 8, height / 8);
        let centre = raster.on_white_at_pixel(width / 2, height / 2);
        let samples = format!(
            "{context}: converted image {index}, PNG={width}x{height}, placement={placement:?}, part={part}; actual corner at ({},{})={corner:?}, centre at ({},{})={centre:?}",
            width / 8, height / 8, width / 2, height / 2
        );
        if index == 0 {
            assert_eq!(
                corner,
                [34, 68, 136],
                "converted.svg background #224488; {samples}"
            );
            assert_eq!(
                centre,
                [255, 240, 153],
                "converted.svg circle #fff099; {samples}"
            );
        } else {
            assert_eq!(corner, [51, 170, 102], "converted.webp #33aa66; {samples}");
            assert_eq!(centre, [51, 170, 102], "converted.webp #33aa66; {samples}");
        }
    }
    assert_matrix_modes(parts);
}

fn assert_matrix_modes(parts: &BTreeMap<String, String>) {
    let frame = |shape: roxmltree::Node<'_, '_>| {
        shape
            .descendants()
            .find(|n| n.has_tag_name("xfrm"))
            .map(|transform| {
                let off = transform
                    .children()
                    .find(|n| n.has_tag_name("off"))
                    .unwrap();
                let ext = transform
                    .children()
                    .find(|n| n.has_tag_name("ext"))
                    .unwrap();
                [
                    off.attribute("x"),
                    off.attribute("y"),
                    ext.attribute("cx"),
                    ext.attribute("cy"),
                ]
                .map(|value| value.unwrap().parse::<i64>().unwrap())
            })
    };
    let layout = roxmltree::Document::parse(&parts["ppt/slideLayouts/slideLayout1.xml"]).unwrap();
    let title = text_shape(&layout, "title");
    // Converted (x,y,width) agree on the first two logical slides. The mode's
    // height is max(40,64), excluding the variant's 88px height.
    assert_eq!(
        frame(title),
        Some([80 * 9525, 48 * 9525, 1120 * 9525, 64 * 9525]),
        "modal title frame: {title:?}"
    );
    assert!(title
        .descendants()
        .any(|n| n.has_tag_name("defRPr") && n.attribute("sz") == Some("2400")));
    for index in 1..=3 {
        let doc =
            roxmltree::Document::parse(&parts[&format!("ppt/slides/slide{index}.xml")]).unwrap();
        let title = text_shape(&doc, "title");
        assert_eq!(
            frame(title),
            (index == 3).then_some([120 * 9525, 72 * 9525, 1080 * 9525, 88 * 9525]),
            "modal title geometry on slide {index}: {title:?}"
        );
        assert_eq!(
            title.descendants().any(|n| n.attribute("sz").is_some()),
            index == 3,
            "modal title style on slide {index}"
        );
        if index == 3 {
            assert!(title
                .descendants()
                .any(|n| n.attribute("sz") == Some("2700")));
        }
        assert_eq!(
            doc.descendants().any(|n| n.has_tag_name("bg")),
            index == 3,
            "per-slide background on slide {index}"
        );
    }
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
#[ignore = "requires real Chrome; verifies oriented JPEG/PNG capture pixels and native image byte preservation"]
fn export_pptx_exif_images_match_chrome_pixels() {
    fn assert_native_picture_is_portrait(parts: &BTreeMap<String, String>, fixture: &str) {
        const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
        const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
        let slide_path = "ppt/slides/slide1.xml";
        let slide = roxmltree::Document::parse(&parts[slide_path]).unwrap();
        let picture = slide
            .descendants()
            .find(|node| {
                node.has_tag_name((P, "pic"))
                    && node.descendants().any(|node| {
                        node.has_tag_name((P, "cNvPr"))
                            && node.attribute("descr") == Some("Measured image")
                    })
            })
            .expect("the measured image must be a picture on the slide");
        let relationships =
            roxmltree::Document::parse(&parts["ppt/slides/_rels/slide1.xml.rels"]).unwrap();
        let target = relationships
            .descendants()
            .find(|node| {
                node.attribute("Type")
                    .is_some_and(|kind| kind.ends_with("/slideLayout"))
            })
            .unwrap()
            .attribute("Target")
            .unwrap();
        let layout_path = format!("ppt/{}", target.strip_prefix("../").unwrap());
        let layout = roxmltree::Document::parse(&parts[&layout_path]).unwrap();
        let extent = |shape: roxmltree::Node<'_, '_>| {
            let properties = shape
                .children()
                .find(|node| node.has_tag_name((P, "spPr")))?;
            let transform = properties
                .children()
                .find(|node| node.has_tag_name((A, "xfrm")))?;
            let ext = transform
                .children()
                .find(|node| node.has_tag_name((A, "ext")))?;
            Some((
                ext.attribute("cx").unwrap().parse::<u64>().unwrap(),
                ext.attribute("cy").unwrap().parse::<u64>().unwrap(),
            ))
        };
        // Real EXIF exports carry this frame in the layout's picture
        // placeholder; the slide's p:pic has no a:xfrm. Check both locations
        // so a future slide-level override cannot hide a browser rotation.
        let slide_extent = extent(picture);
        let layout_extent = picture
            .descendants()
            .find(|node| node.has_tag_name((P, "ph")))
            .and_then(|placeholder| {
                let index = placeholder.attribute("idx").unwrap();
                let shape = layout
                    .descendants()
                    .find(|node| {
                        node.has_tag_name((P, "sp"))
                            && node.descendants().any(|node| {
                                node.has_tag_name((P, "ph"))
                                    && node.attribute("type") == Some("pic")
                                    && node.attribute("idx") == Some(index)
                            })
                    })
                    .expect("the picture's inherited placeholder must exist in its layout");
                extent(shape)
            });
        assert!(
            slide_extent.is_some() || layout_extent.is_some(),
            "{fixture}: picture has no frame in the slide or its layout"
        );
        for (part, frame) in [
            (slide_path, slide_extent),
            (layout_path.as_str(), layout_extent),
        ] {
            if let Some((cx, cy)) = frame {
                assert!(cx > 0 && cx < cy, "{fixture}: stored 150x300 image must stay portrait in {part}: cx={cx}, cy={cy}");
                eprintln!("{fixture}: picture extent in {part}: cx={cx}, cy={cy}");
            }
        }
    }

    let chrome = util::test_chrome_path().expect("Chrome is required for the EXIF image test");
    for (name, capture_reason) in [
        ("rot.jpg", Some("EXIF orientation")),
        ("up.jpg", None),
        ("o0.jpg", None),
        ("long6.jpg", None),
        ("rot.png", Some("EXIF orientation")),
        ("one.png", None),
        ("late.png", None),
        (
            "o9.jpg",
            Some("orientation metadata could not be read reliably"),
        ),
        ("up.png", None),
    ] {
        let capture = capture_reason.is_some();
        let dir = tempdir().unwrap();
        let root = util::workspace_root();
        for asset in ["layouts", "css"] {
            util::copy_deck_dir(
                &root.join("examples/image-showcase").join(asset),
                &dir.path().join(asset),
            );
        }
        let image = fs::read(
            root.join("crates/peitho-core/tests/fixtures/exif-jpeg")
                .join(name),
        )
        .unwrap();
        fs::write(dir.path().join(name), &image).unwrap();
        fs::write(
            dir.path().join("deck.md"),
            format!("# EXIF orientation\n\n![Measured image]({name})\n"),
        )
        .unwrap();
        let result = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .timeout(Duration::from_secs(60))
            .args(["export", "pptx"])
            .output()
            .unwrap();
        util::remove_retained_workspace_if_failed(&result);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{name}: {stderr}");
        let notes: Vec<_> = stderr
            .lines()
            .filter(|line| {
                line.contains("EXIF orientation") || line.contains("orientation metadata")
            })
            .collect();
        assert_eq!(notes.len(), usize::from(capture), "{name}: {stderr}");
        if let Some(reason) = capture_reason {
            assert!(notes[0].starts_with("note:"), "{}", notes[0]);
            assert!(notes[0].contains(reason), "{}", notes[0]);
        }
        let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
        let parts = package_parts(&bytes).unwrap();
        let media: Vec<_> = parts
            .iter()
            .filter(|(path, _)| path.starts_with("ppt/media/"))
            .collect();
        let jpegs: Vec<_> = media
            .iter()
            .filter(|(_, bytes)| bytes.starts_with(b"\xff\xd8\xff"))
            .collect();
        if capture {
            assert!(
                jpegs.is_empty(),
                "images needing capture must not embed JPEGs"
            );
            assert!(
                !media
                    .iter()
                    .any(|(_, bytes)| bytes.as_slice() == image.as_slice()),
                "source bytes needing capture must never be embedded"
            );
            let is_red = |pixel: &[u8]| pixel[0] > 180 && pixel[1] < 80 && pixel[2] < 80;
            let rasters: Vec<_> = media
                .iter()
                .filter(|(_, bytes)| bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
                .map(|(_, bytes)| {
                    let mut decoder = png::Decoder::new(Cursor::new(bytes));
                    decoder.set_transformations(
                        png::Transformations::EXPAND | png::Transformations::STRIP_16,
                    );
                    let mut reader = decoder.read_info().unwrap();
                    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
                    let info = reader.next_frame(&mut pixels).unwrap();
                    assert!(matches!(
                        info.color_type,
                        png::ColorType::Rgb | png::ColorType::Rgba
                    ));
                    pixels.truncate(info.buffer_size());
                    (info, pixels)
                })
                .filter(|(info, pixels)| pixels.chunks_exact(info.color_type.samples()).any(is_red))
                .collect();
            assert_eq!(
                rasters.len(),
                1,
                "exactly one PNG must contain the image's red region"
            );
            let (info, pixels) = &rasters[0];
            let (width, height) = (info.width, info.height);
            let red = |left, right, top, bottom| {
                (top..bottom)
                    .flat_map(|y| (left..right).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        let i = ((y * width + x) as usize) * info.color_type.samples();
                        is_red(&pixels[i..i + info.color_type.samples()])
                    })
                    .count()
            };
            // Ink clipping can add a device row, as in Chrome's 600x302 PNG.
            let aspect_ratio = f64::from(width) / f64::from(height);
            // Leave the middle 10% unjudged because the boundary can have
            // antialiased pixels. Invalid Orientation 9 stays as stored;
            // it is captured because its metadata is unreliable.
            if name == "o9.jpg" {
                let band_rows = height * 45 / 100;
                let band_pixels = width as usize * band_rows as usize;
                let bottom_red = red(0, width, height - band_rows, height);
                assert!(band_pixels > 0 && bottom_red * 10 >= band_pixels * 9,
                    "at least 90% of the bottom 45% must be red: {bottom_red}/{band_pixels} in {width}x{height} PNG");
                assert_eq!(
                    red(0, width, 0, band_rows),
                    0,
                    "the top 45% must contain no red"
                );
                assert!((0.485..=0.515).contains(&aspect_ratio),
                    "Chrome must draw Orientation 9 portrait, within 3% of 1:2: {width}x{height} PNG");
            } else {
                let band_columns = width * 45 / 100;
                let band_pixels = band_columns as usize * height as usize;
                let left_red = red(0, band_columns, 0, height);
                assert!(band_pixels > 0 && left_red * 10 >= band_pixels * 9,
                    "at least 90% of the left 45% must be red: {left_red}/{band_pixels} in {width}x{height} PNG");
                assert_eq!(
                    red(width - band_columns, width, 0, height),
                    0,
                    "the right 45% must contain no red in {width}x{height} PNG"
                );
                assert!((1.94..=2.06).contains(&aspect_ratio),
                    "Chrome must draw the oriented image landscape, within 3% of 2:1: {width}x{height} PNG");
            }
        } else {
            assert_eq!(
                media
                    .iter()
                    .filter(|(_, bytes)| bytes.as_slice() == image.as_slice())
                    .count(),
                1,
                "native image bytes must be unchanged: {name}"
            );
            if matches!(name, "o0.jpg" | "long6.jpg" | "one.png" | "late.png") {
                assert_native_picture_is_portrait(&package_xml(&bytes), name);
            }
        }
    }
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_settle_waits_for_delayed_import_before_measuring_title() {
    let chrome = util::test_chrome_path().expect("Chrome is required for the settle regression");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    let title = r#"<h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1>"#;
    fs::write(
        dir.path().join("layouts/main.html"),
        format!(
            r#"<section>{title}<script>{{
  const root = document.currentScript.closest('section');
  (async () => {{
    await new Promise(r => setTimeout(r, 200));
    const {{ top }} = await import('data:text/javascript,export%20const%20top%20%3D%20240%3B');
    root.querySelector('.title').style.top = `${{top}}px`;
  }})();
}}</script></section>"#
        ),
    )
    .unwrap();
    fs::write(dir.path().join("css/theme.css"),
        ".peitho-slide { position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:white; color:black; font:24px/30px Arial; } .title { position:absolute; left:80px; top:100px; width:1000px; margin:0; font:inherit; }").unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n<!-- {\"key\":\"settle\"} -->\n# Settled title\n",
    )
    .unwrap();
    let output = dir.path().join("async.pptx");
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .timeout(std::time::Duration::from_secs(45))
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let bytes = fs::read(&output).unwrap();
    let parts = package_xml(&bytes);
    assert_eq!(slides(&parts).count(), 1);
    assert!(slides(&parts).any(|xml| xml.contains("<a:t>Settled title</a:t>")));

    // A static title at the final position must produce identical package bytes.
    // This also catches an early export that finishes before the delayed mount.
    let title = title.replace("class=\"title\"", "class=\"title\" style=\"top: 240px\"");
    fs::write(
        dir.path().join("layouts/main.html"),
        format!("<section>{title}</section>"),
    )
    .unwrap();
    let reference = dir.path().join("static.pptx");
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .timeout(std::time::Duration::from_secs(45))
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&reference)
        .assert()
        .success();
    assert!(
        bytes == fs::read(reference).unwrap(),
        "delayed title must export at its final position"
    );
}

#[test]
#[ignore = "requires real Chrome; exercises the 20-second page budget"]
fn export_pptx_settle_rejects_ticking_layout_with_help_within_budget() {
    assert_mutating_layout_rejected("interval", "setInterval(tick, 50);", None, None);
}

#[test]
#[ignore = "requires real Chrome and a loopback server; exercises network and page budgets"]
fn export_pptx_network_timeout_then_ticking_layout_retains_both_help_lines_once() {
    let server = SettleHttpServer::start(HttpReply::Hold);
    assert_mutating_layout_rejected(
        "held-request-and-interval",
        &format!(
            "void fetch('{}/pending?token=super-secret#private-fragment'); setInterval(tick, 50);",
            server.origin
        ),
        Some(&server.origin),
        None,
    );
    let request = server
        .requests
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    assert!(
        request.starts_with("GET /pending?token=super-secret "),
        "{request}"
    );
}

fn settle_wall_clock_bound(page_budgets: u32) -> Duration {
    peitho::cdp::EXPORT_MEASUREMENT_PAGE_TIMEOUT * page_budgets
        + peitho::cdp::EXPORT_QUIET_PERIOD
        + peitho::cdp::CHROME_STDERR_EOF_TIMEOUT
        + Duration::from_secs(30)
}

fn assert_mutating_layout_rejected(
    driver: &str,
    schedule: &str,
    network_origin: Option<&str>,
    previous: Option<&[u8]>,
) {
    // 53.5s for DOM-only, 73.5s for held network + DOM. Startup and
    // slow-runner scheduling get 30s beyond budgets, quiet and stderr EOF.
    let wall_clock_bound = settle_wall_clock_bound(if network_origin.is_some() { 2 } else { 1 });
    let chrome = util::test_chrome_path().expect("Chrome is required for the settle timeout");
    let dir = tempdir().unwrap();
    write_settle_deck(
        dir.path(),
        &format!(
            r#"<section>
<h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1><p>Clock</p>
<script>{{
  const root = document.currentScript.closest('section');
  const el = root.querySelector('p');
  const walker = document.createTreeWalker(root.querySelector('.title'), NodeFilter.SHOW_TEXT);
  let titleText;
  while ((titleText = walker.nextNode()) && !titleText.data.trim()) {{}}
  const started = performance.now();
  let count = 0;
  const firstTicksMs = [];
  function record() {{
    const telemetry = JSON.stringify({{
      driver: '{driver}', visibilityState: document.visibilityState, tickCount: count,
      elapsedMs: Math.round(performance.now() - started), firstTicksMs
    }});
    root.setAttribute('data-settle-probe', telemetry);
    // Preserve the inline fragment boundary comments and publish telemetry in
    // editable text so an unexpected successful export explains what ran.
    if (titleText) titleText.data = 'Ticking title ' + telemetry;
    el.textContent = telemetry;
  }}
  function tick() {{
    count++;
    if (firstTicksMs.length < 8) firstTicksMs.push(Math.round(performance.now() - started));
    record();
  }}
  record();
  {schedule}
}}</script></section>"#
        ),
        "ticking",
        "Ticking title [script did not initialize]",
    );
    let output = dir.path().join("ticking.pptx");
    if let Some(previous) = previous {
        fs::write(&output, previous).unwrap();
    }
    let started = Instant::now();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .timeout(wall_clock_bound)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    let exported_text = if output.exists() && result.status.success() {
        let parts = package_xml(&fs::read(&output).unwrap());
        slides(&parts)
            .map(|xml| drawing_text(roxmltree::Document::parse(xml).unwrap().root()))
            .collect::<Vec<_>>()
    } else {
        vec!["(no exported slide)".into()]
    };
    let report = format!("driver: {driver}; elapsed: {:?}; status: {}\nstdout:\n{}\nstderr:\n{stderr}\nexported slide text: {exported_text:?}",
        started.elapsed(), result.status, String::from_utf8_lossy(&result.stdout));
    eprintln!("{report}");
    util::remove_retained_workspace(&stderr);
    assert!(
        !result.status.success(),
        "mutation probe unexpectedly exported\n{report}"
    );
    for expected in [
        "ExportPageUnsettledError:",
        "was still changing when the 20 second readiness budget plus 500ms quiet period ended",
        "slide 'ticking' <p>",
        "the page was still changing when the readiness budget ended",
        "export needs a full quiet period after the last change",
    ] {
        assert!(stderr.contains(expected), "missing {expected:?}\n{report}");
    }
    assert!(started.elapsed() < wall_clock_bound, "{report}");
    assert_eq!(
        stderr.matches("PPTX network activity did not stop").count(),
        usize::from(network_origin.is_some()),
        "{report}"
    );
    assert_eq!(
        stderr
            .matches("the page was still changing when the readiness budget ended")
            .count(),
        1,
        "{report}"
    );
    if let Some(origin) = network_origin {
        let help = stderr.split_once("help:").expect("terminal help block").1;
        let note = format!("note: deck: PPTX network activity did not stop within 20 seconds; in-flight URLs: \"{origin}/pending\"; continuing with page measurement");
        assert_eq!(help.matches(&note).count(), 1, "{report}");
        for secret in ["super-secret", "private-fragment"] {
            assert!(!stderr.contains(secret), "{report}");
        }
    }
    if let Some(previous) = previous {
        assert_eq!(fs::read(output).unwrap(), previous, "{report}");
    } else {
        assert!(!output.exists(), "{report}");
    }
}

#[test]
#[ignore = "requires real Chrome; nine failing exports, including one 20-second settle budget"]
fn export_pptx_page_errors_never_write_output() {
    let chrome = util::test_chrome_path().expect("Chrome is required for page-error tests");
    const PREVIOUS: &[u8] = b"existing presentation\0\xff";
    // A fixed, out-of-flow body frame cannot move the title or any other box
    // when its paragraph is removed. The font probe is capture-only, so this
    // observer fires after node identities and geometry have been recorded.
    const ISOLATED_BODY: &str = "main { position:absolute; left:80px; top:200px; width:1000px; height:60px; } .slot-body { height:60px; } main p { margin:0; }";
    const REMOVE_BODY: &str = r#"const observer = new MutationObserver(records => {
  if (!records.some(record => Array.from(record.addedNodes).some(node => node.id === 'peitho-export-font-probe'))) return;
  observer.disconnect();
  document.querySelector('[data-peitho-frag="body:0"]').remove();
});
observer.observe(document.body, {childList:true});"#;
    // The existing settle regression already asserts absence on a fresh path;
    // add only preservation here, reusing its located error/help/time checks.
    assert_mutating_layout_rejected(
        "preserve-interval",
        "setInterval(tick, 50);",
        None,
        Some(PREVIOUS),
    );
    for (kind, css, script, messages) in [
        (
            "script",
            "",
            "throw new Error('matrix uncaught layout exception');",
            &[
                "matrix uncaught layout exception",
                "export measurement initialization failed",
            ][..],
        ),
        (
            "asset",
            "",
            "const image = document.createElement('img'); image.src = 'data:image/png;base64,YnJva2Vu'; document.currentScript.closest('section').append(image);",
            &["Unable to load data:image/png"][..],
        ),
        (
            "removed-fragment",
            "",
            REMOVE_BODY,
            &[
                "ExportCaptureDomError: export measurement page removed-fragment step 0 slot body fragment body:0: measured node is missing, replaced, or changed",
            ][..],
        ),
        // Guards run in fragment order. Moving the earlier title makes its
        // geometry guard fail before the removed body's identity guard.
        (
            "removed-fragment-shifts-title",
            ".peitho-slide:has([data-peitho-frag=\"body:0\"]) .title { top:124px; }",
            REMOVE_BODY,
            &[
                "ExportCaptureLayoutError: export measurement page removed-fragment-shifts-title step 0 slot title fragment title:0: capture changed measured layout; recorded=",
                " current=",
            ][..],
        ),
    ] {
        let dir = tempdir().unwrap();
        write_settle_deck(
            dir.path(),
            &format!(
                r#"<section><h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1><main><slot name="body" accepts="blocks" arity="1"></slot></main><script>{{ {script} }}</script></section>"#
            ),
            kind,
            "Failure fixture",
        );
        let theme = dir.path().join("css/theme.css");
        let existing = fs::read_to_string(&theme).unwrap();
        fs::write(theme, format!("{existing}\n{ISOLATED_BODY}\n{css}")).unwrap();
        let input = dir.path().join("deck.md");
        let mut source = fs::read_to_string(&input).unwrap();
        source.push_str("\nMeasured body fragment.\n");
        fs::write(&input, source).unwrap();
        let output = dir.path().join("failure.pptx");
        for previous in [None, Some(PREVIOUS)] {
            eprintln!(
                "export measurement page error: {kind}; existing output: {}",
                previous.is_some()
            );
            if let Some(previous) = previous {
                fs::write(&output, previous).unwrap();
            }
            let result = Command::cargo_bin("peitho")
                .unwrap()
                .current_dir(dir.path())
                .env("PEITHO_CHROME_PATH", &chrome)
                .timeout(Duration::from_secs(45))
                .args(["export", "pptx", "deck.md", "-o", "failure.pptx"])
                .assert();
            let stderr = String::from_utf8_lossy(&result.get_output().stderr);
            util::remove_retained_workspace(&stderr);
            assert!(
                !result.get_output().status.success(),
                "{kind}: export unexpectedly succeeded\nstderr:\n{stderr}"
            );
            for expected in messages {
                assert!(
                    stderr.contains(expected),
                    "{kind}: missing {expected:?}: {stderr}"
                );
            }
            assert!(
                stderr.contains("Chrome PPTX export failed"),
                "{kind}: {stderr}"
            );
            if let Some(previous) = previous {
                assert_eq!(fs::read(&output).unwrap(), previous, "{kind}");
            } else {
                assert!(!output.exists(), "{kind}: failed export wrote output");
            }
        }
    }
}

fn write_gradient_background_deck(dir: &Path) -> std::path::PathBuf {
    fs::create_dir(dir.join("layouts")).unwrap();
    fs::create_dir(dir.join("css")).unwrap();
    fs::write(
        dir.join("layouts/main.html"),
        r#"<section><h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
    )
    .unwrap();
    fs::write(dir.join("css/theme.css"),
        ".peitho-slide { position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:radial-gradient(circle at 85% 10%, rgba(8,142,175,0.1), rgba(0,0,0,0) 50%), linear-gradient(135deg, rgb(15,23,42), rgb(23,32,51)); color:white; font:24px/30px Arial; } .title { position:absolute; left:80px; top:100px; width:1000px; margin:0; font:inherit; }").unwrap();
    let input = dir.join("deck.md");
    let slides_source: Vec<_> = (1..=6).map(|n| format!("# Slide {n}\n")).collect();
    fs::write(
        &input,
        format!(
            "---\nlayouts: layouts\ncss: css\n---\n{}",
            slides_source.join("\n---\n")
        ),
    )
    .unwrap();
    input
}

/// Issue #871: Chrome dithers a gradient in tile-local coordinates, so the same
/// gradient drawn at another document offset has other pixels unless every
/// slide is rastered from its own origin.
#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_shares_one_gradient_background_between_slides_of_one_layout() {
    let chrome = util::test_chrome_path().expect("Chrome is required for PPTX background test");
    let dir = tempdir().unwrap();
    let input = write_gradient_background_deck(dir.path());
    Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(&input)
        .assert()
        .success()
        .stdout(predicate::str::contains("exported 6 slide(s)"));
    let pngs: Vec<_> = package_parts(&fs::read(input.with_extension("pptx")).unwrap())
        .unwrap()
        .into_iter()
        .filter(|(name, _)| name.ends_with(".png"))
        .collect();
    let names: Vec<_> = pngs.iter().map(|(name, _)| name).collect();
    assert_eq!(pngs.len(), 1, "background images: {names:?}");
    // Equal blank captures would share one image too: the image is the gradient.
    let background = decode_pixels(&pngs[0].1, 0.0, 0.0, 1280.0, 720.0);
    let channels = background.info.color_type.samples();
    let (first, last) = (
        &background.pixels[..3],
        &background.pixels[background.pixels.len() - channels..][..3],
    );
    assert!(
        first[0] < 20 && last[0] > first[0] + 4,
        "top-left {first:?}, bottom-right {last:?}"
    );
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_background_probe_is_byte_identical_to_capture_every() {
    let chrome =
        util::test_chrome_path().expect("Chrome is required for PPTX background probe test");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    for layout in ["a", "b"] {
        fs::write(
            dir.path().join(format!("layouts/{layout}.html")),
            format!(
                r#"<section class="background-{layout}"><h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#
            ),
        )
        .unwrap();
    }
    fs::write(
        dir.path().join("css/theme.css"),
        r#".peitho-slide { position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); color:white; font:24px/30px Arial; }
.title { position:absolute; left:80px; top:100px; width:1000px; margin:0; font:inherit; }
.background-a { background:linear-gradient(135deg, rgb(15,23,42), rgb(23,32,51)); }
.background-b { background:linear-gradient(45deg, rgb(90,30,10), rgb(150,80,30)); }
.peitho-slide[data-slide-key="a-override"] { background:radial-gradient(circle at 25% 30%, rgb(100,20,100), rgb(30,10,60)); }"#,
    )
    .unwrap();
    let mut slides: Vec<_> = ["a", "b", "a", "b", "a", "b"]
        .into_iter()
        .enumerate()
        .map(|(index, layout)| {
            format!(
                "<!-- {{\"key\":\"slide-{index}\",\"layout\":\"{layout}\"}} -->\n# Slide {index}\n"
            )
        })
        .collect();
    slides.push("<!-- {\"key\":\"a-override\",\"layout\":\"a\"} -->\n# Override\n".into());
    let input = dir.path().join("deck.md");
    fs::write(
        &input,
        format!(
            "---\nlayouts: layouts\ncss: css\n---\n{}",
            slides.join("\n---\n")
        ),
    )
    .unwrap();

    let mut packages = Vec::new();
    for capture_every in [false, true] {
        let output = dir.path().join(if capture_every {
            "every.pptx"
        } else {
            "probe.pptx"
        });
        let mut command = Command::cargo_bin("peitho").unwrap();
        command.env("PEITHO_CHROME_PATH", &chrome);
        if capture_every {
            command.env("PEITHO_EXPORT_CAPTURE_EVERY_BACKGROUND", "1");
        } else {
            command.env_remove("PEITHO_EXPORT_CAPTURE_EVERY_BACKGROUND");
        }
        command
            .args(["export", "pptx"])
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .assert()
            .success()
            .stdout(predicate::str::contains("exported 7 slide(s)"));
        let bytes = fs::read(output).unwrap();
        let pngs: Vec<_> = package_parts(&bytes)
            .unwrap()
            .into_iter()
            .filter(|(name, _)| name.starts_with("ppt/media/") && name.ends_with(".png"))
            .map(|(name, _)| name)
            .collect();
        assert_eq!(pngs.len(), 3, "capture_every={capture_every}: {pngs:?}");
        packages.push(bytes);
    }
    assert_eq!(
        packages[0], packages[1],
        "probe and capture-every PPTX bytes"
    );
}

fn write_settle_deck(dir: &Path, layout: &str, key: &str, title: &str) {
    fs::create_dir(dir.join("layouts")).unwrap();
    fs::create_dir(dir.join("css")).unwrap();
    fs::write(dir.join("layouts/main.html"), layout).unwrap();
    fs::write(dir.join("css/theme.css"),
        ".peitho-slide { position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:white; color:black; font:24px/30px Arial; } .title { position:absolute; left:80px; top:100px; width:1000px; margin:0; font:inherit; }").unwrap();
    fs::write(
        dir.join("deck.md"),
        format!(
            "---\nlayouts: layouts\ncss: css\n---\n<!-- {{\"key\":\"{key}\"}} -->\n# {title}\n"
        ),
    )
    .unwrap();
}

enum HttpReply {
    Delayed(Duration),
    DelayedAsset(Duration, &'static str, &'static [u8]),
    Hold,
}

/// One server thread; dropping it releases even the deliberately held socket.
/// Records nonempty requests other than OPTIONS, including truncated requests.
struct SettleHttpServer {
    origin: String,
    requests: mpsc::Receiver<String>,
    stop: mpsc::Sender<()>,
    thread: Option<thread::JoinHandle<()>>,
}

impl SettleHttpServer {
    fn start(reply: HttpReply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let (stop, stopped) = mpsc::channel();
        let (requests_tx, requests) = mpsc::channel();
        let thread = thread::spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                stopped.recv_timeout(Duration::from_millis(10))
            {
                let (mut stream, _) = match listener.accept() {
                    Ok(connection) => connection,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
                    Err(error) => panic!("fixture HTTP accept: {error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    let count = stream.read(&mut buffer).unwrap();
                    if count == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..count]);
                    assert!(request.len() <= 16384, "fixture request is too large");
                }
                if request.is_empty() {
                    // A client may open a connection it never uses.
                    continue;
                }
                let request = String::from_utf8(request).unwrap();
                if !request.starts_with("OPTIONS ") {
                    requests_tx.send(request).unwrap();
                    match reply {
                        HttpReply::Delayed(delay) | HttpReply::DelayedAsset(delay, ..) => {
                            if stopped.recv_timeout(delay).is_ok() {
                                break;
                            }
                        }
                        HttpReply::Hold => {
                            let _ = stopped.recv();
                            break; // keep the socket alive without ever answering
                        }
                    }
                }
                let (content_type, body) = match &reply {
                    HttpReply::DelayedAsset(_, content_type, body) => (*content_type, *body),
                    _ => ("text/plain", &b"ok"[..]),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        Self {
            origin,
            requests,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for SettleHttpServer {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[test]
fn settle_http_server_ignores_a_connection_closed_without_a_request() {
    let server = SettleHttpServer::start(HttpReply::Hold);
    let address = server.origin.strip_prefix("http://").unwrap();
    drop(TcpStream::connect(address).unwrap());

    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .write_all(b"GET /real HTTP/1.1\r\nHost: x\r\n\r\n")
        .unwrap();
    let request = server
        .requests
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert!(request.starts_with("GET /real "), "{request:?}");
}

#[test]
#[ignore = "requires real Chrome and loopback HTTP servers; two exports with local delayed font/image responses"]
fn export_pptx_waits_for_delayed_fonts_and_images() {
    use base64::Engine;
    const FONT: &[u8] =
        include_bytes!("../../../examples/custom-fonts/fonts/playfair-display-latin.woff2");
    const IMAGE: &[u8] = include_bytes!("fixtures/export-measure/native.png");
    let chrome = util::test_chrome_path().expect("Chrome is required for delayed resources");
    let font = SettleHttpServer::start(HttpReply::DelayedAsset(
        Duration::from_secs(1),
        "font/woff2",
        FONT,
    ));
    let image = SettleHttpServer::start(HttpReply::DelayedAsset(
        Duration::from_secs(1),
        "image/png",
        IMAGE,
    ));
    let dir = tempdir().unwrap();
    let layout = r#"<section><script>{
  const image = document.createElement('img');
  image.src = '__IMAGE__';
  document.currentScript.closest('section').prepend(image);
}</script><h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#;
    let css = r#"@font-face { font-family:'Playfair Display'; src:url('__FONT__') format('woff2'); }
.peitho-slide { position:relative; box-sizing:border-box; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:white; color:black; padding:40px; font:32px/44px 'Playfair Display',sans-serif; }
.title { position:static; width:1100px; margin:0; font:inherit; }
img { display:block; width:160px; height:auto; }"#;
    write_settle_deck(
        dir.path(),
        &layout.replace("__IMAGE__", &format!("{}/image.png", image.origin)),
        "delayed-assets",
        "Delayed font and image geometry",
    );
    fs::write(
        dir.path().join("css/theme.css"),
        css.replace("__FONT__", &format!("{}/font.woff2", font.origin)),
    )
    .unwrap();
    let export = |name: &str| {
        Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .timeout(Duration::from_secs(45))
            .args(["export", "pptx", "deck.md", "-o", name])
            .assert()
            .success();
        fs::read(dir.path().join(name)).unwrap()
    };
    let delayed = export("delayed.pptx");
    for server in [&font, &image] {
        let request = server
            .requests
            .recv_timeout(Duration::from_secs(1))
            .unwrap();
        assert!(request.starts_with("GET "), "{request:?}");
    }
    let encoded_font = base64::engine::general_purpose::STANDARD.encode(FONT);
    let encoded_image = base64::engine::general_purpose::STANDARD.encode(IMAGE);
    fs::write(
        dir.path().join("layouts/main.html"),
        layout.replace(
            "__IMAGE__",
            &format!("data:image/png;base64,{encoded_image}"),
        ),
    )
    .unwrap();
    fs::write(
        dir.path().join("css/theme.css"),
        css.replace(
            "__FONT__",
            &format!("data:font/woff2;base64,{encoded_font}"),
        ),
    )
    .unwrap();
    let reference = export("loaded.pptx");
    assert!(
        delayed == reference,
        "delayed resources must produce the same geometry and paint as already loaded resources\n{}",
        package_differences(&reference, &delayed)
    );
    let parts = package_xml(&delayed);
    let layout = roxmltree::Document::parse(&parts["ppt/slideLayouts/slideLayout1.xml"]).unwrap();
    let title = text_shape(&layout, "title");
    let y = title
        .descendants()
        .find(|n| {
            n.has_tag_name((
                "http://schemas.openxmlformats.org/drawingml/2006/main",
                "off",
            ))
        })
        .unwrap()
        .attribute("y")
        .unwrap()
        .parse::<i64>()
        .unwrap();
    // The 1x1 PNG scales to 160x160 CSS px, below 40px of slide padding.
    assert_eq!(
        y,
        (40 + 160) * 9525,
        "title must follow the fully loaded image"
    );
    assert!(drawing_text(
        roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"])
            .unwrap()
            .root()
    )
    .contains("Delayed font and image geometry"));
    assert!(parts
        .values()
        .any(|xml| xml.contains("typeface=\"Playfair Display\"")));
}

#[test]
#[ignore = "requires real Chrome and a loopback HTTP server; response delayed 2 seconds"]
fn export_pptx_network_waits_for_delayed_fetch_before_measuring_title() {
    let chrome = util::test_chrome_path().expect("Chrome is required for the network regression");
    let server = SettleHttpServer::start(HttpReply::Delayed(Duration::from_secs(2)));
    let dir = tempdir().unwrap();
    let title = r#"<h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1>"#;
    write_settle_deck(
        dir.path(),
        &format!(
            r#"<section>{title}<script>{{
      const root = document.currentScript.closest('section');
      (async () => {{
        await fetch('{}/delayed');
        const heading = root.querySelector('.title');
        heading.style.top = '240px';
        const walker = document.createTreeWalker(heading, NodeFilter.SHOW_TEXT);
        let text;
        while ((text = walker.nextNode()) && !text.data.trim()) {{}}
        text.data = 'After fetch';
      }})();
    }}</script></section>"#,
            server.origin
        ),
        "network",
        "Before fetch",
    );
    let output = dir.path().join("async.pptx");
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .timeout(Duration::from_secs(45))
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let request = server
        .requests
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    assert!(request.starts_with("GET /delayed "), "{request}");
    let parts = package_xml(&fs::read(&output).unwrap());
    assert_eq!(slides(&parts).count(), 1);
    assert!(parts["ppt/slides/slide1.xml"].contains("<a:t>After fetch</a:t>"));
    assert!(!parts["ppt/slides/slide1.xml"].contains("Before fetch"));

    // Same final state, supplied statically. Compare slide XML to pin both the
    // post-fetch text and position, independently of package metadata.
    fs::write(
        dir.path().join("layouts/main.html"),
        format!(
            "<section>{}</section>",
            title.replace("class=\"title\"", "class=\"title\" style=\"top:240px\"")
        ),
    )
    .unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n<!-- {\"key\":\"network\"} -->\n# After fetch\n",
    )
    .unwrap();
    let reference = dir.path().join("static.pptx");
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .timeout(Duration::from_secs(45))
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&reference)
        .assert()
        .success();
    let reference = package_xml(&fs::read(reference).unwrap());
    assert_eq!(
        parts["ppt/slides/slide1.xml"], reference["ppt/slides/slide1.xml"],
        "fetch-delayed title must have the static final text and position"
    );
}

#[test]
#[ignore = "requires real Chrome and a loopback HTTP server; takes about 20 seconds for a held request"]
fn export_pptx_network_timeout_emits_one_note_with_a_stripped_url() {
    let chrome = util::test_chrome_path().expect("Chrome is required for the network timeout");
    let server = SettleHttpServer::start(HttpReply::Hold);
    let dir = tempdir().unwrap();
    write_settle_deck(
        dir.path(),
        &format!(
            r#"<section>
      <h1 class="title"><slot name="title" accepts="inline" arity="1"></slot></h1>
      <script>void fetch('{}/pending?token=super-secret#private-fragment');</script>
    </section>"#,
            server.origin
        ),
        "network",
        "Static title",
    );
    let wall_clock_bound = settle_wall_clock_bound(1);
    let started = Instant::now();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .env("NO_COLOR", "1")
        .timeout(wall_clock_bound)
        .args(["export", "pptx", "deck.md"])
        .assert()
        .success();
    let elapsed = started.elapsed();
    let request = server
        .requests
        .recv_timeout(Duration::from_secs(1))
        .unwrap();
    assert!(
        request.starts_with("GET /pending?token=super-secret "),
        "{request}"
    );
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    let notes = stderr
        .lines()
        .filter(|line| line.contains("PPTX network activity did not stop"))
        .collect::<Vec<_>>();
    assert_eq!(notes, [format!("note: deck: PPTX network activity did not stop within 20 seconds; in-flight URLs: \"{}/pending\"; continuing with page measurement", server.origin)], "{stderr}");
    for secret in ["token", "super-secret", "private-fragment"] {
        assert!(!stderr.contains(secret), "{stderr}");
    }
    assert!(
        elapsed >= Duration::from_secs(20) && elapsed < wall_clock_bound,
        "{elapsed:?}\n{stderr}"
    );
    let parts = package_xml(&fs::read(dir.path().join("deck.pptx")).unwrap());
    assert!(parts["ppt/slides/slide1.xml"].contains("<a:t>Static title</a:t>"));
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
                .join("crates/peitho/tests/fixtures/export-links-numbers-notes/deck.md"),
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

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_falls_back_per_fragment_and_reports_each_logical_fragment_once() {
    let chrome = util::test_chrome_path().expect("Chrome is required for fragment fallback test");
    let dir = tempdir().unwrap();
    let output = dir.path().join("fallback.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(
            util::workspace_root()
                .join("crates/peitho/tests/fixtures/export-fragment-fallback/deck.md"),
        )
        .arg("-o")
        .arg(&output)
        .assert()
        .success();
    let bytes = fs::read(output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let slides: Vec<_> = slides(&parts).collect();
    assert_eq!(slides.len(), 10);
    for slide in &slides[..2] {
        let doc = roxmltree::Document::parse(slide).unwrap();
        assert_eq!(
            doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
            1
        );
        assert!(slide.contains("Other text stays editable."));
        assert!(!doc
            .descendants()
            .filter(|node| node.has_tag_name("t"))
            .any(|node| node
                .text()
                .is_some_and(|text| text.contains("The marker stays visible."))));
        assert_eq!(
            doc.descendants()
                .filter(|node| node.has_tag_name("pic"))
                .flat_map(|node| node.descendants())
                .filter(|node| node.has_tag_name("cNvPr")
                    && node.attribute("descr") == Some("The marker stays visible."))
                .count(),
            1
        );
    }
    for slide in &slides[2..] {
        let doc = roxmltree::Document::parse(slide).unwrap();
        assert_eq!(
            doc.descendants().filter(|n| n.has_tag_name("pic")).count(),
            0
        );
        assert!(!slide.contains("Hidden source code"));
        assert!(!doc.descendants().any(|n| n.has_tag_name("cNvPr")
            && n.attribute("name")
                .is_some_and(|name| name.contains("code:0"))));
        assert!(slide.contains("The replacement chart is layout content."));
    }
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    for (key, identity, reason) in [
        ("svg-marker", "fragment 'body:0'", "embedded <svg>"),
        (
            "hidden-code",
            "fragment 'code:0'",
            "hidden by the layout's CSS and was not exported",
        ),
        (
            "hidden-code-zero-size",
            "fragment 'code:0'",
            "hidden by the layout's CSS and was not exported",
        ),
        (
            "hidden-code-visibility",
            "fragment 'code:0'",
            "hidden by the layout's CSS and was not exported",
        ),
        (
            "hidden-code-opacity",
            "fragment 'code:0'",
            "hidden by the layout's CSS and was not exported",
        ),
    ] {
        let notes: Vec<_> = stderr
            .lines()
            .filter(|line| {
                line.starts_with("note:")
                    && line.contains(&format!("slide '{key}'"))
                    && line.contains(identity)
                    && line.contains(reason)
            })
            .collect();
        assert_eq!(notes.len(), 1, "{key}: {stderr}");
    }
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_pins_infinite_css_animation_backgrounds() {
    let chrome = util::test_chrome_path().expect("Chrome is required for CSS animation test");
    let dir = util::animated_background_deck();
    let css_path = dir.path().join("css/glow.css");
    let animated_css = fs::read_to_string(&css_path).unwrap();
    assert_eq!(animated_css.matches(util::GLOW_ANIMATION).count(), 1);
    let unanimated_css = animated_css.replace(util::GLOW_ANIMATION, "");
    let delayed_css = format!("{animated_css}\n.peitho-slide {{ animation-delay: -6s; }}\n");
    let export_background = |variant: &'static str, css: &str, repeat: usize| {
        fs::write(&css_path, css).unwrap();
        let mut exports = Vec::new();
        for _ in 0..repeat {
            Command::cargo_bin("peitho")
                .unwrap()
                .current_dir(dir.path())
                .env("PEITHO_CHROME_PATH", &chrome)
                .env("NO_COLOR", "1")
                .args(["export", "pptx"])
                .assert()
                .append_context("animation variant", variant)
                .success()
                .stdout("exported 2 slide(s) to deck.pptx\n");
            exports.push(fs::read(dir.path().join("deck.pptx")).unwrap());
        }
        if repeat > 1 {
            assert!(
                exports[0] == exports[1],
                "{variant}: consecutive package bytes differ: {}",
                package_differences(&exports[0], &exports[1])
            );
        }
        pptx_package_support::assert_package_valid_with(
            &exports[0],
            &pptx_package_support::schema_root(),
        )
        .unwrap();
        let parts = package_parts(&exports[0]).unwrap();
        let pngs: Vec<_> = parts
            .iter()
            .filter(|(name, _)| name.ends_with(".png"))
            .collect();
        assert_eq!(
            pngs.len(),
            1,
            "{variant}: expected one shared background PNG"
        );
        let xml = package_xml(&exports[0]);
        let slide_xml: Vec<_> = slides(&xml).collect();
        assert_eq!(slide_xml.len(), 2, "{variant}: expected two slides");
        for slide in slide_xml {
            let doc = roxmltree::Document::parse(slide).unwrap();
            assert!(
                !doc.descendants().any(|node| node.has_tag_name("bg")),
                "{variant}: slide must not override its layout background"
            );
        }
        let layouts: Vec<_> = xml
            .iter()
            .filter(|(name, _)| name.starts_with("ppt/slideLayouts/") && name.ends_with(".xml"))
            .collect();
        assert_eq!(layouts.len(), 1, "{variant}: expected one shared layout");
        let layout = roxmltree::Document::parse(layouts[0].1).unwrap();
        let background = layout
            .descendants()
            .find(|node| node.has_tag_name("bg"))
            .unwrap();
        assert!(
            background
                .descendants()
                .any(|node| node.has_tag_name("blip")),
            "{variant}: layout must have a background picture"
        );
        // The fixture has no content pictures: its only PNG is the validated
        // layout background. Compare the media bytes, not its package path.
        pngs[0].1.to_vec()
    };
    let zero = export_background("zero delay", &animated_css, 2);
    let unanimated = export_background("animation removed", &unanimated_css, 1);
    assert!(
        zero == unanimated,
        "time-zero background differs from the unanimated style matching the from keyframe"
    );
    let delayed = export_background("delay -6s", &delayed_css, 2);
    assert!(
        delayed != zero,
        "delay -6s background equals zero-delay background; authored delay was not preserved"
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_preserves_finite_entrance_animation_text() {
    let chrome = util::test_chrome_path().expect("Chrome is required for entrance animation test");
    let dir = util::entrance_animation_deck();
    let mut diagnostics = Vec::new();
    for animated in [true, false] {
        if !animated {
            fs::remove_file(dir.path().join("css/fade.css")).unwrap();
        }
        let output = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .env("NO_COLOR", "1")
            .args(["export", "pptx"])
            .assert()
            .success()
            .stdout("exported 1 slide(s) to deck.pptx\n")
            .stderr(predicate::str::contains("hidden by the layout's CSS").not())
            .get_output()
            .clone();
        diagnostics.push(output.stderr);
        let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
        pptx_package_support::assert_package_valid_with(
            &bytes,
            &pptx_package_support::schema_root(),
        )
        .unwrap();
        let xml = package_xml(&bytes);
        let slide = roxmltree::Document::parse(slides(&xml).next().unwrap()).unwrap();
        assert!(
            slide
                .descendants()
                .any(|node| node.has_tag_name("sp")
                    && drawing_text(node) == "Editable entrance body.")
        );
    }
    assert_eq!(diagnostics[0], diagnostics[1]);
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_hides_empty_clip_path_heading() {
    let chrome = util::test_chrome_path().expect("Chrome is required for clip-path heading test");
    let dir = util::clip_path_heading_deck();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "pptx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.pptx\n")
        .stderr(predicate::str::contains(
            "note: slide 'hidden-section-title' step 0, slot 'title', fragment 'title:0' at source line 1: content is hidden by the layout's CSS and was not exported",
        ).count(1));
    let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    for (name, xml) in &parts {
        if name.starts_with("ppt/slides/") || name.starts_with("ppt/slideLayouts/") {
            assert!(!xml.contains("Hidden section title"), "{name}: {xml}");
            let doc = roxmltree::Document::parse(xml).unwrap();
            assert!(
                !doc.descendants().any(|node| node.has_tag_name("ph")
                    && matches!(node.attribute("type"), Some("title" | "ctrTitle"))),
                "hidden title placeholder in {name}: {xml}"
            );
        }
    }
    assert!(slides(&parts).any(|slide| slide.contains("Visible body.")));
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_hides_empty_legacy_clip_heading() {
    let chrome = util::test_chrome_path().expect("Chrome is required for legacy clip heading test");
    let dir = util::legacy_clip_heading_deck();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "pptx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.pptx\n")
        .stderr(predicate::str::contains(
            "note: slide 'hidden-section-title' step 0, slot 'title', fragment 'title:0' at source line 1: content is hidden by the layout's CSS and was not exported",
        ).count(1));
    let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    for (name, xml) in &parts {
        if name.starts_with("ppt/slides/") || name.starts_with("ppt/slideLayouts/") {
            assert!(!xml.contains("Hidden section title"), "{name}: {xml}");
            let doc = roxmltree::Document::parse(xml).unwrap();
            assert!(
                !doc.descendants().any(|node| node.has_tag_name("ph")
                    && matches!(node.attribute("type"), Some("title" | "ctrTitle"))),
                "hidden title placeholder in {name}: {xml}"
            );
        }
    }
    assert!(slides(&parts).any(|slide| slide.contains("Visible body.")));
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_partially_clipped_paragraph() {
    let dir = util::clipped_strong_paragraph_deck();
    let bytes = assert_clipped_pptx_content(
        dir.path(),
        "partial-clip",
        "Partial clip",
        "Visible start clipped words visible end.",
        &["Visible start", "clipped words", "visible end."],
    );
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let picture = doc
        .descendants()
        .find(|node| node.has_tag_name("pic"))
        .unwrap();
    let pixels = raster_pixels(&bytes, &parts, picture, 1);
    assert_eq!(pixels.info.color_type, png::ColorType::Rgba);
    let width = pixels.info.width as usize;
    let height = pixels.info.height as usize;
    let columns: Vec<_> = (0..width)
        .map(|x| (0..height).any(|y| pixels.pixels[(y * width + x) * 4 + 3] > 0))
        .collect();
    let first = columns.iter().position(|ink| *ink).expect("left ink group");
    let last = columns
        .iter()
        .rposition(|ink| *ink)
        .expect("right ink group");
    let mut gap = 0;
    let mut gaps = Vec::new();
    for &ink in &columns[first..=last] {
        if ink {
            if gap > 0 {
                gaps.push(gap);
                gap = 0;
            }
        } else {
            gap += 1;
        }
    }
    gaps.sort_unstable_by(|a, b| b.cmp(a));
    assert!(gaps.len() >= 2, "expected inter-word and inter-letter gaps");
    assert!(
        gaps[0] >= 3 * gaps[1],
        "clipped words must leave a gap at least three times the next largest gap: {gaps:?}"
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_legacy_clipped_paragraph() {
    let dir = util::legacy_clipped_strong_paragraph_deck();
    let bytes = assert_clipped_pptx_content(
        dir.path(),
        "legacy-partial-clip",
        "Legacy partial clip",
        "Visible start clipped words visible end.",
        &["Visible start", "clipped words", "visible end."],
    );
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let picture = doc
        .descendants()
        .find(|node| node.has_tag_name("pic"))
        .unwrap();
    let off = picture
        .descendants()
        .find(|node| node.has_tag_name("off"))
        .unwrap();
    let ext = picture
        .descendants()
        .find(|node| node.has_tag_name("ext"))
        .unwrap();
    let y = off.attribute("y").unwrap().parse::<i64>().unwrap();
    let height = ext.attribute("cy").unwrap().parse::<i64>().unwrap();
    // base.css: 64px top padding + 56px * 1.05 title + 32px flex gap
    // puts this single body row at 154.8px with a 30px * 1.35 = 40.5px pitch.
    // Whole-pixel capture rounding fits well within these generous bounds.
    assert!(
        y > 150 * 9525,
        "body picture must start below the title: {y} EMU"
    );
    assert!(
        height < 80 * 9525,
        "body picture must stay within one row: {height} EMU"
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_own_overflow_clipped_paragraph() {
    let dir = util::own_overflow_clipped_strong_paragraph_deck();
    assert_clipped_pptx_content(
        dir.path(),
        "own-overflow-clip",
        "Own overflow clip",
        "Visible start clipped words visible end.",
        &["Visible start", "clipped words", "visible end."],
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_partially_clipped_list() {
    let dir = util::partially_clipped_list_deck();
    assert_clipped_pptx_content(
        dir.path(),
        "partial-list-clip",
        "Partial list clip",
        "first item\nclipped item\nthird item",
        &["first item", "clipped item", "third item"],
    );
}

fn assert_clipped_pptx_content(
    dir: &Path,
    key: &str,
    title: &str,
    description: &str,
    forbidden_runs: &[&str],
) -> Vec<u8> {
    let chrome = util::test_chrome_path().expect("Chrome is required for partial clip test");
    let output = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir)
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "pptx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.pptx\n")
        .stderr(predicate::str::contains(format!(
            "note: slide '{key}' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because CSS hides part of its content",
        )).count(1))
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.contains("was exported as an image"))
            .count(),
        1,
        "{stderr}"
    );
    assert!(
        !stderr.contains("is hidden by the layout's CSS"),
        "{stderr}"
    );
    let bytes = fs::read(dir.join("deck.pptx")).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    for (name, xml) in &parts {
        if name.starts_with("ppt/slides/") || name.starts_with("ppt/slideLayouts/") {
            let doc = roxmltree::Document::parse(xml).unwrap();
            for node in doc.descendants().filter(|node| {
                node.has_tag_name(("http://schemas.openxmlformats.org/drawingml/2006/main", "t"))
            }) {
                let text = node.text().unwrap_or_default();
                assert!(
                    forbidden_runs.iter().all(|words| !text.contains(words)),
                    "native text in {name}: {text}"
                );
            }
        }
    }
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|node| node.has_tag_name("pic"))
        .collect();
    assert_eq!(
        pictures.len(),
        1,
        "clipped fragment must export as one picture"
    );
    assert_eq!(
        pictures[0]
            .descendants()
            .find(|node| node.has_tag_name("cNvPr"))
            .unwrap()
            .attribute("descr"),
        Some(description)
    );
    assert_eq!(drawing_text(text_shape(&doc, "title")), title);
    bytes
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_first_paragraph_above_box() {
    let chrome = util::test_chrome_path().expect("Chrome is required for paragraph fallback test");
    for dir in util::first_paragraph_above_box_decks() {
        Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .env("NO_COLOR", "1")
            .args(["export", "pptx"])
            .assert()
            .success()
            .stdout("exported 1 slide(s) to deck.pptx\n")
            .stderr(predicate::str::contains(
                "note: slide 'first-paragraph-above-box' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because its text starts above its own box",
            ).count(1));
        let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
        pptx_package_support::assert_package_valid_with(
            &bytes,
            &pptx_package_support::schema_root(),
        )
        .unwrap();
        let parts = package_xml(&bytes);
        let slides: Vec<_> = slides(&parts).collect();
        assert_eq!(slides.len(), 1);
        let doc = roxmltree::Document::parse(slides[0]).unwrap();
        let pictures: Vec<_> = doc
            .descendants()
            .filter(|n| n.has_tag_name("pic"))
            .collect();
        assert_eq!(pictures.len(), 1);
        assert_eq!(
            pictures[0]
                .descendants()
                .find(|n| n.has_tag_name("cNvPr"))
                .unwrap()
                .attribute("descr"),
            Some("First paragraph.\nSecond paragraph.")
        );
        assert_eq!(doc.descendants().filter(|n| n.has_tag_name("p")).count(), 2);
        assert_eq!(
            doc.descendants()
                .filter(|n| n.has_tag_name("t"))
                .filter_map(|n| n.text())
                .collect::<Vec<_>>(),
            ["First paragraph above box", "Editable body."]
        );
    }
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_mid_line_footnote_separator() {
    assert_mid_line_retained_content(
        util::footnote_separator_deck(),
        "footnote-separators",
        "A claim with two sources.",
        &["Footnote separators", "Source A.", "Source B."],
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_mid_line_link_icons() {
    assert_mid_line_retained_content(
        util::link_icon_row_deck(),
        "link-icons",
        "First Second Third",
        &["Link icons"],
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_keeps_empty_mid_line_code_pseudos_native() {
    let chrome = util::test_chrome_path().expect("Chrome is required for empty inline pseudos");
    for inline_block in [false, true] {
        let dir = util::empty_inline_code_pseudo_deck(inline_block);
        let result = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .env("NO_COLOR", "1")
            .args(["export", "pptx"])
            .output()
            .unwrap();
        util::remove_retained_workspace_if_failed(&result);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            result.status.success(),
            "inline-block={inline_block}: {stderr}"
        );
        assert!(!stderr.contains("exported as an image"), "{stderr}");
        let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
        pptx_package_support::assert_package_valid_with(
            &bytes,
            &pptx_package_support::schema_root(),
        )
        .unwrap();
        let parts = package_xml(&bytes);
        let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
        assert!(!doc.descendants().any(|node| node.has_tag_name("pic")));
        assert_eq!(drawing_text(text_shape(&doc, "body")), "Before code after.");
        assert_eq!(
            drawing_text(text_shape(&doc, "title")),
            "Empty inline pseudo"
        );
    }
}

fn assert_mid_line_retained_content(
    dir: tempfile::TempDir,
    key: &str,
    description: &str,
    native_text: &[&str],
) {
    let chrome = util::test_chrome_path().expect("Chrome is required for retained inline content");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "pptx"])
        .output()
        .unwrap();
    util::remove_retained_workspace_if_failed(&result);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"exported 1 slide(s) to deck.pptx\n");
    let stderr = String::from_utf8(result.stderr).unwrap();
    let note = format!("note: slide '{key}' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because in-flow content cannot share its native text geometry");
    assert_eq!(stderr.matches(&note).count(), 1, "{stderr}");
    assert_eq!(
        stderr.matches("content was exported as an image").count(),
        1,
        "{stderr}"
    );
    // Generated pseudos are owned by the fragment raster, not by the background.
    assert!(
        !stderr.contains("generated content remains in the background"),
        "{stderr}"
    );
    let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|node| node.has_tag_name("pic"))
        .collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(
        pictures[0]
            .descendants()
            .find(|node| node.has_tag_name("cNvPr"))
            .unwrap()
            .attribute("descr"),
        Some(description)
    );
    let text = doc
        .descendants()
        .filter(|node| node.has_tag_name("t"))
        .filter_map(|node| node.text())
        .collect::<String>();
    assert!(!text.contains(description), "{text}");
    for expected in native_text {
        assert!(
            text.contains(expected),
            "missing native {expected:?}: {text}"
        );
    }
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_rasterizes_non_stacked_paragraphs() {
    let chrome = util::test_chrome_path().expect("Chrome is required for paragraph fallback test");
    let dir = util::non_stacked_paragraph_deck();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "pptx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.pptx\n")
        .stderr(predicate::str::contains(
            "note: slide 'two-column-list' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because its paragraphs are not vertically stacked in source order",
        ).count(1));
    let bytes = fs::read(dir.path().join("deck.pptx")).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let slides: Vec<_> = slides(&parts).collect();
    assert_eq!(slides.len(), 1);
    let doc = roxmltree::Document::parse(slides[0]).unwrap();
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("pic"))
        .collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(
        pictures[0]
            .descendants()
            .find(|n| n.has_tag_name("cNvPr"))
            .unwrap()
            .attribute("descr"),
        Some("one\ntwo\nthree\nfour")
    );
    // The title is the only native paragraph; the list belongs to the picture.
    assert_eq!(doc.descendants().filter(|n| n.has_tag_name("p")).count(), 1);
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("t"))
            .filter_map(|n| n.text())
            .collect::<String>(),
        "Two-column list"
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_live_showcase_reports_hidden_code_once_and_keeps_other_slides_editable() {
    let chrome = util::test_chrome_path().expect("Chrome is required for live-showcase test");
    let dir = tempdir().unwrap();
    let output = dir.path().join("live-showcase.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(util::workspace_root().join("examples/live-showcase/deck.md"))
        .arg("-o")
        .arg(&output)
        .assert()
        .success();
    let bytes = fs::read(output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let slides: Vec<_> = slides(&parts).collect();
    assert_eq!(slides.len(), 4);
    for (slide, title) in slides.iter().zip([
        "Slides that move",
        "Stars over the year",
        "Run it on stage",
        "How it works",
    ]) {
        let doc = roxmltree::Document::parse(slide).unwrap();
        assert!(
            doc.descendants()
                .filter(|n| n.has_tag_name("t"))
                .any(|n| n.text() == Some(title)),
            "{slide}"
        );
    }
    assert!(slides[0].contains("Markdown content, layout scripts, no framework."));
    assert!(slides[2].contains("function"));
    assert!(slides[3].contains("The Markdown holds only content"));
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.starts_with("note:")
                && line.contains("hidden by the layout's CSS and was not exported"))
            .count(),
        1,
        "{stderr}"
    );
    assert!(!stderr.contains("no slide fills this slot"), "{stderr}");
}

struct RasterPixels {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    info: png::OutputInfo,
    pixels: Vec<u8>,
    png: Vec<u8>,
}

fn raster_pixels(
    bytes: &[u8],
    parts: &BTreeMap<String, String>,
    picture: roxmltree::Node<'_, '_>,
    slide: usize,
) -> RasterPixels {
    let relationships_path = format!("ppt/slides/_rels/slide{slide}.xml.rels");
    let relationships = roxmltree::Document::parse(&parts[&relationships_path]).unwrap();
    let layout_target = relationships
        .descendants()
        .find(|n| {
            n.attribute("Type")
                .is_some_and(|t| t.ends_with("/slideLayout"))
        })
        .unwrap()
        .attribute("Target")
        .unwrap();
    let layout_path = format!("ppt/{}", layout_target.strip_prefix("../").unwrap());
    let layout = roxmltree::Document::parse(&parts[&layout_path]).unwrap();
    let transform = picture
        .descendants()
        .find(|n| n.has_tag_name("xfrm"))
        .or_else(|| {
            let reference = picture.descendants().find(|n| n.has_tag_name("ph"))?;
            let idx = reference.attribute("idx");
            layout
                .descendants()
                .find(|n| {
                    n.has_tag_name("sp")
                        && n.descendants().any(|p| {
                            p.has_tag_name("ph") && idx.is_some() && p.attribute("idx") == idx
                        })
                })?
                .descendants()
                .find(|n| n.has_tag_name("xfrm"))
        })
        .unwrap();
    let off = transform
        .children()
        .find(|n| n.has_tag_name("off"))
        .unwrap();
    let ext = transform
        .children()
        .find(|n| n.has_tag_name("ext"))
        .unwrap();
    let px = |node: roxmltree::Node<'_, '_>, attr| {
        node.attribute(attr).unwrap().parse::<f64>().unwrap() / 9525.0
    };
    let (left, top, width, height) = (px(off, "x"), px(off, "y"), px(ext, "cx"), px(ext, "cy"));
    decode_pixels(
        &picture_bytes(bytes, parts, picture, slide),
        left,
        top,
        width,
        height,
    )
}

fn decode_pixels(png: &[u8], left: f64, top: f64, width: f64, height: f64) -> RasterPixels {
    let mut decoder = png::Decoder::new(Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert!(matches!(
        info.color_type,
        png::ColorType::Rgb | png::ColorType::Rgba
    ));
    RasterPixels {
        left,
        top,
        width,
        height,
        info,
        pixels,
        png: png.to_vec(),
    }
}

// Plain screenshots use the same Rust measurement document renderer and CDP
// capture helpers as export, before any measurement or paint isolation mutates it.
struct PlainScreenshot {
    pixels: RasterPixels,
    region: peitho_core::export::measured::measure::Rect,
}

fn with_plain_page<T>(
    chrome: &std::path::Path,
    deck: &peitho_core::Deck<peitho_core::Rendered>,
    inspect: impl FnOnce(&mut peitho::cdp::CdpClient, Instant) -> T,
) -> T {
    use peitho::cdp::{self, CdpClient, DeviceMetrics};
    use std::{
        process::{Child, Command as ProcessCommand, Stdio},
        time::{Duration, Instant},
    };
    struct Chrome(Child);
    impl Drop for Chrome {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let dir = tempdir().unwrap();
    let document = dir.path().join("plain.html");
    fs::write(
        &document,
        peitho_core::render_export_measure_document(&deck.check_stylesheet_imports(dir.path()))
            .unwrap(),
    )
    .unwrap();
    let profile = dir.path().join("profile");
    let mut chrome = Chrome(
        ProcessCommand::new(chrome)
            .args([
                "--headless=new",
                "--disable-gpu",
                // Linux CI measured identical ink bounds and zero shift, but LCD colour
                // fringes only in the opaque plain capture; transparent rasters use
                // greyscale antialiasing.
                "--disable-lcd-text",
                "--no-sandbox",
                "--remote-debugging-port=0",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    let port = cdp::wait_for_devtools_port(&profile, deadline, || {
        assert!(
            chrome.0.try_wait().unwrap().is_none(),
            "Chrome exited before DevTools was ready"
        );
        Ok(())
    })
    .unwrap();
    let url = cdp::fetch_page_websocket_url(port, deadline).unwrap();
    let mut client = CdpClient::connect(port, &url, deadline).unwrap();
    client.page_enable(deadline).unwrap();
    client
        .set_device_metrics(DeviceMetrics::new(1280, 720, 2.0).unwrap(), deadline)
        .unwrap();
    client
        .page_navigate(
            url::Url::from_file_path(&document).unwrap().as_str(),
            deadline,
        )
        .unwrap();
    cdp::wait_for_export_measure_ready(&mut client, deadline).unwrap();
    let ready: bool = client.evaluate_json(r#"(async () => {
        await document.fonts.ready;
        await Promise.all([...document.images].map(image => image.complete ? Promise.resolve() : new Promise((resolve, reject) => {
            image.addEventListener('load', resolve, {once:true}); image.addEventListener('error', reject, {once:true});
        })));
        return true;
    })()"#, deadline).unwrap();
    assert!(ready);
    inspect(&mut client, deadline)
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_fast_and_default_captures_have_equal_pixels_and_different_bytes() {
    use peitho::cdp::{PngCaptureRequest, ScreenshotClip};
    use peitho_core::export::measured::capture::PngImage;

    let chrome = util::test_chrome_path().expect("Chrome is required for PNG encoding test");
    let deck = measurement_fixtures::render_with_css(
        "# Probe encoding\n",
        ".slide { width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:radial-gradient(circle at 85% 10%, rgb(8,142,175), rgb(15,23,42)); color:white; font:24px/30px Arial; }",
    );
    with_plain_page(&chrome, &deck, |client, deadline| {
        let clip = ScreenshotClip::new(0.0, 0.0, 1280.0, 720.0).unwrap();
        let mut capture = |request| {
            PngImage::decode(
                client
                    .capture_in_viewport(request, deadline)
                    .unwrap()
                    .as_ref()
                    .to_vec(),
            )
            .unwrap()
        };
        let fast = capture(PngCaptureRequest::fast(clip));
        let default = capture(PngCaptureRequest::new(clip));
        assert_eq!(fast.pixel_hash(), default.pixel_hash());
        assert_ne!(fast.bytes(), default.bytes());
    });
}

fn annotation_fixture() -> peitho_core::Deck<peitho_core::Rendered> {
    measurement_fixtures::render_with_layout_sources(
        "---\npage_numbers: current\n---\n# First\n\n# Second\n\nBody **text**.\n\n- One\n- Two\n\n---\n# Off viewport\n\nLast page body.\n",
        r#".slide { position:relative; box-sizing:border-box; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); padding:40px; background:white; color:black; font:24px/36px sans-serif; }
h1 { margin:0 0 24px; font:32px/40px sans-serif; }
.slot-title { display:inline; }
.slot-body > :first-child { margin-top:0; }
.slot-body > p + ul { margin-top:12px; }
.slide[data-slide-key="off-viewport"] { background:#dceef8; }
.slide[data-peitho-page-number]::after { content:attr(data-peitho-page-number); position:absolute; left:1100px; top:650px; width:80px; height:40px; font:24px/40px sans-serif; }"#,
        &[(
            "neutral",
            r#"<section class="slide"><h1><slot name="title" accepts="inline" arity="1..*"></slot></h1><main><slot name="body" accepts="blocks" arity="1..*"></slot></main></section>"#,
        )],
    )
}

#[test]
fn export_pptx_annotation_fixture_has_exact_fragment_annotations() {
    let dir = tempdir().unwrap();
    let html = peitho_core::render_export_measure_document(
        &annotation_fixture().check_stylesheet_imports(dir.path()),
    )
    .unwrap();
    let mut attributes = Vec::new();
    let mut comments = Vec::new();
    lol_html::rewrite_str(
        &html,
        lol_html::RewriteStrSettings {
            element_content_handlers: vec![lol_html::element!("[data-peitho-frag]", |element| {
                attributes.push((
                    element.tag_name(),
                    element.get_attribute("data-peitho-frag").unwrap(),
                ));
                Ok(())
            })],
            document_content_handlers: vec![lol_html::doc_comments!(|comment| {
                let text = comment.text();
                if text.starts_with("peitho-frag") {
                    comments.push(text);
                }
                Ok(())
            })],
            ..Default::default()
        },
    )
    .unwrap();
    // Convention mapping sends only the first shallowest heading to title.
    // The other heading and paragraph get root attributes; the list's two
    // top-level items share its fragment ID. The last page adds one paragraph.
    assert_eq!(
        attributes,
        [
            ("h1", "body:0"),
            ("p", "body:1"),
            ("li", "body:2"),
            ("li", "body:2"),
            ("p", "body:0")
        ]
        .map(|(tag, id)| (tag.to_owned(), id.to_owned())),
        "fragment attributes: {attributes:?}; comments: {comments:?}"
    );
    // Inline fragments always get a start/end pair, including singleton titles.
    assert_eq!(
        comments,
        [
            "peitho-frag title:0",
            "peitho-frag",
            "peitho-frag title:0",
            "peitho-frag"
        ],
        "fragment attributes: {attributes:?}; comments: {comments:?}"
    );
}

#[test]
#[ignore = "requires real Chrome; checks annotation geometry, off-viewport capture and terminal background preparation"]
fn export_pptx_annotations_are_neutral_and_background_preparation_is_terminal() {
    use peitho::cdp::{self, PngCaptureRequest, ScreenshotClip};
    use peitho_core::export::measured::measure::{validate_measurement, ExportMeasurement};
    let chrome =
        util::test_chrome_path().expect("Chrome is required for annotation/capture geometry");
    let deck = annotation_fixture();
    with_plain_page(&chrome, &deck, |client, deadline| {
        // These sections came through ordinary render_deck, independently of
        // the private measurement renderer. Parse them afresh in a second
        // document with the same styles, wrappers and viewport in this session.
        let ordinary_slides: String = deck
            .slides()
            .iter()
            .map(|slide| format!("<div class=\"peitho-slide-wrap\">{}</div>", slide.html()))
            .collect();
        let script = r#"(async () => {
  const iframe = document.createElement('iframe');
  iframe.style.cssText = 'position:fixed;left:0;top:0;width:1280px;height:720px;border:0;visibility:hidden';
  document.body.append(iframe);
  try {
    const ordinary = iframe.contentDocument;
    ordinary.open();
    ordinary.write('<!doctype html><html><head>' + [...document.querySelectorAll('style')].map(style => style.outerHTML).join('') + '</head><body>' + __ORDINARY_SLIDES__ + '</body></html>');
    ordinary.close();
    await ordinary.fonts.ready;
    const rect = r => [r.x,r.y,r.width,r.height];
    const snapshot = doc => [...doc.querySelectorAll('section.peitho-slide')].map(slide => {
      const elements = [slide, ...slide.querySelectorAll('*')].map(node => ({tag:node.tagName,rect:rect(node.getBoundingClientRect())}));
      const text = [];
      const walker = doc.createTreeWalker(slide, NodeFilter.SHOW_TEXT);
      let node;
      while ((node = walker.nextNode())) {
        // Character ranges correspond even when boundary comments split an
        // ordinary text node into several measurement text nodes.
        for (let i = 0; i < node.data.length; i++) {
          const range = doc.createRange();
          range.setStart(node,i); range.setEnd(node,i+1);
          text.push({char:node.data[i],rects:[...range.getClientRects()].map(rect)});
        }
      }
      return {key:slide.getAttribute('data-slide-key'),elements,text};
    });
    const annotations = doc => {
      const walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_COMMENT);
      let node, comments = 0;
      while ((node = walker.nextNode())) if (node.data.startsWith('peitho-frag')) comments++;
      return {attributes:doc.querySelectorAll('[data-peitho-frag]').length,comments};
    };
    return {measurement:snapshot(document),ordinary:snapshot(ordinary),annotations:annotations(document),ordinaryAnnotations:annotations(ordinary)};
  } finally {
    iframe.remove();
  }
})()"#.replace("__ORDINARY_SLIDES__", &serde_json::to_string(&ordinary_slides).unwrap());
        let facts: serde_json::Value = client.evaluate_json(&script, deadline).unwrap();
        assert_eq!(
            facts["annotations"],
            serde_json::json!({"attributes":5,"comments":4}),
            "the fixture must exercise both annotation forms"
        );
        assert_eq!(
            facts["ordinaryAnnotations"],
            serde_json::json!({"attributes":0,"comments":0})
        );
        assert_eq!(
            facts["measurement"], facts["ordinary"],
            "measurement elements and character ranges must lay out like independently rendered ordinary slide HTML"
        );
        let json = cdp::measure_export(
            client
                .enable_network_tracking(deadline)
                .unwrap()
                .wait_for_idle(deadline)
                .unwrap(),
            deadline,
        )
        .unwrap();
        let measured: ExportMeasurement = serde_json::from_str(&json).unwrap();
        validate_measurement(&deck, &measured).unwrap();
        assert_eq!(measured.pages.len(), 2);
        for (index, page) in measured.pages.iter().enumerate() {
            let identity = serde_json::json!({"key": page.key, "step": page.step});
            let clip: serde_json::Value = client.evaluate_json(&format!(r#"(() => {{
  const slide = document.querySelectorAll('section.peitho-slide')[{index}];
  const r = slide.getBoundingClientRect();
  return {{x:r.x+scrollX,y:r.y+scrollY,width:r.width,height:r.height,number:slide.getAttribute('data-peitho-page-number')}};
}})()"#), deadline).unwrap();
            let y = clip["y"].as_f64().unwrap();
            if index == 1 {
                assert!(
                    y >= 720.0,
                    "second page must be outside the initial viewport: {clip}"
                );
            }
            let request = PngCaptureRequest::new(
                ScreenshotClip::new(clip["x"].as_f64().unwrap(), y, 1280.0, 720.0).unwrap(),
            );
            let before = decode_pixels(
                client
                    .capture_in_viewport(request, deadline)
                    .unwrap()
                    .as_ref(),
                0.0,
                0.0,
                1280.0,
                720.0,
            );
            let prepared: String = client
                .evaluate_json(
                    &format!(
                        "document[Symbol.for('peitho.export.measure')].prepareBackground({identity})"
                    ),
                    deadline,
                )
                .unwrap();
            let prepared: serde_json::Value = serde_json::from_str(&prepared).unwrap();
            assert_eq!(prepared["clip"]["y"], clip["y"]);
            let after = decode_pixels(
                client
                    .capture_in_viewport(request, deadline)
                    .unwrap()
                    .as_ref(),
                0.0,
                0.0,
                1280.0,
                720.0,
            );
            let background = if index == 0 {
                [255; 3]
            } else {
                [220, 238, 248]
            };
            assert_eq!((after.info.width, after.info.height), (2560, 1440));
            assert_eq!(
                after.on_white_at_device_pixel(0, 0),
                background,
                "off-viewport page paint"
            );
            let mut number_ink = 0;
            for y in 1300..1380 {
                for x in 2200..2360 {
                    number_ink += usize::from(before.on_white_at_device_pixel(x, y) != background);
                    assert_eq!(
                        after.on_white_at_device_pixel(x, y),
                        background,
                        "page-number ink must transfer off the background"
                    );
                }
            }
            assert!(page.page_number.is_some() && number_ink > 0);
            let retained: serde_json::Value = client.evaluate_json(&format!("document.querySelectorAll('section.peitho-slide')[{index}].getAttribute('data-peitho-page-number')"), deadline).unwrap();
            assert_eq!(
                retained, clip["number"],
                "numbering attributes must survive masking"
            );
        }
        let refused: Vec<String> = client
            .evaluate_json(
                r#"(async () => {
  const api = document[Symbol.for('peitho.export.measure')];
  const results = [];
  for (const operation of [
    () => api.isolateRaster({key:'first',step:0,fragment:'body:0'}),
    () => api.restoreRaster(),
    () => api({timeoutMs:1000,quietPeriodMs:500})
  ]) {
    try { await operation(); results.push('unexpected success'); }
    catch (error) { results.push(error.name + ': ' + error.message); }
  }
  return results;
})()"#,
                deadline,
            )
            .unwrap();
        assert_eq!(refused.len(), 3);
        for error in refused {
            assert!(
                error.contains("ExportCaptureStateError")
                    && error.contains("background preparation is terminal"),
                "{error}"
            );
        }
    });
}

fn plain_screenshot(
    chrome: &std::path::Path,
    deck: &peitho_core::Deck<peitho_core::Rendered>,
    selector: &str,
) -> PlainScreenshot {
    use peitho::cdp::{PngCaptureRequest, ScreenshotClip};
    with_plain_page(chrome, deck, |client, deadline| {
        let region = client
            .evaluate_json(
                &format!(
                    r#"(() => {{
                const rect = document.querySelector({}).getBoundingClientRect();
                return {{x:rect.x, y:rect.y, w:rect.width, h:rect.height}};
            }})()"#,
                    serde_json::to_string(selector).unwrap()
                ),
                deadline,
            )
            .unwrap();
        let png = client
            .capture_in_viewport(
                PngCaptureRequest::new(ScreenshotClip::new(0.0, 0.0, 1280.0, 720.0).unwrap()),
                deadline,
            )
            .unwrap();
        PlainScreenshot {
            pixels: decode_pixels(png.as_ref(), 0.0, 0.0, 1280.0, 720.0),
            region,
        }
    })
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_plain_two_heading_inline_slot_stays_native() {
    assert_native_two_heading_slot("");
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_centered_two_heading_inline_slot_stays_native() {
    assert_native_two_heading_slot("h1 { text-align:center; }");
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_two_heading_inline_slot_with_absolute_after_accent_stays_native() {
    assert_native_two_heading_slot(
        "h1::after { content:\"\"; position:absolute; bottom:0; left:0; width:60px; height:4px; background:red; }",
    );
}

fn assert_native_two_heading_slot(extra_css: &str) {
    let chrome = util::test_chrome_path().expect("Chrome is required for inline slot geometry");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("layouts/main.html"),
        r#"<section class="two"><h1><slot name="title" accepts="inline" arity="1..*"></slot></h1><div><slot name="body" accepts="blocks" arity="0..*"></slot></div></section>"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("css/theme.css"),
        format!(
            ".peitho-slide {{ position:relative; box-sizing:border-box; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); padding:40px; background:white; color:black; font:24px/36px sans-serif; }} h1 {{ position:relative; margin:0 0 40px; font:36px/48px sans-serif; }} {extra_css}"
        ),
    )
    .unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n::: {slot=title}\n# First\n\n# Second\n:::\n\nBody text here.",
    )
    .unwrap();
    let output = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx", "deck.md"])
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&output.get_output().stderr);
    assert!(
        !stderr
            .lines()
            .any(|line| line.contains("note:") && line.contains("slot 'title'")),
        "{stderr}"
    );
    let parts = package_xml(&fs::read(dir.path().join("deck.pptx")).unwrap());
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|node| node.has_tag_name("pic"))
            .count(),
        0
    );
    for text in ["First", "Second"] {
        assert!(
            doc.descendants().any(|node| node.has_tag_name("sp")
                && node
                    .descendants()
                    .any(|child| child.has_tag_name("t") && child.text() == Some(text))),
            "missing native title text {text:?}: {parts:?}"
        );
    }
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_generated_before_first_line_matches_reference_span() {
    assert_first_line_geometry(false, false);
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_generated_before_wrapped_title_indents_only_the_first_line() {
    assert_first_line_geometry(true, false);
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_text_indent_2em_indents_only_the_first_paragraph_line() {
    assert_first_line_geometry(true, true);
}

fn assert_first_line_geometry(wrapped: bool, text_indent: bool) {
    let chrome =
        util::test_chrome_path().expect("Chrome is required for generated-content geometry");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    let title = if wrapped {
        "A native title with enough words to wrap onto several lines"
    } else {
        "A native title"
    };
    let layout = if text_indent {
        format!(
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1>
        <div class="paragraph"><slot name="body" accepts="blocks" arity="1"></slot></div>
        <div class="reference"><span class="text">{title}</span></div></section>"#
        )
    } else {
        format!(
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1>
        <div class="reference"><span class="prefix">// </span><span class="text">{title}</span></div></section>"#
        )
    };
    let common_css = r#"
.peitho-slide { position:relative; display:block; box-sizing:border-box; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); padding:0; background:white; color:black; font:24px/36px monospace; }
h1, .paragraph, .reference { position:absolute; left:100px; top:100px; width:300px; margin:0; padding:0; font:inherit; text-align:left; }
.reference { top:400px; }
"#;
    let css = format!(
        "{common_css}{}",
        if text_indent {
            "h1 { top:20px; } .paragraph p { margin:0; padding:0; } .paragraph p, .reference { text-indent:2em; }"
        } else {
            ".slot-title::before { content:\"// \"; color:teal; }"
        }
    );
    let markdown = if text_indent {
        format!("---\nlayouts: layouts\ncss: css\n---\n# Indent\n\n{title}\n")
    } else {
        format!("---\nlayouts: layouts\ncss: css\n---\n# {title}\n")
    };
    fs::write(dir.path().join("layouts/main.html"), &layout).unwrap();
    fs::write(dir.path().join("css/theme.css"), &css).unwrap();
    fs::write(dir.path().join("deck.md"), &markdown).unwrap();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .args(["export", "pptx", "deck.md"])
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    assert!(!stderr.contains("rasterized"), "{stderr}");
    let parts = package_xml(&fs::read(dir.path().join("deck.pptx")).unwrap());
    let layout_doc =
        roxmltree::Document::parse(&parts["ppt/slideLayouts/slideLayout1.xml"]).unwrap();
    let slide_doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let name = if text_indent { "body" } else { "title" };
    let inherited_shape = text_shape(&layout_doc, name);
    let inherited = inherited_shape
        .descendants()
        .find(|n| n.has_tag_name("lvl1pPr"))
        .unwrap();
    let native = text_shape(&slide_doc, name);
    assert!(native
        .descendants()
        .any(|n| n.has_tag_name("t") && n.text() == Some(title)));
    let override_style = native.descendants().find(|n| n.has_tag_name("pPr"));
    let indent = override_style
        .and_then(|n| n.attribute("indent"))
        .or_else(|| inherited.attribute("indent"))
        .unwrap()
        .parse::<f64>()
        .unwrap()
        / 9525.0;
    assert!(indent > 0.0, "{parts:?}");
    let margin = override_style
        .and_then(|n| n.attribute("marL"))
        .or_else(|| inherited.attribute("marL"))
        .unwrap()
        .parse::<f64>()
        .unwrap()
        / 9525.0;
    let x = native
        .descendants()
        .find(|n| n.has_tag_name("off"))
        .or_else(|| {
            inherited_shape
                .descendants()
                .find(|n| n.has_tag_name("off"))
        })
        .unwrap()
        .attribute("x")
        .unwrap()
        .parse::<f64>()
        .unwrap()
        / 9525.0;
    let deck =
        measurement_fixtures::render_with_layout_sources(&markdown, &css, &[("main", &layout)]);
    let selector = if text_indent {
        ".slot-body p"
    } else {
        ".slot-title"
    };
    let geometry: serde_json::Value = with_plain_page(&chrome, &deck, |client, deadline| {
        client.evaluate_json(&format!(r#"(() => {{
        const selector = {};
        const rects = selector => {{
            const range = document.createRange();
            range.selectNodeContents(document.querySelector(selector));
            return [...range.getClientRects()].filter(r => r.width > 0 && r.height > 0).map(r => ({{x:r.x, y:r.y}}));
        }};
        const native = rects(selector), reference = rects('.reference .text');
        const column = document.querySelector(selector).closest('h1,p').getBoundingClientRect().left;
        const prefix = document.querySelector('.prefix');
        const advance = prefix ? prefix.getBoundingClientRect().width : native[0].x - column;
        return {{native, reference, advance}};
    }})()"#, serde_json::to_string(selector).unwrap()), deadline).unwrap()
    });
    let first = geometry["native"][0]["x"].as_f64().unwrap();
    let twin = geometry["reference"][0]["x"].as_f64().unwrap();
    let advance = geometry["advance"].as_f64().unwrap();
    let tolerance = if text_indent { 1.0 / 64.0 } else { 1.0 };
    assert!(
        (indent - advance).abs() <= tolerance,
        "indent={indent}, reference={geometry}"
    );
    assert!((first - twin).abs() <= tolerance, "{geometry}");
    assert!(
        (x + margin + indent - twin).abs() <= tolerance,
        "native package x={}, reference={geometry}",
        x + margin + indent
    );
    if wrapped {
        assert!(
            geometry["native"].as_array().unwrap().len() > 1,
            "{geometry}"
        );
        for source in ["native", "reference"] {
            for line in geometry[source].as_array().unwrap().iter().skip(1) {
                let later = line["x"].as_f64().unwrap();
                assert!(
                    (x + margin - later).abs() <= tolerance,
                    "later {source} lines must return to the column: {geometry}"
                );
            }
        }
    }
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_centered_single_line_with_generated_before_matches_browser_start() {
    assert_generated_before_title_or_cell(false);
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_table_cell_with_generated_before_matches_browser_start() {
    assert_generated_before_title_or_cell(true);
}

fn assert_generated_before_title_or_cell(table: bool) {
    let chrome =
        util::test_chrome_path().expect("Chrome is required for generated-content geometry");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    let layout = r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1>
        <div class="body"><slot name="body" accepts="blocks" arity="0..*"></slot></div></section>"#;
    let common_css = r#"
.peitho-slide { position:relative; display:block; box-sizing:border-box; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); padding:0; background:white; color:black; font:24px/36px monospace; }
h1, .body { position:absolute; left:100px; top:100px; width:600px; margin:0; padding:0; font:inherit; }
h1 { text-align:center; } .body { top:200px; }
table { width:600px; table-layout:fixed; border-collapse:collapse; border-spacing:0; }
th, td { padding:12px; border:0; text-align:left; font:inherit; }
"#;
    let css = format!(
        "{common_css}{}",
        if table {
            "td::before { content:\"// \"; color:teal; }"
        } else {
            ".slot-title::before { content:\"// \"; color:teal; }"
        }
    );
    let markdown = format!(
        "---\nlayouts: layouts\ncss: css\n---\n# Centered title\n{}",
        if table {
            "\n| Header |\n| --- |\n| Cell text |\n"
        } else {
            ""
        }
    );
    fs::write(dir.path().join("layouts/main.html"), layout).unwrap();
    fs::write(dir.path().join("css/theme.css"), &css).unwrap();
    fs::write(dir.path().join("deck.md"), &markdown).unwrap();
    let output = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .args(["export", "pptx", "deck.md"])
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&output.get_output().stderr);
    assert!(!stderr.contains("rasterized"), "{stderr}");
    let parts = package_xml(&fs::read(dir.path().join("deck.pptx")).unwrap());
    let slide = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let inherited =
        roxmltree::Document::parse(&parts["ppt/slideLayouts/slideLayout1.xml"]).unwrap();
    let deck =
        measurement_fixtures::render_with_layout_sources(&markdown, &css, &[("main", layout)]);
    let selector = if table { "td" } else { ".slot-title" };
    let geometry: serde_json::Value = with_plain_page(&chrome, &deck, |client, deadline| {
        client
            .evaluate_json(
                &format!(
                    r#"(() => {{
            const element = document.querySelector({});
            const range = document.createRange(); range.selectNodeContents(element);
            const rects = [...range.getClientRects()].filter(r => r.width > 0 && r.height > 0);
            const column = element.closest('h1,td').getBoundingClientRect();
            return {{left:rects[0].left, width:rects[0].width, lines:rects.length,
                center:column.left + column.width / 2}};
        }})()"#,
                    serde_json::to_string(selector).unwrap()
                ),
                deadline,
            )
            .unwrap()
    });
    assert_eq!(geometry["lines"], 1, "{geometry}");
    fn px(node: roxmltree::Node<'_, '_>, attr: &str) -> f64 {
        node.attribute(attr).unwrap_or("0").parse::<f64>().unwrap() / 9525.0
    }
    fn shape<'a>(doc: &'a roxmltree::Document<'a>) -> roxmltree::Node<'a, 'a> {
        doc.descendants()
            .find(|n| {
                n.has_tag_name("sp")
                    && n.descendants()
                        .any(|c| c.has_tag_name("cNvPr") && c.attribute("name") == Some("title"))
            })
            .unwrap()
    }
    let start = if table {
        let frame = slide
            .descendants()
            .find(|n| n.has_tag_name("graphicFrame"))
            .unwrap();
        let cell = frame
            .descendants()
            .find(|n| {
                n.has_tag_name("tc")
                    && n.descendants()
                        .any(|t| t.has_tag_name("t") && t.text() == Some("Cell text"))
            })
            .unwrap();
        let properties = cell.descendants().find(|n| n.has_tag_name("pPr")).unwrap();
        let cell_properties = cell.children().find(|n| n.has_tag_name("tcPr")).unwrap();
        let indent = px(properties, "indent");
        assert!(
            indent > 1.0,
            "cell prefix must produce an indent: {parts:?}"
        );
        let x = px(
            frame.descendants().find(|n| n.has_tag_name("off")).unwrap(),
            "x",
        );
        x + px(cell_properties, "marL") + px(properties, "marL") + indent
    } else {
        let native = shape(&slide);
        let base = shape(&inherited);
        assert!(native
            .descendants()
            .any(|n| n.has_tag_name("t") && n.text() == Some("Centered title")));
        let property = |attr| {
            native
                .descendants()
                .find(|n| n.has_tag_name("pPr"))
                .and_then(|n| n.attribute(attr))
                .or_else(|| {
                    base.descendants()
                        .find(|n| n.has_tag_name("lvl1pPr"))
                        .and_then(|n| n.attribute(attr))
                })
                .unwrap_or("0")
                .parse::<f64>()
                .unwrap()
                / 9525.0
        };
        let transform = |tag, attr| {
            px(
                native
                    .descendants()
                    .find(|n| n.has_tag_name(tag))
                    .or_else(|| base.descendants().find(|n| n.has_tag_name(tag)))
                    .unwrap(),
                attr,
            )
        };
        let x = transform("off", "x");
        let width = transform("ext", "cx");
        let left = property("marL");
        let right = property("marR");
        let center = x + left + (width - left - right) / 2.0;
        assert!(
            (center - geometry["center"].as_f64().unwrap()).abs() > 1.0,
            "generated prefix must shift the exported alignment anchor: {geometry}"
        );
        center - geometry["width"].as_f64().unwrap() / 2.0
    };
    assert!(
        (start - geometry["left"].as_f64().unwrap()).abs() <= 1.0,
        "exported text starts at {start}px, browser geometry: {geometry}"
    );
}

impl RasterPixels {
    fn on_white_at_pixel(&self, x: u32, y: u32) -> [u8; 3] {
        assert!(x < self.info.width && y < self.info.height);
        let channels = self.info.color_type.samples();
        let index = (y as usize * self.info.width as usize + x as usize) * channels;
        let pixel = &self.pixels[index..index + channels];
        let alpha = if channels == 4 {
            u32::from(pixel[3])
        } else {
            255
        };
        std::array::from_fn(|channel| {
            ((u32::from(pixel[channel]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        })
    }

    fn on_white_at_device_pixel(&self, x: i32, y: i32) -> [u8; 3] {
        // Trimming at scale 2 can yield half-CSS-pixel frames. DrawingML rounds
        // their extents to whole EMU, at most half an EMU on each axis.
        let rounding = 1.0 / 9525.0 + 1e-9;
        assert!((f64::from(self.info.width) - self.width * 2.0).abs() <= rounding);
        assert!((f64::from(self.info.height) - self.height * 2.0).abs() <= rounding);
        let x = x - (self.left * 2.0).round() as i32;
        let y = y - (self.top * 2.0).round() as i32;
        if x < 0 || y < 0 || x >= self.info.width as i32 || y >= self.info.height as i32 {
            return [255; 3];
        }
        self.on_white_at_pixel(x as u32, y as u32)
    }
}

fn pixel_diagnostics(
    test_name: &str,
    raster: &RasterPixels,
    plain: Option<&RasterPixels>,
    region: peitho_core::export::measured::measure::Rect,
    counts: &str,
) -> String {
    let (left, top, right, bottom) = (
        (region.x * 2.0).floor() as i32,
        (region.y * 2.0).floor() as i32,
        ((region.x + region.w) * 2.0).ceil() as i32,
        ((region.y + region.h) * 2.0).ceil() as i32,
    );
    let mut colored = [0usize; 2];
    let mut ink = [0usize; 2];
    let mut bounds = [None; 3];
    let mut dx = [0usize; 7];
    let mut dy = [0usize; 7];
    let include = |bounds: &mut Option<(i32, i32, i32, i32)>, x, y| {
        let b = bounds.get_or_insert((x, y, x + 1, y + 1));
        *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
    };
    // Match the comparisons' channel tolerance, including exact white backgrounds.
    let tolerance = if plain.is_some() { 4 } else { 0 };
    let differs = |a: [u8; 3], b: [u8; 3]| (0..3).any(|c| a[c].abs_diff(b[c]) > tolerance);
    for y in top..bottom {
        for x in left..right {
            let actual = raster.on_white_at_device_pixel(x, y);
            let expected = plain.map_or([255; 3], |p| p.on_white_at_device_pixel(x, y));
            for (index, pixel) in [actual, expected].iter().enumerate() {
                if pixel.iter().max().unwrap() - pixel.iter().min().unwrap() > 8 {
                    colored[index] += 1;
                }
                if pixel.iter().any(|c| *c < 200) {
                    ink[index] += 1;
                    include(&mut bounds[index], x, y);
                }
            }
            if differs(actual, expected) {
                include(&mut bounds[2], x, y);
            }
            // Positive offsets move the raster right/down in the fixed region.
            for (index, offset) in (-3..=3).enumerate() {
                dx[index] += usize::from(differs(
                    raster.on_white_at_device_pixel(x - offset, y),
                    expected,
                ));
                dy[index] += usize::from(differs(
                    raster.on_white_at_device_pixel(x, y - offset),
                    expected,
                ));
            }
        }
    }
    // Prefer the smallest movement when multiple offsets have the same count.
    let best = |histogram: [usize; 7]| {
        (-3_i32..=3)
            .zip(histogram)
            .min_by_key(|(offset, different)| (*different, offset.abs()))
            .unwrap()
    };
    let placement = (raster.left, raster.top, raster.width, raster.height);
    let reference = if plain.is_some() {
        "screenshot"
    } else {
        "white"
    };
    let diagnostics = format!(
        "region={region:?}, placement={placement:?}, scale=2; {counts}; \
         device_region=({left}, {top}, {right}, {bottom}), bbox=(left,top,right_exclusive,bottom_exclusive); \
         raster(colored={}, ink={}, ink_bbox={:?}), plain({reference}, colored={}, ink={}, ink_bbox={:?}); \
         different_bbox={:?}, different>{tolerance}; raster_shift(-3..=3): dx={dx:?}, best_dx(offset,different)={:?}, dy={dy:?}, best_dy(offset,different)={:?}",
        colored[0], ink[0], bounds[0], colored[1], ink[1], bounds[1], bounds[2], best(dx), best(dy),
    );
    let Some(dir) = std::env::var_os("PEITHO_TEST_ARTIFACT_DIR") else {
        return diagnostics;
    };
    let dir = std::path::Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    // Background checks use white as the reference; retain the paired captures.
    if let Some(plain) = plain {
        fs::write(dir.join(format!("{test_name}-raster.png")), &raster.png).unwrap();
        fs::write(dir.join(format!("{test_name}-plain.png")), &plain.png).unwrap();
    }
    // Preserve counts from each comparison, including individual marker rows.
    let mut report = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{test_name}.txt")))
        .unwrap();
    writeln!(report, "{diagnostics}").unwrap();
    diagnostics
}

fn assert_same_ink(
    test_name: &str,
    raster: &RasterPixels,
    plain: &RasterPixels,
    region: peitho_core::export::measured::measure::Rect,
) -> String {
    assert_same_ink_with_context(test_name, raster, plain, region, "")
}

fn assert_same_ink_with_context(
    test_name: &str,
    raster: &RasterPixels,
    plain: &RasterPixels,
    region: peitho_core::export::measured::measure::Rect,
    context: &str,
) -> String {
    let mut different = 0;
    let mut total = 0;
    let mut ink = 0;
    let mut max_difference = 0;
    for y in (region.y * 2.0).floor() as i32..((region.y + region.h) * 2.0).ceil() as i32 {
        for x in (region.x * 2.0).floor() as i32..((region.x + region.w) * 2.0).ceil() as i32 {
            let actual = raster.on_white_at_device_pixel(x, y);
            let expected = plain.on_white_at_device_pixel(x, y);
            let delta = (0..3)
                .map(|channel| actual[channel].abs_diff(expected[channel]))
                .max()
                .unwrap();
            if delta > 4 {
                different += 1;
            }
            if expected.iter().any(|channel| *channel < 200) {
                ink += 1;
            }
            max_difference = max_difference.max(delta);
            total += 1;
        }
    }
    let context = pixel_diagnostics(
        test_name,
        raster,
        Some(plain),
        region,
        &format!("different={different}, total={total}, max_difference={max_difference}, plain_ink={ink}; {context}"),
    );
    assert!(
        ink > 100,
        "plain screenshot must contain ink: ink={ink}, total={total}; {context}"
    );
    // Permit a few antialiasing rounding differences, never a shifted or
    // differently sized glyph. Include the area outside the PNG to detect crops.
    assert!(different * 1000 <= total && max_difference <= 24,
        "raster differs from plain 2x screenshot: {different}/{total} device pixels, maximum channel difference {max_difference}; {context}");
    context
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_wrapping_inline_slot_is_one_faithful_picture() {
    assert_inline_slot_picture(
        "export_pptx_wrapping_inline_slot_is_one_faithful_picture",
        "",
        false,
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_wrapping_inline_slot_keeps_per_line_background_boxes() {
    assert_inline_slot_picture(
        "export_pptx_wrapping_inline_slot_keeps_per_line_background_boxes",
        ".slot-title { background: #ff0; }",
        false,
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_wrapping_inline_slot_captures_ancestor_gradient_text_once() {
    assert_inline_slot_picture("export_pptx_wrapping_inline_slot_captures_ancestor_gradient_text_once", "h1 { background: linear-gradient(90deg, red, blue); background-clip: text; color: transparent; }", true);
}

fn assert_inline_slot_picture(test_name: &str, extra_css: &str, emphasis: bool) -> PlainScreenshot {
    assert_inline_slot_picture_with_static(test_name, extra_css, emphasis, false)
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_non_canvas_theme_keeps_located_size_error_and_help() {
    assert_theme_failure(
        ".peitho-slide { width:960px; height:540px; margin:40px auto; }",
        &[
            "slide 'sized' step 0",
            "background PNG clip differs from the logical canvas",
            "width: var(--peitho-canvas-width)",
            "height: var(--peitho-canvas-height)",
        ],
    );
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_zero_height_theme_keeps_main_frame_error() {
    // d76c2e8's slotFrame skips the content-sized absolute slot, then rejects
    // the zero-height slide before background canvas validation is reached.
    assert_theme_failure(
        ".peitho-slide { position:relative; width:var(--peitho-canvas-width); height:0; min-height:0; margin:0; padding:0; border:0; } .slot-body { position:absolute; left:80px; top:200px; }",
        &[
            "Chrome PPTX export failed",
            "export measurement page sized step 0 slot body: Slot has no frame ancestor inside its slide",
        ],
    );
}

fn assert_theme_failure(css: &str, expected_messages: &[&str]) {
    let chrome = util::test_chrome_path().expect("Chrome is required for theme size validation");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("layouts/main.html"),
        r#"<section><slot name="body" accepts="blocks" arity="1"></slot></section>"#,
    )
    .unwrap();
    fs::write(dir.path().join("css/theme.css"), css).unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n<!-- {\"key\":\"sized\"} -->\nBody.\n",
    )
    .unwrap();
    let output = dir.path().join("sized.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    util::remove_retained_workspace(&stderr);
    assert!(
        !result.get_output().status.success(),
        "theme export unexpectedly succeeded\nstderr:\n{stderr}"
    );
    for &expected in expected_messages {
        assert!(stderr.contains(expected), "missing {expected:?}: {stderr}");
    }
    assert!(
        !output.exists(),
        "a failed theme measurement must not emit a PPTX"
    );
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_page_numbers_preserve_chrome_wrapping() {
    let chrome = util::test_chrome_path().expect("Chrome is required for page-number wrapping");
    let source = (1..=12)
        .map(|index| format!("# Slide {index}\n\nBody.\n"))
        .collect::<Vec<_>>()
        .join("\n---\n\n");
    let source = with_frontmatter_setting(&source, "page_numbers", "current_of_total");
    // Two list reveals add two pages to the 12-slide deck.
    let steps_source = with_frontmatter_setting(
        &source.replacen(
            "Body.",
            "Body.\n\n::: {reveal}\n\n- First item\n- Second item\n\n:::\n",
            1,
        ),
        "public_reveal",
        "steps",
    );
    for (extra_css, expected, source, expected_slides) in [
        ("", "none", &source, 12),
        (
            ".peitho-slide[data-peitho-page-number]::after { box-sizing: border-box; padding: 0 12px; }",
            "none",
            &source,
            12,
        ),
        (
            ".peitho-slide[data-peitho-page-number]::after { box-sizing: border-box; padding: 0 12px; width: 44px; }",
            "square",
            &source,
            12,
        ),
        (
            ".peitho-slide[data-peitho-page-number]::after { width: 20px; }",
            "square",
            &source,
            12,
        ),
        (
            ".peitho-slide[data-peitho-page-number]::after { width: 20px !important; }",
            "square",
            &source,
            12,
        ),
        (
            ".peitho-slide[data-peitho-page-number]::after { width: 96px; text-align: right; white-space: nowrap; }",
            "none",
            &source,
            12,
        ),
        (
            ".peitho-slide[data-peitho-page-number]::after { width: 20px; white-space: nowrap; }",
            "none",
            &source,
            12,
        ),
        (
            r#".peitho-slide[data-peitho-page-number]::after { width: 60px; white-space: pre-wrap; content: attr(data-peitho-page-number) "     /     " attr(data-peitho-page-total); }
.peitho-slide[data-peitho-page-total]::after { content: attr(data-peitho-page-number) "     /     " attr(data-peitho-page-total); }"#,
            "square",
            &source,
            12,
        ),
        ("", "none", &steps_source, 14),
    ] {
        let dir = tempdir().unwrap();
        let source = if extra_css.is_empty() {
            source.clone()
        } else {
            fs::write(
                dir.path().join("theme.css"),
                format!("{}\n{extra_css}", include_str!("../../../themes/base.css")),
            )
            .unwrap();
            with_frontmatter_setting(source, "css", "theme.css")
        };
        fs::write(dir.path().join("deck.md"), source).unwrap();
        let result = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .timeout(Duration::from_secs(120))
            .args(["export", "pptx"])
            .output()
            .unwrap();
        util::remove_retained_workspace_if_failed(&result);
        result.assert().success();
        let parts = package_xml(&fs::read(dir.path().join("deck.pptx")).unwrap());
        assert_eq!(slides(&parts).count(), expected_slides);
        let layouts: Vec<_> = parts
            .iter()
            .filter(|(path, _)| path.starts_with("ppt/slideLayouts/") && path.ends_with(".xml"))
            .map(|(_, xml)| xml.as_str())
            .collect();
        assert_eq!(layouts.len(), 1);
        for xml in slides(&parts).chain(layouts) {
            let document = roxmltree::Document::parse(xml).unwrap();
            let numbers: Vec<_> = document
                .descendants()
                .filter(|node| {
                    node.has_tag_name("sp")
                        && node.descendants().any(|child| {
                            child.has_tag_name("ph") && child.attribute("type") == Some("sldNum")
                        })
                })
                .collect();
            assert_eq!(numbers.len(), 1, "{xml}");
            let body = numbers[0]
                .descendants()
                .find(|node| node.has_tag_name("bodyPr"))
                .unwrap();
            assert_eq!(body.attribute("wrap"), Some(expected), "{extra_css}: {xml}");
        }
    }
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_default_theme_uses_jetbrains_mono_for_block_and_inline_code_in_japanese_deck() {
    let chrome = util::test_chrome_path().expect("Chrome is required for default theme code fonts");
    let dir = tempdir().unwrap();
    let input = dir.path().join("deck.md");
    fs::write(
        &input,
        "---\nlang: ja\n---\n# Code fonts\n\nThis paragraph contains `inline_code_marker` alongside ordinary body text.\n\n```\nfenced_code_marker\n```\n",
    )
    .unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx"])
        .arg(&input)
        .assert()
        .success();

    let parts = package_xml(&fs::read(input.with_extension("pptx")).unwrap());
    assert_eq!(slides(&parts).count(), 1);
    let xml = &parts["ppt/slides/slide1.xml"];
    let doc = roxmltree::Document::parse(xml).unwrap();
    let layout = roxmltree::Document::parse(&parts["ppt/slideLayouts/slideLayout1.xml"]).unwrap();
    let drawingml = "http://schemas.openxmlformats.org/drawingml/2006/main";
    for expected in ["fenced_code_marker", "inline_code_marker"] {
        let runs: Vec<_> = doc
            .descendants()
            .filter(|node| node.has_tag_name((drawingml, "r")))
            .filter(|run| {
                run.children().any(|node| {
                    node.has_tag_name((drawingml, "t")) && node.text() == Some(expected)
                })
            })
            .collect();
        assert!(!runs.is_empty(), "missing editable code {expected}: {xml}");
        for run in runs {
            let latin = run
                .descendants()
                .find(|node| node.has_tag_name((drawingml, "latin")))
                .or_else(|| {
                    // A code slot can inherit its typeface from the layout placeholder.
                    let shape = run.ancestors().find(|node| node.has_tag_name("sp"))?;
                    let placeholder = shape.descendants().find(|node| node.has_tag_name("ph"))?;
                    let index = placeholder.attribute("idx")?;
                    let layout_placeholder = layout.descendants().find(|node| {
                        node.has_tag_name("ph") && node.attribute("idx") == Some(index)
                    })?;
                    let layout_shape = layout_placeholder
                        .ancestors()
                        .find(|node| node.has_tag_name("sp"))?;
                    layout_shape
                        .descendants()
                        .find(|node| node.has_tag_name((drawingml, "lvl1pPr")))?
                        .descendants()
                        .find(|node| node.has_tag_name((drawingml, "latin")))
                })
                .expect("code runs must resolve to a Latin typeface in the run or layout");
            assert_eq!(
                latin.attribute("typeface"),
                Some("JetBrains Mono"),
                "{expected}: {xml}"
            );
        }
    }
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_example_themes_use_only_theme_latin_typefaces() {
    let chrome = util::test_chrome_path().expect("Chrome is required for example theme code fonts");
    let dir = tempdir().unwrap();
    let examples: [(&str, &[&str]); 6] = [
        ("code-images", &["Inter", "JetBrains Mono"]),
        ("code-walkthrough", &["JetBrains Mono"]),
        ("custom-fonts", &["JetBrains Mono", "Playfair Display"]),
        ("layout-pin", &["Inter", "JetBrains Mono"]),
        ("live-showcase", &["Inter", "JetBrains Mono"]),
        ("footnotes", &["Inter", "JetBrains Mono"]),
    ];
    let drawingml = "http://schemas.openxmlformats.org/drawingml/2006/main";
    for (example, theme_fonts) in examples {
        let example_dir = util::workspace_root().join("examples").join(example);
        let input = if example == "code-images" {
            // Preserve the CSS override's key while testing the theme without Graphviz.
            let deck = dir.path().join("code-images.md");
            fs::write(
                &deck,
                format!(
                    r#"---
layouts: {}
css: {}
---
<!-- {{"key":"config-source","layout":"source"}} -->
# Theme code fonts

Inline `code` uses the theme font.

```rust
fn main() {{}}
```
"#,
                    example_dir.join("layouts").display(),
                    example_dir.join("css").display(),
                ),
            )
            .unwrap();
            deck
        } else {
            example_dir.join("deck.md")
        };
        let output = dir.path().join(format!("{example}.pptx"));
        Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .args(["export", "pptx"])
            .arg(input)
            .arg("-o")
            .arg(&output)
            .assert()
            .success();

        let parts = package_xml(&fs::read(output).unwrap());
        assert!(slides(&parts).next().is_some(), "{example}: no slides");
        let mut latin_count = 0;
        for (path, xml) in &parts {
            let doc = roxmltree::Document::parse(xml)
                .unwrap_or_else(|error| panic!("{example}: invalid XML in {path}: {error}"));
            for latin in doc
                .descendants()
                .filter(|node| node.has_tag_name((drawingml, "latin")))
            {
                let typeface = latin
                    .attribute("typeface")
                    .unwrap_or_else(|| panic!("{example}: missing Latin typeface in {path}"));
                assert!(
                    theme_fonts.contains(&typeface),
                    "{example}: unexpected Latin typeface {typeface:?} in {path}; expected one of {theme_fonts:?}"
                );
                latin_count += 1;
            }
        }
        assert!(latin_count > 0, "{example}: no Latin typefaces in package");
    }
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_default_theme_overflow_keeps_last_paragraph_editable_without_hidden_note() {
    let chrome = util::test_chrome_path().expect("Chrome is required for default theme overflow");
    let dir = tempdir().unwrap();
    let mut markdown = String::from("<!-- {\"key\":\"overflow\"} -->\n# Overflow\n\n");
    for index in 0..40 {
        markdown.push_str(&format!("Overflow paragraph {index}.\n\n"));
    }
    let last = "Last overflowing paragraph remains editable.";
    markdown.push_str(last);
    markdown.push('\n');
    fs::write(dir.path().join("deck.md"), markdown).unwrap();
    let output = dir.path().join("overflow.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let parts = package_xml(&fs::read(output).unwrap());
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    assert!(doc.descendants().any(|node| node.has_tag_name("sp")
        && node
            .descendants()
            .any(|child| child.has_tag_name("t") && child.text() == Some(last))));
    let messages = format!(
        "{}{}",
        String::from_utf8_lossy(&result.get_output().stdout),
        String::from_utf8_lossy(&result.get_output().stderr),
    );
    assert!(
        !messages.contains("hidden by the layout's CSS"),
        "{messages}"
    );
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_absolute_text_escapes_static_overflow_stage_and_stays_editable() {
    assert_editable_text_under_wrapper(
        ".stage { overflow:hidden; border-radius:24px; } .slot-body { position:absolute; top:200px; left:80px; width:1120px; }",
    );
}

#[test]
#[ignore = "requires real Chrome"]
fn export_pptx_display_contents_overflow_wrapper_keeps_editable_text() {
    assert_editable_text_under_wrapper(
        ".stage { display:contents; overflow:hidden; } .slot-body { position:relative; top:200px; left:80px; width:1120px; }",
    );
}

fn assert_editable_text_under_wrapper(wrapper_css: &str) {
    let chrome = util::test_chrome_path().expect("Chrome is required for clip ancestry validation");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("layouts/main.html"),
        r#"<section><div class="stage"><slot name="body" accepts="blocks" arity="1..*"></slot></div></section>"#,
    )
    .unwrap();
    fs::write(
        dir.path().join("css/theme.css"),
        format!(".peitho-slide {{ position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); margin:0; padding:0; color:black; font:20px/30px sans-serif; }} p {{ margin:0; }} {wrapper_css}"),
    )
    .unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n<!-- {\"key\":\"visible\"} -->\nVisible editable text.\n",
    )
    .unwrap();
    let output = dir.path().join("visible.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let parts = package_xml(&fs::read(output).unwrap());
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    assert!(doc.descendants().any(|node| node.has_tag_name("sp")
        && node.descendants().any(
            |child| child.has_tag_name("t") && child.text() == Some("Visible editable text.")
        )));
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    assert!(!stderr.contains("hidden by the layout's CSS"), "{stderr}");
    assert!(!stderr.contains("was exported as an image"), "{stderr}");
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_css_clipped_native_image_keeps_main_terminal_note() {
    let chrome = util::test_chrome_path().expect("Chrome is required for the legacy image note");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("layouts/main.html"),
        r#"<section><slot name="image" accepts="image" arity="1"></slot></section>"#,
    )
    .unwrap();
    fs::write(dir.path().join("css/theme.css"),
        ".peitho-slide { width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); } img { width:200px; height:100px; clip-path:inset(10px); }").unwrap();
    fs::write(
        dir.path().join("picture.png"),
        measurement_fixtures::capture_png(20, 20, false).bytes(),
    )
    .unwrap();
    fs::write(dir.path().join("deck.md"),
        "---\nlayouts: layouts\ncss: css\n---\n::: {slot=image}\n\n![Clipped image](picture.png)\n\n:::\n").unwrap();
    let output = dir.path().join("clipped.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    let notes: Vec<_> = stderr
        .lines()
        .filter(|line| {
            line.starts_with("note:")
                && line.contains("fragment 'image:0'")
                && line.contains("content is rasterized as a picture")
        })
        .collect();
    assert_eq!(notes.len(), 1, "{stderr}");
    assert!(
        !stderr.contains("content was exported as an image because"),
        "{stderr}"
    );
    let bytes = fs::read(output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|node| node.has_tag_name("pic"))
            .count(),
        1
    );
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_slot_raster_discards_ancestor_text_decorators() {
    assert_inline_slot_picture_with_static(
        "export_pptx_slot_raster_discards_ancestor_text_decorators",
        "h1 { text-decoration: underline; }",
        false,
        true,
    );
}

fn assert_inline_slot_picture_with_static(
    test_name: &str,
    extra_css: &str,
    emphasis: bool,
    static_text: bool,
) -> PlainScreenshot {
    let chrome = util::test_chrome_path().expect("Chrome is required for inline slot pixels");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    let layout = format!(
        r#"<section><h1>{}<slot name="title" accepts="inline" arity="0..*"></slot></h1></section>"#,
        if static_text { "Static " } else { "" }
    );
    let css = r#"
.peitho-slide { position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); display:block; padding:0; background:white; color:black; font:20px/40px monospace; }
h1 { position:absolute; left:100px; top:100px; width:300px; margin:0; font:20px/40px monospace; }
"#;
    let css = format!("{css}\n{extra_css}");
    fs::write(dir.path().join("layouts/main.html"), &layout).unwrap();
    fs::write(dir.path().join("css/theme.css"), &css).unwrap();
    let second = "A long second heading that wraps across several lines";
    let first = if emphasis { "First *em*" } else { "First" };
    let markdown = format!("---\nlayouts: layouts\ncss: css\n---\n::: {{slot=title}}\n\n# {first}\n\n## {second}\n\n:::\n");
    fs::write(dir.path().join("deck.md"), &markdown).unwrap();
    let output = dir.path().join("inline.pptx");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let bytes = fs::read(output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    assert!(!doc.descendants().any(|node| node.has_tag_name("t")));
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|node| node.has_tag_name("pic"))
        .collect();
    assert_eq!(pictures.len(), 1);
    assert!(
        !doc.descendants().any(|node| node.has_tag_name("sp")),
        "slot paint must not emit extra rectangle shapes"
    );
    let first_plain = if emphasis { "First em" } else { "First" };
    let alt = format!("{first_plain}\n{second}");
    assert!(pictures[0]
        .descendants()
        .any(|node| node.has_tag_name("cNvPr") && node.attribute("descr") == Some(alt.as_str())));
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    let notes: Vec<_> = stderr
        .lines()
        .filter(|line| {
            line.starts_with("note:") && line.contains("whole slot was exported as one image")
        })
        .collect();
    assert_eq!(notes.len(), 1, "{stderr}");
    assert!(
        notes[0].contains("title:1")
            && notes[0].contains("mid-line")
            && notes[0].contains("whole slot was exported as one image"),
        "{stderr}"
    );
    let raster = raster_pixels(&bytes, &parts, pictures[0], 1);
    let deck =
        measurement_fixtures::render_with_layout_sources(&markdown, &css, &[("main", &layout)]);
    let plain = plain_screenshot(&chrome, &deck, "[data-peitho-slot=title]");
    // Wrapped lines below the static prefix contain only slot content. Compare
    // their underline/glyph pixels and ensure the background does not duplicate
    // them; the prefix's underline must remain layout-owned on the first line.
    let region = if static_text {
        peitho_core::export::measured::measure::Rect {
            y: plain.region.y + 40.0,
            h: plain.region.h - 40.0,
            ..plain.region
        }
    } else {
        plain.region
    };
    assert_same_ink(test_name, &raster, &plain.pixels, region);
    assert_blank_package_backgrounds(test_name, &bytes, region);
    plain
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_raster_list_item_keeps_outside_marker_ink() {
    let test_name = "export_pptx_raster_list_item_keeps_outside_marker_ink";
    let chrome = util::test_chrome_path().expect("Chrome is required for raster marker pixels");
    let dir = tempdir().unwrap();
    let output = dir.path().join("list.pptx");
    let fixture =
        util::workspace_root().join("crates/peitho/tests/fixtures/export-fragment-fallback");
    Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", &chrome)
        .args(["export", "pptx"])
        .arg(fixture.join("list.md"))
        .arg("-o")
        .arg(&output)
        .assert()
        .success();
    let bytes = fs::read(output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    assert!(!doc
        .descendants()
        .filter(|node| node.has_tag_name("t"))
        .any(|node| matches!(node.text(), Some("One" | "Two"))));
    let pictures: Vec<_> = doc
        .descendants()
        .filter(|node| node.has_tag_name("pic"))
        .collect();
    assert_eq!(pictures.len(), 1);
    let raster = raster_pixels(&bytes, &parts, pictures[0], 1);
    let markdown = fs::read_to_string(fixture.join("list.md")).unwrap();
    let layout = fs::read_to_string(fixture.join("layouts/list.html")).unwrap();
    let deck = measurement_fixtures::render_with_layout_sources(
        &markdown,
        include_str!("../../../themes/base.css"),
        &[("list", &layout)],
    );
    let plain = plain_screenshot(&chrome, &deck, ".items");
    let region = peitho_core::export::measured::measure::Rect {
        x: plain.region.x - 40.0,
        w: plain.region.w + 40.0,
        ..plain.region
    };
    let context = assert_same_ink(test_name, &raster, &plain.pixels, region);
    assert!(
        raster.width <= plain.region.w + 40.0 + 2.0 && raster.height <= plain.region.h + 2.0,
        "raster {}x{} exceeds list region {:?} plus marker column; {context}",
        raster.width,
        raster.height,
        plain.region
    );
    // Device pixels at scale 2, strictly left of the rendered list's box.
    let marker_right = (plain.region.x * 2.0) as i32;
    let list_top = (plain.region.y * 2.0) as i32;
    for row in 0..2 {
        let top = list_top + row * 80 + 20;
        let bottom = list_top + (row + 1) * 80;
        let marker_ink = |pixels: &RasterPixels| {
            (top..bottom)
                .flat_map(|y| (marker_right - 40..marker_right).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    pixels
                        .on_white_at_device_pixel(x, y)
                        .iter()
                        .all(|channel| *channel < 100)
                })
                .count()
        };
        let plain_ink = marker_ink(&plain.pixels);
        let raster_ink = marker_ink(&raster);
        let context = pixel_diagnostics(
            test_name,
            &raster,
            Some(&plain.pixels),
            peitho_core::export::measured::measure::Rect {
                x: f64::from(marker_right - 40) / 2.0,
                y: f64::from(top) / 2.0,
                w: 20.0,
                h: f64::from(bottom - top) / 2.0,
            },
            &format!("marker_row={row}, window={:?}, threshold=100, plain_ink={plain_ink}, raster_ink={raster_ink}", (marker_right - 40, top, marker_right, bottom)),
        );
        assert!(
            plain_ink > 5,
            "plain screenshot has no outside marker ink at device y={top}..{bottom}: {plain_ink}; {context}"
        );
        assert_eq!(
            raster_ink, plain_ink,
            "outside marker ink differs from the plain screenshot at device y={top}..{bottom}; {context}"
        );
    }
}

// The test decks have a white layout background. Any title pixels left in a
// full-page PNG would double the slot glyphs when the picture is composited.
fn assert_blank_package_backgrounds(
    test_name: &str,
    bytes: &[u8],
    region: peitho_core::export::measured::measure::Rect,
) {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut backgrounds = 0;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        if !entry.name().starts_with("ppt/media/") || !entry.name().ends_with(".png") {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let pixels = decode_pixels(&bytes, 0.0, 0.0, 1280.0, 720.0);
        if (pixels.info.width, pixels.info.height) != (2560, 1440) {
            continue;
        }
        backgrounds += 1;
        let context = pixel_diagnostics(
            test_name,
            &pixels,
            None,
            region,
            &format!("background={}, expected=white", entry.name()),
        );
        for y in (region.y * 2.0).floor() as i32..((region.y + region.h) * 2.0).ceil() as i32 {
            for x in (region.x * 2.0).floor() as i32..((region.x + region.w) * 2.0).ceil() as i32 {
                assert_eq!(
                    pixels.on_white_at_device_pixel(x, y),
                    [255; 3],
                    "slot ink remained in background at {x},{y}; {context}"
                );
            }
        }
    }
    assert!(backgrounds > 0);
}

#[test]
#[ignore = "requires real Chrome and xmllint"]
fn export_pptx_decimal_leading_zero_markers_are_complete_and_tightly_trimmed() {
    let test_name = "export_pptx_decimal_leading_zero_markers_are_complete_and_tightly_trimmed";
    let chrome = util::test_chrome_path().expect("Chrome is required for marker trimming");
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    let layout = r#"<section><div class="items"><slot name="items" accepts="list" arity="1"></slot></div>
<script>{
 const root = document.currentScript.closest('section');
 const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
 svg.setAttribute('width', '20'); svg.setAttribute('height', '10');
 svg.innerHTML = '<path d="M0 5 L20 5" stroke="red" stroke-width="4"/>';
 root.querySelector('li').append(svg);
}</script></section>"#;
    let css = ".peitho-slide { position:relative; width:var(--peitho-canvas-width); height:var(--peitho-canvas-height); background:white; color:black; font:20px/40px monospace; } .items { position:absolute; left:120px; top:80px; width:300px; } .items ol { margin:0; padding-left:0; list-style: decimal-leading-zero outside; }";
    fs::write(dir.path().join("layouts/main.html"), layout).unwrap();
    fs::write(dir.path().join("css/theme.css"), css).unwrap();
    let items = (1..=12)
        .map(|i| format!("{i}. Item {i}\n"))
        .collect::<String>();
    let markdown =
        format!("---\nlayouts: layouts\ncss: css\n---\n::: {{slot=items}}\n\n{items}\n:::\n");
    fs::write(dir.path().join("deck.md"), &markdown).unwrap();
    let output = dir.path().join("markers.pptx");
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .args(["export", "pptx", "deck.md", "-o"])
        .arg(&output)
        .assert()
        .success();
    let bytes = fs::read(&output).unwrap();
    pptx_package_support::assert_package_valid_with(&bytes, &pptx_package_support::schema_root())
        .unwrap();
    let parts = package_xml(&bytes);
    let doc = roxmltree::Document::parse(&parts["ppt/slides/slide1.xml"]).unwrap();
    let pictures = doc
        .descendants()
        .filter(|n| n.has_tag_name("pic"))
        .collect::<Vec<_>>();
    let deck =
        measurement_fixtures::render_with_layout_sources(&markdown, css, &[("main", layout)]);
    let plain = plain_screenshot(&chrome, &deck, ".items");
    let region = peitho_core::export::measured::measure::Rect {
        x: plain.region.x - 80.0,
        w: plain.region.w + 80.0,
        ..plain.region
    };
    // Keep the original hand-computed tenth-marker window and threshold. If
    // Chrome itself paints no ink here, report that explicitly instead of
    // blaming the crop. A single run shows both captures' counts and placement.
    let window = (
        (plain.region.x * 2.0) as i32 - 100,
        (plain.region.y * 2.0) as i32 + 9 * 80,
        (plain.region.x * 2.0) as i32,
        (plain.region.y * 2.0) as i32 + 10 * 80,
    );
    let ink_in_window = |pixels: &RasterPixels| {
        (window.1..window.3)
            .flat_map(|y| (window.0..window.2).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                pixels
                    .on_white_at_device_pixel(x, y)
                    .iter()
                    .any(|c| *c < 100)
            })
            .count()
    };
    let plain_ink = ink_in_window(&plain.pixels);
    assert_eq!(pictures.len(), 1,
        "region={region:?}, source_region={:?}, window={window:?}, threshold=100, scale=2, plain_ink={plain_ink}, raster_ink=unavailable, placement=unavailable: expected one picture", plain.region);
    let raster = raster_pixels(&bytes, &parts, pictures[0], 1);
    let raster_ink = ink_in_window(&raster);
    let placement = (raster.left, raster.top, raster.width, raster.height);
    let context = format!("region={region:?}, source_region={:?}, window={window:?}, threshold=100, scale=2, plain_ink={plain_ink}, raster_ink={raster_ink}, placement={placement:?}, png={}x{}", plain.region, raster.info.width, raster.info.height);
    let marker_context = pixel_diagnostics(
        test_name,
        &raster,
        Some(&plain.pixels),
        peitho_core::export::measured::measure::Rect {
            x: f64::from(window.0) / 2.0,
            y: f64::from(window.1) / 2.0,
            w: f64::from(window.2 - window.0) / 2.0,
            h: f64::from(window.3 - window.1) / 2.0,
        },
        &context,
    );
    assert!(
        plain_ink > 0,
        "plain screenshot has no 10. marker ink in the assertion window; {marker_context}"
    );
    assert_eq!(
        raster_ink, plain_ink,
        "10. marker ink differs from the plain screenshot; {marker_context}"
    );
    let context = assert_same_ink_with_context(test_name, &raster, &plain.pixels, region, &context);
    let channels = raster.info.color_type.samples();
    assert_eq!(channels, 4, "expected RGBA capture; {context}");
    let (mut left, mut top, mut right, mut bottom) = (raster.info.width, raster.info.height, 0, 0);
    for (index, pixel) in raster.pixels.chunks_exact(channels).enumerate() {
        if pixel[3] == 0 {
            continue;
        }
        let x = index as u32 % raster.info.width;
        let y = index as u32 / raster.info.width;
        left = left.min(x);
        top = top.min(y);
        right = right.max(x + 1);
        bottom = bottom.max(y + 1);
    }
    let bounds = (left, top, right, bottom);
    let horizontal_slack = raster.width - f64::from(right - left) / 2.0;
    let vertical_slack = raster.height - f64::from(bottom - top) / 2.0;
    assert!(
        horizontal_slack <= 2.0,
        "horizontal slack={horizontal_slack}, bounds={bounds:?}; {context}"
    );
    assert!(
        vertical_slack <= 2.0,
        "vertical slack={vertical_slack}, bounds={bounds:?}; {context}"
    );
    assert_eq!(
        (left, top, right, bottom),
        (0, 0, raster.info.width, raster.info.height),
        "alpha bounds={bounds:?} must reach every PNG edge; {context}"
    );
}
