use std::{
    error::Error,
    io::{Cursor, Read},
};

use serde_json::json;
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, DateTime, ZipArchive};

#[path = "util/keyx_fixtures.rs"]
mod fixtures;
#[path = "util/keyx_package.rs"]
mod keyx_package;
#[path = "util/keyx_schema.rs"]
mod schema;
#[allow(clippy::result_large_err)]
#[path = "../../peitho-core/tests/support/export_measure.rs"]
mod source_support;

use keyx_package::KeyxPackage;

mod util;

#[test]
fn export_keyx_cli_contract() {
    use assert_cmd::Command;
    use predicates::prelude::*;

    Command::cargo_bin("peitho")
        .unwrap()
        .args(["export", "keyx", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with(
            "Export an editable Keynote presentation\n",
        ))
        .stdout(predicate::str::contains(
            "Usage: peitho export keyx [OPTIONS] [INPUT]",
        ))
        .stdout(predicate::str::contains("[default: deck.md]"))
        .stdout(predicate::str::contains("-o, --out <OUT>"))
        .stdout(predicate::str::contains("<INPUT stem>.keyx"));
    for flag in [
        "--scale",
        "--format",
        "--theme",
        "--title",
        "--og-slide",
        "--base-url",
    ] {
        Command::cargo_bin("peitho")
            .unwrap()
            .args(["export", "keyx", flag, "value"])
            .assert()
            .failure()
            .stderr(predicate::str::contains("unexpected argument"));
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("deck.md"),
        "---\nkeyx: true\n---\n# Source\n",
    )
    .unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", dir.path().join("missing-chrome"))
        .args(["export", "keyx"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("unknown field `keyx`"));
    assert!(!dir.path().join("deck.keyx").exists());

    #[cfg(unix)]
    {
        // A destination aliasing the input proves which path clap and the
        // driver select, without requiring Chrome in the portable contract.
        use std::{fs, os::unix::fs::symlink};
        for (input, args, output) in [
            ("deck.md", vec![], "deck.keyx"),
            (
                "nested/slides.md",
                vec!["nested/slides.md"],
                "nested/slides.keyx",
            ),
            (
                "slides.md",
                vec!["slides.md", "-o", "short.keyx"],
                "short.keyx",
            ),
            (
                "slides.md",
                vec!["slides.md", "--out", "long.keyx"],
                "long.keyx",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("nested")).unwrap();
            fs::write(dir.path().join(input), "# Source\n").unwrap();
            symlink(dir.path().join(input), dir.path().join(output)).unwrap();
            let fake = util::fake_chrome(dir.path());
            Command::cargo_bin("peitho")
                .unwrap()
                .current_dir(dir.path())
                .env("PEITHO_CHROME_PATH", fake)
                .args(["export", "keyx"])
                .args(args)
                .assert()
                .failure()
                .stderr(predicate::str::contains("overlaps build input"));
            assert!(!dir.path().join("chrome-started").exists());
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("explicit.md");
        fs::write(&input, "# Source\n").unwrap();
        symlink(&input, input.with_extension("keyx")).unwrap();
        Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", dir.path().join("missing-chrome"))
            .args(["export", "keyx"])
            .arg(&input)
            .assert()
            .failure()
            .stderr(predicate::str::contains("overlaps build input"));
    }

    // Pin the sibling command's parsing without invoking Chrome.
    Command::cargo_bin("peitho")
        .unwrap()
        .args(["export", "pptx", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("-o, --out <OUT>"))
        .stdout(predicate::str::contains("<INPUT stem>.pptx"));
}

#[test]
fn export_keyx_preserves_user_fields_slide_keys_and_paths() {
    use assert_cmd::Command;
    use std::fs;

    let dir = tempfile::Builder::new()
        .prefix("keyx-pptx-PowerPoint-")
        .tempdir()
        .unwrap();
    let input = dir.path().join("deck-pptx-PowerPoint.md");
    let output = dir.path().join("out-pptx-PowerPoint.keyx");
    let run = |input: &std::path::Path, output: &std::path::Path| {
        let result = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", dir.path().join("missing-chrome"))
            .env("NO_COLOR", "1")
            .args(["export", "keyx"])
            .arg(input)
            .arg("-o")
            .arg(output)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(result.stdout.is_empty());
        assert!(!output.exists() || output == input);
        String::from_utf8(result.stderr).unwrap()
    };

    fs::write(&input, "---\npptx: true\n---\n# Source\n").unwrap();
    let error = run(&input, &output);
    assert!(error.contains("unknown field `pptx`"), "{error}");
    assert!(
        error.starts_with(
            "error: deck-pptx-PowerPoint.md:2: invalid deck frontmatter: unknown field `pptx`,"
        ),
        "{error}"
    );

    fs::write(
        &input,
        "<!-- {\"key\":\"export-to-pptx\",\"layout\":\"missing-pptx-layout\"} -->\n# Source\n",
    )
    .unwrap();
    let error = run(&input, &output);
    assert_eq!(error, "error: slide 1 ('export-to-pptx'), line 1: unknown layout 'missing-pptx-layout'\n help: use one of: title-body-code\n");

    let missing = dir.path().join("missing-pptx-PowerPoint.md");
    let error = run(&missing, &output);
    assert!(
        error.starts_with(&format!("error: failed to read {}\n", missing.display())),
        "{error}"
    );

    fs::write(&input, "# Source\n").unwrap();
    let error = run(&input, &input);
    assert!(
        error.starts_with(&format!(
            "error: output file {} overlaps build input {}\n",
            input.display(),
            input.display()
        )),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&input).unwrap(), "# Source\n");
}

#[cfg(unix)]
#[test]
fn export_keyx_import_warnings_use_the_shared_seam_and_preserve_pptx_bytes() {
    use assert_cmd::Command;
    use std::fs;

    for (url, explanation) in [
        (
            "missing.css",
            "which is not a file in the output; browsers ignore it and",
        ),
        (
            "../outside.css",
            "which points outside the output; it loads only where that path is served, and",
        ),
    ] {
        for format in ["keyx", "pptx"] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
            fs::create_dir(dir.path().join("css")).unwrap();
            fs::write(
                dir.path().join("css/theme.css"),
                format!("@import url('{url}');\n"),
            )
            .unwrap();
            let chrome = util::fake_chrome(dir.path());
            let result = Command::cargo_bin("peitho")
                .unwrap()
                .current_dir(dir.path())
                .env("NO_COLOR", "1")
                .env("PEITHO_CHROME_PATH", chrome)
                .args(["export", format])
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&result.stderr);
            util::remove_retained_workspace_if_failed(&result);
            assert!(!result.status.success());
            let expected = format!(
                "warning: theme.css imports {url:?}, {explanation} the PowerPoint and Keynote exports skip it"
            );
            assert_eq!(
                stderr
                    .lines()
                    .filter(|line| line.starts_with("warning:"))
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(
                stderr
                    .matches("relative @import URLs resolve against the output root")
                    .count(),
                1
            );
        }
    }
}

#[path = "util/keyx_cli_fixtures.rs"]
mod cli_fixtures;

#[test]
fn keyx_checker_uses_layout_picture_slot_and_rejects_other_slot_tags() -> Result<(), Box<dyn Error>>
{
    use peitho_core::export::measured::{
        measure::validate_measurement, test_support::CapturePlanTestExt, ImageBytes,
    };
    use source_support as m;

    let dir = cli_fixtures::matrix_deck("examples/image-showcase/deck.md", "final");
    let image_slot = cli_fixtures::picture_slot(dir.path())?.unwrap();
    assert_eq!(image_slot, "hero");
    let html = std::fs::read_to_string(dir.path().join("layouts/visual.html"))?;
    let deck = m::render_with_layout_sources(
        "# picture-slot\n\n![PNG](native.png)\n",
        "",
        &[("visual", &html)],
    );
    let mut page = m::page("picture-slot", 0, vec![], vec![]);
    page["slots"] = json!([
        page["slots"][0],
        m::slot(
            &image_slot,
            vec![m::fragment(
                &format!("{image_slot}:0"),
                json!({"kind":"picture", "src":m::image_src("native.png"),
                    "crop":null, "cornerRadius":{"px":0}, "opacity":1.0}),
            )],
        ),
    ]);
    let measured = m::measurement(vec![page]);
    let plan = peitho_core::export::measured::test_support::capture_plan(
        validate_measurement(&deck, &measured)?,
        1.0,
    )?;
    let mut results = m::capture_results(&plan);
    for report in results.fonts.values_mut() {
        for font in &mut report.fonts {
            font.font.family = ("Helvetica").into();
            font.font.custom = false;
        }
    }
    for background in results.backgrounds.values_mut() {
        background.diagnostics.clear();
    }
    let captured = plan.complete(results)?;
    let images = ImageBytes::load(&captured, m::read_image_bytes)?;
    let bytes = peitho_core::keyx::build(&images)?.bytes;
    let schemas = schema::load_pinned()?;
    KeyxPackage::read(&bytes)?.validate_emitted_with_picture_slot(&schemas, Some(&image_slot))?;

    for paths in [
        vec!["/theme/slide_layouts/0"],
        vec!["/slides/0"],
        vec!["/theme/slide_layouts/0", "/slides/0"],
    ] {
        // Reject another real slot and the checker's former hard-coded tag,
        // even when the slide and its layout carry the same wrong tag.
        for wrong_slot in ["title", "image"] {
            let mut package = KeyxPackage::read(&bytes)?;
            for path in &paths {
                let object = package.main.pointer_mut(path).unwrap()["contents"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|object| object["object"].get("image").is_some())
                    .unwrap();
                object["placeholder_info"] = json!({"tagged":wrong_slot});
            }
            let error = package
                .validate_emitted_with_picture_slot(&schemas, Some(&image_slot))
                .expect_err("accepted another slot's picture tag")
                .to_string();
            assert!(
                error.contains("placeholder_info") && error.contains(&image_slot),
                "{paths:?}, {wrong_slot}: {error}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache; run serially"]
fn keyx_schema_export_fixture_matrix() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use std::{fs, path::Path, time::Duration};

    let chrome =
        util::test_chrome_path().expect("Chrome is required for the Keynote fixture matrix");
    let schemas = schema::load_pinned()?;
    let mut failures = Vec::new();
    for (row, &(name, source, final_slides, steps_slides)) in
        cli_fixtures::MATRIX_ROWS.iter().enumerate()
    {
        for (mode, expected_slides) in [("final", final_slides), ("steps", steps_slides)] {
            let context = if mode == "final" {
                name.to_owned()
            } else {
                format!("{name}-steps")
            };
            let dir = cli_fixtures::matrix_deck(source, mode);
            let image_slot = cli_fixtures::picture_slot(dir.path())?;
            let mut command = Command::cargo_bin("peitho")?;
            command
                .current_dir(dir.path())
                .env("PEITHO_CHROME_PATH", &chrome)
                .timeout(Duration::from_secs(120))
                .args(["export", "keyx"]);
            let output = match row % 4 {
                0 => "deck.keyx",
                1 => {
                    command.arg("deck.md");
                    "deck.keyx"
                }
                2 => {
                    command
                        .arg(dir.path().join("deck.md"))
                        .args(["-o", "matrix.keyx"]);
                    "matrix.keyx"
                }
                _ => {
                    command.args(["deck.md", "--out", "matrix.keyx"]);
                    "matrix.keyx"
                }
            };
            let result = command.output()?;
            let stdout = String::from_utf8_lossy(&result.stdout);
            let stderr = String::from_utf8_lossy(&result.stderr);
            if let Some(destination) = std::env::var_os("KEYX_ARTIFACT_DIR") {
                fs::create_dir_all(&destination)?;
                fs::write(
                    Path::new(&destination).join(format!("{context}.log")),
                    format!(
                        "status={}\nstdout:\n{stdout}\nstderr:\n{stderr}",
                        result.status
                    ),
                )?;
            }
            util::remove_retained_workspace_if_failed(&result);
            if !result.status.success() {
                eprintln!("Keynote matrix: {context}: FAILED: {stderr}");
                failures.push(format!("{context}: {stderr}"));
                continue;
            }
            let bytes = fs::read(dir.path().join(output))?;
            fixtures::retain(&format!("{context}.keyx"), &bytes)?;
            let checked = KeyxPackage::read(&bytes).and_then(|package| {
                package.validate_emitted_with_picture_slot(&schemas, image_slot.as_deref())?;
                assert_eq!(package.slide_count(), expected_slides, "{context}");
                assert_eq!(
                    stdout,
                    format!("exported {} slide(s) to {output}\n", package.slide_count()),
                    "{context}"
                );
                Ok(())
            });
            if let Err(error) = checked {
                eprintln!("Keynote matrix: {context}: FAILED validation: {error}");
                failures.push(format!("{context}: {error}"));
            } else {
                eprintln!("Keynote matrix: {context}: schema and references passed");
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_pins_infinite_css_animation_backgrounds() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    let chrome = util::test_chrome_path().expect("Chrome is required for CSS animation test");
    let dir = util::animated_background_deck();
    let css_path = dir.path().join("css/glow.css");
    let animated_css = std::fs::read_to_string(&css_path)?;
    assert_eq!(animated_css.matches(util::GLOW_ANIMATION).count(), 1);
    let unanimated_css = animated_css.replace(util::GLOW_ANIMATION, "");
    let delayed_css = format!("{animated_css}\n.peitho-slide {{ animation-delay: -6s; }}\n");
    let export_background =
        |variant: &'static str, css: &str, repeat: usize| -> Result<Vec<u8>, Box<dyn Error>> {
            std::fs::write(&css_path, css)?;
            let mut exports = Vec::new();
            for _ in 0..repeat {
                Command::cargo_bin("peitho")?
                    .current_dir(dir.path())
                    .env("PEITHO_CHROME_PATH", &chrome)
                    .env("NO_COLOR", "1")
                    .args(["export", "keyx"])
                    .assert()
                    .append_context("animation variant", variant)
                    .success()
                    .stdout("exported 2 slide(s) to deck.keyx\n");
                exports.push(std::fs::read(dir.path().join("deck.keyx"))?);
            }
            if repeat > 1 {
                assert!(
                    exports[0] == exports[1],
                    "{variant}: consecutive package bytes differ"
                );
            }
            let package = KeyxPackage::read(&exports[0])?;
            package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
            assert_eq!(package.slide_count(), 2, "{variant}: expected two slides");
            assert_eq!(
                package.layout_count(),
                1,
                "{variant}: expected one shared layout"
            );
            let background =
                &package.layout_named("title-body-code")?["background"]["standard"]["image"];
            let png = package.picture_bytes(background)?;
            assert!(
                !png.is_empty(),
                "{variant}: layout must have a background picture"
            );
            for slide in package.main["slides"].as_array().unwrap() {
                assert!(
                    slide.get("background").is_none(),
                    "{variant}: slide must not override its layout background"
                );
            }
            let archive = ZipArchive::new(Cursor::new(&exports[0]))?;
            assert_eq!(
                archive
                    .file_names()
                    .filter(|name| name.starts_with("Data/") && name.ends_with(".png"))
                    .count(),
                1,
                "{variant}: expected one shared background PNG"
            );
            Ok(png.to_vec())
        };
    let zero = export_background("zero delay", &animated_css, 2)?;
    let unanimated = export_background("animation removed", &unanimated_css, 1)?;
    assert!(
        zero == unanimated,
        "time-zero background differs from the unanimated style matching the from keyframe"
    );
    let delayed = export_background("delay -6s", &delayed_css, 2)?;
    assert!(
        delayed != zero,
        "delay -6s background equals zero-delay background; authored delay was not preserved"
    );
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_preserves_finite_entrance_animation_text() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use predicates::prelude::*;
    let chrome = util::test_chrome_path().expect("Chrome is required for entrance animation test");
    let dir = util::entrance_animation_deck();
    let mut diagnostics = Vec::new();
    for animated in [true, false] {
        if !animated {
            std::fs::remove_file(dir.path().join("css/fade.css"))?;
        }
        let output = Command::cargo_bin("peitho")?
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .env("NO_COLOR", "1")
            .args(["export", "keyx"])
            .assert()
            .success()
            .stdout("exported 1 slide(s) to deck.keyx\n")
            .stderr(predicate::str::contains("hidden by the layout's CSS").not())
            .get_output()
            .clone();
        diagnostics.push(output.stderr);
        let package = KeyxPackage::read(&std::fs::read(dir.path().join("deck.keyx"))?)?;
        package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
        assert_eq!(package.slide_count(), 1);
        assert_eq!(
            package.plain_text()?,
            ["Entrance animation", "Editable entrance body."]
        );
    }
    assert_eq!(diagnostics[0], diagnostics[1]);
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_hides_empty_clip_path_heading() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use predicates::prelude::*;
    let chrome = util::test_chrome_path().expect("Chrome is required for clip-path heading test");
    let dir = util::clip_path_heading_deck();
    Command::cargo_bin("peitho")?
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "keyx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.keyx\n")
        .stderr(predicate::str::contains(
            "note: slide 'hidden-section-title' step 0, slot 'title', fragment 'title:0' at source line 1: content is hidden by the layout's CSS and was not exported",
        ).count(1));
    let package = KeyxPackage::read(&std::fs::read(dir.path().join("deck.keyx"))?)?;
    package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
    assert_eq!(package.slide_count(), 1);
    assert_eq!(package.plain_text()?, ["Visible body."]);
    let layout = package.layout_named("title-body-code")?;
    for owner in [&package.main["slides"][0], layout] {
        assert!(owner["contents"].as_array().unwrap().iter().all(|item| {
            let info = &item["placeholder_info"];
            info["defined"]["kind"] != "title" && info["tagged"] != "title"
        }));
    }
    assert!(!package.main.to_string().contains("Hidden section title"));
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_hides_empty_legacy_clip_heading() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use predicates::prelude::*;
    let chrome = util::test_chrome_path().expect("Chrome is required for legacy clip heading test");
    let dir = util::legacy_clip_heading_deck();
    Command::cargo_bin("peitho")?
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "keyx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.keyx\n")
        .stderr(predicate::str::contains(
            "note: slide 'hidden-section-title' step 0, slot 'title', fragment 'title:0' at source line 1: content is hidden by the layout's CSS and was not exported",
        ).count(1));
    let package = KeyxPackage::read(&std::fs::read(dir.path().join("deck.keyx"))?)?;
    package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
    assert_eq!(package.slide_count(), 1);
    assert_eq!(package.plain_text()?, ["Visible body."]);
    let layout = package.layout_named("title-body-code")?;
    for owner in [&package.main["slides"][0], layout] {
        assert!(owner["contents"].as_array().unwrap().iter().all(|item| {
            let info = &item["placeholder_info"];
            info["defined"]["kind"] != "title" && info["tagged"] != "title"
        }));
    }
    assert!(!package.main.to_string().contains("Hidden section title"));
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_partially_clipped_paragraph() -> Result<(), Box<dyn Error>> {
    let dir = util::clipped_strong_paragraph_deck();
    assert_clipped_keyx_content(
        dir.path(),
        "partial-clip",
        "Partial clip",
        "Visible start clipped words visible end.",
        &["Visible start", "clipped words", "visible end."],
    )
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_legacy_clipped_paragraph() -> Result<(), Box<dyn Error>> {
    let dir = util::legacy_clipped_strong_paragraph_deck();
    assert_clipped_keyx_content(
        dir.path(),
        "legacy-partial-clip",
        "Legacy partial clip",
        "Visible start clipped words visible end.",
        &["Visible start", "clipped words", "visible end."],
    )
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_partially_clipped_list() -> Result<(), Box<dyn Error>> {
    let dir = util::partially_clipped_list_deck();
    assert_clipped_keyx_content(
        dir.path(),
        "partial-list-clip",
        "Partial list clip",
        "first item\nclipped item\nthird item",
        &["first item", "clipped item", "third item"],
    )
}

fn assert_clipped_keyx_content(
    dir: &std::path::Path,
    key: &str,
    title: &str,
    description: &str,
    forbidden_runs: &[&str],
) -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use predicates::prelude::*;
    let chrome = util::test_chrome_path().expect("Chrome is required for partial clip test");
    let output = Command::cargo_bin("peitho")?
        .current_dir(dir)
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "keyx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.keyx\n")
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
    let package = KeyxPackage::read(&std::fs::read(dir.join("deck.keyx"))?)?;
    package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
    assert_eq!(package.slide_count(), 1);
    assert_eq!(package.plain_text()?, [title]);
    // Inspect every text storage and run, including those owned by layouts.
    let mut pending = vec![&package.main];
    while let Some(value) = pending.pop() {
        if let Some(object) = value.as_object() {
            if let Some(text) = object.get("paragraphs").or_else(|| object.get("string")) {
                let text = text.to_string();
                assert!(
                    forbidden_runs.iter().all(|words| !text.contains(words)),
                    "native text in main.json: {text}"
                );
            }
            pending.extend(object.values());
        } else if let Some(array) = value.as_array() {
            pending.extend(array);
        }
    }
    let pictures: Vec<_> = package.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["object"].get("image"))
        .collect();
    assert_eq!(
        pictures.len(),
        1,
        "clipped fragment must export as one picture"
    );
    assert_eq!(pictures[0]["description"], description);
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_first_paragraph_above_box() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use predicates::prelude::*;
    use std::fs;
    let chrome = util::test_chrome_path().expect("Chrome is required for paragraph fallback test");
    for dir in util::first_paragraph_above_box_decks() {
        Command::cargo_bin("peitho")?
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .env("NO_COLOR", "1")
            .args(["export", "keyx"])
            .assert()
            .success()
            .stdout("exported 1 slide(s) to deck.keyx\n")
            .stderr(predicate::str::contains(
                "note: slide 'first-paragraph-above-box' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because its text starts above its own box",
            ).count(1));
        let package = KeyxPackage::read(&fs::read(dir.path().join("deck.keyx"))?)?;
        package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
        assert_eq!(package.slide_count(), 1);
        let pictures: Vec<_> = package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["object"].get("image"))
            .collect();
        assert_eq!(pictures.len(), 1);
        assert_eq!(
            pictures[0]["description"],
            "First paragraph.\nSecond paragraph."
        );
        assert_eq!(
            package.plain_text()?,
            ["First paragraph above box", "Editable body."]
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_mid_line_footnote_separator() -> Result<(), Box<dyn Error>> {
    assert_mid_line_retained_content(
        util::footnote_separator_deck(),
        "footnote-separators",
        "A claim with two sources.",
        &["Footnote separators", "Source A.", "Source B."],
    )
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_mid_line_link_icons() -> Result<(), Box<dyn Error>> {
    assert_mid_line_retained_content(
        util::link_icon_row_deck(),
        "link-icons",
        "First Second Third",
        &["Link icons"],
    )
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_keeps_empty_mid_line_code_pseudos_native() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use std::fs;
    let chrome = util::test_chrome_path().expect("Chrome is required for empty inline pseudos");
    for inline_block in [false, true] {
        let dir = util::empty_inline_code_pseudo_deck(inline_block);
        let result = Command::cargo_bin("peitho")?
            .current_dir(dir.path())
            .env("PEITHO_CHROME_PATH", &chrome)
            .env("NO_COLOR", "1")
            .args(["export", "keyx"])
            .output()?;
        util::remove_retained_workspace_if_failed(&result);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            result.status.success(),
            "inline-block={inline_block}: {stderr}"
        );
        assert!(!stderr.contains("exported as an image"), "{stderr}");
        let package = KeyxPackage::read(&fs::read(dir.path().join("deck.keyx"))?)?;
        package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
        assert!(package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["object"].get("image").is_none()));
        let text = package.plain_text()?;
        assert!(text.iter().any(|value| value == "Before code after."));
        assert!(text.iter().any(|value| value == "Empty inline pseudo"));
    }
    Ok(())
}

fn assert_mid_line_retained_content(
    dir: tempfile::TempDir,
    key: &str,
    description: &str,
    native_text: &[&str],
) -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use std::fs;
    let chrome = util::test_chrome_path().expect("Chrome is required for retained inline content");
    let result = Command::cargo_bin("peitho")?
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "keyx"])
        .output()?;
    util::remove_retained_workspace_if_failed(&result);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"exported 1 slide(s) to deck.keyx\n");
    let stderr = String::from_utf8(result.stderr)?;
    let note = format!("note: slide '{key}' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because in-flow content cannot share its native text geometry");
    assert_eq!(stderr.matches(&note).count(), 1, "{stderr}");
    assert_eq!(
        stderr.matches("content was exported as an image").count(),
        1,
        "{stderr}"
    );
    // Capture owns the comma and all three icons inside the paragraph picture.
    assert!(
        !stderr.contains("generated content remains in the background"),
        "{stderr}"
    );
    let package = KeyxPackage::read(&fs::read(dir.path().join("deck.keyx"))?)?;
    package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
    assert_eq!(package.slide_count(), 1);
    let pictures: Vec<_> = package.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["object"].get("image"))
        .collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0]["description"], description);
    let text = package.plain_text()?.join("\n");
    assert!(!text.contains(description), "{text}");
    for expected in native_text {
        assert!(
            text.contains(expected),
            "missing native {expected:?}: {text}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires real Chrome and the authenticated Apple schema cache"]
fn export_keyx_rasterizes_non_stacked_paragraphs() -> Result<(), Box<dyn Error>> {
    use assert_cmd::Command;
    use predicates::prelude::*;
    use std::fs;
    let chrome = util::test_chrome_path().expect("Chrome is required for paragraph fallback test");
    let dir = util::non_stacked_paragraph_deck();
    Command::cargo_bin("peitho")?
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", chrome)
        .env("NO_COLOR", "1")
        .args(["export", "keyx"])
        .assert()
        .success()
        .stdout("exported 1 slide(s) to deck.keyx\n")
        .stderr(predicate::str::contains(
            "note: slide 'two-column-list' step 0, slot 'body', fragment 'body:0' at source line 3: content was exported as an image because its paragraphs are not vertically stacked in source order",
        ).count(1));
    let package = KeyxPackage::read(&fs::read(dir.path().join("deck.keyx"))?)?;
    package.validate_emitted_with_picture_slot(&schema::load_pinned()?, None)?;
    assert_eq!(package.slide_count(), 1);
    let pictures: Vec<_> = package.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["object"].get("image"))
        .collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0]["description"], "one\ntwo\nthree\nfour");
    assert_eq!(package.plain_text()?, ["Two-column list"]);
    Ok(())
}

#[test]
fn keyx_totality_and_diagnostics() -> Result<(), Box<dyn Error>> {
    use peitho_core::export::measured::{
        capture::DiagnosticSeverity, measure::MeasurementLocation,
    };
    use peitho_core::keyx::{AutomaticNumberingLostReason, KeynoteDiagnosticKind, KeyxDiagnostic};
    let fixture = fixtures::totality_fixture()?;
    let output = peitho_core::keyx::build(&fixture.images)?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    fixtures::assert_retained_content_accounted_for(&package, &fixture, &output.diagnostics)?;
    // Each IR list keeps its own explicit ordinal after its depth clamps.
    let mut ordinals = vec![1; 9];
    ordinals.extend([7, 11, 8]);
    assert_eq!(package.numbered_ordinals("mixed")?, ordinals.repeat(2));
    assert_eq!(
        package.hyperlink_targets()?,
        ["https://example.test/", "https://example.test/"]
    );
    assert_eq!(package.hyperlink_text("Plain")?, None);
    assert_eq!(
        output.diagnostics,
        fixtures::expected_keynote_diagnostics(&fixture)
    );
    // Both step copies carry the table; its four padding facts occur once,
    // after shared planning/capture, derivation and list-emission facts.
    assert_eq!(
        output
            .diagnostics
            .iter()
            .filter(|fact| matches!(fact, KeyxDiagnostic::Keynote(_)))
            .count(),
        4
    );
    for fact in &output.diagnostics {
        assert_eq!(fact.severity(), DiagnosticSeverity::Note);
        if let KeyxDiagnostic::Keynote(fact) = fact {
            assert!(matches!(
                fact.location(),
                MeasurementLocation::Fragment { step: 0, .. }
            ));
            let rendered = peitho::labels::render_keyx_diagnostic(
                &KeyxDiagnostic::Keynote(fact.clone()),
                peitho::labels::LabelStyle::PLAIN,
            );
            assert!(
                rendered.contains(
                    "cell padding raised to Keynote's minimum: left +2.06252 pt, right +0.18748 pt"
                ),
                "{rendered}"
            );
        }
    }
    for diagnostic in &output.diagnostics {
        for style in [
            peitho::labels::LabelStyle::PLAIN,
            peitho::labels::LabelStyle::COLORED,
        ] {
            let rendered = peitho::labels::render_keyx_diagnostic(diagnostic, style);
            for forbidden in ["powerpoint", "pptx"] {
                assert!(
                    !rendered.to_ascii_lowercase().contains(forbidden),
                    "{rendered}"
                );
            }
        }
    }
    let repeated = peitho_core::keyx::build(&fixture.images)?;
    assert_eq!(output.bytes, repeated.bytes);
    assert_eq!(output.diagnostics, repeated.diagnostics);
    fixtures::retain("totality.keyx", &output.bytes)?;

    // With no reveal copies, the physical slide position can use Keynote's
    // automatic slide-number placeholder. Account for that object as well.
    let automatic = fixtures::automatic_totality_fixture()?;
    let automatic_output = peitho_core::keyx::build(&automatic.images)?;
    let automatic_package = KeyxPackage::read(&automatic_output.bytes)?;
    automatic_package.validate_emitted(&schema::load_pinned()?)?;
    fixtures::assert_retained_content_accounted_for(
        &automatic_package,
        &automatic,
        &automatic_output.diagnostics,
    )?;
    assert!(automatic_output.diagnostics.is_empty());

    let all_sides = fixtures::table_all_sides_padding_package()?;
    for style in [
        peitho::labels::LabelStyle::PLAIN,
        peitho::labels::LabelStyle::COLORED,
    ] {
        assert_eq!(peitho::labels::render_keyx_diagnostic(&KeyxDiagnostic::Keynote(all_sides.keynote_diagnostics[0].clone()),style),format!("{}slide 'tables' step 0, slot 'body', fragment 'body:0' at source line 2: row 1 column 1: cell padding raised to Keynote's minimum: left +3 pt, top +1 pt, right +3 pt, bottom +1 pt",style.note()));
    }

    for (form, reason, wording) in [
        (
            fixtures::NumberForm::Decorated,
            AutomaticNumberingLostReason::Prefix,
            "the measured number has a prefix",
        ),
        (
            fixtures::NumberForm::PrefixLineBreak,
            AutomaticNumberingLostReason::LineBreakInNumberText,
            "the measured number text contains a line or paragraph break",
        ),
        (
            fixtures::NumberForm::SuffixLineSeparator,
            AutomaticNumberingLostReason::LineBreakInNumberText,
            "the measured number text contains a line or paragraph break",
        ),
    ] {
        let fixture = fixtures::numbers_fixture(false, form)?;
        let output = peitho_core::keyx::build(&source_support::image_bytes(&fixture.derived))?;
        KeyxPackage::read(&output.bytes)?.validate_emitted(&schema::load_pinned()?)?;
        let facts: Vec<_> = output
            .diagnostics
            .iter()
            .filter_map(|fact| match fact {
                KeyxDiagnostic::Shared(_) => None,
                KeyxDiagnostic::Keynote(fact) => match fact.kind() {
                    KeynoteDiagnosticKind::AutomaticNumberingLost { .. } => Some(fact),
                    KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(_) => None,
                },
            })
            .collect();
        assert_eq!(facts.len(), 1);
        let first = MeasurementLocation::PageNumber {
            key: "links".into(),
            step: 1,
        };
        assert_eq!(facts[0].location(), &MeasurementLocation::Deck);
        assert_eq!(
            facts[0].kind(),
            &KeynoteDiagnosticKind::AutomaticNumberingLost {
                reason,
                pages: 2,
                first: first.clone()
            }
        );
        for style in [
            peitho::labels::LabelStyle::PLAIN,
            peitho::labels::LabelStyle::COLORED,
        ] {
            assert_eq!(peitho::labels::render_keyx_diagnostic(&KeyxDiagnostic::Keynote(facts[0].clone()),style),format!("{}deck: automatic page numbering was replaced with measured text on 2 pages because {wording}; first: {first}",style.note()));
        }
    }
    // All accepted reachable errors retain the fragment context through the
    // public builder used by these fixture helpers.
    for (kind, message) in [
        ("box-thin", "a 0.15 pt border cannot be written to Keynote: its file format accepts border widths from 0.25 pt to 100 pt; change the border width in the layout CSS"),
        ("box-wide", "a 100.5 pt border cannot be written to Keynote: its file format accepts border widths from 0.25 pt to 100 pt; change the border width in the layout CSS"),
        ("decoration-thin", "a 0.15 pt border cannot be written to Keynote: its file format accepts border widths from 0.25 pt to 100 pt; change the border width in the layout CSS"),
        ("run-newline", "text contains U+000A, which cannot be written inside Keynote text; remove it from the Markdown"),
    ] {
        let error = fixtures::unsupported_text_package(kind)
            .expect_err("accepted located error disappeared");
        let peitho_core::keyx::KeyxBuildError::UnsupportedContent { location, .. } = error
            .downcast_ref::<peitho_core::keyx::KeyxBuildError>()
            .ok_or("unstructured build error")?
        else {
            panic!("{error}");
        };
        assert!(
            matches!(location,MeasurementLocation::Fragment { fragment,.. } if fragment == "body:0")
        );
        assert!(!error.to_string().contains("task "));
        assert_eq!(error.to_string(), format!("{location}: {message}"));
    }
    let error = fixtures::table_rejection_package("stroke").unwrap_err();
    assert!(error.to_string().contains("fragment 'body:0'"));
    assert!(error
        .to_string()
        .contains("row 2 column 1: a 0.075039 pt border cannot be written to Keynote: its file format accepts border widths from 0.25 pt to 100 pt; change the border width in the layout CSS"));
    let error = fixtures::gif_emission_package_with_effects(
        &fixtures::animated_probe_gif(),
        true,
        json!({"l":0.25,"t":0.0,"r":0.0,"b":0.0}),
        0.0,
    )
    .unwrap_err();
    assert!(
        matches!(
            error.downcast_ref::<peitho_core::keyx::KeyxBuildError>(),
            Some(peitho_core::keyx::KeyxBuildError::Image {
                location: MeasurementLocation::Fragment { .. },
                ..
            })
        ),
        "{error}"
    );
    assert!(error.to_string().contains("a Keynote movie has no mask"));
    Ok(())
}

#[test]
fn keyx_accounting_detects_dropped_fragments_independently() -> Result<(), Box<dyn Error>> {
    let fixture = fixtures::totality_fixture()?;
    let output = peitho_core::keyx::build(&fixture.images)?;
    let original = KeyxPackage::read(&output.bytes)?;
    fixtures::assert_retained_content_accounted_for(&original, &fixture, &output.diagnostics)?;
    // Removing any native group, picture, table, paint or number must fail the
    // accounting even when the package still has valid JSON and references.
    for slide in 0..original.slide_count() {
        for object in 0..original.main["slides"][slide]["contents"]
            .as_array()
            .unwrap()
            .len()
        {
            let mut package = KeyxPackage::read(&output.bytes)?;
            package.main["slides"][slide]["contents"]
                .as_array_mut()
                .unwrap()
                .remove(object);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixtures::assert_retained_content_accounted_for(
                    &package,
                    &fixture,
                    &output.diagnostics,
                )
            }));
            assert!(
                !matches!(result, Ok(Ok(()))),
                "deleting page {slide} object {object} escaped input accounting"
            );
        }
    }
    let rejected = |package: &KeyxPackage, diagnostics: &[peitho_core::keyx::KeyxDiagnostic]| {
        !matches!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                fixtures::assert_retained_content_accounted_for(package, &fixture, diagnostics)
            })),
            Ok(Ok(()))
        )
    };
    // A deleted fragment inside a surviving grouped text object must also fail.
    let mut package = KeyxPackage::read(&output.bytes)?;
    let textbox = package.main["slides"][1]["contents"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find_map(|object| {
            let paragraphs = object["object"]["textbox"]["text"]["paragraphs"].as_array_mut()?;
            (paragraphs.len() > 1).then_some(paragraphs)
        })
        .ok_or("missing grouped native text")?;
    textbox.pop();
    assert!(rejected(&package, &output.diagnostics));

    let mut package = KeyxPackage::read(&output.bytes)?;
    let table = package.main["slides"][0]["contents"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find_map(|object| object["object"].get_mut("table"))
        .ok_or("missing native table")?;
    table["content"][0]["cells"][0]["unformatted_value"]["rich_text"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    assert!(
        rejected(&package, &output.diagnostics),
        "deleted cell paragraph escaped accounting"
    );

    let mut package = KeyxPackage::read(&output.bytes)?;
    package.main["slides"][0]
        .as_object_mut()
        .unwrap()
        .remove("note");
    assert!(
        rejected(&package, &output.diagnostics),
        "deleted note escaped accounting"
    );

    let mut package = KeyxPackage::read(&output.bytes)?;
    let objects = package.main["slides"][0]["contents"]
        .as_array_mut()
        .unwrap();
    let decoration = objects
        .iter()
        .position(|object| {
            object["object"]["shape"]["geometry"]["position"] == json!({"x":22.5,"y":765.0})
        })
        .ok_or("missing rounded in-content decoration")?;
    objects.remove(decoration);
    assert!(
        rejected(&package, &output.diagnostics),
        "deleted decoration escaped accounting"
    );

    let mut package = KeyxPackage::read(&output.bytes)?;
    let objects = package.main["slides"][0]["contents"]
        .as_array_mut()
        .unwrap();
    let first_frame = objects[decoration]["object"]["shape"]["geometry"].clone();
    let second_frame = objects[decoration + 1]["object"]["shape"]["geometry"].clone();
    assert_ne!(first_frame, second_frame);
    objects[decoration]["object"]["shape"]["geometry"] = second_frame;
    objects[decoration + 1]["object"]["shape"]["geometry"] = first_frame;
    assert!(
        rejected(&package, &output.diagnostics),
        "swapped decoration frames escaped accounting"
    );

    let mut package = KeyxPackage::read(&output.bytes)?;
    let objects = package.main["slides"][0]["contents"]
        .as_array_mut()
        .unwrap();
    let text_indices: Vec<_> = objects
        .iter()
        .enumerate()
        .filter_map(|(index, object)| object["object"].get("textbox").map(|_| index))
        .collect();
    objects.swap(text_indices[1], text_indices[2]);
    assert!(
        rejected(&package, &output.diagnostics),
        "reordered text objects escaped accounting"
    );

    let mut diagnostics = output.diagnostics.clone();
    diagnostics.retain(|fact| {
        !matches!(
            fact,
            peitho_core::keyx::KeyxDiagnostic::Shared(
                peitho_core::export::measured::capture::CaptureDiagnostic {
                    kind: peitho_core::export::measured::capture::DiagnosticKind::HiddenFragment,
                    ..
                }
            )
        )
    });
    assert!(
        rejected(&original, &diagnostics),
        "hidden input lost its located diagnostic"
    );
    let mut package = KeyxPackage::read(&output.bytes)?;
    let object = package.main["slides"][0]["contents"][text_indices[1]].clone();
    package.main["slides"][0]["contents"]
        .as_array_mut()
        .unwrap()
        .push(object);
    assert!(
        rejected(&package, &output.diagnostics),
        "unaccounted object escaped hidden-input exclusion"
    );
    Ok(())
}

#[test]
fn keyx_reveal_pages() -> Result<(), Box<dyn Error>> {
    use peitho_core::export::measured::layout::{PageNumberContent, SlotGeometry};
    use serde_json::Value;

    fn texts(slide: &Value) -> Vec<String> {
        slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|object| object["object"].get("textbox"))
            .map(|textbox| {
                textbox["text"]["paragraphs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|paragraph| {
                        paragraph["contents"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|part| part["run"]["string"].as_str().unwrap())
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect()
    }

    let final_fixture = fixtures::reveal_fixture(false)?;
    let steps_fixture = fixtures::reveal_fixture(true)?;
    let final_package = KeyxPackage::read(&final_fixture.output.bytes)?;
    let steps_package = KeyxPackage::read(&steps_fixture.output.bytes)?;
    assert_eq!(final_package.slide_count(), 2);
    assert_eq!(steps_package.slide_count(), 6);
    assert_eq!(final_package.layout_count(), 1);
    assert_eq!(steps_package.layout_count(), 1);
    let final_layout = final_package.layout_named("reveal")?;
    let steps_layout = steps_package.layout_named("reveal")?;
    for slot in ["title", "body", "code", "slide_number"] {
        assert_eq!(
            final_package.text_placeholder(final_layout, slot)?["geometry"],
            steps_package.text_placeholder(steps_layout, slot)?["geometry"],
            "only fully revealed pages may vote for {slot} geometry"
        );
    }
    // Four early titles are at x=40 CSS px. If copies voted, that position
    // would win instead of this final-page frame.
    assert_eq!(
        steps_package.text_placeholder(steps_layout, "title")?["geometry"],
        json!({"position":{"x":75.0,"y":60.0},"size":{"width":600.0,"height":24.0},
            "width_valid":true,"height_valid":false})
    );
    assert!(steps_fixture.measured.pages[0].slots[1].frame.is_some());
    assert!(steps_fixture.measured.pages[0].slots[1]
        .fragments
        .is_empty());
    assert!(steps_fixture.derived.pages()[0].slots()[1]
        .groups()
        .is_empty());
    assert!(steps_package
        .text_placeholder(&steps_package.main["slides"][0], "body")
        .is_err());
    assert!(steps_package
        .text_placeholder(&steps_package.main["slides"][2], "code")
        .is_err());

    let schemas = schema::load_pinned()?;
    for (steps, fixture, package) in [
        (false, &final_fixture, &final_package),
        (true, &steps_fixture, &steps_package),
    ] {
        let expected_pages: &[(&str, usize)] = if steps {
            &[
                ("first", 0),
                ("first", 1),
                ("first", 2),
                ("skipped", 0),
                ("skipped", 1),
                ("skipped", 2),
            ]
        } else {
            &[("first", 2), ("skipped", 2)]
        };
        let expected_texts: &[&[&str]] = if steps {
            &[
                &["Reveal", "1"],
                &["Reveal", "First.", "1"],
                &["Reveal", "First.\nSecond.", "1"],
                &["Skipped", "Skipped body.", "alpha()\u{2028}beta()", "2"],
                &["Skipped", "Skipped body.", "alpha()\u{2028}beta()", "2"],
                &["Skipped", "Skipped body.", "alpha()\u{2028}beta()", "2"],
            ]
        } else {
            &[
                &["Reveal", "First.\nSecond.", ""],
                &["Skipped", "Skipped body.", "alpha()\u{2028}beta()", ""],
            ]
        };
        let expected_numbers: &[&str] = if steps {
            &["1", "1", "1", "2", "2", "2"]
        } else {
            &["1", "2"]
        };
        let expected_backgrounds: &[Option<usize>] = if steps {
            &[None, None, None, None, Some(1), Some(2)]
        } else {
            &[None, None]
        };
        let expected_alphas: &[[f64; 2]] = if steps {
            &[[1.0, 1.0], [1.0, 0.45], [0.45, 1.0]]
        } else {
            &[[1.0, 1.0]]
        };
        assert_eq!(fixture.derived.pages().len(), expected_pages.len());
        // The private document and its validator share the page authority.
        let records: Value = serde_json::from_str(
            fixture
                .document
                .split_once("id=\"peitho-export-pages\">")
                .unwrap()
                .1
                .split_once("</script>")
                .unwrap()
                .0,
        )?;
        assert_eq!(
            records
                .as_array()
                .unwrap()
                .iter()
                .map(|page| (
                    page["key"].as_str().unwrap(),
                    page["step"].as_u64().unwrap() as usize
                ))
                .collect::<Vec<_>>(),
            expected_pages
        );
        let layout = package.layout_named("reveal")?;
        assert_eq!(
            package.picture_bytes(&layout["background"]["standard"]["image"])?,
            fixture.backgrounds[0]
        );
        assert_eq!(
            fixture
                .derived
                .pages()
                .iter()
                .zip(package.main["slides"].as_array().unwrap())
                .filter(|(_, slide)| slide.get("background").is_some())
                .map(|(page, _)| (page.page().key.as_str(), page.page().step))
                .collect::<Vec<_>>(),
            if steps {
                vec![("skipped", 1), ("skipped", 2)]
            } else {
                vec![]
            }
        );
        for (index, &(key, step)) in expected_pages.iter().enumerate() {
            let page = &fixture.derived.pages()[index];
            let slide = &package.main["slides"][index];
            assert_eq!((page.page().key.as_str(), page.page().step), (key, step));
            assert_eq!(slide["layout"], layout["identifier"]);
            let title = package.text_placeholder(slide, "title")?;
            if steps && step < 2 {
                assert!(matches!(
                    page.slots()[0].geometry(),
                    SlotGeometry::Override(_)
                ));
                assert_eq!(title["geometry"]["position"]["x"], 30.0);
            } else {
                assert_eq!(page.slots()[0].geometry(), SlotGeometry::Inherited);
                assert_eq!(title["geometry"]["position"]["x"], 75.0);
                assert_eq!(
                    title["geometry"],
                    package.text_placeholder(layout, "title")?["geometry"]
                );
            }
            assert_eq!(texts(slide), expected_texts[index]);
            let expected_note = (key == "first").then_some("Speaker first.\n\nSpeaker third.");
            assert_eq!(page.notes(), expected_note);
            assert_eq!(package.note_text(index)?.as_deref(), expected_note);
            let number = page.page_number().unwrap().content();
            let measured_text = match number {
                PageNumberContent::Field(text) => {
                    assert!(!steps);
                    text.plain_text()
                }
                PageNumberContent::Literal(text) => {
                    assert!(steps);
                    text.plain_text()
                }
            };
            assert_eq!(measured_text, expected_numbers[index]);
            let number_object = slide["contents"].as_array().unwrap().last().unwrap();
            if steps {
                assert_eq!(number_object["source_kind"], "user");
                assert!(number_object.get("placeholder_info").is_none());
                assert!(slide["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|object| object["placeholder_info"]["defined"]["kind"] != "slide_number"));
            } else {
                assert_eq!(number_object["source_kind"], "placeholder");
                assert_eq!(
                    number_object["placeholder_info"],
                    json!({"defined":{"kind":"slide_number","is_visible":true}})
                );
            }
            assert!(number_object["object"]["textbox"].is_object());
            match expected_backgrounds[index] {
                Some(capture) => {
                    assert_eq!(
                        page.background().unwrap().as_slice(),
                        fixture.backgrounds[capture]
                    );
                    assert_eq!(
                        package.picture_bytes(&slide["background"]["standard"]["image"])?,
                        fixture.backgrounds[capture]
                    );
                }
                None => {
                    assert!(page.background().is_none());
                    assert!(slide.get("background").is_none());
                }
            }
            if key == "skipped" {
                let code = package.text_placeholder(slide, "code")?;
                let box_style =
                    package.preset_properties(code["preset_identifier"].as_str().unwrap())?;
                let base = package.preset_properties(
                    box_style["paragraph_properties"]["preset_identifier"]
                        .as_str()
                        .unwrap(),
                )?;
                let paragraph = &code["text"]["paragraphs"][0];
                for (line, text) in ["alpha()", "beta()"].into_iter().enumerate() {
                    let run = &paragraph["contents"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|part| part["run"]["string"] == text)
                        .unwrap()["run"];
                    let delta = package.character_delta(run)?;
                    let alpha = delta.pointer("/character_fill/color/rgba/alpha").unwrap_or(
                        &base["character_properties"]["character_fill"]["color"]["rgba"]["alpha"],
                    );
                    assert_eq!(
                        alpha.as_f64(),
                        Some(expected_alphas[if steps { step } else { 0 }][line]),
                        "page {index}, {text}"
                    );
                }
            }
        }
        for private in [
            "DRAFT_TITLE",
            "DRAFT_BODY",
            "DRAFT_NOTE",
            "PRIVATE_TITLE",
            "PRIVATE_BODY",
            "PRIVATE_NOTE",
        ] {
            assert!(!fixture.document.contains(private));
            assert!(!serde_json::to_string(&package.main)?.contains(private));
        }
        assert!(fixture.output.keynote_diagnostics.is_empty());
        package.validate_emitted(&schemas)?;
        let name = if steps {
            "reveal-steps"
        } else {
            "reveal-final"
        };
        fixtures::retain(&format!("{name}.keyx"), &fixture.output.bytes)?;
        fixtures::retain(&format!("{name}.md"), fixture.source.as_bytes())?;
    }
    fixtures::retain("reveal.html", fixtures::REVEAL_LAYOUT.as_bytes())?;
    fixtures::retain("reveal.css", fixtures::REVEAL_CSS.as_bytes())?;
    Ok(())
}

#[test]
fn keyx_checker_rejects_reveal_controls() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::layout_binding_package()?.bytes;
    let schemas = schema::load_pinned()?;
    KeyxPackage::read(&bytes)?.validate_emitted(&schemas)?;
    // Apple's pinned Slide, SlideLayout, SlideObject and CanvasObject schemas
    // define no build/transition/animation/skip fields. These are deliberately
    // invented keys: the open-world schemas accept them, our checker must not.
    for owner in [
        "/slides/0",
        "/theme/slide_layouts/0",
        "/slides/0/contents/0",
        "/theme/slide_layouts/0/contents/0",
        "/slides/0/contents/0/object/textbox",
        "/theme/slide_layouts/0/contents/0/object/textbox",
    ] {
        for key in [
            "build",
            "builds",
            "transition",
            "transitions",
            "animation",
            "animations",
            "skip",
            "is_skipped",
        ] {
            let mut package = KeyxPackage::read(&bytes)?;
            package.main.pointer_mut(owner).unwrap()[key] = json!(true);
            schemas.validate(&package)?;
            let failure = package
                .validate_emitted(&schemas)
                .expect_err("accepted an invented reveal control")
                .to_string();
            assert!(
                failure.contains(&format!("main.json#{owner}/{key}")),
                "{failure}"
            );
            assert!(failure.contains("reveal control"), "{failure}");
        }
    }
    Ok(())
}

#[test]
fn keyx_task13_number_probes() -> Result<(), Box<dyn Error>> {
    let before_bytes = fixtures::task12_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&before_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "c7cd1a8c2d17dbfe9968a6e1eb354dab5f3b6902a611969eccf2136265475261"
    );
    let before = KeyxPackage::read(&before_bytes)?;
    let bytes = fixtures::before_script_probes_package()?;
    // Pins the measured probe bytes; emitter changes must update this hash together with the measurement record.
    assert_eq!(
        Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        "196b878789f37a25e984e8cc0c4320c672f646223d5b05962c3a00ede851a4d3"
    );
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 230);
    assert_eq!(package.layout_count(), 198);
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..185],
        before.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..157],
        before.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..before.presets.as_array().unwrap().len()],
        before.presets.as_array().unwrap()
    );
    // Pin the actual JSON bytes of the entire old slides array, not just equal
    // parsed values. Only its final ']' becomes a comma before the new slides.
    let old_slides = serde_json::to_string(&before.main["slides"])?;
    let raw_main = |bytes| -> Result<String, Box<dyn Error>> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        let mut text = String::new();
        archive.by_name("main.json")?.read_to_string(&mut text)?;
        Ok(text)
    };
    assert!(raw_main(&before_bytes)?.contains(&old_slides));
    assert!(raw_main(&bytes)?.contains(&old_slides[..old_slides.len() - 1]));
    let mut before_zip = ZipArchive::new(Cursor::new(&before_bytes))?;
    let mut after_zip = ZipArchive::new(Cursor::new(&bytes))?;
    assert_eq!(before_zip.len(), after_zip.len());
    for index in 0..before_zip.len() {
        let entry = before_zip.by_index(index)?;
        if matches!(entry.name(), "main.json" | "presets.json") {
            continue;
        }
        let after = after_zip.by_name(entry.name())?;
        let start = entry.data_start() as usize;
        let after_start = after.data_start() as usize;
        assert_eq!(
            before_bytes[start..start + entry.compressed_size() as usize],
            bytes[after_start..after_start + after.compressed_size() as usize]
        );
    }
    let report = fixtures::number_probe_report(&bytes)?;
    let probes = report["probes"].as_array().unwrap();
    assert_eq!(probes.len(), 45);
    assert_eq!(probes[0]["slide_number"], 186);
    assert_eq!(probes[0]["layout"], probes[1]["layout"]);
    assert_eq!(
        probes[2]["slide_number_objects"][0]["placeholder_info"]["defined"]["is_visible"],
        false
    );
    assert_eq!(
        probes[3]["slide_number_objects"][0]["object"]["textbox"]["geometry"]["position"],
        json!({"x":760.0,"y":460.0})
    );
    let style = &probes[4]["slide_number_objects"][0]["object"]["textbox"]["text"]["paragraphs"][0];
    assert_eq!(style["style"]["alignment"], "left");
    assert_eq!(
        package.character_delta(&style["contents"][0]["run"])?["font_size"],
        20.0
    );
    let literal = &probes[5]["slide_number_objects"][1];
    assert_eq!(literal["source_kind"], "user");
    assert!(literal.get("placeholder_info").is_none());
    assert_eq!(
        literal["object"]["textbox"]["geometry"]["width_valid"],
        false
    );
    assert_eq!(
        literal["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
        "7"
    );
    assert_eq!(probes[6]["slide_number_objects"], json!([]));
    assert_eq!(probes[7]["layout_number_objects"], json!([]));
    for (index, probe) in probes.iter().enumerate() {
        assert_eq!(probe["slide_number"], index + 186);
        let slide = &package.main["slides"][index + 185];
        assert_eq!(
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            probe["title"]
        );
    }
    // Both admitted CanvasObject kinds, all three Text encodings, and text on
    // the layout versus text on the slide are independent measurement controls.
    for kind in ["textbox", "shape"] {
        for form in ["affixes", "total"] {
            for owner in ["layout", "slide"] {
                for encoding in ["string", "runs", "paragraphs"] {
                    let name = format!("m5-{kind}-{form}-{owner}-{encoding}");
                    let probe = probes.iter().find(|p| p["title"] == name).unwrap();
                    let text_owner = if owner == "layout" {
                        "layout_number_objects"
                    } else {
                        "slide_number_objects"
                    };
                    let other_owner = if owner == "layout" {
                        "slide_number_objects"
                    } else {
                        "layout_number_objects"
                    };
                    let text = &probe[text_owner][0]["object"][kind]["text"];
                    let key = if encoding == "runs" {
                        "text_runs"
                    } else {
                        encoding
                    };
                    assert!(text.get(key).is_some(), "{name}");
                    assert!(probe[other_owner][0]["object"][kind].get("text").is_none());
                }
            }
        }
    }
    package.validate_probe(&schema::load_pinned()?)?;
    fixtures::retain("text-probe.keyx", &fixtures::text_probe_package()?)?;
    fixtures::retain("number-probes.json", &serde_json::to_vec_pretty(&report)?)?;
    Ok(())
}

#[test]
fn keyx_number_no_wrap_alignment_probes_append_after_slide_228() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 242);
    let frozen = serde_json::to_vec(&package.main["slides"].as_array().unwrap()[..228])?;
    assert_eq!(
        Sha256::digest(&frozen)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "7e64fcc0b471dd5738811bc4cc9fe1a73e723bba8307bcdb4a44594713a5f1ca"
    );
    for (index, alignment) in [(228, "center"), (229, "left")] {
        let textbox = package.text_placeholder(&package.main["slides"][index], "slide_number")?;
        assert_eq!(
            textbox["geometry"],
            json!({"position":{"x":860.0,"y":500.0},"size":{"width":80.0,"height":24.0},"width_valid":false,"height_valid":false})
        );
        assert_eq!(
            textbox["text"],
            json!({"paragraphs":[{"contents":[{"run":{"string":" / 200 total pages long"}}]}]})
        );
        let paragraph = &package
            .preset_properties(textbox["preset_identifier"].as_str().unwrap())?
            ["paragraph_properties"]["preset_identifier"];
        assert_eq!(
            package.preset_properties(paragraph.as_str().unwrap())?["alignment"],
            alignment
        );
    }
    package.validate_probe(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_number_override_probes_preserve_slides_1_through_222() -> Result<(), Box<dyn Error>> {
    let before_bytes = fixtures::task13_number_baseline_package()?;
    assert_eq!(
        Sha256::digest(&before_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "0016a07943db34cf53212ba74274225e2b8d03e7debd9ae97172294ba3c4de70"
    );
    let before = KeyxPackage::read(&before_bytes)?;
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 242);
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..222],
        before.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..193],
        before.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..before.presets.as_array().unwrap().len()],
        before.presets.as_array().unwrap()
    );
    let old_slides = serde_json::to_string(&before.main["slides"])?;
    let raw_main = |bytes| -> Result<String, Box<dyn Error>> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        let mut text = String::new();
        archive.by_name("main.json")?.read_to_string(&mut text)?;
        Ok(text)
    };
    assert!(raw_main(&before_bytes)?.contains(&old_slides));
    assert!(raw_main(&bytes)?.contains(&old_slides[..old_slides.len() - 1]));
    let report = fixtures::number_probe_report(&bytes)?;
    let probes = &report["probes"].as_array().unwrap()[37..43];
    assert_eq!(probes.len(), 6);
    let textbox =
        |probe: &serde_json::Value| probe["slide_number_objects"][0]["object"]["textbox"].clone();
    for (index, suffix) in [(0, ""), (1, " / 9")] {
        assert_eq!(probes[index]["slide_number"], index + 223);
        let slide_number = textbox(&probes[index]);
        let layout_number = &probes[index]["layout_number_objects"][0]["object"]["textbox"];
        assert_ne!(
            slide_number["preset_identifier"],
            layout_number["preset_identifier"]
        );
        let properties =
            |textbox: &serde_json::Value| -> Result<serde_json::Value, Box<dyn Error>> {
                let paragraph = &package
                    .preset_properties(textbox["preset_identifier"].as_str().unwrap())?
                    ["paragraph_properties"]["preset_identifier"];
                Ok(package
                    .preset_properties(paragraph.as_str().unwrap())?
                    .clone())
            };
        let a = properties(layout_number)?;
        let b = properties(&slide_number)?;
        assert_eq!(a["alignment"], "right");
        assert_eq!(a["character_properties"]["font_name"], "Helvetica");
        assert_eq!(a["character_properties"]["font_size"], 14.0);
        assert_eq!(
            a["character_properties"]["character_fill"]["color"]["rgba"]["red"],
            1.0
        );
        assert_eq!(b["alignment"], "left");
        assert_eq!(b["character_properties"]["font_name"], "Courier");
        assert_eq!(b["character_properties"]["font_size"], 20.0);
        assert_eq!(b["character_properties"]["bold"], true);
        assert_eq!(
            b["character_properties"]["character_fill"]["color"]["rgba"]["blue"],
            1.0
        );
        assert_eq!(
            slide_number["text"],
            json!({"paragraphs":[{"contents":[{"run":{"string":suffix}}]}]})
        );
        assert_eq!(
            layout_number["text"],
            json!({"paragraphs":[{"contents":[{"run":{"string":""}}]}]})
        );
    }
    for (index, square) in [(2, false), (3, true)] {
        let number = textbox(&probes[index]);
        assert_eq!(
            number["geometry"],
            json!({"position":{"x":860.0,"y":500.0},"size":{"width":80.0,"height":24.0},"width_valid":square,"height_valid":false})
        );
        assert_eq!(
            number["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
            " / 200 total pages long"
        );
    }
    assert_eq!(probes[4]["layout"], probes[5]["layout"]);
    assert_eq!(
        probes[4]["slide_number_objects"][0]["placeholder_info"]["defined"]["is_visible"],
        true
    );
    assert_eq!(
        textbox(&probes[4])["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
        " / 228"
    );
    assert!(probes[5]["slide_number_objects"][0]
        .get("placeholder_info")
        .is_none());
    assert_eq!(
        textbox(&probes[5])["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
        "Day 3 · 228"
    );
    package.validate_probe(&schema::load_pinned()?)?;
    fixtures::retain("text-probe.keyx", &bytes)?;
    fixtures::retain("number-probes.json", &serde_json::to_vec_pretty(&report)?)?;
    fixtures::retain(
        "number-override-probes.json",
        &serde_json::to_vec_pretty(
            &json!({"first_probe_slide":223,"probes":probes,"presets":report["presets"].as_array().unwrap().iter().filter(|p| p["identifier"].as_str().is_some_and(|id| id.starts_with(fixtures::NUMBER_OVERRIDE_PROBE_PREFIX))).collect::<Vec<_>>()}),
        )?,
    )?;
    Ok(())
}

#[test]
fn keyx_page_numbers() -> Result<(), Box<dyn Error>> {
    use fixtures::NumberForm;
    use peitho_core::export::measured::layout::PageNumberContent;
    let schemas = schema::load_pinned()?;
    for (form, expected) in [
        (NumberForm::Current, [Some("1"), None, Some("3")]),
        (NumberForm::Total, [Some("1 / 3"), None, Some("3 / 3")]),
        (
            NumberForm::Decorated,
            [Some("Day 1 · 1"), None, Some("Day 3 · 3")],
        ),
        (
            NumberForm::Affixes,
            [
                Some("  Day 1 · 1 / 3 (1)  "),
                None,
                Some("  Day 1 · 3 / 3 (1)  "),
            ],
        ),
        (NumberForm::Wrapped, [Some("1 / 3"), None, Some("3 / 3")]),
    ] {
        for steps in [false, true] {
            let fixture = fixtures::numbers_fixture(steps, form)?;
            let package = KeyxPackage::read(&fixture.output.bytes)?;
            let layout = package.layout_named("measurement")?;
            let number = package.text_placeholder(layout, "slide_number")?;
            assert_eq!(
                number["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
                ""
            );
            assert_eq!(
                number["geometry"]["position"],
                json!({"x":825.3750393700788,"y":510.1874803149606})
            );
            assert_eq!(
                number["geometry"]["size"],
                json!({"width":75.18748031496063,"height":17.43748031496063})
            );
            let box_preset = &number["preset_identifier"];
            let paragraph_id = &package.preset_properties(box_preset.as_str().unwrap())?
                ["paragraph_properties"]["preset_identifier"];
            let properties = package.preset_properties(paragraph_id.as_str().unwrap())?;
            assert_eq!(properties["alignment"], "right");
            assert_eq!(
                properties["line_spacing"],
                json!({"kind":"exact","value":17.44})
            );
            assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
            assert_eq!(properties["character_properties"]["font_size"], 18.38);
            assert_eq!(
                properties["character_properties"]["character_fill"]["color"]["rgba"],
                json!({
                    "color_space":"srgb","red":17.0/255.0,"green":34.0/255.0,"blue":51.0/255.0,"alpha":1.0,
                })
            );
            let indexes = if steps {
                vec![0, 0, 1, 2]
            } else {
                vec![0, 1, 2]
            };
            assert_eq!(package.slide_count(), indexes.len());
            for (physical, (&logical, page)) in
                indexes.iter().zip(fixture.derived.pages()).enumerate()
            {
                let slide = &package.main["slides"][physical];
                let numbers: Vec<_> = slide["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|object| {
                        object["placeholder_info"]["defined"]["kind"] == "slide_number"
                    })
                    .collect();
                let automatic = !steps
                    && matches!(
                        form,
                        NumberForm::Current | NumberForm::Total | NumberForm::Wrapped
                    )
                    && expected[logical].is_some();
                assert_eq!(numbers.len(), usize::from(automatic));
                let literals: Vec<_> = slide["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|object| {
                        object["source_kind"] == "user"
                            && object["object"]["textbox"]["preset_identifier"] == *box_preset
                    })
                    .collect();
                if let Some(expected) = expected[logical] {
                    assert_eq!(literals.len(), usize::from(!automatic));
                    let object = if automatic { numbers[0] } else { literals[0] };
                    if automatic {
                        assert_eq!(object["placeholder_info"]["defined"]["is_visible"], true);
                    } else {
                        assert!(object.get("placeholder_info").is_none());
                    }
                    let textbox = &object["object"]["textbox"];
                    let expected_text = if automatic {
                        if matches!(form, NumberForm::Current) {
                            ""
                        } else {
                            " / 3"
                        }
                    } else {
                        expected
                    };
                    assert_eq!(
                        textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
                        expected_text
                    );
                    let derived_number = page.page_number().unwrap();
                    assert_eq!(
                        matches!(derived_number.content(), PageNumberContent::Literal(_)),
                        steps
                    );
                    let frame = derived_number.transform().unwrap_or(
                        fixture
                            .derived
                            .design()
                            .first_layout()
                            .page_number()
                            .unwrap()
                            .frame,
                    );
                    assert_eq!(
                        textbox["geometry"]["position"],
                        json!({"x":f64::from(frame.x)/12700.0,"y":f64::from(frame.y)/12700.0})
                    );
                    assert_eq!(
                        textbox["geometry"]["size"],
                        json!({"width":f64::from(frame.width)/12700.0,"height":f64::from(frame.height)/12700.0})
                    );
                    assert_eq!(
                        textbox["geometry"]["width_valid"],
                        matches!(form, NumberForm::Wrapped)
                    );
                    let paragraph = &textbox["text"]["paragraphs"][0];
                    if logical == 0 {
                        assert!(paragraph.get("style").is_none());
                        assert!(paragraph["contents"][0]["run"].get("style").is_none());
                        assert!(derived_number.transform().is_none());
                    } else if automatic {
                        assert!(derived_number.transform().is_some());
                        assert!(paragraph.get("style").is_none());
                        assert!(paragraph["contents"][0]["run"].get("style").is_none());
                        assert_ne!(textbox["preset_identifier"], *box_preset);
                        let effective_paragraph = &package
                            .preset_properties(textbox["preset_identifier"].as_str().unwrap())?
                            ["paragraph_properties"]["preset_identifier"];
                        let effective =
                            package.preset_properties(effective_paragraph.as_str().unwrap())?;
                        assert_eq!(effective["alignment"], "center");
                        assert_eq!(
                            effective["line_spacing"],
                            json!({"kind":"exact","value":18.19})
                        );
                        assert_eq!(effective["character_properties"]["font_size"], 19.13);
                        assert_eq!(effective["character_properties"]["font_name"], "Helvetica");
                        assert_eq!(
                            effective["character_properties"]["character_fill"],
                            properties["character_properties"]["character_fill"]
                        );
                    } else {
                        assert!(derived_number.transform().is_some());
                        assert_eq!(
                            paragraph["style"],
                            json!({"preset_identifier":paragraph_id,
                            "alignment":"center","line_spacing":{"kind":"exact","value":18.19}})
                        );
                        assert_eq!(
                            package.character_delta(expected)?,
                            json!({"font_size":19.13})
                        );
                    }
                } else {
                    assert!(page.page_number().is_none());
                    assert!(literals.is_empty());
                }
            }
            package.validate_emitted(&schemas)?;
            if matches!(form, NumberForm::Total) {
                if !steps {
                    assert_eq!(
                        Sha256::digest(&fixture.output.bytes)
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>(),
                        "d94587640fccc3d07e813a3745f7f95444c1c2124de3b54aef055be4b1b4d5aa",
                        "numbers.keyx must remain byte-identical"
                    );
                }
                let report = fixtures::number_emission_report(&fixture)?;
                fixtures::retain(
                    if steps {
                        "numbers-steps-report.json"
                    } else {
                        "numbers-report.json"
                    },
                    &serde_json::to_vec_pretty(&report)?,
                )?;
                fixtures::retain(
                    if steps {
                        "numbers-steps.keyx"
                    } else {
                        "numbers.keyx"
                    },
                    &fixture.output.bytes,
                )?;
                fixtures::retain(
                    if steps {
                        "numbers-steps.md"
                    } else {
                        "numbers.md"
                    },
                    fixture.source.as_bytes(),
                )?;
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_page_number_separators_become_literal_paragraphs() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for steps in [false, true] {
        for (form, name, expected) in [
            (
                fixtures::NumberForm::PrefixLineBreak,
                "numbers-prefix-line-break",
                [["Page", " 1 / 3"], ["Page", " 3 / 3"]],
            ),
            (
                fixtures::NumberForm::SuffixLineSeparator,
                "numbers-suffix-line-separator",
                [["1 / 3", ""], ["3 / 3", ""]],
            ),
        ] {
            let fixture = fixtures::numbers_fixture(steps, form)?;
            let report = fixtures::number_emission_report(&fixture)?;
            let package = KeyxPackage::read(&fixture.output.bytes)?;
            let numbered: Vec<_> = report["slides"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|slide| slide["form"] != "omitted")
                .collect();
            assert_eq!(numbered.len(), if steps { 3 } else { 2 });
            for slide in numbered {
                let strings = expected[usize::from(slide["key"] == "last")];
                assert_eq!(slide["form"], "literal");
                let paragraphs = slide["number_object"]["object"]["textbox"]["text"]["paragraphs"]
                    .as_array()
                    .unwrap();
                assert_eq!(paragraphs.len(), 2);
                if slide["key"] == "links" {
                    assert_eq!(
                        paragraphs,
                        &vec![
                            json!({"contents":[{"run":{"string":strings[0]}}]}),
                            json!({"contents":[{"run":{"string":strings[1]}}]}),
                        ]
                    );
                }
                for (paragraph, string) in paragraphs.iter().zip(strings) {
                    assert_eq!(paragraph["contents"][0]["run"]["string"], string);
                    assert_eq!(paragraph["contents"].as_array().unwrap().len(), 1);
                    assert_eq!(paragraph.get("style"), paragraphs[0].get("style"));
                    assert_eq!(
                        paragraph["contents"][0]["run"].get("style"),
                        paragraphs[0]["contents"][0]["run"].get("style")
                    );
                }
            }
            package.validate_emitted(&schemas)?;
            if !steps {
                fixtures::retain(&format!("{name}.keyx"), &fixture.output.bytes)?;
                fixtures::retain(
                    &format!("{name}-report.json"),
                    &serde_json::to_vec_pretty(&report)?,
                )?;
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_number_runs_obey_the_independent_separator_check() -> Result<(), Box<dyn Error>> {
    for steps in [false, true] {
        let fixture = fixtures::numbers_fixture(steps, fixtures::NumberForm::Total)?;
        let report = fixtures::number_emission_report(&fixture)?;
        let number = &report["slides"][0]["number_object"];
        for separator in [
            '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
        ] {
            let mut package = KeyxPackage::read(&fixture.output.bytes)?;
            let object = package.main["slides"][0]["contents"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|object| *object == number)
                .unwrap();
            object["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]["run"]["string"] =
                json!(format!("bad{separator}number"));
            let error = package.assert_all_references_resolve().unwrap_err();
            assert!(error.to_string().contains("run"), "{error}");
        }
    }
    Ok(())
}

#[test]
fn keyx_number_separator_split_is_total_and_keeps_all_empty_paragraphs(
) -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for steps in [false, true] {
        let fixture = fixtures::numbers_fixture(steps, fixtures::NumberForm::SeparatorStress)?;
        let package = KeyxPackage::read(&fixture.output.bytes)?;
        let report = fixtures::number_emission_report(&fixture)?;
        for slide in report["slides"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|slide| slide["form"] != "omitted")
        {
            assert_eq!(slide["form"], "literal");
            let current = if slide["key"] == "last" { "3" } else { "1" };
            let paragraphs = slide["number_object"]["object"]["textbox"]["text"]["paragraphs"]
                .as_array()
                .unwrap();
            let strings: Vec<_> = paragraphs
                .iter()
                .map(|paragraph| paragraph["contents"][0]["run"]["string"].as_str().unwrap())
                .collect();
            assert_eq!(strings, ["", "", "Page", current, "", "", "", "", ""]);
            for paragraph in paragraphs {
                assert_eq!(paragraph.get("style"), paragraphs[0].get("style"));
                assert_eq!(
                    paragraph["contents"][0]["run"].get("style"),
                    paragraphs[0]["contents"][0]["run"].get("style")
                );
            }
        }
        package.validate_emitted(&schemas)?;
    }
    Ok(())
}

#[test]
fn keyx_page_numbers_keep_missing_measurement_warning_and_background() -> Result<(), Box<dyn Error>>
{
    use peitho_core::export::measured::{capture::DiagnosticKind, measure::MeasurementLocation};
    for (form, pages) in [
        (fixtures::NumberForm::Missing, 1),
        (fixtures::NumberForm::AllMissing, 2),
    ] {
        let fixture = fixtures::numbers_fixture(false, form)?;
        let package = KeyxPackage::read(&fixture.output.bytes)?;
        let warnings: Vec<_> = fixture
            .output
            .diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::MissingPageNumber { .. }))
            .collect();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].location, MeasurementLocation::Deck);
        assert_eq!(
            warnings[0].kind,
            DiagnosticKind::MissingPageNumber {
                pages,
                first: MeasurementLocation::PageNumber {
                    key: if pages == 1 { "last" } else { "links" }.into(),
                    step: if pages == 1 { 0 } else { 1 },
                },
            }
        );
        assert!(fixture.derived.pages()[2].page_number().is_none());
        assert!(package.main["slides"][2].get("background").is_none());
        let layout = package.layout_named("measurement")?;
        assert!(layout["background"]["standard"]["image"].is_object());
        assert_eq!(
            package.picture_bytes(&layout["background"]["standard"]["image"])?,
            fixture
                .derived
                .design()
                .first_layout()
                .background_png()
                .unwrap()
                .as_slice()
        );
        if pages == 2 {
            assert!(fixture
                .derived
                .design()
                .first_layout()
                .page_number()
                .is_none());
            assert!(layout["contents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["placeholder_info"]["defined"]["kind"] != "slide_number"));
        }
        assert!(package.main["slides"][2]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|object| object["placeholder_info"]["defined"]["kind"] != "slide_number"));
        package.validate_emitted(&schema::load_pinned()?)?;
    }
    Ok(())
}

#[test]
fn keyx_automatic_number_merges_run_and_paragraph_overrides_into_its_preset(
) -> Result<(), Box<dyn Error>> {
    let fixture = fixtures::numbers_fixture(false, fixtures::NumberForm::Styled)?;
    let package = KeyxPackage::read(&fixture.output.bytes)?;
    let number = package.text_placeholder(&package.main["slides"][2], "slide_number")?;
    let paragraph_id = &package.preset_properties(number["preset_identifier"].as_str().unwrap())?
        ["paragraph_properties"]["preset_identifier"];
    let style = package.preset_properties(paragraph_id.as_str().unwrap())?;
    assert_eq!(style["alignment"], "center");
    assert_eq!(style["line_spacing"], json!({"kind":"exact","value":18.19}));
    let characters = &style["character_properties"];
    assert_eq!(characters["font_name"], "Courier");
    assert_eq!(characters["font_size"], 20.0);
    assert_eq!(characters["bold"], false);
    assert_eq!(characters["italic"], true);
    assert_eq!(characters["tracking"], 0.05);
    assert_eq!(characters["underline"], "single");
    assert_eq!(characters["strikethrough"], "single");
    assert!(characters["baseline_shift"]
        .as_f64()
        .is_some_and(|n| n > 0.0));
    assert_eq!(
        characters["character_fill"]["color"]["rgba"],
        json!({"color_space":"srgb","red":0.0,"green":0.0,"blue":1.0,"alpha":1.0})
    );
    assert_eq!(
        characters["background_color"]["rgba"],
        json!({"color_space":"srgb","red":1.0,"green":1.0,"blue":0.0,"alpha":0.5})
    );
    assert_eq!(
        number["text"],
        json!({"paragraphs":[{"contents":[{"run":{"string":" / 3"}}]}]})
    );
    assert!(!fixture.output.keynote_diagnostics.iter().any(|d| matches!(
        d.kind(),
        peitho_core::keyx::test_support::KeynoteDiagnosticKind::AutomaticNumberingLost { .. }
    )));
    package.validate_emitted(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_page_number_diagnostics_are_located_and_only_describe_new_losses(
) -> Result<(), Box<dyn Error>> {
    use peitho_core::{
        export::measured::measure::MeasurementLocation,
        keyx::test_support::{AutomaticNumberingLostReason, KeynoteDiagnosticKind},
    };
    for steps in [false, true] {
        for form in [
            fixtures::NumberForm::Current,
            fixtures::NumberForm::Total,
            fixtures::NumberForm::Decorated,
            fixtures::NumberForm::Affixes,
            fixtures::NumberForm::Wrapped,
            fixtures::NumberForm::PrefixLineBreak,
            fixtures::NumberForm::SuffixLineSeparator,
            fixtures::NumberForm::SeparatorStress,
        ] {
            let fixture = fixtures::numbers_fixture(steps, form)?;
            let losses: Vec<_> = fixture
                .output
                .keynote_diagnostics
                .iter()
                .filter(|d| {
                    matches!(
                        d.kind(),
                        KeynoteDiagnosticKind::AutomaticNumberingLost { .. }
                    )
                })
                .collect();
            let reason = match form {
                fixtures::NumberForm::Decorated | fixtures::NumberForm::Affixes => {
                    Some(AutomaticNumberingLostReason::Prefix)
                }
                fixtures::NumberForm::PrefixLineBreak
                | fixtures::NumberForm::SuffixLineSeparator
                | fixtures::NumberForm::SeparatorStress => {
                    Some(AutomaticNumberingLostReason::LineBreakInNumberText)
                }
                _ => None,
            };
            let loses_automatic = !steps && reason.is_some();
            assert_eq!(losses.len(), if loses_automatic { 1 } else { 0 });
            if loses_automatic {
                for fact in losses {
                    assert_eq!(fact.location(), &MeasurementLocation::Deck);
                    assert_eq!(
                        fact.severity(),
                        peitho_core::export::measured::capture::DiagnosticSeverity::Note
                    );
                    assert_eq!(
                        fact.kind(),
                        &KeynoteDiagnosticKind::AutomaticNumberingLost {
                            reason: reason.unwrap(),
                            pages: 2,
                            first: MeasurementLocation::PageNumber {
                                key: "links".into(),
                                step: 1
                            },
                        }
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_notes() -> Result<(), Box<dyn Error>> {
    let fixture = fixtures::notes_fixture()?;
    let output = peitho_core::keyx::test_support::text_probe(&fixture.images)?;
    let package = KeyxPackage::read(&output.bytes)?;
    let expected = [
        ("first", 0, Some("First\n\nThird")),
        ("absent", 0, None),
        ("empty", 0, None),
        ("boundaries", 0, Some("a\nb\nc\nd")),
        ("whitespace", 0, Some("first  \n \tinner\t \nlast")),
        ("unicode", 0, Some("日本語 😀 e\u{301}")),
        ("reveal", 0, Some("Repeat\n\nnote.")),
        ("reveal", 1, Some("Repeat\n\nnote.")),
        ("last", 0, Some("After discarded slides")),
        ("notes-with-separators", 0, Some("A\nB")),
    ];
    assert_eq!(package.slide_count(), expected.len());
    assert_eq!(fixture.derived.pages()[9].notes(), Some("A\u{2028}B"));
    let list_style = &package.main["slides"][0]["note"]["paragraphs"][0]["list_style"];
    let list_id = list_style["preset_identifier"].as_str().unwrap();
    assert_eq!(
        package.preset_properties(list_id)?,
        &json!({"levels":[{"label":"none","label_indent":0.0,"text_indent":0.0}]})
    );
    for (index, ((key, step, text), page)) in expected
        .into_iter()
        .zip(fixture.derived.pages())
        .enumerate()
    {
        assert_eq!((&*page.page().key, page.page().step), (key, step));
        if let Some(note) = package.main["slides"][index].get("note") {
            for paragraph in note["paragraphs"].as_array().unwrap() {
                assert!(paragraph.get("style").is_none(), "{paragraph}");
                assert_eq!(&paragraph["list_style"], list_style);
                assert_eq!(paragraph["list_level"], 0);
            }
        }
        assert_eq!(package.note_text(index)?.as_deref(), text);
        assert_eq!(page.notes().is_some(), text.is_some());
    }
    assert_eq!(
        package.main["slides"][6]["note"],
        package.main["slides"][7]["note"]
    );
    let without_notes = fixtures::notes_fixture_without_notes()?;
    let without_notes = peitho_core::keyx::test_support::text_probe(&without_notes.images)?;
    let without_notes = KeyxPackage::read(&without_notes.bytes)?;
    assert!(without_notes.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .all(|slide| slide.get("note").is_none()));
    let mut expected_presets = without_notes.presets.as_array().unwrap().clone();
    assert!(expected_presets.iter().all(|preset| {
        preset["properties"].get("levels").is_none() && preset["properties"] != json!({})
    }));
    expected_presets.push(json!({
        "identifier":list_id,
        "properties":{"levels":[{"label":"none","label_indent":0.0,"text_indent":0.0}]}
    }));
    assert_eq!(package.presets, json!(expected_presets));
    let json = serde_json::to_string(&package.main)?;
    assert!(!json.contains("PRESENT_ONLY_NOTES_MUST_NOT_APPEAR"));
    assert!(!json.contains("DRAFT_NOTES_MUST_NOT_APPEAR"));
    package.validate_emitted(&schema::load_pinned()?)?;
    fixtures::retain("notes.keyx", &output.bytes)?;
    fixtures::retain("notes.md", fixture.source.as_bytes())?;
    Ok(())
}

#[test]
fn keyx_notes_split_audited_separators_and_preserve_empty_paragraphs() -> Result<(), Box<dyn Error>>
{
    let schemas = schema::load_pinned()?;
    for separator in ['\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}'] {
        for (body, expected) in [
            (separator.to_string(), vec!["start", "end"]),
            (
                format!("\n{separator}{separator}\r\n{separator}\r"),
                vec!["start", "", "", "", "", "", "end"],
            ),
        ] {
            let output = fixtures::note_text_package(&body)?;
            let package = KeyxPackage::read(&output.bytes)?;
            let paragraphs: Vec<_> = package.main["slides"][0]["note"]["paragraphs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["contents"][0]["run"]["string"].as_str().unwrap())
                .collect();
            assert_eq!(paragraphs, expected, "separator U+{:04X}", separator as u32);
            package.validate_emitted(&schemas)?;
        }
    }
    let output = fixtures::note_text_package("\u{0001}\u{007f}\t<&>\"\\")?;
    let package = KeyxPackage::read(&output.bytes)?;
    assert_eq!(
        package.note_text(0)?.as_deref(),
        Some("start\u{0001}\u{007f}\t<&>\"\\end")
    );
    package.validate_emitted(&schemas)?;
    Ok(())
}

#[test]
fn keyx_notes_checker_rejects_mutations() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::notes_package()?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    original.assert_all_references_resolve()?;
    let note = &original.main["slides"][0]["note"];
    let paragraph = &note["paragraphs"][0];
    assert!(paragraph.get("style").is_none());
    let text_style_id = original.presets[0]["identifier"].as_str().unwrap();
    let list_id = paragraph["list_style"]["preset_identifier"]
        .as_str()
        .unwrap();
    assert_eq!(
        original.preset_properties(list_id)?,
        &json!({"levels":[{
        "label":"none","label_indent":0.0,"text_indent":0.0}]})
    );
    let list_index = original
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == list_id)
        .unwrap();
    let root = "/slides/0/note";
    for (suffix, value) in [
        ("", json!(null)),
        ("", json!("text")),
        ("", json!({"string":"text"})),
        ("", json!({"text_runs":[]})),
        ("/paragrahps", json!([])),
        ("/paragraphs", json!([])),
        ("/paragraphs", json!(null)),
        ("/paragraphs", json!({})),
        ("/paragraphs/0", json!({})),
        ("/paragraphs/0", json!(null)),
        ("/paragraphs/0/contents", json!([])),
        ("/paragraphs/0/contents", json!(null)),
        (
            "/paragraphs/0/contents",
            json!([{"hyperlink":{"run":{"string":"x"},"url":"https://example.com"}}]),
        ),
        (
            "/paragraphs/0/contents/0",
            json!({"run":{"string":"x"},"shape":{}}),
        ),
        ("/paragraphs/0/contents/0/run", json!({"string":1})),
        (
            "/paragraphs/0/contents/0/run",
            json!({"string":"x","stirng":"y"}),
        ),
        (
            "/paragraphs/0/contents/0/run",
            json!({"string":"x","style":{}}),
        ),
        ("/paragraphs/0/contents/0/run/string", json!("a\nb")),
        ("/paragraphs/0/contents/0/run/string", json!("a\u{2028}b")),
        ("/paragraphs/0/style", json!({})),
        ("/paragraphs/0/style", json!(null)),
        (
            "/paragraphs/0/style",
            json!({"preset_identifier":"missing"}),
        ),
        ("/paragraphs/0/style", json!({"preset_identifier":list_id})),
        (
            "/paragraphs/0/style",
            json!({"preset_identifier":text_style_id}),
        ),
        (
            "/paragraphs/0/list_style",
            json!({"preset_identifier":"missing"}),
        ),
        (
            "/paragraphs/0/list_style",
            json!({"preset_identifier":text_style_id}),
        ),
        (
            "/paragraphs/0/list_style",
            json!({"preset_identifier":list_id,"levels":[]}),
        ),
        ("/paragraphs/0/list_level", json!(1)),
        ("/paragraphs/0/list_level", json!(-1)),
        ("/paragraphs/0/list_level", json!("0")),
        ("/paragraphs/0/list_level", json!(null)),
        ("/paragraphs/0/list_start", json!(1)),
        ("/paragraphs/0/break_type", json!("line")),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let path = format!("{root}{suffix}");
        // Object additions and replacements both go through this small test seam.
        let (parent, key) = path.rsplit_once('/').unwrap();
        let parent = package.main.pointer_mut(parent).unwrap();
        if let Some(object) = parent.as_object_mut() {
            object.insert(key.to_owned(), value);
        } else {
            parent[key.parse::<usize>()?] = value;
        }
        let error = package
            .assert_all_references_resolve()
            .expect_err(&format!("accepted note mutation at {path}"));
        assert!(error.to_string().contains("note"), "{path}: {error}");
    }
    for field in ["list_style", "list_level"] {
        let mut package = KeyxPackage::read(&bytes)?;
        package.main["slides"][0]["note"]["paragraphs"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err(&format!("accepted note without {field}"));
        assert!(error.to_string().contains(field), "{error}");
    }
    let mut styled = KeyxPackage::read(&bytes)?;
    styled.presets.as_array_mut().unwrap().push(json!({
        "identifier":"forbidden-note-style","properties":{}
    }));
    styled.main["slides"][0]["note"]["paragraphs"][0]["style"] =
        json!({"preset_identifier":"forbidden-note-style"});
    let error = styled
        .assert_all_references_resolve()
        .expect_err("accepted a note adopting an empty paragraph preset");
    assert!(
        error.to_string().contains("/note/paragraphs/0/style"),
        "{error}"
    );
    for (index, suffix, value) in [
        (list_index, "/parent_identifier", json!(list_id)),
        (
            list_index,
            "/properties/levels/0/label",
            json!({"string":{"string":"*"}}),
        ),
        (list_index, "/properties/levels/0/label_indent", json!(1)),
        (list_index, "/properties/levels/0/text_indent", json!(1)),
        (list_index, "/properties/levels/0/lable", json!("none")),
        (list_index, "/properties/font_color", json!({})),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let path = format!("/{index}{suffix}");
        let (parent, key) = path.rsplit_once('/').unwrap();
        package
            .presets
            .pointer_mut(parent)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert(key.into(), value);
        assert!(
            package.assert_all_references_resolve().is_err(),
            "accepted note preset mutation {path}"
        );
    }
    // Apple's open-world schema accepts unknown keys, so the independent gate is required.
    let mut package = KeyxPackage::read(&bytes)?;
    package.main["slides"][0]["note"]["paragrahps"] = json!([]);
    schema::load_pinned()?.validate(&package)?;
    assert!(package.assert_all_references_resolve().is_err());
    Ok(())
}

#[test]
fn keyx_task12_note_probes() -> Result<(), Box<dyn Error>> {
    let previous_bytes = fixtures::task11_complete_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&previous_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "4b49d1e70cf9a90cf2e12aae82994008e481846fba6032d404a5b8475c6f8a75"
    );
    let previous = KeyxPackage::read(&previous_bytes)?;
    let original_notes_bytes = fixtures::task12_complete_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_notes_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "a40373bad1f301c4d3542d9c4f453eed352804ccd551cc41af2c8d139b23f1ca",
        "the complete slides 1-177 package must remain byte-identical"
    );
    let original_notes = KeyxPackage::read(&original_notes_bytes)?;
    let bytes = fixtures::default_note_style_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 181);
    assert_eq!(
        Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "12ce437ace0595dff8d7d9d850b263b40d10fca1602d38675efa2630dbf6c7d8",
        "the measured slides 1-181 package must remain byte-identical"
    );
    let mut original_main = package.main.clone();
    original_main["slides"]
        .as_array_mut()
        .unwrap()
        .truncate(177);
    assert_eq!(
        serde_json::to_vec(&original_main)?,
        serde_json::to_vec(&original_notes.main)?,
        "appending default-style probes must preserve all earlier slides and theme"
    );
    assert_eq!(
        serde_json::to_vec(&package.main["slides"].as_array().unwrap()[..169])?,
        serde_json::to_vec(&previous.main["slides"])?
    );
    assert_eq!(package.main["theme"], previous.main["theme"]);
    assert_eq!(
        &package.presets.as_array().unwrap()[..previous.presets.as_array().unwrap().len()],
        previous.presets.as_array().unwrap()
    );
    let mut before = ZipArchive::new(Cursor::new(&original_notes_bytes))?;
    let mut after = ZipArchive::new(Cursor::new(&bytes))?;
    assert_eq!(before.len(), after.len());
    for index in 0..before.len() {
        let mut entry = before.by_index(index)?;
        if entry.name() == "main.json" {
            continue;
        }
        let mut a = Vec::new();
        let mut b = Vec::new();
        entry.read_to_end(&mut a)?;
        after.by_name(entry.name())?.read_to_end(&mut b)?;
        assert_eq!(a, b, "existing {} changed", entry.name());
    }
    let expected: &[&[&str]] = &[
        &["One paragraph."],
        &["First", "", "Third"],
        &["  leading\tand trailing  "],
        &["日本語 😀 e\u{301}"],
        &["Same note style sample."],
        &["Same note style sample."],
        &[],
        &[""],
    ];
    for (index, (name, expected)) in fixtures::NOTE_PROBES.into_iter().zip(expected).enumerate() {
        let slide = &package.main["slides"][169 + index];
        assert_eq!(
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            name
        );
        let texts: Vec<_> = slide["note"]["paragraphs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["contents"][0]["run"]["string"].as_str().unwrap())
            .collect();
        assert_eq!(texts, *expected, "slide {}: {name}", 170 + index);
        for paragraph in slide["note"]["paragraphs"].as_array().unwrap() {
            let style = package
                .preset_properties(paragraph["style"]["preset_identifier"].as_str().unwrap())?;
            if index == 4 {
                assert_eq!(style["character_properties"]["font_name"], "Helvetica");
                assert_eq!(style["character_properties"]["font_size"], 24.0);
            } else {
                assert_eq!(style, &json!({}));
            }
        }
    }
    for (index, name) in fixtures::DEFAULT_NOTE_STYLE_PROBES.into_iter().enumerate() {
        let slide = &package.main["slides"][177 + index];
        assert_eq!(
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            name
        );
        let paragraphs = slide["note"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 1);
        assert_eq!(
            paragraphs[0]["contents"],
            json!([{"run":{"string":"Default style probe 日本語"}}])
        );
    }
    package.validate_probe(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_note_separator_probes_preserve_slides_1_through_181() -> Result<(), Box<dyn Error>> {
    let previous_bytes = fixtures::default_note_style_probe_package()?;
    let previous = KeyxPackage::read(&previous_bytes)?;
    let bytes = fixtures::task12_text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 185);
    let mut previous_main = package.main.clone();
    previous_main["slides"]
        .as_array_mut()
        .unwrap()
        .truncate(181);
    assert_eq!(
        serde_json::to_vec(&previous_main)?,
        serde_json::to_vec(&previous.main)?
    );
    assert_eq!(package.presets, previous.presets);
    let mut before = ZipArchive::new(Cursor::new(&previous_bytes))?;
    let mut after = ZipArchive::new(Cursor::new(&bytes))?;
    assert_eq!(before.len(), after.len());
    for index in 0..before.len() {
        let entry = before.by_index(index)?;
        if entry.name() == "main.json" {
            continue;
        }
        let copied = after.by_name(entry.name())?;
        let start = entry.data_start() as usize;
        let end = start + entry.compressed_size() as usize;
        let copied_start = copied.data_start() as usize;
        let copied_end = copied_start + copied.compressed_size() as usize;
        assert_eq!(
            previous_bytes[start..end],
            bytes[copied_start..copied_end],
            "raw ZIP entry {} changed",
            entry.name()
        );
    }
    let expected: &[&[&str]] = &[
        &["A\u{2028}B"],
        &["A\u{000B}B"],
        &["A\u{0001}B\u{007F}C"],
        &["A", "B"],
    ];
    for (index, (name, expected)) in fixtures::NOTE_SEPARATOR_PROBES
        .into_iter()
        .zip(expected)
        .enumerate()
    {
        let slide = &package.main["slides"][181 + index];
        assert_eq!(
            slide["identifier"],
            format!("notes-probe-slide-{}", 182 + index)
        );
        assert_eq!(
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            name
        );
        let paragraphs = slide["note"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), expected.len());
        for (paragraph, expected) in paragraphs.iter().zip(*expected) {
            assert!(paragraph.get("style").is_none());
            assert_eq!(paragraph["contents"], json!([{"run":{"string":expected}}]));
        }
    }
    for index in [181, 182] {
        let error = package
            .note_text(index)
            .expect_err("raw separator is probe-only");
        assert!(error.to_string().contains("separator"), "{error}");
    }
    assert_eq!(
        package.note_text(183)?.as_deref(),
        Some("A\u{0001}B\u{007F}C")
    );
    assert_eq!(package.note_text(184)?.as_deref(), Some("A\nB"));
    package.validate_probe(&schema::load_pinned()?)?;
    fixtures::retain("text-probe.keyx", &fixtures::text_probe_package()?)?;
    Ok(())
}

#[test]
fn keyx_backgrounds() -> Result<(), Box<dyn Error>> {
    let fixture = fixtures::backgrounds_fixture()?;
    let package = KeyxPackage::read(&fixture.output.bytes)?;
    assert_ne!(fixture.captures[0], fixture.captures[1]);
    assert_eq!(package.layout_count(), 2);
    let derived = fixture.derived.pages();
    assert!(derived[0].background().is_none());
    assert!(
        derived[1].background().is_none(),
        "derivation compares decoded pixels"
    );
    assert!(derived[2].background().is_some());
    assert!(derived[3].background().is_none());
    for (index, page) in derived.iter().enumerate() {
        use peitho_core::export::measured::measure::DecorationOwnership;

        let native_fill = page.slots()[1].text_fragments().next().unwrap();
        assert_eq!(
            native_fill.box_style().ownership(),
            DecorationOwnership::Shape
        );
        assert!(native_fill.box_style().fill().is_some());
        assert_eq!(native_fill.decorations().len(), 1);
        let captured_decoration = page.slots()[2].content_fragments().next().unwrap();
        assert_eq!(
            captured_decoration.box_style().ownership(),
            DecorationOwnership::Background
        );
        assert!(captured_decoration.box_style().border().is_some());

        let slide = &package.main["slides"][index];
        let layout = &package.main["theme"]["slide_layouts"][usize::from(index == 3)];
        let background = &layout["background"]["standard"]["image"];
        assert_eq!(background["technique"], "stretch");
        let expected = if index == 3 {
            &fixture.captures[3]
        } else {
            &fixture.captures[0]
        };
        assert_eq!(package.picture_bytes(background)?, expected);
        assert_eq!(
            slide.get("background").is_some(),
            page.background().is_some()
        );
        if let Some(png) = page.background() {
            let image = &slide["background"]["standard"]["image"];
            assert_eq!(image["technique"], "stretch");
            assert_eq!(package.picture_bytes(image)?, png.as_slice());
            assert_eq!(package.picture_bytes(image)?, fixture.captures[2]);
        }
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(
            objects.len(),
            5,
            "only two native paints, two texts and one picture"
        );
        let shapes: Vec<_> = objects
            .iter()
            .filter_map(|object| object["object"].get("shape"))
            .collect();
        assert_eq!(shapes.len(), 2);
        for (shape, expected) in shapes.iter().zip([
            json!({"position":{"x":30.0,"y":165.0},"size":{"width":450.0,"height":45.0}}),
            json!({"position":{"x":30.0,"y":206.25},"size":{"width":450.0,"height":1.5}}),
        ]) {
            assert_eq!(shape["geometry"], expected);
        }
        assert!(
            shapes.iter().all(|shape| shape["geometry"]
                != json!({"position":{"x":675.0,"y":300.0},"size":{"width":240.0,"height":135.0}})),
            "the background-owned picture border must not emit a shape"
        );
        assert!(objects[..2]
            .iter()
            .all(|o| o["object"].get("shape").is_some()));
        assert!(
            objects[2..]
                .iter()
                .all(|o| o["object"].get("shape").is_none()),
            "background-owned picture paint must not be duplicated"
        );
        assert_eq!(layout["contents"].as_array().unwrap().len(), 3);
    }
    assert_eq!(package.data_entries_with_bytes(&fixture.captures[0]), 1);
    assert_eq!(
        package.data_entries_with_bytes(&fixture.captures[2]),
        1,
        "layout background and slide override share the single registry"
    );
    assert_eq!(
        package.data_entries_with_bytes(&fixture.captures[1]),
        0,
        "an inherited capture's alternate encoding is unused"
    );
    package.validate_emitted(&schema::load_pinned()?)?;
    fixtures::retain("backgrounds.keyx", &fixture.output.bytes)?;
    Ok(())
}

#[test]
fn keyx_backgrounds_reveal_steps_keep_overrides_per_page() -> Result<(), Box<dyn Error>> {
    let fixture = fixtures::step_backgrounds_fixture()?;
    let package = KeyxPackage::read(&fixture.output.bytes)?;
    assert_eq!((package.layout_count(), package.slide_count()), (1, 3));
    assert_eq!(fixture.derived.pages().len(), 3);
    let layout_background =
        &package.main["theme"]["slide_layouts"][0]["background"]["standard"]["image"];
    assert_eq!(
        package.picture_bytes(layout_background)?,
        fixture.captures[1]
    );
    for (step, page) in fixture.derived.pages().iter().enumerate() {
        assert_eq!(page.page().key, "background-steps");
        assert_eq!(page.page().step, step);
        let slide = &package.main["slides"][step];
        assert_eq!(
            slide["layout"],
            package.main["theme"]["slide_layouts"][0]["identifier"]
        );
        if step == 0 {
            let derived_png = page.background().expect("first step derives an override");
            assert_eq!(derived_png.as_slice(), fixture.captures[0]);
            let image = &slide["background"]["standard"]["image"];
            assert_eq!(image["technique"], "stretch");
            assert_eq!(package.picture_bytes(image)?, derived_png.as_slice());
        } else {
            assert!(
                page.background().is_none(),
                "step {step} inherits the layout"
            );
            assert!(slide.get("background").is_none(), "step {step}");
        }
    }
    package.validate_emitted(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_background_checker_rejects_mutations() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::layout_binding_package()?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    let image =
        original.main["theme"]["slide_layouts"][0]["background"]["standard"]["image"].clone();
    let solid = json!({"rgba":{"color_space":"srgb","red":0.2,"green":0.4,"blue":0.6,"alpha":1.0}});
    for root in ["/theme/slide_layouts/0/background", "/slides/0/background"] {
        for (background, rule) in [
            (json!(null), "background"),
            (json!({}), "standard"),
            (json!({"standard":null}), "fill"),
            (json!({"standard":{}}), "fill"),
            (
                json!({"standard":{"image":image},"standrad":{}}),
                "background field",
            ),
            (json!({"standard":{"image":image,"color":solid}}), "fill"),
            (json!({"standard":{"gradient":{}}}), "fill"),
            (json!({"standard":{"colour":solid}}), "fill"),
            (
                json!({"standard":{"image":{"resource":image["resource"],"technique":"scale_to_fill"}}}),
                "stretch",
            ),
            (
                json!({"standard":{"image":{"resource":image["resource"],"technique":"strech"}}}),
                "stretch",
            ),
            (
                json!({"standard":{"image":{"resource":image["resource"]}}}),
                "stretch",
            ),
            (
                json!({"standard":{"image":{"resource":image["resource"],"technique":null}}}),
                "stretch",
            ),
            (
                json!({"standard":{"image":{"resource":image["resource"],"technique":"stretch","scale_percent":100}}}),
                "image fill field",
            ),
            (
                json!({"standard":{"image":{"resource":{},"technique":"stretch"}}}),
                "indirect",
            ),
            (
                json!({"standard":{"image":{"resource":{"indirect":{"filename":"missing.png"}},"technique":"stretch"}}}),
                "does not resolve",
            ),
            (
                json!({"standard":{"image":{"resource":{"indirect":{"filename":"../resource.png"}},"technique":"stretch"}}}),
                "flat",
            ),
            (
                json!({"standard":{"image":{"resource":{"indirect":{"filename":image["resource"]["indirect"]["filename"],"extra":true}},"technique":"stretch"}}}),
                "resource field",
            ),
            (
                json!({"standard":{"color":{"rgba":{"color_space":"srgb","red":-0.1,"green":0.4,"blue":0.6,"alpha":1.0}}}}),
                "colour",
            ),
            (
                json!({"standard":{"color":{"rgba":{"color_space":"srgb","red":0.2,"green":0.4,"blue":0.6}}}}),
                "colour",
            ),
            (
                json!({"standard":{"color":{"rgba":{"color_space":"srgb","red":0.2,"green":0.4,"blue":0.6,"alpha":0.5}}}}),
                "colour",
            ),
            (
                json!({"standard":{"color":{"rgba":{"color_space":"display_p3","red":0.2,"green":0.4,"blue":0.6,"alpha":1.0}}}}),
                "colour",
            ),
            (
                json!({"standard":{"color":{"rgba":{"color_space":"srgb","red":0.2,"green":0.4,"blue":0.6,"alpha":1.0,"extra":true}}}}),
                "colour",
            ),
        ] {
            let mut package = KeyxPackage::read(&bytes)?;
            let (parent, field) = root.rsplit_once('/').unwrap();
            package.main.pointer_mut(parent).unwrap()[field] = background;
            let message = package
                .assert_all_references_resolve()
                .expect_err("accepted broken background")
                .to_string();
            assert!(
                message.contains(&format!("main.json#{root}")) && message.contains(rule),
                "{root} ({rule}): {message}"
            );
        }
        let mut package = KeyxPackage::read(&bytes)?;
        let (parent, field) = root.rsplit_once('/').unwrap();
        package.main.pointer_mut(parent).unwrap()[field] = json!({"standard":{"color":solid}});
        package.assert_all_references_resolve()?;
    }
    Ok(())
}

#[test]
fn keyx_background_checker_requires_every_emitted_layout_background() -> Result<(), Box<dyn Error>>
{
    let bytes = fixtures::layout_binding_package()?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    original.assert_all_references_resolve()?;
    for index in 0..original.layout_count() {
        let mut package = KeyxPackage::read(&bytes)?;
        package.main["theme"]["slide_layouts"][index]
            .as_object_mut()
            .unwrap()
            .remove("background")
            .expect("the production layout has a background");
        let message = package
            .assert_all_references_resolve()
            .expect_err("accepted an emitted layout without a background")
            .to_string();
        assert!(
            message.contains(&format!(
                "main.json#/theme/slide_layouts/{index}/background"
            )),
            "{message}"
        );
    }
    // Probe layouts may deliberately omit backgrounds.
    KeyxPackage::read(&fixtures::minimal_title_package()?)?
        .validate_probe(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_background_property_probe() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::background_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!((package.layout_count(), package.slide_count()), (2, 10));
    for index in 0..10 {
        assert_eq!(
            package.main["slides"][index].get("background").is_some(),
            !matches!(index, 0 | 2)
        );
    }
    package.validate_emitted(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_task11_background_probes() -> Result<(), Box<dyn Error>> {
    let previous_bytes = fixtures::task10_complete_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&previous_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "254b229454cd1336abfe3e0a95f971104c70c936d2095d2f89fcb70f631fff0f"
    );
    let previous = KeyxPackage::read(&previous_bytes)?;
    let bytes = fixtures::task11_complete_text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 169);
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..159],
        previous.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..previous.layout_count()],
        previous.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(package.presets, previous.presets);
    let mut before = ZipArchive::new(Cursor::new(&previous_bytes))?;
    let mut after = ZipArchive::new(Cursor::new(&bytes))?;
    for index in 0..before.len() {
        let mut original = before.by_index(index)?;
        if original.name() == "main.json" {
            continue;
        }
        let mut a = Vec::new();
        let mut b = Vec::new();
        original.read_to_end(&mut a)?;
        after.by_name(original.name())?.read_to_end(&mut b)?;
        assert_eq!(
            a,
            b,
            "existing {} must stay byte-identical",
            original.name()
        );
    }
    let image_layout = package.layout_named("background-probe-image")?;
    let solid_layout = package.layout_named("background-probe-solid")?;
    assert_eq!(
        image_layout["background"]["standard"]["image"]["technique"],
        "stretch"
    );
    assert_eq!(
        solid_layout["background"],
        json!({"standard":{"color":{"rgba":{
        "color_space":"srgb","red":0.2,"green":0.4,"blue":0.6,"alpha":1.0}}}})
    );
    for (index, name) in fixtures::BACKGROUND_PROBES.into_iter().enumerate() {
        let slide = &package.main["slides"][159 + index];
        assert_eq!(
            slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            name
        );
        assert_eq!(
            &slide["layout"],
            if index == 2 {
                &solid_layout["identifier"]
            } else {
                &image_layout["identifier"]
            }
        );
        assert_eq!(slide.get("background").is_some(), !matches!(index, 0 | 2));
        if index == 2 {
            continue;
        }
        if index == 3 {
            assert_eq!(
                slide["background"]["standard"]["color"]["rgba"],
                json!({
                "color_space":"srgb","red":0.9,"green":0.6,"blue":0.2,"alpha":1.0})
            );
            continue;
        }
        let background = slide
            .get("background")
            .unwrap_or(&image_layout["background"]);
        let image = &background["standard"]["image"];
        let technique = match index {
            4 => "natural_size",
            5 => "scale_to_fill",
            6 => "scale_to_fit",
            7 => "tile",
            _ => "stretch",
        };
        assert_eq!(image["technique"], technique);
        assert_eq!(
            image.get("scale_percent"),
            matches!(index, 4 | 7).then_some(&json!(100))
        );
        let data = package.picture_bytes(image)?;
        let mut reader = png::Decoder::new(Cursor::new(data)).read_info()?;
        let (width, height) = match index {
            8 => (1920, 1080),
            9 => (480, 270),
            _ => (960, 540),
        };
        assert_eq!((reader.info().width, reader.info().height), (width, height));
        let mut pixels = vec![0; reader.output_buffer_size().ok_or("PNG too large")?];
        reader.next_frame(&mut pixels)?;
        if index != 1 {
            for (x, y, color) in [
                (10, 10, [255, 0, 0]),
                (950, 10, [0, 255, 0]),
                (10, 530, [0, 0, 255]),
                (950, 530, [255, 255, 0]),
            ] {
                let offset = ((y * height / 540 * width + x * width / 960) * 3) as usize;
                assert_eq!(pixels[offset..offset + 3], color, "{name} corner");
            }
        }
    }
    assert_ne!(
        package.main["slides"][160]["background"],
        image_layout["background"]
    );
    package.validate_probe(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_task10_picture_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    fixtures::retain("text-probe.keyx", &bytes)?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 242, "all number override probes");
    let stable_slides = serde_json::to_vec(&package.main["slides"].as_array().unwrap()[..159])?;
    assert_eq!(
        Sha256::digest(&stable_slides)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "791d38d52c25bafdb4a29a45c52484aa3436b646248f797e14ac1e7a05f206a3",
        "slides 1-159 must remain byte-stable"
    );
    package.validate_probe(&schema::load_pinned()?)?;
    let stable_slides = serde_json::to_vec(&package.main["slides"].as_array().unwrap()[..152])?;
    assert_eq!(
        Sha256::digest(&stable_slides)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "c6c40225f7cadd934d68be2add1317bdf46a627a221e5ba8b509d9c79887632b",
        "Measurement 3 slides 1-152 must remain byte-stable"
    );
    let previous_bytes = fixtures::task9_complete_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&previous_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "a600730d8e643759aa83b69e322c6105387f8543df6227c027222e818a8ad64b"
    );
    let previous = KeyxPackage::read(&previous_bytes)?;
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..128],
        previous.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..128],
        previous.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..previous.presets.as_array().unwrap().len()],
        previous.presets.as_array().unwrap()
    );
    let pictures = |index: usize| {
        package.main["slides"][128 + index]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["object"].get("image"))
            .collect::<Vec<_>>()
    };
    for (i, name) in fixtures::PICTURE_PROBES.iter().enumerate() {
        let slide = &package.main["slides"][128 + i];
        assert_eq!(
            pictures(i).len(),
            match i {
                13 => 2,
                23 | 24 | 26 => 0,
                _ => 1,
            },
            "{name}"
        );
        let label = slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|o| o["object"].get("textbox"))
            .unwrap();
        assert_eq!(
            label["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
            *name
        );
        assert_eq!(label["geometry"]["position"], json!({"x":20.0,"y":20.0}));
    }
    let frame =
        |w: f64, h: f64| json!({"position":{"x":100.0,"y":120.0},"size":{"width":w,"height":h}});
    assert_eq!(pictures(0)[0]["geometry"], frame(400.0, 200.0));
    assert_eq!(pictures(1)[0]["geometry"], frame(200.0, 100.0));
    assert_eq!(pictures(2)[0]["geometry"], frame(300.0, 200.0));
    assert!(pictures(2)[0].get("mask").is_none());
    assert_eq!(
        pictures(3)[0]["geometry"],
        json!({"position":{"x":0.0,"y":120.0},"size":{"width":400.0,"height":200.0}})
    );
    assert_eq!(pictures(3)[0]["mask"]["geometry"], frame(200.0, 200.0));
    assert!(pictures(7)[0]["mask"]["path"]["bezier"]["path"]
        .as_str()
        .unwrap()
        .starts_with("M 20 "));
    assert!(pictures(8)[0]["mask"]["path"]["bezier"]["path"]
        .as_str()
        .unwrap()
        .starts_with("M 40 "));
    assert_eq!(pictures(9)[0]["opacity"], 0.5);
    assert_eq!(pictures(13)[0]["resource"], pictures(13)[1]["resource"]);
    assert_eq!(
        package.data_entries_with_bytes(&fixtures::picture_grid_png(false)?),
        1
    );
    assert_eq!(
        package.data_entries_with_bytes(&source_support::fixture_image_bytes("native.jpg")),
        1
    );
    assert_eq!(
        package.data_entries_with_bytes(&fixtures::animated_probe_gif()),
        1
    );
    assert_eq!(pictures(14)[0]["is_placeholder"], true);
    assert_eq!(pictures(14)[0]["geometry"], frame(400.0, 200.0));
    assert_eq!(pictures(15)[0]["is_placeholder"], true);
    assert_eq!(
        pictures(15)[0]["geometry"],
        json!({"position":{"x":160.0,"y":180.0},"size":{"width":300.0,"height":150.0}})
    );
    assert_eq!(
        package.main["slides"][142]["layout"],
        package.main["slides"][143]["layout"]
    );
    assert_eq!(
        pictures(16)[0]["description"],
        "32 colored cells with a black outer border."
    );
    assert!(pictures(18)[0]["mask"].get("geometry").is_none());
    assert!(pictures(19)[0].get("mask").is_none());
    assert!(pictures(19)[0].get("instant_alpha_path").is_some());
    assert!(pictures(21)[0]["mask"]["path"]["bezier"]
        .get("space")
        .is_some());
    let movie = &package.main["slides"][151]["contents"][1]["object"]["movie"];
    assert_eq!(movie["geometry"], pictures(12)[0]["geometry"]);
    assert_eq!(movie["resource"], pictures(12)[0]["resource"]);
    assert_eq!(
        movie["playback_options"],
        json!({"loop_option":"repeating","volume":0})
    );
    assert_eq!(movie["poster_time"], json!({"seconds":0}));
    assert_eq!(movie["stroke"], "empty");
    assert_eq!(movie["aspect_ratio_locked"], true);
    assert!(movie.get("mask").is_none());
    let static_placeholder = |owner: &serde_json::Value| {
        owner["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|o| {
                o["placeholder_info"]["tagged"] == "image" && o["object"].get("image").is_some()
            })
            .count()
    };
    for index in 152..155 {
        let slide = &package.main["slides"][index];
        let layout = package.main["theme"]["slide_layouts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["identifier"] == slide["layout"])
            .unwrap();
        assert_eq!(
            static_placeholder(layout),
            1,
            "all controls have a tagged static layout sample"
        );
        assert_eq!(static_placeholder(slide), usize::from(index == 153));
        let object = slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["object"].get("movie").is_some())
            .unwrap();
        assert_eq!(
            object["source_kind"],
            if index == 154 { "placeholder" } else { "user" }
        );
        assert_eq!(
            object.get("placeholder_info"),
            (index == 154).then_some(&json!({"tagged":"image"}))
        );
        assert_eq!(
            object["object"]["movie"]["geometry"],
            pictures(12)[0]["geometry"]
        );
        assert_eq!(
            object["object"]["movie"]["playback_options"]["plays_across_slides"],
            false
        );
    }
    Ok(())
}

#[test]
fn keyx_review_picture_probes_follow_production_layout_samples() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 242);
    package.validate_probe(&schema::load_pinned()?)?;
    let layout_for = |slide: &serde_json::Value| {
        package.main["theme"]["slide_layouts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["identifier"] == slide["layout"])
            .unwrap()
    };
    let movie_slide = &package.main["slides"][155];
    let still_slide = &package.main["slides"][156];
    assert_eq!(movie_slide["layout"], still_slide["layout"]);
    let sample = layout_for(movie_slide)["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["object"].get("movie").is_some())
        .ok_or("movie layout sample missing")?;
    package.assert_picture_object(sample, Some("image"), "movie layout sample")?;
    for (slide, kind) in [(movie_slide, "movie"), (still_slide, "image")] {
        let picture = slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|o| o["object"].get(kind).is_some())
            .ok_or("placeholder fill missing")?;
        package.assert_picture_object(picture, Some("image"), "movie-sample fill")?;
        assert_eq!(
            picture["object"][kind]["geometry"],
            sample["object"]["movie"]["geometry"]
        );
        assert_eq!(
            picture["object"][kind]["geometry"],
            json!({"position":{"x":100.0,"y":120.0},"size":{"width":400.0,"height":200.0}})
        );
        if kind == "movie" {
            assert_eq!(
                picture["object"][kind]["resource"],
                sample["object"]["movie"]["resource"]
            );
        }
    }
    // Slide 153 already covers the still sample with no picture filling its slot.
    let empty_slide = &package.main["slides"][152];
    assert!(layout_for(empty_slide)["contents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["object"].get("image").is_some()
            && o["placeholder_info"] == json!({"tagged":"image"})));
    assert!(empty_slide["contents"]
        .as_array()
        .unwrap()
        .iter()
        .all(|o| o["source_kind"] != "placeholder"
            || o["object"]
                .get("image")
                .or_else(|| o["object"].get("movie"))
                .is_none()));
    let apng_slide = &package.main["slides"][157];
    let pictures: Vec<_> = apng_slide["contents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| {
            o["object"]
                .get("image")
                .or_else(|| o["object"].get("movie"))
                .is_some()
        })
        .collect();
    assert_eq!(pictures.len(), 1);
    let error = package
        .assert_picture_object(pictures[0], None, "free APNG")
        .expect_err("the measured APNG-as-image negative control must be rejected")
        .to_string();
    assert!(
        error.contains("/object/image/resource/indirect/filename")
            && error.contains("single-frame"),
        "{error}"
    );
    assert_eq!(
        pictures[0]["object"]["image"]["geometry"],
        json!({"position":{"x":100.0,"y":120.0},"size":{"width":400.0,"height":200.0}})
    );
    let png = package.picture_bytes(&pictures[0]["object"]["image"])?;
    let apng_movie_slide = &package.main["slides"][158];
    assert_eq!(apng_movie_slide["identifier"], "text-probe-slide-159");
    assert_eq!(apng_movie_slide["layout"], apng_slide["layout"]);
    assert_eq!(apng_movie_slide["contents"].as_array().unwrap().len(), 2);
    assert_eq!(
        apng_movie_slide["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]["contents"]
            [0]["run"]["string"],
        "p18b-apng-as-movie"
    );
    let mut expected = package.main["slides"][151]["contents"][1].clone();
    expected["object"]["movie"]["resource"] = pictures[0]["object"]["image"]["resource"].clone();
    assert_eq!(apng_movie_slide["contents"][1], expected);
    let movie = &apng_movie_slide["contents"][1]["object"]["movie"];
    assert!(movie["resource"]["indirect"]["filename"]
        .as_str()
        .unwrap()
        .ends_with(".png"));
    assert_eq!(package.picture_bytes(movie)?, png);
    let decoder = png::Decoder::new(Cursor::new(png));
    let mut reader = decoder.read_info()?;
    assert_eq!(
        reader.info().animation_control.as_ref().unwrap().num_frames,
        2
    );
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let first = reader.next_frame(&mut pixels)?;
    assert!(pixels[..first.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| *p == [255, 0, 0, 255]));
    let second = reader.next_frame(&mut pixels)?;
    assert!(pixels[..second.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| *p == [0, 0, 255, 255]));
    Ok(())
}

#[test]
fn keyx_pictures_and_fallbacks() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    let (output, derived) = fixtures::pictures_package_with_derivation()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schemas)?;
    assert_derived_pictures(&package, &derived)?;
    let images: Vec<_> = package.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["object"].get("image").is_some())
        .collect();
    assert_eq!(
        images.len(),
        7,
        "math, PNG/JPEG/GIF, SVG/WebP captures, repeated PNG"
    );
    assert_eq!(images[1]["source_kind"], "placeholder");
    assert_eq!(images[2]["source_kind"], "user");
    assert_eq!(images[1]["placeholder_info"], json!({"tagged":"image"}));
    assert_eq!(images[1]["object"]["image"]["opacity"], 0.33333);
    assert_eq!(images[1]["object"]["image"]["description"], "PNG");
    for name in ["native.png", "native.jpg", "native.gif"] {
        assert_eq!(
            package.data_entries_with_bytes(&source_support::fixture_image_bytes(name)),
            1,
            "{name}"
        );
    }
    assert_eq!(output.bytes, fixtures::pictures_package()?.bytes);
    let overridden = package.main["slides"][2]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["placeholder_info"]["tagged"] == "image")
        .unwrap();
    assert_eq!(overridden["source_kind"], "placeholder");
    assert_eq!(
        overridden["object"]["image"]["geometry"],
        json!({"position":{"x":60.0,"y":315.0},"size":{"width":112.5,"height":75.0}})
    );
    let painted = fixtures::pictures_painting_package()?;
    let painted = KeyxPackage::read(&painted.bytes)?;
    painted.validate_emitted(&schemas)?;
    let image = painted.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["placeholder_info"]["tagged"] == "image")
        .unwrap();
    let image = &image["object"]["image"];
    assert_eq!(
        image["mask"]["geometry"]["position"],
        json!({"x":286941.0/12700.0,"y":4288631.0/12700.0})
    );
    assert_eq!(
        image["mask"]["geometry"]["size"],
        json!({"width":75.37503937007874,"height":37.68748031496063})
    );
    assert!(image["mask"]["path"]["bezier"]["path"]
        .as_str()
        .unwrap()
        .starts_with("M "));
    let layout_sample = &painted.main["theme"]["slide_layouts"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["placeholder_info"]["tagged"] == "image")
        .unwrap()["object"]["image"];
    assert!(
        layout_sample.get("mask").is_none(),
        "mask belongs to the slide image"
    );
    let jpeg = KeyxPackage::read(&fixtures::jpeg_only_package()?.bytes)?;
    assert_eq!(
        jpeg.data_entries_with_bytes(&source_support::fixture_image_bytes("native.png")),
        0,
        "layout placeholder must use its actual resource, without a synthetic sample"
    );
    for fixture in fixtures::picture_fallback_fixtures()? {
        assert_eq!(
            fixture.output.diagnostics, fixture.shared,
            "shared reasons, locations and deduplication must stay unchanged"
        );
        let package = KeyxPackage::read(&fixture.output.bytes)?;
        package.validate_emitted(&schemas)?;
        assert_derived_rasters(&package, &fixture)?;
    }
    fixtures::retain("pictures.keyx", &output.bytes)?;
    Ok(())
}

fn assert_derived_rasters(
    package: &KeyxPackage,
    fixture: &fixtures::FallbackFixture,
) -> Result<(), Box<dyn Error>> {
    // Match captures within their own step page, retaining duplicate resources.
    assert_eq!(package.slide_count(), fixture.picture_counts.len());
    for ((slide, rasters), expected_count) in package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .zip(&fixture.rasters)
        .zip(&fixture.picture_counts)
    {
        let pictures: Vec<_> = slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["object"].get("image"))
            .collect();
        assert_eq!(
            pictures.len(),
            *expected_count,
            "an image disappeared from a step page"
        );
        for (png, frame) in rasters {
            let matching: Vec<_> = pictures
                .iter()
                .filter(|image| package.picture_bytes(image).unwrap() == png)
                .collect();
            let expected = rasters.iter().filter(|(bytes, _)| bytes == png).count();
            assert_eq!(
                matching.len(),
                expected,
                "captured image count on this step page"
            );
            let expected_frame_count = rasters
                .iter()
                .filter(|(bytes, geometry)| bytes == png && geometry == frame)
                .count();
            assert_eq!(
                matching
                    .iter()
                    .filter(|image| image["geometry"] == *frame)
                    .count(),
                expected_frame_count
            );
            for image in matching {
                assert!(
                    image.get("opacity").is_none(),
                    "capture already baked opacity"
                );
                assert!(
                    image.get("mask").is_none(),
                    "capture already baked crop/corners"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_raster_checker_detects_a_duplicate_dropped_from_one_step() -> Result<(), Box<dyn Error>> {
    let fixtures = fixtures::picture_fallback_fixtures()?;
    let fixture = &fixtures[0];
    let mut package = KeyxPackage::read(&fixture.output.bytes)?;
    assert_derived_rasters(&package, fixture)?;
    assert!(
        fixture.rasters[0]
            .iter()
            .any(|(png, _)| fixture.rasters[1].iter().any(|(other, _)| png == other)),
        "fixture must repeat a PNG on two step pages"
    );
    let contents = package.main["slides"][1]["contents"]
        .as_array_mut()
        .unwrap();
    let dropped = contents
        .iter()
        .position(|o| o["object"].get("image").is_some())
        .unwrap();
    contents.remove(dropped);
    assert!(
        matches!(
            std::panic::catch_unwind(|| assert_derived_rasters(&package, fixture)),
            Err(_) | Ok(Err(_))
        ),
        "a missing duplicate passed the raster checker"
    );
    Ok(())
}

#[test]
fn keyx_asymmetric_crop_has_literal_geometry() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::gif_emission_package_with_effects(
        &source_support::fixture_image_bytes("native.gif"),
        true,
        json!({"l":0.1,"t":0.2,"r":0,"b":0.3}),
        0.0,
    )?
    .bytes;
    let package = KeyxPackage::read(&bytes)?;
    let image = package.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|o| o["object"].get("image"))
        .unwrap();
    assert_eq!(
        image["geometry"],
        json!({"position":{"x":55.55555555555555,"y":40.0},"size":{"width":444.44444444444446,"height":400.0}})
    );
    assert_eq!(
        image["mask"]["geometry"],
        json!({"position":{"x":100.0,"y":120.0},"size":{"width":400.0,"height":200.0}})
    );
    package.assert_all_references_resolve()?;
    Ok(())
}

fn assert_derived_pictures(
    package: &KeyxPackage,
    derived: &peitho_core::export::measured::layout::DerivedLayouts,
) -> Result<(), Box<dyn Error>> {
    assert_eq!(package.slide_count(), derived.pages().len());
    use peitho_core::export::measured::{
        design::Rect,
        layout::{ContentOverrides, PicturePlacement},
    };
    let points = |rect: Rect| {
        [
            f64::from(rect.x) / 12700.0,
            f64::from(rect.y) / 12700.0,
            f64::from(rect.width) / 12700.0,
            f64::from(rect.height) / 12700.0,
        ]
    };
    let frame = |value: &serde_json::Value| {
        [
            value["position"]["x"].as_f64().unwrap(),
            value["position"]["y"].as_f64().unwrap(),
            value["size"]["width"].as_f64().unwrap(),
            value["size"]["height"].as_f64().unwrap(),
        ]
    };
    let near = |actual: f64, expected: f64| {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}")
    };
    let mut report = Vec::new();
    for (page, slide) in derived
        .pages()
        .iter()
        .zip(package.main["slides"].as_array().unwrap())
    {
        let mut images = slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| {
                o["object"]
                    .get("image")
                    .or_else(|| o["object"].get("movie"))
                    .map(|picture| (o, picture))
            });
        for slot in page.slots() {
            for fragment in slot.content_fragments() {
                let (placement, crop, adjustment, picture, raster) = match fragment.content() {
                    ContentOverrides::Table { .. } => continue,
                    ContentOverrides::Picture {
                        frame,
                        crop,
                        corner,
                        picture,
                        ..
                    } => (*frame, *crop, corner.get(), Some(picture), false),
                    ContentOverrides::Raster {
                        placement, picture, ..
                    } => (*placement, None, 0, picture.as_ref(), true),
                };
                let (object, image) = images.next().ok_or("missing derived picture")?;
                let movie = object["object"].get("movie").is_some();
                let apng = page.page().key.as_str() == "pictures-animated-png";
                assert_eq!(
                    movie,
                    apng || page.page().key.as_str() == "pictures-animated"
                );
                let inherited = matches!(picture, Some(PicturePlacement::Placeholder { .. }));
                let visible = points(match picture {
                    Some(PicturePlacement::Placeholder { transform, .. }) => transform
                        .unwrap_or_else(|| {
                            derived
                                .design()
                                .layouts()
                                .next()
                                .unwrap()
                                .placeholders()
                                .iter()
                                .find(|p| &p.name == slot.name())
                                .unwrap()
                                .frame
                        }),
                    Some(PicturePlacement::Free { frame, .. }) => *frame,
                    None => placement,
                });
                package.assert_picture_object(
                    object,
                    inherited.then_some(slot.name().as_str()),
                    "derived picture",
                )?;
                assert_eq!(object["source_kind"] == "placeholder", inherited);
                if movie {
                    assert!(crop.is_none() && adjustment == 0);
                    assert!(image.get("is_placeholder").is_none());
                    assert_eq!(image["opacity"], 0.5);
                    assert_eq!(
                        image["description"],
                        if apng {
                            "Red and blue animated PNG"
                        } else {
                            "Red and blue animated GIF"
                        }
                    );
                    assert_eq!(
                        image["playback_options"],
                        json!({"loop_option":"repeating", "plays_across_slides":false, "volume":0})
                    );
                    assert_eq!(image["title_is_positioned_on_top"], true);
                    assert_eq!(
                        package.picture_bytes(image)?,
                        if apng {
                            fixtures::animated_probe_png()?
                        } else {
                            fixtures::animated_probe_gif()
                        }
                    );
                } else {
                    assert_eq!(image["is_placeholder"], inherited);
                }
                // Independent oracle: start from the fixture's *derived*
                // fractions and short-side adjustment, never the Keyx mapper.
                let fractions = crop.map_or([0.0; 4], |c| {
                    c.sides().map(|v| f64::from(v.get()) / 100000.0)
                });
                let [left, top, right, bottom] = fractions;
                let [x, y, w, h] = visible;
                let whole_w = w / (1.0 - left - right);
                let whole_h = h / (1.0 - top - bottom);
                let expected = [x - left * whole_w, y - top * whole_h, whole_w, whole_h];
                for (actual, expected) in frame(&image["geometry"]).into_iter().zip(expected) {
                    near(actual, expected);
                }
                let radius = w.min(h) * f64::from(adjustment) / 100000.0;
                if crop.is_some() || radius > 0.0 {
                    for (actual, expected) in
                        frame(&image["mask"]["geometry"]).into_iter().zip(visible)
                    {
                        near(actual, expected);
                    }
                    if radius > 0.0 {
                        let tokens: Vec<_> = image["mask"]["path"]["bezier"]["path"]
                            .as_str()
                            .unwrap()
                            .split_whitespace()
                            .collect();
                        near(tokens[1].parse()?, radius);
                        let arcs: Vec<_> = tokens.windows(3).filter(|v| v[0] == "A").collect();
                        assert_eq!(arcs.len(), 4);
                        for arc in arcs {
                            near(arc[1].parse()?, radius);
                            near(arc[2].parse()?, radius);
                        }
                    } else {
                        assert!(image["mask"].get("path").is_none());
                    }
                } else {
                    assert!(image.get("mask").is_none());
                }
                let filename = image["resource"]["indirect"]["filename"].as_str().unwrap();
                report.push(json!({"page":page.page().key,"slot":slot.name().as_str(),
                    "location":fragment.location().to_string(),"kind":if apng { "movie PNG" } else if movie { "movie GIF" } else if raster { "raster PNG" } else { filename.rsplit('.').next().unwrap() },
                    "derived_frame_pt":visible,"crop_ltrb":fractions,"corner_adjustment":adjustment,
                    "radius_pt":radius,"geometry":image["geometry"],"mask":image.get("mask")}));
            }
        }
        assert!(images.next().is_none(), "unexpected emitted picture");
    }
    assert_eq!(report.len(), 23);
    fixtures::retain(
        "pictures-objects.json",
        &serde_json::to_vec_pretty(&report)?,
    )?;
    Ok(())
}

#[test]
fn keyx_animated_gifs_use_movies_and_follow_the_loop_extension() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for first in [true, false] {
        for (count, expected) in [
            (None, "none"),
            (Some(0), "repeating"),
            (Some(1), "none"),
            (Some(2), "none"),
            (Some(256), "none"),
            (Some(u16::MAX), "none"),
        ] {
            let animated = fixtures::animated_probe_gif_with_loop(count);
            let output = fixtures::gif_emission_package(&animated, first)?;
            let package = KeyxPackage::read(&output.bytes)?;
            package.validate_emitted(&schemas)?;
            let object = package.main["slides"][0]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["object"].get("movie").is_some())
                .ok_or("movie missing")?;
            let movie = &object["object"]["movie"];
            assert_eq!(
                object["source_kind"],
                if first { "placeholder" } else { "user" }
            );
            if first {
                assert_eq!(object["placeholder_info"], json!({"tagged":"image"}));
                let layout_sample = package.main["theme"]["slide_layouts"][0]["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["placeholder_info"]["tagged"] == "image")
                    .ok_or("tagged layout movie missing")?;
                assert!(layout_sample["object"].get("movie").is_some());
            } else {
                assert!(object.get("placeholder_info").is_none());
            }
            assert_eq!(
                movie["geometry"],
                json!({"position":{"x":100.0,"y":120.0},"size":{"width":400.0,"height":200.0}})
            );
            assert_eq!(movie["opacity"], 0.5);
            assert_eq!(movie["description"], "GIF");
            assert_eq!(
                movie["playback_options"],
                json!({"loop_option":expected,"plays_across_slides":false,"volume":0})
            );
            assert_eq!(movie["poster_time"], json!({"seconds":0}));
            assert_eq!(movie["aspect_ratio_locked"], true);
            assert_eq!(movie["stroke"], "empty");
            assert_eq!(movie["title_is_positioned_on_top"], true);
            for field in ["mask", "is_placeholder", "title", "caption"] {
                assert!(movie.get(field).is_none(), "{field}");
            }
            assert_eq!(package.picture_bytes(movie)?, animated);
            assert_eq!(package.data_entries_with_bytes(&animated), 1);
            assert_eq!(
                output.bytes,
                fixtures::gif_emission_package(&animated, first)?.bytes
            );
        }
    }
    Ok(())
}

#[test]
fn keyx_animated_pngs_use_movies_in_image_slots() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for first in [true, false] {
        for (plays, expected_loop) in [(0, "repeating"), (3, "none"), (u32::MAX, "none")] {
            let animated = fixtures::animated_probe_png_with_plays(plays)?;
            let output = fixtures::png_emission_package(&animated, first)?;
            let package = KeyxPackage::read(&output.bytes)?;
            let object = package.main["slides"][0]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["object"].get("movie").is_some())
                .ok_or("APNG movie missing")?;
            let movie = &object["object"]["movie"];
            package.assert_picture_object(object, first.then_some("image"), "APNG movie")?;
            assert_eq!(
                object["source_kind"],
                if first { "placeholder" } else { "user" }
            );
            if first {
                assert_eq!(object["placeholder_info"], json!({"tagged":"image"}));
                let sample = package.main["theme"]["slide_layouts"][0]["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["placeholder_info"]["tagged"] == "image")
                    .ok_or("tagged APNG layout sample missing")?;
                assert!(sample["object"].get("movie").is_some());
                assert_eq!(sample["object"]["movie"]["resource"], movie["resource"]);
            } else {
                assert!(object.get("placeholder_info").is_none());
            }
            assert_eq!(
                movie["geometry"],
                json!({
                    "position":{"x":100.0,"y":120.0},"size":{"width":400.0,"height":200.0}
                })
            );
            assert_eq!(movie["opacity"], 0.5);
            assert_eq!(movie["description"], "PNG");
            assert_eq!(
                movie["playback_options"],
                json!({
                    "loop_option":expected_loop,"plays_across_slides":false,"volume":0
                })
            );
            assert!(movie["resource"]["indirect"]["filename"]
                .as_str()
                .unwrap()
                .ends_with(".png"));
            assert!(movie.get("mask").is_none());
            assert_eq!(package.picture_bytes(movie)?, animated);
            assert_eq!(package.data_entries_with_bytes(&animated), 1);
            package.validate_emitted(&schemas)?;
            assert_eq!(
                output.bytes,
                fixtures::png_emission_package(&animated, first)?.bytes
            );
        }
    }
    Ok(())
}

#[test]
fn keyx_png_export_counts_observed_frames_instead_of_declared_frames() -> Result<(), Box<dyn Error>>
{
    for plays in [0, 3] {
        let animated = fixtures::animated_probe_png_with_plays(plays)?;
        let control = animated.windows(4).position(|w| w == b"acTL").unwrap() - 4;
        let second_frame = animated.windows(4).rposition(|w| w == b"fcTL").unwrap() - 4;
        let mut declared_one_frame = animated.clone();
        declared_one_frame[control + 8..control + 12].copy_from_slice(&1u32.to_be_bytes());
        let mut one_frame = animated[..second_frame].to_vec();
        one_frame.extend_from_slice(&animated[animated.len() - 12..]);
        let mut late_control = animated.clone();
        let chunk: Vec<_> = late_control.drain(control..control + 20).collect();
        let end = late_control.len() - 12;
        late_control.splice(end..end, chunk);
        for (bytes, movie) in [
            (declared_one_frame.as_slice(), true),
            (&one_frame, false),
            (&late_control, false),
        ] {
            for first in [true, false] {
                let output = fixtures::png_emission_package(bytes, first)?;
                let package = KeyxPackage::read(&output.bytes)?;
                let object = package.main["slides"][0]["contents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| {
                        o["object"]
                            .get("movie")
                            .or_else(|| o["object"].get("image"))
                            .is_some_and(|p| package.picture_bytes(p).unwrap() == bytes)
                    })
                    .ok_or("PNG bytes disappeared")?;
                assert_eq!(
                    object["object"].get("movie").is_some(),
                    movie,
                    "{} bytes, first {first}",
                    bytes.len()
                );
                if movie {
                    assert_eq!(
                        object["object"]["movie"]["playback_options"]["loop_option"],
                        if plays == 0 { "repeating" } else { "none" }
                    );
                }
                package.assert_all_references_resolve()?;
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_animated_image_masks_fail_with_their_fragment_location() -> Result<(), Box<dyn Error>> {
    use peitho_core::keyx::test_support::ProbeError;
    let schemas = schema::load_pinned()?;
    for (extension, animated) in [
        ("gif", fixtures::animated_probe_gif()),
        ("png", fixtures::animated_probe_png()?),
    ] {
        let export = |bytes: &[u8], first, crop, radius| {
            if extension == "png" {
                fixtures::png_emission_package_with_effects(bytes, first, crop, radius)
            } else {
                fixtures::gif_emission_package_with_effects(bytes, first, crop, radius)
            }
        };
        for first in [true, false] {
            let fragment = if first { "image:0" } else { "image:1" };
            for (crop, radius) in [
                (json!({"l":0.25,"t":0,"r":0.25,"b":0}), 0.0),
                (json!(null), 8.0),
                (json!({"l":0.25,"t":0,"r":0.25,"b":0}), 8.0),
            ] {
                let failure = export(&animated, first, crop.clone(), radius)
                    .err()
                    .ok_or("accepted a masked animated image")?;
                assert!(
                    matches!(
                        failure.downcast_ref::<ProbeError>(),
                        Some(ProbeError::Image { .. })
                    ),
                    "{failure}"
                );
                let source = failure
                    .source()
                    .ok_or("image error lost its typed source")?;
                assert_eq!(source.to_string(), "an animated image that is cropped or has rounded corners cannot be written to Keynote: a Keynote movie has no mask");
                let Some(ProbeError::Image { source: typed, .. }) =
                    failure.downcast_ref::<ProbeError>()
                else {
                    unreachable!();
                };
                fn same_source<E: Error + 'static>(source: &(dyn Error + 'static), typed: &E) {
                    assert!(source
                        .downcast_ref::<E>()
                        .is_some_and(|source| std::ptr::eq(source, typed)));
                }
                same_source(source, typed);
                assert_eq!(format!("{typed:?}"), "AnimatedMask");
                let error = failure.to_string();
                assert!(error.contains(&format!("slide '{extension}-picture' step 0, slot 'image', fragment '{fragment}' at source line")), "{error}");
                assert!(error.ends_with("an animated image that is cropped or has rounded corners cannot be written to Keynote: a Keynote movie has no mask"), "{error}");
                let still = source_support::fixture_image_bytes(&format!("native.{extension}"));
                let output = export(&still, first, crop, radius)?;
                KeyxPackage::read(&output.bytes)?.validate_emitted(&schemas)?;
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_gif_export_uses_complete_frames_and_never_rejects_the_walk() -> Result<(), Box<dyn Error>> {
    let still = source_support::fixture_image_bytes("native.gif");
    let animated = fixtures::animated_probe_gif();
    let mut stray = animated[..animated.len() - 1].to_vec();
    stray.extend_from_slice(b"?ignored,;!");
    let mut stopped = still[..still.len() - 1].to_vec();
    stopped.push(b'?');
    stopped.extend_from_slice(&animated[19..]);
    for (bytes, movie) in [
        (b"GIF89a".as_slice(), false),
        (b"GIF89a\x01\x00\x01\x00\x00\x00\x00;", false),
        (&still[..still.len() - 1], false),
        (&stopped, false),
        (&animated[..animated.len() - 2], false),
        (&animated[..animated.len() - 1], true),
        (&stray, true),
    ] {
        for first in [true, false] {
            let output = fixtures::gif_emission_package(bytes, first)?;
            let package = KeyxPackage::read(&output.bytes)?;
            package.assert_all_references_resolve()?;
            let object = package.main["slides"][0]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| {
                    o["object"]
                        .get("movie")
                        .or_else(|| o["object"].get("image"))
                        .is_some_and(|p| package.picture_bytes(p).unwrap() == bytes)
                })
                .ok_or("GIF bytes disappeared")?;
            assert_eq!(
                object["object"].get("movie").is_some(),
                movie,
                "{} bytes, first {first}",
                bytes.len()
            );
        }
    }
    Ok(())
}

#[test]
fn keyx_movie_checker_rejects_mutations() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::gif_emission_package(&fixtures::animated_probe_gif(), false)?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    original.assert_all_references_resolve()?;
    let index = original.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .position(|o| o["object"].get("movie").is_some())
        .unwrap();
    let root = format!("/slides/0/contents/{index}/object/movie");
    for (path, value, rule) in [
        ("", json!("movie"), "expected movie object"),
        ("/mask", json!({}), "unsupported movie field"),
        ("/is_placeholder", json!(true), "unsupported movie field"),
        (
            "/title",
            json!({"is_visible":true}),
            "must not show a title or caption",
        ),
        (
            "/caption",
            json!({"is_visible":true}),
            "must not show a title or caption",
        ),
        ("/geometry", json!(null), "picture geometry required"),
        (
            "/geometry/size/width",
            json!(0),
            "dimension must be positive",
        ),
        (
            "/geometry/position/x",
            json!(null),
            "position must be finite",
        ),
        ("/opacity", json!(-0.1), "movie opacity"),
        ("/opacity", json!(1.1), "movie opacity"),
        ("/description", json!(false), "description must be a string"),
        (
            "/aspect_ratio_locked",
            json!(false),
            "aspect_ratio_locked must be true",
        ),
        ("/stroke", json!({}), "stroke must be"),
        (
            "/title_is_positioned_on_top",
            json!(false),
            "title_is_positioned_on_top must be true",
        ),
        (
            "/poster_time",
            json!({"seconds":1}),
            "poster_time must be zero",
        ),
        ("/poster_time/extra", json!(0), "poster_time must be zero"),
        (
            "/resource",
            json!({"base64_encoded":{"data":"AAAA"}}),
            "one indirect registered resource",
        ),
        (
            "/resource/indirect/extra",
            json!(true),
            "one indirect registered resource",
        ),
        (
            "/resource/indirect/filename",
            json!("resource.jpg"),
            "must be an animated image",
        ),
        (
            "/resource/indirect/filename",
            json!("missing.gif"),
            "does not resolve",
        ),
        ("/playback_options", json!({}), "exactly loop_option"),
        (
            "/playback_options/start_time",
            json!({"seconds":1}),
            "exactly loop_option",
        ),
        ("/playback_options/volume", json!(1), "volume must be 0"),
        (
            "/playback_options/plays_across_slides",
            json!(true),
            "plays_across_slides must be false",
        ),
        (
            "/playback_options/loop_option",
            json!("none"),
            "loop_option must follow the animated image",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let target = format!("{root}{path}");
        let (parent, key) = target.rsplit_once('/').unwrap();
        package
            .main
            .pointer_mut(parent)
            .ok_or("mutation parent missing")?[key] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted broken movie")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{root}")) && error.contains(rule),
            "{path}: {error}"
        );
    }
    for field in [
        "geometry",
        "resource",
        "opacity",
        "aspect_ratio_locked",
        "playback_options",
        "poster_time",
        "stroke",
        "title_is_positioned_on_top",
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        package
            .main
            .pointer_mut(&root)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted missing movie field")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{root}/{field}")),
            "{field}: {error}"
        );
    }
    Ok(())
}

#[test]
fn keyx_schema_checks_movie_fields_and_tagged_placeholders() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::gif_emission_package(&fixtures::animated_probe_gif(), true)?.bytes;
    let schemas = schema::load_pinned()?;
    let original = KeyxPackage::read(&bytes)?;
    schemas.validate(&original)?;
    let index = original.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .position(|o| o["object"].get("movie").is_some())
        .unwrap();
    let root = format!("/slides/0/contents/{index}/object/movie");
    for (path, value, rule) in [
        (
            "/opacity",
            json!("half"),
            "Movie.schema.json#/properties/opacity/type",
        ),
        (
            "/playback_options/loop_option",
            json!("finite"),
            "PlaybackOptions.LoopOption.schema.json#",
        ),
        (
            "/playback_options/volume",
            json!(2),
            "PlaybackOptions.schema.json#/properties/volume/maximum",
        ),
        (
            "/poster_time/seconds",
            json!("zero"),
            "Duration.schema.json#/oneOf/0/properties/seconds/type",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let target = format!("{root}{path}");
        *package
            .main
            .pointer_mut(&target)
            .ok_or("schema mutation field missing")? = value;
        let error = schemas
            .validate(&package)
            .expect_err("schema accepted malformed movie field")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{target}")) && error.contains(rule),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn keyx_picture_checker_rejects_mutations() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::pictures_painting_package()?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    let index = original.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .position(|o| o["placeholder_info"]["tagged"] == "image")
        .unwrap();
    let root = format!("/slides/0/contents/{index}/object/image");
    let mask = &original.main.pointer(&root).unwrap()["mask"]["geometry"]["size"];
    let w = mask["width"].as_f64().unwrap();
    let h = mask["height"].as_f64().unwrap();
    let rounded = |r: f64| {
        let right = w - r;
        let bottom = h - r;
        format!("M {r} 0 L {right} 0 A {r} {r} 0 0 1 {w} {r} L {w} {bottom} A {r} {r} 0 0 1 {right} {h} L {r} {h} A {r} {r} 0 0 1 0 {bottom} L 0 {r} A {r} {r} 0 0 1 {r} 0 Z")
    };
    for (path, value, rule) in [
        ("/geometry/size/width", json!(0), "positive"),
        ("/geometry/size/height", json!(-1), "positive"),
        ("/geometry/position/x", json!("0"), "finite"),
        ("/geometry/position/y", json!(null), "finite"),
        ("/geometry/height_valid", json!(false), "fixed"),
        ("/geometry/width_valid", json!(false), "fixed"),
        ("/geometry/angle", json!(90), "geometry field"),
        ("/geometry/position/extra", json!(0), "position fields"),
        ("/geometry/size/extra", json!(0), "size fields"),
        ("/geometry", json!(null), "geometry"),
        ("/opacity", json!(-0.1), "opacity"),
        ("/opacity", json!(1.1), "opacity"),
        ("/opacity", json!(null), "opacity"),
        ("/description", json!(5), "description"),
        ("/is_placeholder", json!(false), "is_placeholder"),
        ("/is_placeholder", json!(null), "is_placeholder"),
        ("/crop", json!({"l":25000}), "image field"),
        (
            "/resource",
            json!({"base64_encoded":{"data":"AAAA"}}),
            "indirect",
        ),
        ("/resource/indirect/extra", json!(true), "resource field"),
        (
            "/resource/indirect/filename",
            json!("missing.png"),
            "does not resolve",
        ),
        ("/mask", json!({}), "mask geometry"),
        ("/mask/geometry/size/height", json!(0), "positive"),
        ("/mask/geometry/position/x", json!(-9999), "inside"),
        ("/mask/geometry/position/y", json!(-9999), "inside"),
        ("/mask/geometry/size/width", json!(9999), "inside"),
        ("/mask/geometry/size/height", json!(9999), "inside"),
        ("/mask/corner_radius", json!(8), "mask field"),
        ("/mask/path", json!({}), "rounded mask path"),
        (
            "/mask/path/bezier/path",
            json!("M 1 0"),
            "rounded mask path",
        ),
        ("/mask/path/bezier/extra", json!(true), "rounded mask path"),
        (
            "/mask/path/bezier/path",
            json!(rounded(w.min(h) / 2.0 + 1.0)),
            "half the shorter mask side",
        ),
        (
            "/mask/path/bezier/path",
            json!("M 0 0"),
            "rounded mask path",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let pointer = format!("{root}{path}");
        let (parent, field) = pointer.rsplit_once('/').unwrap();
        package
            .main
            .pointer_mut(parent)
            .ok_or("missing mutation parent")?[field] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted broken picture")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{root}")) && error.contains(rule),
            "{path}: {error}"
        );
    }
    for opacity in [0.0, 1.0] {
        let mut package = KeyxPackage::read(&bytes)?;
        package.main.pointer_mut(&root).unwrap()["opacity"] = json!(opacity);
        package.assert_all_references_resolve()?;
    }
    let mut package = KeyxPackage::read(&bytes)?;
    package
        .main
        .pointer_mut(&format!("{root}/mask/path/bezier"))
        .unwrap()["path"] = json!(rounded(w.min(h) / 2.0));
    package.assert_all_references_resolve()?;
    Ok(())
}

#[test]
fn keyx_task9_table_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 242);
    package.validate_probe(&schema::load_pinned()?)?;
    let original_bytes = fixtures::task8_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "fe72a1f28be07534ce6277fd2a3a8904dc0ac88aecd0bbfe7bc90cabd87ddb5e"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..90],
        original.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..90],
        original.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    for (index, name) in [
        "t1-baseline",
        "t2-row-heights",
        "t3-small-row",
        "t4-wrapping",
        "t5-padding",
        "t6-strokes",
        "t7-fills",
        "t8-empty",
        "t9-text-sizes",
        "t10-geometry-size",
        "t11-absent-outer-strokes",
        "t11-empty-outer-strokes",
        "t12-vertical-alignment",
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][90 + index];
        assert_eq!(
            package.main["theme"]["slide_layouts"][90 + index]["name"],
            name
        );
        assert_eq!(slide["contents"].as_array().unwrap().len(), 2);
        let table = &slide["contents"][1]["object"]["table"];
        assert_eq!(table["geometry"]["position"], json!({"x":54.0,"y":100.0}));
        assert_eq!(
            table["column_headers"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["column_width"].as_f64().unwrap())
                .collect::<Vec<_>>(),
            [120.0, 200.0, 80.0]
        );
        assert_eq!(table["number_of_rows"], 3);
    }
    let table =
        |index: usize| &package.main["slides"][90 + index]["contents"][1]["object"]["table"];
    assert_eq!(
        table(0)["geometry"]["size"],
        json!({"width":400.0,"height":120.0})
    );
    assert_eq!(
        table(1)["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row_height"].as_f64().unwrap())
            .collect::<Vec<_>>(),
        [30.0, 60.0, 90.0]
    );
    assert_eq!(table(2)["content"][1]["row_height"], 10.0);
    assert_eq!(
        table(4)["content"][1]["cells"][1]["cell_properties"]["padding"],
        json!({"left":20.0,"top":10.0,"right":5.0,"bottom":0.0})
    );
    assert!(table(6)["content"][1]["cells"][1]["cell_properties"]
        .get("fill")
        .is_none());
    assert_eq!(table(7)["content"][1]["cells"][0]["value"], "");
    assert_eq!(
        table(9)["geometry"]["size"],
        json!({"width":500.0,"height":200.0})
    );
    assert!(table(10)["content"][0]["cells"][0]["strokes"]
        .get("top")
        .is_none());
    assert_eq!(
        table(11)["content"][0]["cells"][0]["strokes"]["top"],
        "empty"
    );
    assert_eq!(table(12)["content"][0]["row_height"], 90.0);
    let baseline = &table(0)["content"][0]["cells"][0];
    assert_eq!(baseline["value"], "r1c1");
    assert_eq!(
        baseline["cell_properties"]["padding"],
        json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0})
    );
    for (edge, width, color) in [
        ("top", 1.0, [1.0, 0.0, 0.0]),
        ("right", 3.0, [0.0, 1.0, 0.0]),
        ("bottom", 6.0, [0.0, 0.0, 1.0]),
        ("left", 3.0, [1.0, 0.5, 0.0]),
    ] {
        let line = &table(5)["content"][1]["cells"][1]["strokes"][edge]["line"];
        assert_eq!(line["width"], width);
        assert_eq!(
            line["color"]["rgba"],
            json!({"color_space":"srgb","red":color[0],"green":color[1],"blue":color[2],"alpha":1.0})
        );
        assert_eq!(baseline["strokes"][edge]["line"]["width"], 1.0);
    }
    for (c, size) in [(0, 12.0), (1, 48.0)] {
        let id = table(8)["content"][0]["cells"][c]["text_properties"]["preset_identifier"]
            .as_str()
            .unwrap();
        assert_eq!(
            package.preset_properties(id)?["character_properties"]["font_size"],
            size
        );
        assert_eq!(
            package.preset_properties(id)?["line_spacing"]["value"],
            30.0
        );
    }
    for (c, alignment) in ["top", "center", "bottom"].into_iter().enumerate() {
        assert_eq!(
            table(12)["content"][0]["cells"][c]["cell_properties"]["vertical_alignment"],
            alignment
        );
    }
    assert!(
        package.assert_all_references_resolve().is_err(),
        "production checker accepted measurement controls"
    );
    let controls = peitho_core::keyx::test_support::table_property_probe()?;
    for index in 0..13 {
        let mut control = KeyxPackage::read(&controls)?;
        let slide = control.main["slides"][index].clone();
        control.main["slides"] = json!([slide]);
        assert!(
            control.assert_all_references_resolve().is_err(),
            "strict checker accepted raw Measurement 2 control {}",
            index + 1
        );
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_task9_table_padding_probes() -> Result<(), Box<dyn Error>> {
    let original_bytes = fixtures::task9_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "9acba51f7c86e5d0d2753445b715ad98f23104ea730b7dc3d58d57966971cefc"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!((package.slide_count(), package.layout_count()), (242, 210));
    let mut prefix = package.main.clone();
    prefix["slides"].as_array_mut().unwrap().truncate(103);
    prefix["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(103);
    assert_eq!(
        serde_json::to_vec(&prefix)?,
        serde_json::to_vec(&original.main)?
    );
    assert_eq!(package.manifest, original.manifest);
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    let baseline = &package.main["slides"][90]["contents"][1]["object"]["table"];
    for (offset, name) in [
        "t13-left-padding",
        "t14-right-padding",
        "t15-top-padding",
        "t16-center-padding",
        "t17-textbox-reference",
        "t18-null-absent-fill",
        "t19-fill-alpha",
        "t20-paragraph-indents",
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][103 + offset];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let contents = slide["contents"].as_array().unwrap();
        let label = &contents[0]["object"]["textbox"];
        assert_eq!(label["geometry"]["position"], json!({"x":54.0,"y":30.0}));
        assert_eq!(
            label["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
            name
        );
        if offset == 4 {
            assert_eq!(contents.len(), 3);
            for (object, (x, y, width, text)) in contents[1..]
                .iter()
                .zip([(54.0, 100.0, 120.0, "r1c1"), (174.0, 140.0, 200.0, "r2c2")])
            {
                let textbox = &object["object"]["textbox"];
                assert_eq!(textbox["geometry"]["position"], json!({"x":x,"y":y}));
                assert_eq!(
                    textbox["geometry"]["size"],
                    json!({"width":width,"height":40.0})
                );
                assert_eq!(
                    textbox["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
                    text
                );
                let properties =
                    package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
                assert_eq!(
                    properties["layout_properties"],
                    json!({
                        "padding":{"left":0.0,"top":0.0,"right":0.0,"bottom":0.0},
                        "vertical_alignment":"top","shrink_to_fit":false
                    })
                );
                assert_eq!(
                    properties["paragraph_properties"],
                    baseline["content"][0]["cells"][0]["text_properties"]
                );
            }
            continue;
        }
        let behind = offset == 5 || offset == 6;
        assert_eq!(contents.len(), if behind { 3 } else { 2 });
        if behind {
            let shape = &contents[1]["object"]["shape"];
            assert_eq!(
                shape["geometry"],
                json!({"position":{"x":40.0,"y":90.0},"size":{"width":430.0,"height":140.0}})
            );
            assert_eq!(
                shape["fill"]["color"]["rgba"],
                json!({"color_space":"srgb","red":1.0,"green":0.5,"blue":0.0,"alpha":1.0})
            );
            assert_eq!(shape["stroke"], "empty");
        }
        let table = &contents[if behind { 2 } else { 1 }]["object"]["table"];
        for field in [
            "geometry",
            "column_headers",
            "number_of_columns",
            "number_of_rows",
            "visual_properties",
            "title",
            "caption",
        ] {
            assert_eq!(table[field], baseline[field], "{name}: {field}");
        }
        for r in 0..3 {
            assert_eq!(table["content"][r]["row_height"], 40.0);
            for c in 0..3 {
                let cell = &table["content"][r]["cells"][c];
                let base = &baseline["content"][r]["cells"][c];
                assert_eq!(cell["strokes"], base["strokes"]);
                assert_eq!(cell["cell_format"], base["cell_format"]);
                assert_eq!(cell["cell_properties"]["vertical_alignment"], "top");
                assert_eq!(cell["cell_properties"]["text_wrap"], true);
                let mut padding = json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0});
                if offset < 3 {
                    padding[["left", "right", "top"][offset]] =
                        json!([[0.0, 1.0, 2.0], [3.0, 4.0, 6.0], [10.0, 0.5, 0.25]][r][c]);
                } else if offset == 3 && r < 2 {
                    padding[["left", "right"][r]] = json!([0.0, 10.0, 20.0][c]);
                }
                assert_eq!(
                    cell["cell_properties"]["padding"], padding,
                    "{name}: r{r}c{c}"
                );
                let mut style = package
                    .preset_properties(
                        cell["text_properties"]["preset_identifier"]
                            .as_str()
                            .unwrap(),
                    )?
                    .clone();
                assert_eq!(
                    style["alignment"],
                    match offset {
                        1 => "right",
                        3 => "center",
                        _ => "left",
                    }
                );
                style["alignment"] = json!("left");
                assert_eq!(
                    &style,
                    package.preset_properties(
                        base["text_properties"]["preset_identifier"]
                            .as_str()
                            .unwrap()
                    )?
                );
                if offset == 5 && r == 1 {
                    assert_eq!(
                        cell["cell_properties"].get("fill"),
                        Some(&serde_json::Value::Null)
                    );
                } else if offset == 5 && r == 2 {
                    assert!(cell["cell_properties"].get("fill").is_none());
                } else if offset == 6 && r == 0 {
                    assert_eq!(
                        cell["cell_properties"]["fill"]["color"]["rgba"],
                        json!({
                            "color_space":"srgb","red":0.0,"green":0.0,"blue":0.0,"alpha":([0.25,0.5,1.0][c])
                        })
                    );
                } else {
                    assert_eq!(
                        cell["cell_properties"]["fill"],
                        base["cell_properties"]["fill"]
                    );
                }
                if offset == 7 && r == 1 && c == 1 {
                    assert_eq!(cell["value"], "r2c2 alpha beta gamma");
                    assert_eq!(
                        cell["unformatted_value"]["rich_text"]["paragraphs"],
                        json!([{
                            "contents":[{"run":{"string":"r2c2 alpha beta gamma"}}],
                            "style":{
                                "preset_identifier":base["text_properties"]["preset_identifier"],
                                "left_indent":10.0,"first_line_indent":30.0
                            }
                        }])
                    );
                } else {
                    assert_eq!(cell["value"], base["value"]);
                    assert_eq!(cell["unformatted_value"], base["unformatted_value"]);
                }
            }
        }
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_task9_table_content_probes() -> Result<(), Box<dyn Error>> {
    let original_bytes = fixtures::table_padding_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "fdf17ca793f0356d8768cb88b01b5355b63098d38d8dce68396431af5380c819"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!((package.slide_count(), package.layout_count()), (242, 210));
    let mut prefix = package.main.clone();
    prefix["slides"].as_array_mut().unwrap().truncate(111);
    prefix["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(111);
    assert_eq!(
        serde_json::to_vec(&prefix)?,
        serde_json::to_vec(&original.main)?
    );
    assert_eq!(package.manifest, original.manifest);
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    for (offset, name) in [
        "t21-stroke-content-inset",
        "t22-inline-paragraph-indents",
        "t23-paragraph-spacing-lists",
        "t24-cell-paragraph-indents",
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][111 + offset];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let label = &slide["contents"][0]["object"]["textbox"];
        assert_eq!(label["geometry"]["position"], json!({"x":54.0,"y":30.0}));
        assert_eq!(
            label["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
            name
        );
    }
    let table = |slide: usize| &package.main["slides"][slide - 1]["contents"][1]["object"]["table"];
    let baseline = &table(91)["content"][0]["cells"][0];
    let stroke_table = table(112);
    assert_eq!(
        stroke_table["geometry"],
        json!({
            "position":{"x":54.0,"y":100.0},"size":{"width":448.0,"height":420.0}
        })
    );
    assert_eq!(
        (
            stroke_table["number_of_rows"].as_u64(),
            stroke_table["number_of_columns"].as_u64()
        ),
        (Some(7), Some(7))
    );
    assert_eq!(
        stroke_table["column_headers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["column_width"].as_f64().unwrap())
            .collect::<Vec<_>>(),
        [12.0, 120.0, 12.0, 200.0, 12.0, 80.0, 12.0]
    );
    for r in 0..7 {
        assert_eq!(stroke_table["content"][r]["row_height"], 60.0);
        for c in 0..7 {
            let cell = &stroke_table["content"][r]["cells"][c];
            let mut properties = baseline["cell_properties"].clone();
            properties["padding"]["left"] = json!(10.0);
            properties["padding"]["top"] = json!(10.0);
            assert_eq!(cell["cell_properties"], properties);
            assert_eq!(cell["text_properties"], baseline["text_properties"]);
            if r > 0 {
                assert_eq!(
                    cell["strokes"]["top"],
                    stroke_table["content"][r - 1]["cells"][c]["strokes"]["bottom"]
                );
            }
            if c > 0 {
                assert_eq!(
                    cell["strokes"]["left"],
                    stroke_table["content"][r]["cells"][c - 1]["strokes"]["right"]
                );
            }
            if r % 2 == 0 || c % 2 == 0 {
                assert_eq!(cell["value"], "");
                continue;
            }
            let widths = match (r, c) {
                (1, 1) => [None; 4],
                (1, 5) => [Some(4.0); 4],
                (3, 1) => [Some(8.0); 4],
                (3, 3) => [Some(8.0), Some(8.0), Some(1.0), Some(1.0)],
                (3, 5) => [None, None, Some(8.0), Some(8.0)],
                _ => [Some(1.0); 4],
            };
            assert_eq!(
                cell["value"],
                format!("r{}c{}", r.div_ceil(2), c.div_ceil(2))
            );
            for (edge, width) in ["left", "top", "right", "bottom"].into_iter().zip(widths) {
                let mut expected = baseline["strokes"][edge].clone();
                if let Some(width) = width {
                    expected["line"]["width"] = json!(width);
                } else {
                    expected = json!("empty");
                }
                assert_eq!(cell["strokes"][edge], expected);
            }
        }
    }
    for slide in 113..=115 {
        let current = table(slide);
        assert_eq!(current["geometry"]["position"], json!({"x":54.0,"y":100.0}));
        assert_eq!(current["column_headers"], table(91)["column_headers"]);
        let heights = if slide == 114 {
            [120.0, 120.0, 40.0]
        } else {
            [80.0; 3]
        };
        assert_eq!(
            current["geometry"]["size"],
            json!({"width":400.0,"height":heights.iter().sum::<f64>()})
        );
        for (r, height) in heights.into_iter().enumerate() {
            assert_eq!(current["content"][r]["row_height"], height);
            for cell in current["content"][r]["cells"].as_array().unwrap() {
                assert_eq!(cell["cell_properties"], baseline["cell_properties"]);
                assert_eq!(cell["strokes"], baseline["strokes"]);
                assert_eq!(cell["cell_format"], baseline["cell_format"]);
            }
        }
    }
    let base_id = baseline["text_properties"]["preset_identifier"]
        .as_str()
        .unwrap();
    for (r, expected) in [
        json!({"preset_identifier":base_id,"left_indent":20.0,"first_line_indent":20.0}),
        json!({"preset_identifier":base_id,"first_line_indent":20.0}),
        json!({"preset_identifier":base_id,"left_indent":20.0}),
    ]
    .into_iter()
    .enumerate()
    {
        let inline = &table(113)["content"][r]["cells"][1];
        let cell_style = &table(115)["content"][r]["cells"][1];
        let paragraphs = &inline["unformatted_value"]["rich_text"]["paragraphs"];
        assert_eq!(inline["value"], "r2c2 alpha beta gamma delta");
        assert_eq!(paragraphs.as_array().unwrap().len(), 1);
        assert_eq!(paragraphs[0]["style"], expected);
        assert_eq!(inline["text_properties"], baseline["text_properties"]);
        assert_eq!(cell_style["text_properties"], expected);
        let mut content = paragraphs[0].clone();
        content.as_object_mut().unwrap().remove("style");
        assert_eq!(
            cell_style["unformatted_value"]["rich_text"]["paragraphs"],
            json!([content])
        );
    }
    for (r, expected) in [
        json!({"preset_identifier":base_id,"left_indent":20.0,"first_line_indent":20.0}),
        json!({"preset_identifier":base_id,"alignment":"right","right_indent":20.0}),
        json!({"preset_identifier":base_id,"alignment":"center","left_indent":20.0,"first_line_indent":20.0}),
    ].into_iter().enumerate() {
        let cell = &table(113)["content"][r]["cells"][0];
        assert_eq!(cell["value"], format!("r{}c1", r + 1));
        assert_eq!(cell["unformatted_value"]["rich_text"]["paragraphs"][0]["style"], expected);
    }
    let content = &table(114)["content"];
    assert_eq!(content[0]["cells"][0]["value"], "a\u{2028}b");
    assert_eq!(
        content[0]["cells"][0]["unformatted_value"]["rich_text"]["paragraphs"],
        json!([{
            "contents":[{"run":{"string":"a\u{2028}b"}}],
            "style":{"preset_identifier":base_id,"line_spacing":{"kind":"exact","value":48.0}}
        }])
    );
    assert_eq!(content[0]["cells"][1]["value"], "one\ntwo");
    assert_eq!(
        content[0]["cells"][1]["unformatted_value"]["rich_text"]["paragraphs"],
        json!([
            {"contents":[{"run":{"string":"one"}}]},
            {"contents":[{"run":{"string":"two"}}],"style":{"preset_identifier":base_id,"space_before":12.0}}
        ])
    );
    let list = &content[1]["cells"][1];
    assert_eq!(list["value"], "one\ntwo");
    let paragraphs = list["unformatted_value"]["rich_text"]["paragraphs"]
        .as_array()
        .unwrap();
    assert_eq!(paragraphs.len(), 2, "no trailing list terminator");
    for (paragraph, text) in paragraphs.iter().zip(["one", "two"]) {
        assert_eq!(paragraph["contents"], json!([{"run":{"string":text}}]));
        assert_eq!(paragraph["style"], json!({"preset_identifier":base_id}));
        assert_eq!(paragraph["list_level"], 0);
        assert!(paragraph.get("list_start").is_none());
        assert_eq!(
            package.preset_properties(
                paragraph["list_style"]["preset_identifier"]
                    .as_str()
                    .unwrap()
            )?,
            &json!({
                "levels":[{"label":{"string":{"string":"•"}},"label_indent":0.0,"text_indent":1.0}],
                "font_color":{"rgba":{"color_space":"srgb","red":0.0,"green":0.0,"blue":0.0,"alpha":1.0}}
            })
        );
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_task9_table_import_probes() -> Result<(), Box<dyn Error>> {
    let original_bytes = fixtures::table_content_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "344b6cc051d12e466ce7c49c8c23c7ae78fc22235dc4ee4fdbe45932fb0de4db"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!((package.slide_count(), package.layout_count()), (242, 210));
    let mut prefix = package.main.clone();
    prefix["slides"].as_array_mut().unwrap().truncate(115);
    prefix["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(115);
    assert_eq!(
        serde_json::to_vec(&prefix)?,
        serde_json::to_vec(&original.main)?
    );
    assert_eq!(package.manifest, original.manifest);
    assert_eq!(
        serde_json::to_vec(
            &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()]
        )?,
        serde_json::to_vec(&original.presets)?
    );
    let table = |slide: usize| &package.main["slides"][slide - 1]["contents"][1]["object"]["table"];
    let cell = |slide, r, c| &table(slide)["content"][r]["cells"][c];
    let paragraphs =
        |slide, r, c| &cell(slide, r, c)["unformatted_value"]["rich_text"]["paragraphs"];
    let baseline = cell(91, 0, 0);
    let base_id = baseline["text_properties"]["preset_identifier"]
        .as_str()
        .unwrap();
    let plain = json!({"preset_identifier":base_id});
    let right = json!({"preset_identifier":base_id,"alignment":"right"});
    let indented = json!({"preset_identifier":base_id,"left_indent":20.0,"first_line_indent":20.0});
    for (offset, name) in [
        "t25-plain-rich-inline-alignment",
        "t26-cell-inline-indent-precedence",
        "t27-right-stroke-content-inset",
        "t28-text-wrap-overflow",
        "t29-wrap-width-padding-0-2-4",
        "t29-wrap-width-padding-6-8-10",
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][115 + offset];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let label = &slide["contents"][0]["object"]["textbox"];
        assert_eq!(label["geometry"]["position"], json!({"x":54.0,"y":30.0}));
        assert_eq!(
            label["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
            name
        );
        let current = table(116 + offset);
        assert_eq!(current["geometry"]["position"], json!({"x":54.0,"y":100.0}));
        let height = match offset {
            3 => 40.0,
            4 | 5 => 70.0,
            _ => 60.0,
        };
        assert_eq!(current["default_row_height"], height);
        assert_eq!(current["geometry"]["size"]["height"], 3.0 * height);
        if offset != 2 {
            assert_eq!(current["column_headers"], table(91)["column_headers"]);
            for row in current["content"].as_array().unwrap() {
                assert_eq!(row["row_height"], height);
                for cell in row["cells"].as_array().unwrap() {
                    assert_eq!(cell["strokes"], baseline["strokes"]);
                }
            }
        }
    }
    let red_id = paragraphs(116, 1, 1)[0]["contents"][0]["run"]["style"]["preset_identifier"]
        .as_str()
        .unwrap();
    let mut red = package.preset_properties(base_id)?["character_properties"].clone();
    red["character_fill"]["color"]["rgba"]["red"] = json!(1.0);
    assert_eq!(package.preset_properties(red_id)?, &red);
    for (r, c, value, contents) in [
        (0, 1, "r1c2", json!([{"run":{"string":"r1c2"}}])),
        (
            1,
            1,
            "r2c2",
            json!([{"run":{"string":"r2c2","style":{"preset_identifier":red_id}}}]),
        ),
        (
            2,
            1,
            "r3c2",
            json!([{"run":{"string":"r3"}},{"run":{"string":"c2"}}]),
        ),
        (0, 0, "r1c1", json!([{"run":{"string":"r1c1"}}])),
        (
            1,
            0,
            "r2c1",
            json!([{"hyperlink":{"target":{"url":"https://example.com/t25"},"run":{"string":"r2c1"}}}]),
        ),
        (2, 0, "a\u{2028}b", json!([{"run":{"string":"a\u{2028}b"}}])),
    ] {
        assert_eq!(cell(116, r, c)["value"], value);
        assert_eq!(
            paragraphs(116, r, c),
            &json!([{"contents":contents,"style":right}])
        );
        assert_eq!(
            &cell(116, r, c)["text_properties"],
            if (r, c) == (0, 0) { &right } else { &plain }
        );
        assert_eq!(
            cell(116, r, c)["cell_properties"],
            baseline["cell_properties"]
        );
    }
    for r in 0..3 {
        assert_eq!(cell(117, r, 1)["text_properties"], indented);
        assert_eq!(
            &paragraphs(117, r, 1)[0]["style"],
            if r == 2 { &plain } else { &indented }
        );
        let expected = if r == 0 {
            json!({"string":"r1c2"})
        } else {
            json!({"string":format!("r{}c2",r + 1),"style":{"preset_identifier":red_id}})
        };
        assert_eq!(
            paragraphs(117, r, 1)[0]["contents"],
            json!([{"run":expected}])
        );
    }
    assert_eq!(cell(117, 0, 0)["text_properties"], plain);
    assert_eq!(
        paragraphs(117, 0, 0),
        &json!([{
            "contents":[{"run":{"string":"r1c1","style":{"preset_identifier":red_id}}}],"style":indented
        }])
    );
    assert_eq!(cell(117, 1, 0)["value"], "r2c1\nr2c1");
    assert_eq!(cell(117, 1, 0)["text_properties"], plain);
    assert_eq!(
        paragraphs(117, 1, 0),
        &json!([
            {"contents":[{"run":{"string":"r2c1"}}],"style":plain},
            {"contents":[{"run":{"string":"r2c1"}}],"style":right}
        ])
    );
    assert_eq!(cell(117, 2, 0)["text_properties"], right);
    assert_eq!(
        paragraphs(117, 2, 0),
        &json!([{"contents":[{"run":{"string":"r3c1"}}]}])
    );
    let strokes = table(118);
    assert_eq!(strokes["geometry"]["size"]["width"], 448.0);
    assert_eq!(strokes["number_of_columns"], 7);
    assert_eq!(
        strokes["column_headers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["column_width"].as_f64().unwrap())
            .collect::<Vec<_>>(),
        [12.0, 120.0, 12.0, 200.0, 12.0, 80.0, 12.0]
    );
    for r in 0..3 {
        assert_eq!(strokes["content"][r]["row_height"], 60.0);
        for c in 0..7 {
            let current = cell(118, r, c);
            if c > 0 {
                assert_eq!(
                    current["strokes"]["left"],
                    cell(118, r, c - 1)["strokes"]["right"]
                );
            }
            if r > 0 {
                assert_eq!(
                    current["strokes"]["top"],
                    cell(118, r - 1, c)["strokes"]["bottom"]
                );
            }
            if c % 2 == 0 {
                assert_eq!(current["value"], "");
            } else {
                assert_eq!(current["value"], format!("r{}c{}", r + 1, c.div_ceil(2)));
                assert_eq!(current["text_properties"], right);
                let mut properties = baseline["cell_properties"].clone();
                properties["padding"]["right"] = json!(10.0);
                assert_eq!(current["cell_properties"], properties);
                for edge in ["left", "top", "bottom"] {
                    assert_eq!(current["strokes"][edge], baseline["strokes"][edge]);
                }
                let mut stroke = baseline["strokes"]["right"].clone();
                if (r, c) == (0, 1) {
                    stroke = json!("empty");
                }
                if (r, c) == (0, 5) {
                    stroke["line"]["width"] = json!(8.0);
                }
                assert_eq!(current["strokes"]["right"], stroke);
            }
        }
    }
    for r in 0..3 {
        let value = "r1c2 alpha beta gamma delta epsilon";
        assert_eq!(cell(119, r, 1)["value"], value);
        assert_eq!(
            paragraphs(119, r, 1),
            &json!([{"contents":[{"run":{"string":value}}]}])
        );
        let mut properties = baseline["cell_properties"].clone();
        properties["text_wrap"] = json!(r == 2);
        assert_eq!(cell(119, r, 1)["cell_properties"], properties);
        assert_eq!(cell(119, r, 1)["text_properties"], plain);
    }
    assert_eq!(cell(119, 0, 2)["value"], "");
    assert_eq!(paragraphs(119, 0, 2), &json!([{"contents":[]}]));
    assert_eq!(cell(119, 1, 2)["value"], "r2c3");
    let sentence = "alpha beta gamma delta";
    for (slide, paddings) in [(120, [0.0, 2.0, 4.0]), (121, [6.0, 8.0, 10.0])] {
        for (r, padding) in paddings.into_iter().enumerate() {
            assert_eq!(cell(slide, r, 1)["value"], sentence);
            assert_eq!(
                paragraphs(slide, r, 1),
                &json!([{"contents":[{"run":{"string":sentence}}]}])
            );
            let mut properties = baseline["cell_properties"].clone();
            properties["padding"]["left"] = json!(padding);
            assert_eq!(cell(slide, r, 1)["cell_properties"], properties);
            assert_eq!(cell(slide, r, 1)["text_properties"], plain);
        }
        let objects = package.main["slides"][slide - 1]["contents"]
            .as_array()
            .unwrap();
        assert_eq!(objects.len(), 6);
        for (i, width) in [200.0, 198.0, 196.0, 194.0].into_iter().enumerate() {
            let textbox = &objects[2 + i]["object"]["textbox"];
            assert_eq!(
                textbox["geometry"]["position"],
                json!({"x":54.0 + 216.0 * i as f64,"y":330.0})
            );
            assert_eq!(
                textbox["geometry"]["size"],
                json!({"width":width,"height":90.0})
            );
            assert_eq!(textbox["geometry"]["width_valid"], true);
            assert_eq!(
                textbox["text"]["paragraphs"],
                json!([{"contents":[{"run":{"string":sentence}}]}])
            );
            let properties =
                package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
            assert_eq!(properties["paragraph_properties"], plain);
            assert_eq!(
                properties["layout_properties"]["padding"],
                baseline["cell_properties"]["padding"]
            );
            assert_eq!(properties["layout_properties"]["shrink_to_fit"], false);
        }
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_task9_table_rich_and_resize_probes() -> Result<(), Box<dyn Error>> {
    let original_bytes = fixtures::table_import_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "7d0baf2408349905887b4885c8a92db5cf81e8ab13c127afb453e96b153ea818"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    let baseline_bytes = fixtures::table_rich_and_resize_probe_package()?;
    assert_eq!(
        Sha256::digest(&baseline_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "b2532f9c379b7b1f83eae29e72274bb22dd59042f07a2b7ac49975d2b1ecf76b",
        "Measurement 2 slides 1–127 must stay byte-stable"
    );
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!((package.slide_count(), package.layout_count()), (242, 210));
    let mut prefix = package.main.clone();
    prefix["slides"].as_array_mut().unwrap().truncate(121);
    prefix["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(121);
    assert_eq!(
        serde_json::to_vec(&prefix)?,
        serde_json::to_vec(&original.main)?
    );
    assert_eq!(package.manifest, original.manifest);
    assert_eq!(
        serde_json::to_vec(
            &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()]
        )?,
        serde_json::to_vec(&original.presets)?
    );
    let table = |slide: usize| &package.main["slides"][slide - 1]["contents"][1]["object"]["table"];
    let cell = |slide, r, c| &table(slide)["content"][r]["cells"][c];
    let paragraphs =
        |slide, r, c| &cell(slide, r, c)["unformatted_value"]["rich_text"]["paragraphs"];
    let plain = cell(91, 0, 0)["text_properties"].clone();
    let base_id = plain["preset_identifier"].as_str().unwrap();
    for (offset, name) in [
        "t30-single-list-item",
        "t31-no-op-character-styles",
        "t32-auto-resize-row-heights",
        "t33-auto-resize-small-row",
        "t34-auto-resize-wrapping",
        "t35-auto-resize-large-multiparagraph",
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][121 + offset];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        assert_eq!(slide["contents"].as_array().unwrap().len(), 2);
        let label = &slide["contents"][0]["object"]["textbox"];
        assert_eq!(
            label["geometry"],
            package.main["slides"][90]["contents"][0]["object"]["textbox"]["geometry"]
        );
        assert_eq!(
            label["text"]["paragraphs"][0]["contents"][0]["run"]["string"],
            name
        );
        let current = table(122 + offset);
        assert_eq!(
            current["geometry"]["position"],
            table(91)["geometry"]["position"]
        );
        assert_eq!(current["column_headers"], table(91)["column_headers"]);
        assert_eq!(
            current["visual_properties"]["overall_properties"]["auto_resize"],
            offset >= 2
        );
        for row in current["content"].as_array().unwrap() {
            for cell in row["cells"].as_array().unwrap() {
                assert_eq!(
                    cell["cell_properties"],
                    table(91)["content"][0]["cells"][0]["cell_properties"]
                );
                assert_eq!(
                    cell["strokes"],
                    table(91)["content"][0]["cells"][0]["strokes"]
                );
            }
        }
        if offset < 2 {
            assert_eq!(current["default_row_height"], 60.0);
            assert_eq!(
                current["geometry"]["size"],
                json!({"width":400.0,"height":180.0})
            );
            for row in current["content"].as_array().unwrap() {
                assert_eq!(row["row_height"], 60.0);
            }
        }
    }
    // The single unstyled bullet is byte-for-byte the production-shaped t23
    // item. Only the red run or the cell-level list reference differ below.
    for r in 0..3 {
        let mut item = paragraphs(114, 1, 1)[0].clone();
        if r == 1 {
            item["contents"][0]["run"]["style"] =
                json!({"preset_identifier":"text-probe-tables-t25-red"});
        }
        assert_eq!(paragraphs(122, r, 1), &json!([item]));
        assert_eq!(cell(122, r, 1)["value"], "one");
        let mut properties = plain.clone();
        if r == 2 {
            properties["list_style"] = json!("text-probe-tables-t23-bullet");
        }
        assert_eq!(cell(122, r, 1)["text_properties"], properties);
    }
    let character = &package.preset_properties(base_id)?["character_properties"];
    for r in 0..3 {
        let current = paragraphs(123, r, 1);
        assert_eq!(current.as_array().unwrap().len(), 1);
        assert_eq!(
            current[0]["style"],
            json!({"preset_identifier":base_id,"alignment":"right"})
        );
        assert_eq!(cell(123, r, 1)["text_properties"], plain);
        let contents = current[0]["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["run"]["string"], format!("r{}c2", r + 1));
        let style = &contents[0]["run"]["style"];
        if r == 2 {
            assert_eq!(style, character);
            assert!(style.get("preset_identifier").is_none());
        } else {
            let properties =
                package.preset_properties(style["preset_identifier"].as_str().unwrap())?;
            if r == 0 {
                assert_eq!(properties, character);
            } else {
                assert_eq!(properties, &json!({}));
            }
        }
    }
    // t32-t34 must change exactly one table property from t2-t4.
    for (current, source) in [(124, 92), (125, 93), (126, 94)] {
        let mut expected = table(source).clone();
        expected["visual_properties"]["overall_properties"]["auto_resize"] = json!(true);
        assert_eq!(table(current), &expected);
    }
    let mut expected = table(91).clone();
    expected["visual_properties"]["overall_properties"]["auto_resize"] = json!(true);
    expected["content"][0]["cells"][1] = cell(99, 0, 1).clone();
    expected["content"][1]["cells"][1]["value"] = json!("one\ntwo\nthree");
    expected["content"][1]["cells"][1]["unformatted_value"]["rich_text"]["paragraphs"] = json!([
        {"contents":[{"run":{"string":"one"}}],"style":plain},
        {"contents":[{"run":{"string":"two"}}],"style":plain},
        {"contents":[{"run":{"string":"three"}}],"style":plain}
    ]);
    assert_eq!(table(127), &expected);
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_task9_table_right_indent_probe() -> Result<(), Box<dyn Error>> {
    let original = KeyxPackage::read(&fixtures::table_rich_and_resize_probe_package()?)?;
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!((package.slide_count(), package.layout_count()), (242, 210));
    let mut prefix = package.main.clone();
    prefix["slides"].as_array_mut().unwrap().truncate(127);
    prefix["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(127);
    assert_eq!(
        serde_json::to_vec(&prefix)?,
        serde_json::to_vec(&original.main)?
    );
    assert_eq!(
        serde_json::to_vec(
            &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()]
        )?,
        serde_json::to_vec(&original.presets)?
    );
    assert_eq!(package.manifest, original.manifest);

    let slide = &package.main["slides"][127];
    assert_eq!(
        slide["layout"],
        package.layout_named("t36-right-indent")?["identifier"]
    );
    let baseline = &package.main["slides"][90]["contents"][1]["object"]["table"];
    let table = &slide["contents"][1]["object"]["table"];
    assert_eq!(table["column_headers"], baseline["column_headers"]);
    assert_eq!(table["column_headers"][1]["column_width"], 200.0);
    assert_eq!(
        table["geometry"]["size"],
        json!({"width":400.0,"height":180.0})
    );
    assert_eq!(table["default_row_height"], 60.0);
    assert_eq!(table["number_of_rows"], 3);
    assert_eq!(table["visual_properties"], baseline["visual_properties"]);
    let base_id = &baseline["content"][0]["cells"][0]["text_properties"]["preset_identifier"];
    for (r, text) in ["r1c2 PLAIN", "r2c2 STYLED", "r3c2 reference"]
        .into_iter()
        .enumerate()
    {
        assert_eq!(table["content"][r]["row_height"], 60.0);
        for c in [0, 2] {
            assert_eq!(
                table["content"][r]["cells"][c],
                baseline["content"][r]["cells"][c]
            );
        }
        let cell = &table["content"][r]["cells"][1];
        let paragraphs = cell["unformatted_value"]["rich_text"]["paragraphs"]
            .as_array()
            .unwrap();
        assert_eq!(paragraphs.len(), 1);
        let expected_style = if r == 2 {
            json!({"preset_identifier":base_id,"alignment":"right"})
        } else {
            json!({"preset_identifier":base_id,"alignment":"right","right_indent":20.0})
        };
        assert_eq!(cell["text_properties"], expected_style);
        assert_eq!(paragraphs[0]["style"], expected_style);
        assert_eq!(cell["value"], text);
        let contents = paragraphs[0]["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["run"]["string"], text);
        let run_style = &contents[0]["run"]["style"];
        if r == 1 {
            let red =
                package.preset_properties(run_style["preset_identifier"].as_str().unwrap())?;
            assert_eq!(red["character_fill"]["color"]["rgba"]["red"], 1.0);
            assert_eq!(red["character_fill"]["color"]["rgba"]["green"], 0.0);
            assert_eq!(red["character_fill"]["color"]["rgba"]["blue"], 0.0);
        } else {
            assert!(contents[0]["run"].get("style").is_none());
        }
        assert_eq!(
            cell["cell_properties"],
            baseline["content"][r]["cells"][1]["cell_properties"]
        );
        assert_eq!(
            cell["strokes"],
            baseline["content"][r]["cells"][1]["strokes"]
        );
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_table_padding_is_reported_once_per_cell_across_reveal_steps() -> Result<(), Box<dyn Error>>
{
    use peitho_core::{
        export::measured::measure::MeasurementLocation,
        keyx::test_support::{CellSide, KeynoteDiagnosticKind},
    };

    let output = fixtures::table_steps_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    assert_eq!(package.slide_count(), 3);
    for slide in package.main["slides"].as_array().unwrap() {
        let table = slide["contents"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|object| object["object"].get("table"))
            .unwrap();
        assert_eq!(table["content"].as_array().unwrap().len(), 4);
        for row in table["content"].as_array().unwrap() {
            assert_eq!(row["cells"].as_array().unwrap().len(), 2);
        }
    }
    assert_eq!(output.keynote_diagnostics.len(), 8);
    for (index, fact) in output.keynote_diagnostics.iter().enumerate() {
        assert_eq!(
            fact.location(),
            &MeasurementLocation::Fragment {
                key: "tables".into(),
                step: 0,
                slot: "body".into(),
                fragment: "body:0".into(),
                line: Some(5),
            }
        );
        let KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(raised) = fact.kind() else {
            panic!("a table without page numbers emitted a number diagnostic");
        };
        assert_eq!(
            (raised.row(), raised.column()),
            (index / 2 + 1, index % 2 + 1)
        );
        assert_eq!(
            raised
                .sides()
                .iter()
                .map(|side| (side.side(), side.amount_emu()))
                .collect::<Vec<_>>(),
            [(CellSide::Left, 26_194.0), (CellSide::Right, 2_381.0)]
        );
    }
    package.validate_emitted(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_table_padding_emits_keynote_only_facts() -> Result<(), Box<dyn Error>> {
    use peitho_core::{
        export::measured::{capture::DiagnosticSeverity, measure::MeasurementLocation},
        keyx::test_support::{CellSide, KeynoteDiagnosticKind},
    };
    let output = fixtures::tables_package()?;
    assert_eq!(output.keynote_diagnostics.len(), 8);
    for row in 1..=4 {
        for column in 1..=2 {
            let fact = &output.keynote_diagnostics[(row - 1) * 2 + column - 1];
            assert_eq!(
                fact.location(),
                &MeasurementLocation::Fragment {
                    key: "tables".into(),
                    step: 0,
                    slot: "body".into(),
                    fragment: "body:0".into(),
                    line: Some(2),
                }
            );
            let KeynoteDiagnosticKind::CellPaddingRaisedToMinimum(raised) = fact.kind() else {
                panic!("a table without page numbers emitted a number diagnostic");
            };
            assert_eq!((raised.row(), raised.column()), (row, column));
            assert_eq!(
                raised
                    .sides()
                    .iter()
                    .map(|side| (side.side(), side.amount_emu()))
                    .collect::<Vec<_>>(),
                [(CellSide::Left, 26_194.0), (CellSide::Right, 2_381.0)]
            );
            assert_eq!(fact.severity(), DiagnosticSeverity::Note);
        }
    }
    assert_eq!(
        Sha256::digest(&output.bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        // Task 10 removed the unused Task 4 image sample and rebased Data refs.
        "f98c5998b1dab82631221ad23370a8a50e28604ae55e83e707d57ffa1f5abbf4"
    );
    let comfortable = fixtures::table_comfortable_padding_package()?;
    KeyxPackage::read(&comfortable.bytes)?.validate_emitted(&schema::load_pinned()?)?;
    assert!(
        comfortable.keynote_diagnostics.is_empty(),
        "{:?}",
        comfortable.keynote_diagnostics
    );
    Ok(())
}

#[test]
fn keyx_tables() -> Result<(), Box<dyn Error>> {
    let output = fixtures::tables_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    let table = &package.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|object| object["object"].get("table"))
        .ok_or("native table was not emitted")?;
    assert_eq!(table["number_of_columns"], 2);
    assert_eq!(table["number_of_rows"], 4);
    assert_eq!(table["title"], json!({"is_visible":false}));
    assert_eq!(table["caption"], json!({"is_visible":false}));
    assert_eq!(
        table["column_headers"][0]["column_width"],
        2859881.0 / 12700.0
    );
    assert_eq!(
        table["column_headers"][1]["column_width"],
        2855119.0 / 12700.0
    );
    assert_eq!(
        table["content"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["row_height"].as_f64().unwrap())
            .collect::<Vec<_>>(),
        [
            347662.0 / 12700.0,
            388144.0 / 12700.0,
            326231.0 / 12700.0,
            342900.0 / 12700.0
        ]
    );
    let derived = fixtures::tables_derived()?;
    let mut padding_report = Vec::new();
    for (r, row) in derived.rows().iter().enumerate() {
        for (c, cell) in row.cells().iter().enumerate() {
            let emitted = &table["content"][r]["cells"][c];
            let mut derived_pt = Vec::new();
            let mut strokes_pt = Vec::new();
            let mut written_pt = Vec::new();
            for (i, edge) in ["left", "top", "right", "bottom"].into_iter().enumerate() {
                // Independent Measurement 2 oracle over the fixture's retained
                // derivation values; never call the emitter's compensation.
                let padding_emu = f64::from(cell.padding()[i].get());
                let stroke_emu = cell.borders()[i]
                    .as_ref()
                    .map_or(0.0, |b| f64::from(b.width().get()));
                let minimum_pt = if matches!(edge, "left" | "right") {
                    2.0
                } else {
                    0.0
                };
                let expected =
                    ((padding_emu - (stroke_emu / 2.0).max(12_700.0)) / 12_700.0).max(minimum_pt);
                let written = emitted["cell_properties"]["padding"][edge]
                    .as_f64()
                    .unwrap();
                assert!(
                    (written - expected).abs() < 1e-10,
                    "r{}c{} {edge}: {written} != {expected}",
                    r + 1,
                    c + 1
                );
                derived_pt.push(padding_emu / 12_700.0);
                strokes_pt.push(stroke_emu / 12_700.0);
                written_pt.push(written);
            }
            padding_report.push(json!({"row":r+1,"column":c+1,"derived_pt":derived_pt,"strokes_pt":strokes_pt,"keynote_pt":written_pt}));
        }
    }
    for (r, c, value) in [
        (1, 0, "1"),
        (1, 1, ""),
        (2, 0, ""),
        (2, 1, ""),
        (3, 0, "2026-01-01"),
        (3, 1, "=x"),
    ] {
        let cell = &table["content"][r]["cells"][c];
        assert_eq!(cell["value"], value);
        assert_eq!(cell["cell_format"], json!({"format_type":"text"}));
        if value.is_empty() {
            assert_eq!(
                cell["unformatted_value"],
                json!({"rich_text":{"paragraphs":[{"contents":[]}]}})
            );
        }
    }
    let cell = &table["content"][1]["cells"][0];
    assert_eq!(
        cell["unformatted_value"]["rich_text"]["paragraphs"][0]["contents"][0],
        json!({"hyperlink":{"target":{"url":"https://example.com/cell"},"run":{"string":"1","style":{"preset_identifier":"preset-3"}}}})
    );
    assert_eq!(
        cell["unformatted_value"]["rich_text"]["paragraphs"][0]["contents"][0]["hyperlink"]
            ["target"],
        json!({"url":"https://example.com/cell"})
    );
    assert_eq!(
        cell["strokes"]["bottom"]["line"]["width"],
        0.9374803149606299
    );
    assert_eq!(
        cell["strokes"]["bottom"],
        table["content"][2]["cells"][0]["strokes"]["top"]
    );
    assert_eq!(
        table["content"][3]["cells"][1]["cell_properties"]["fill"],
        serde_json::Value::Null
    );
    let empty = &table["content"][2]["cells"][1];
    assert_eq!(
        empty["cell_properties"]["padding"],
        json!({"left":2.0,"top":11113.0/12700.0,"right":2.0,"bottom":26591.0/12700.0})
    );
    let rgba = |r: u8, g: u8, b: u8, alpha: f64| json!({"rgba":{"color_space":"srgb","red":f64::from(r)/255.0,"green":f64::from(g)/255.0,"blue":f64::from(b)/255.0,"alpha":alpha}});
    let line = |width: f64, r, g, b, alpha| json!({"line":{"width":width,"pattern":"solid","color":rgba(r,g,b,alpha)}});
    assert_eq!(
        empty,
        &json!({
            "value":"","unformatted_value":{"rich_text":{"paragraphs":[{"contents":[]}]}},
            "cell_format":{"format_type":"text"},
            "cell_properties":{"fill":{"color":rgba(250,240,230,0.33333)},"padding":{"left":2.0,"top":11113.0/12700.0,"right":2.0,"bottom":26591.0/12700.0},"vertical_alignment":"top","text_wrap":true},
            "strokes":{"left":"empty","top":line(11906.0/12700.0,4,5,6,0.5),"right":line(7144.0/12700.0,7,8,9,1.0),"bottom":line(11906.0/12700.0,4,5,6,0.5)},
            "text_properties":{"preset_identifier":"preset-1"}
        })
    );
    let linked_run =
        &cell["unformatted_value"]["rich_text"]["paragraphs"][0]["contents"][0]["hyperlink"]["run"];
    let delta = package.character_delta(linked_run)?;
    assert_eq!(delta["character_fill"]["color"], rgba(90, 80, 70, 0.12346));
    assert_eq!(delta["background_color"], rgba(200, 100, 50, 0.33333));
    fixtures::retain("tables.keyx", &output.bytes)?;
    fixtures::retain(
        "tables-padding.json",
        &serde_json::to_vec_pretty(&padding_report)?,
    )?;
    fixtures::retain("tables.md", fixtures::TABLES_SOURCE.as_bytes())?;
    let linked = KeyxPackage::read(&fixtures::links_table_package()?.bytes)?;
    linked.validate_emitted(&schema::load_pinned()?)?;
    assert!(linked.main.to_string().contains("https://example.com/cell"));
    let contents = linked.main["slides"][0]["contents"].as_array().unwrap();
    // The first body group claims its text placeholder; the following table
    // remains a free object in the same derivation order.
    assert_eq!(contents[1]["source_kind"], "placeholder");
    assert_eq!(
        contents[1]["placeholder_info"],
        json!({"defined":{"kind":"body"}})
    );
    assert!(contents[1]["object"]["textbox"].is_object());
    assert!(contents[1]["object"]["textbox"]["text"]
        .to_string()
        .contains("Probe 0"));
    assert_eq!(contents[2]["source_kind"], "user");
    assert!(contents[2].get("placeholder_info").is_none());
    let frame = fixtures::links_table_frame()?;
    assert_eq!(
        contents[2]["object"]["table"]["geometry"],
        json!({
            "position":{"x":f64::from(frame.x)/12700.0,"y":f64::from(frame.y)/12700.0},
            "size":{"width":f64::from(frame.width)/12700.0,"height":f64::from(frame.height)/12700.0}
        })
    );
    Ok(())
}

#[test]
fn keyx_schema_checks_table_cell_fields() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::tables_package()?.bytes)?;
    let schemas = schema::load_pinned()?;
    schemas.validate_presentation(&package.main)?;
    let cell = "/slides/0/contents/0/object/table/content/0/cells/0";
    let original = package.main.clone();

    // Apple's cell schema permits unknown keys and makes cell_properties
    // optional, so this misspelling passes the schema alone.
    let fields = package
        .main
        .pointer_mut(cell)
        .unwrap()
        .as_object_mut()
        .unwrap();
    let properties = fields.remove("cell_properties").unwrap();
    fields.insert("cell_properites".into(), properties);
    schemas
        .validate_presentation(&package.main)
        .expect("the pinned Apple cell schema permits unknown properties");

    for (path, value, schema) in [
        ("/value", json!(42), "Table.Cell.schema.json#"),
        ("/strokes", json!([]), "Table.Cell.Strokes.schema.json#"),
        ("/strokes/left", json!([]), "Stroke.schema.json#"),
    ] {
        package.main = original.clone();
        *package.main.pointer_mut(&format!("{cell}{path}")).unwrap() = value;
        let error = schemas
            .validate_presentation(&package.main)
            .expect_err("Apple schema accepted a malformed table cell field")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{cell}{path}")),
            "{error}"
        );
        assert!(error.contains(schema), "{error}");
    }
    Ok(())
}

#[test]
fn keyx_table_plain_cell_shares_complete_first_paragraph_style() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::table_paragraph_styles_package()?.bytes;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    let table = &package.main["slides"][0]["contents"][0]["object"]["table"];
    let plain = &table["content"][0]["cells"][0];
    let paragraphs = plain["unformatted_value"]["rich_text"]["paragraphs"]
        .as_array()
        .unwrap();
    assert_eq!(paragraphs.len(), 1);
    assert!(paragraphs[0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["run"].is_object() && c["run"].get("style").is_none()));
    assert_eq!(plain["text_properties"]["alignment"], "right");
    assert_eq!(plain["text_properties"], paragraphs[0]["style"]);
    assert!(plain["text_properties"].get("line_spacing").is_some());

    // The Markdown measurement contract currently permits only one paragraph
    // per cell. Exercise the strict rich-cell rule with a package mutation;
    // model unit tests exercise the two-paragraph constructor itself.
    let mut missing_second_style = KeyxPackage::read(&bytes)?;
    let rich = &mut missing_second_style.main["slides"][0]["contents"][0]["object"]["table"]
        ["content"][0]["cells"][1];
    let second = rich["unformatted_value"]["rich_text"]["paragraphs"][0].clone();
    rich["unformatted_value"]["rich_text"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .push(second);
    rich["value"] = json!("Other\nOther");
    missing_second_style.assert_all_references_resolve()?;
    missing_second_style.main["slides"][0]["contents"][0]["object"]["table"]["content"][0]["cells"]
        [1]["unformatted_value"]["rich_text"]["paragraphs"][1]
        .as_object_mut()
        .unwrap()
        .remove("style");
    let error = missing_second_style
        .assert_all_references_resolve()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("cell paragraph requires an explicit inline style"),
        "{error}"
    );
    Ok(())
}

#[test]
fn keyx_tables_reject_inexpressible_cell_text_and_preserve_raster_classification(
) -> Result<(), Box<dyn Error>> {
    for separator in [
        "\n", "\r", "\u{000B}", "\u{000C}", "\u{0085}", "\u{2028}", "\u{2029}", "stroke",
    ] {
        let error = fixtures::table_rejection_package(separator)
            .expect_err("cell bypassed text/paint audit")
            .to_string();
        assert!(
            error.contains("body:0") && error.contains("row 2 column 1"),
            "{error}"
        );
        assert!(!error.contains("task "), "{error}");
        if separator == "stroke" {
            assert!(
                error.contains("border cannot be written to Keynote"),
                "{error}"
            );
        } else {
            let character = separator.chars().next().unwrap();
            assert!(
                error.contains(&format!("U+{:04X}", u32::from(character))),
                "{error}"
            );
            assert!(
                error.contains("which cannot be written inside Keynote text"),
                "{error}"
            );
            assert!(error.contains("remove it from the Markdown"), "{error}");
        }
    }
    for reason in [
        "nonTilingCells",
        "clippedOrTransformed",
        "conflictingCellBorders",
        "separateCellBorders",
        "unsupportedCellBorders",
    ] {
        let output = fixtures::raster_table_package(reason)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.assert_all_references_resolve()?;
        assert!(package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["object"].get("image").is_some()));
        let reasons = output
            .diagnostics
            .iter()
            .filter_map(|d| match d.kind {
                peitho_core::export::measured::capture::DiagnosticKind::RasterizedTable {
                    reason,
                } => Some(reason),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(serde_json::to_value(reasons)?, json!([reason]));
    }
    Ok(())
}

#[test]
fn keyx_table_checker_rejects_mutations() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::tables_package()?.bytes;
    let root = "/slides/0/contents/0/object/table";
    for (path, value, rule) in [
        ("/number_of_columns", json!(3), "column count"),
        ("/number_of_rows", json!(5), "row count"),
        ("/column_headers/0/column_width", json!(0), "positive"),
        ("/content/0/row_height", json!(0), "positive"),
        ("/content/0/cells", json!([]), "cell count"),
        ("/geometry/size/width", json!(999), "grid size"),
        (
            "/content/0/cells/0/cell_format/format_type",
            json!("automatic"),
            "text format",
        ),
        ("/content/0/cells/0/value", json!("wrong"), "rich text"),
        (
            "/content/0/cells/0/unformatted_value",
            json!({"number":1}),
            "rich text",
        ),
        (
            "/content/0/cells/0/cell_properties/vertical_alignment",
            json!("center"),
            "top alignment",
        ),
        (
            "/content/0/cells/0/cell_properties/text_wrap",
            json!(false),
            "wrapping",
        ),
        (
            "/content/0/cells/0/cell_properties/padding/left",
            json!(-1),
            "padding",
        ),
        (
            "/content/0/cells/0/cell_properties/padding/left",
            json!(1.999),
            "Measurement 2 requires horizontal padding",
        ),
        (
            "/content/0/cells/0/cell_properties/padding/right",
            json!(0.25),
            "Measurement 2 requires horizontal padding",
        ),
        (
            "/content/0/cells/0/text_properties/alignment",
            json!("right"),
            "text_properties must match the first inline paragraph style",
        ),
        (
            "/content/0/cells/0/unformatted_value/rich_text/paragraphs/0/style/right_indent",
            json!(1.0),
            "text_properties must match the first inline paragraph style",
        ),
        (
            "/content/0/cells/0/cell_properties/fill",
            json!({}),
            "explicit color",
        ),
        (
            "/content/0/cells/0/cell_properties/fill/color/rgba/alpha",
            json!(2),
            "explicit color",
        ),
        (
            "/content/0/cells/0/column_index",
            json!(1),
            "dense authored text",
        ),
        (
            "/content/0/cells/0/formula",
            json!({}),
            "dense authored text",
        ),
        ("/content/0/row_index", json!(1), "dense visible"),
        (
            "/content/0/cells/0/strokes/bottom",
            json!("empty"),
            "shared edge",
        ),
        (
            "/content/0/cells/0/unformatted_value/rich_text/paragraphs",
            json!([]),
            "rich text paragraphs",
        ),
        (
            "/content/0/cells/0/unformatted_value/rich_text/paragraphs/0/contents/0/run/string",
            json!(1),
            "run string",
        ),
        (
            "/content/0/visibility_state",
            json!("hidden"),
            "dense visible",
        ),
        (
            "/column_headers/0/visibility_state",
            json!("hidden"),
            "visible body columns",
        ),
        (
            "/content/0/cells/0/strokes/left/line/width",
            json!(0.1),
            "stroke width",
        ),
        (
            "/content/0/cells/0/strokes/left/line/pattern",
            json!("dashed"),
            "solid color",
        ),
        (
            "/content/0/cells/0/strokes/right",
            json!({"line":{"width":1,"pattern":"solid","color":{"rgba":{"red":1,"green":0,"blue":0,"alpha":1,"color_space":"srgb"}}}}),
            "shared edge",
        ),
        (
            "/content/0/cells/0/text_properties/preset_identifier",
            json!("missing"),
            "missing preset",
        ),
        (
            "/visual_properties/overall_properties/auto_resize",
            json!(true),
            "explicit table policy",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let (parent, field) = path.rsplit_once('/').unwrap();
        package
            .main
            .pointer_mut(&format!("{root}{parent}"))
            .ok_or_else(|| format!("missing mutation parent {parent}"))?[field] = value;
        let error = package
            .assert_all_references_resolve()
            .err()
            .ok_or_else(|| format!("accepted invalid native table at {path}"))?
            .to_string();
        assert!(error.contains(rule), "{path}: {error}");
    }
    for (path, rule) in [
        (
            "/content/0/cells/0/cell_properties/fill",
            "cell fill must be explicit color or null",
        ),
        (
            "/content/0/cells/0/text_properties",
            "cell requires explicit text_properties",
        ),
        (
            "/content/0/cells/0/strokes/top",
            "cell stroke must be explicit on all four edges",
        ),
        (
            "/content/0/cells/0/unformatted_value/rich_text/paragraphs/0/style",
            "text_properties must match the first inline paragraph style",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let (parent, field) = path.rsplit_once('/').unwrap();
        package
            .main
            .pointer_mut(&format!("{root}{parent}"))
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted missing measured cell property")
            .to_string();
        assert!(error.contains(rule), "{path}: {error}");
    }
    for (path, rule) in [
        ("/column_headers", "explicit column headers required"),
        ("/content", "explicit rows required"),
        ("/content/0/cells", "explicit cell count required"),
        (
            "/column_headers/0/column_width",
            "column width must be explicit and positive",
        ),
        (
            "/content/0/row_height",
            "row height must be explicit and positive",
        ),
        (
            "/content/0/cells/0/cell_properties/fill/color/rgba/alpha",
            "cell fill must be explicit color or null",
        ),
        (
            "/content/0/cells/0/strokes/left/line/color/rgba/red",
            "cell stroke must have explicit solid color",
        ),
        (
            "/content/0/cells/0/cell_properties/padding/bottom",
            "cell padding must be explicit on all four edges",
        ),
        (
            "/content/0/cells/0/value",
            "cell value differs from rich text",
        ),
        (
            "/content/0/cells/0/unformatted_value",
            "cell requires explicit rich text paragraphs",
        ),
        (
            "/content/0/cells/0/unformatted_value/rich_text/paragraphs/0/contents",
            "rich text contents required",
        ),
        ("/number_of_header_rows", "explicit table policy differs"),
        ("/number_of_header_columns", "explicit table policy differs"),
        ("/number_of_footer_rows", "explicit table policy differs"),
        ("/aspect_ratio_locked", "explicit table policy differs"),
        (
            "/table_name_border_enabled",
            "explicit table policy differs",
        ),
        ("/default_column_width", "explicit table policy differs"),
        ("/default_row_height", "explicit table policy differs"),
        ("/title", "explicit table policy differs"),
        ("/caption", "explicit table policy differs"),
        (
            "/visual_properties/overall_properties/auto_resize",
            "explicit table policy differs",
        ),
        (
            "/visual_properties/overall_properties/has_alternating_rows",
            "explicit table policy differs",
        ),
        (
            "/visual_properties/overall_properties/alternating_rows_fill",
            "explicit table policy differs",
        ),
        (
            "/visual_properties/overall_properties/behaves_like_spreadsheet",
            "explicit table policy differs",
        ),
        (
            "/visual_properties/overall_properties/rounded_corners",
            "explicit table policy differs",
        ),
        (
            "/visual_properties/overall_properties/writing_direction",
            "explicit table policy differs",
        ),
        (
            "/visual_properties/body_stroke_properties/horizontal_border_stroke",
            "explicit table policy requires empty region strokes",
        ),
        (
            "/visual_properties/body_stroke_properties/vertical_border_stroke",
            "explicit table policy requires empty region strokes",
        ),
        (
            "/visual_properties/body_stroke_properties/horizontal_stroke",
            "explicit table policy requires empty region strokes",
        ),
        (
            "/visual_properties/body_stroke_properties/vertical_stroke",
            "explicit table policy requires empty region strokes",
        ),
        (
            "/visual_properties/body_stroke_properties/border_strokes_visible",
            "explicit table policy requires enabled cell strokes",
        ),
        (
            "/visual_properties/body_stroke_properties/horizontal_strokes_visible",
            "explicit table policy requires enabled cell strokes",
        ),
        (
            "/visual_properties/body_stroke_properties/vertical_strokes_visible",
            "explicit table policy requires enabled cell strokes",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let (parent, field) = path.rsplit_once('/').unwrap();
        package
            .main
            .pointer_mut(&format!("{root}{parent}"))
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted missing native table field")
            .to_string();
        assert!(error.contains(rule), "{path}: {error}");
    }
    for field in [
        "font_name",
        "font_size",
        "character_fill",
        "bold",
        "italic",
        "tracking",
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        package.presets[0]["properties"]["character_properties"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted missing root character property")
            .to_string();
        assert!(
            error.contains(
                "cell text preset must supply explicit root font and character properties"
            ),
            "{field}: {error}"
        );
    }
    for (field, rule) in [
        (
            "text_properties",
            "cell text preset must supply explicit root font and character properties",
        ),
        (
            "unformatted_value/rich_text/paragraphs/0/style",
            "cell text_properties must match the first inline paragraph style",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let cell = &mut package.main["slides"][0]["contents"][0]["object"]["table"]["content"][0]
            ["cells"][0];
        let id = cell["unformatted_value"]["rich_text"]["paragraphs"][0]["contents"][0]["run"]
            ["style"]["preset_identifier"]
            .clone();
        cell.pointer_mut(&format!("/{field}")).unwrap()["preset_identifier"] = id;
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted character preset as a paragraph preset")
            .to_string();
        assert!(error.contains(rule), "{field}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_links() -> Result<(), Box<dyn Error>> {
    use peitho_core::export::measured::{
        capture::{DiagnosticKind, DiagnosticSeverity},
        links::PlainTextReason,
        measure::MeasurementLocation,
    };
    let output = fixtures::links_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(
        package.hyperlink_targets()?,
        fixtures::expected_external_urls()
    );
    for name in ["Relative", "Fragment", "Unsupported"] {
        assert_eq!(package.hyperlink_text(name)?, None);
        let style = package.effective_characters(name)?;
        assert_eq!(
            style["character_fill"]["color"]["rgba"]["red"],
            170.0 / 255.0
        );
        assert!(style.get("background_color").is_some());
    }
    let notes: Vec<_> = output
        .diagnostics
        .iter()
        .filter(|d| matches!(d.kind, DiagnosticKind::PlainTextLink { .. }))
        .collect();
    assert_eq!(notes.len(), 3);
    for (note, (href, reason)) in notes.into_iter().zip([
        ("../deck", PlainTextReason::Relative),
        ("#local", PlainTextReason::Relative),
        ("custom:target", PlainTextReason::UnsupportedScheme),
    ]) {
        assert_eq!(note.severity(), DiagnosticSeverity::Note);
        assert_eq!(
            note.kind,
            DiagnosticKind::PlainTextLink {
                href: href.into(),
                reason
            }
        );
        assert!(
            matches!(&note.location, MeasurementLocation::Fragment { key, slot, fragment, .. }
            if key == "links" && slot == "body" && fragment == "body:0")
        );
    }
    let external = package.effective_characters("Probe 0")?;
    assert_eq!(
        external["character_fill"]["color"]["rgba"]["red"],
        170.0 / 255.0
    );
    assert!(external.get("background_color").is_some());
    for name in ["Probe 0", "Mail", "List", "Later", "Code"] {
        assert_eq!(package.hyperlink_text(name)?, Some(name));
    }
    let breaks = package.paragraphs_named("link-break")?;
    assert_eq!(breaks.len(), 1);
    let contents = breaks[0]["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 3);
    assert_eq!(contents[0]["hyperlink"]["run"]["string"], "before");
    assert_eq!(contents[1], json!({"run":{"string":"\u{2028}\u{2028}"}}));
    assert_eq!(contents[2]["hyperlink"]["run"]["string"], "after");
    assert_eq!(
        contents[0]["hyperlink"]["target"],
        contents[2]["hyperlink"]["target"]
    );
    assert_eq!(package.character_delta("after")?["underline"], "single");
    assert!(package
        .plain_text()?
        .contains(&"before\u{2028}\u{2028}after".to_owned()));
    let adjacent = package.paragraphs_named("link-adjacent-styles")?;
    let contents = adjacent[0]["contents"].as_array().unwrap();
    assert_eq!(contents.len(), 3);
    let (first, second) = (&contents[1]["hyperlink"], &contents[2]["hyperlink"]);
    assert_eq!(first["target"], second["target"]);
    assert_eq!(first["run"]["string"], "click here");
    assert_eq!(second["run"]["string"], " then here");
    let first_style = package.character_delta(&first["run"])?;
    assert_eq!(first_style["underline"], "single");
    assert_eq!(first_style["character_fill"]["color"]["rgba"]["blue"], 1.0);
    let second_style = package.character_delta(&second["run"])?;
    assert_eq!(second_style["bold"], true);
    assert_eq!(second_style["character_fill"]["color"]["rgba"]["red"], 1.0);
    let inherited = package.paragraphs_named("link-inherited")?;
    assert!(inherited[0]["contents"][1]["hyperlink"]["run"]
        .get("style")
        .is_none());
    assert_eq!(package.numbered_ordinals("link-numbered-item")?, [1]);
    fixtures::retain("links.keyx", &output.bytes)?;
    fixtures::retain("links.md", fixtures::links_source()?.as_bytes())?;
    Ok(())
}

#[test]
fn keyx_empty_linked_runs_preserve_style_and_counted_breaks() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for breaks in [0, 2] {
        let output = fixtures::empty_link_package(breaks)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.validate_emitted(&schemas)?;
        let contents = package
            .main
            .pointer("/slides/0/contents/1/object/textbox/text/paragraphs/0/contents")
            .unwrap()
            .as_array()
            .unwrap();
        let empty = contents.last().unwrap();
        assert!(empty.get("hyperlink").is_none());
        assert_eq!(empty["run"]["string"], "");
        assert_eq!(
            package.character_delta(&empty["run"])?["underline"],
            "single"
        );
        if breaks > 0 {
            assert_eq!(
                contents[contents.len() - 2],
                json!({"run":{"string":"\u{2028}".repeat(breaks)}})
            );
        }
        assert_eq!(
            package.hyperlink_targets()?,
            fixtures::expected_external_urls()
        );
    }
    Ok(())
}

#[test]
fn keyx_links_reject_malformed_absolute_urls() -> Result<(), Box<dyn Error>> {
    for cell in [false, true] {
        for href in ["http://[", "https://[", "https://example.com:invalid"] {
            let error = fixtures::invalid_link_package(href, cell)
                .expect_err("malformed URL passed the checked measurement boundary");
            assert!(
                error
                    .downcast_ref::<peitho_core::export::measured::measure::InvalidMeasurement>()
                    .is_some(),
                "{error}"
            );
            let error = error.to_string();
            assert!(
                error.contains(if cell { "body:1" } else { "body:0" }),
                "{error}"
            );
        }
    }
    Ok(())
}

#[test]
fn keyx_list_plain_text_links_keep_shared_notes() -> Result<(), Box<dyn Error>> {
    use peitho_core::export::measured::{
        capture::{DiagnosticKind, DiagnosticSeverity},
        links::PlainTextReason,
        measure::MeasurementLocation,
    };
    for (href, reason) in [
        ("../deck", PlainTextReason::Relative),
        ("#local", PlainTextReason::Relative),
        ("custom:target", PlainTextReason::UnsupportedScheme),
    ] {
        let output = fixtures::list_link_package(href)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.validate_emitted(&schema::load_pinned()?)?;
        assert_eq!(package.hyperlink_text("List")?, None);
        let style = package.effective_characters("List")?;
        assert_eq!(
            style["character_fill"]["color"]["rgba"]["red"],
            170.0 / 255.0
        );
        assert!(style.get("background_color").is_some());
        let notes: Vec<_> = output
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(&d.location, MeasurementLocation::Fragment { key, slot, fragment, .. }
                if key == "links" && slot == "body" && fragment == "body:1")
            })
            .collect();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].severity(), DiagnosticSeverity::Note);
        assert_eq!(
            notes[0].kind,
            DiagnosticKind::PlainTextLink {
                href: href.into(),
                reason
            }
        );
    }
    Ok(())
}

#[test]
fn keyx_task8_link_probes() -> Result<(), Box<dyn Error>> {
    let original_bytes = fixtures::task7_text_probe_package()?;
    assert_eq!(
        Sha256::digest(&original_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "25a20e407af1e59faa6c321654f577e70e5b2a21fb8f6fbe89195b55b4534625"
    );
    let original = KeyxPackage::read(&original_bytes)?;
    let bytes = fixtures::task8_text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!(package.slide_count(), 90);
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..83],
        original.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..83],
        original.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    assert_eq!(package.manifest, original.manifest);
    for (index, (name, href)) in fixtures::LINK_PROBES.into_iter().enumerate() {
        let slide = &package.main["slides"][83 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(objects.len(), 1);
        let textbox = &objects[0]["object"]["textbox"];
        assert_eq!(textbox["geometry"]["position"]["x"], 54.0);
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph_style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(
            paragraph_style["character_properties"]["font_name"],
            "Helvetica"
        );
        assert_eq!(paragraph_style["character_properties"]["font_size"], 24.0);
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 1);
        let paragraph = &paragraphs[0];
        assert!(paragraph.to_string().contains(name));
        let contents = paragraph["contents"].as_array().unwrap();
        assert_eq!(contents.len(), if index == 5 { 3 } else { 2 });
        for field in &contents[1..] {
            assert_eq!(
                field["hyperlink"]["target"]["url"],
                if index == 4 {
                    fixtures::ENCODED_UNICODE_URL
                } else {
                    href
                }
            );
        }
        match index {
            0 | 5 => {
                let delta = package.character_delta(&contents[1]["hyperlink"]["run"])?;
                assert_eq!(delta["underline"], "single");
                assert_eq!(delta["character_fill"]["color"]["rgba"]["blue"], 1.0);
            }
            1 => assert!(contents[1]["hyperlink"]["run"].get("style").is_none()),
            6 => {
                assert_eq!(
                    package.list_label(paragraph)?,
                    keyx_package::ListLabel::Number
                );
                assert_eq!(paragraph["list_start"], 1);
            }
            _ => {}
        }
    }
    fixtures::retain("text-probe-task8.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_checker_enforces_hyperlink_invariants() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::links_package()?.bytes)?;
    package.assert_all_references_resolve()?;
    let original = package.main.clone();
    let field = "/slides/0/contents/1/object/textbox/text/paragraphs/0/contents/0/hyperlink";
    for (property, value, message) in [
        ("target", json!({}), "url"),
        ("target", json!({"url":null}), "url"),
        ("target", json!({"url":"../deck"}), "absolute"),
        ("target", json!({"url":"#local"}), "absolute"),
        ("target", json!({"url":"https://["}), "absolute"),
        ("target", json!({"url":"javascript:alert(1)"}), "scheme"),
        ("target", json!({"url":"file:///deck"}), "scheme"),
        ("target", json!({"url":"ftp://example.com/"}), "scheme"),
        (
            "target",
            json!({"url":"https://example.com/","file":"deck"}),
            "target",
        ),
        ("run", json!(null), "run"),
        ("run", json!([]), "run"),
        ("run", json!({}), "string"),
        ("run", json!({"string":42}), "string"),
        ("run", json!({"string":""}), "empty"),
        ("run", json!({"string":"before\u{2028}after"}), "U+2028"),
        ("extra", json!(true), "only target and run"),
        (
            "run",
            json!({"string":"Text.","style":{"preset_identifier":"missing-link-style"}}),
            "preset",
        ),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(field).unwrap()[property] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an invalid hyperlink")
            .to_string();
        assert!(error.contains(message), "{property}: {error}");
    }
    for property in ["target", "run"] {
        package.main = original.clone();
        package
            .main
            .pointer_mut(field)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(property);
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an incomplete hyperlink")
            .to_string();
        assert!(error.contains(property), "{error}");
    }
    Ok(())
}

#[test]
fn keyx_schema_checks_hyperlink_fields() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::links_package()?.bytes)?;
    let schemas = schema::load_pinned()?;
    schemas.validate(&package)?;
    let field = "/slides/0/contents/1/object/textbox/text/paragraphs/0/contents/0/hyperlink";
    let original = package.main.clone();
    for (property, value) in [
        ("target", json!({})),
        ("target", json!({"url":42})),
        ("run", json!({})),
        ("run", json!({"string":42})),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(field).unwrap()[property] = value;
        let error = schemas
            .validate(&package)
            .expect_err("schema accepted a malformed hyperlink field")
            .to_string();
        assert!(error.contains("main.json#"), "{error}");
        assert!(error.contains(".schema.json#"), "{error}");
    }
    package.main = original;
    let run = &package.paragraphs_named("link-http-styled")?[0]["contents"][1]["hyperlink"]["run"];
    let id = run["style"]["preset_identifier"].as_str().unwrap();
    let index = package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == id)
        .unwrap();
    package.presets[index]["properties"]["underline"] = json!("invalid");
    let error = schemas
        .validate(&package)
        .expect_err("schema skipped the hyperlink run's character preset")
        .to_string();
    assert!(
        error.contains(&format!("presets.json#/{index}/properties")),
        "{error}"
    );
    assert!(error.contains("CharacterProperties"), "{error}");
    Ok(())
}

#[test]
fn keyx_lists_only_write_starts_that_keynote_cannot_count() -> Result<(), Box<dyn Error>> {
    let output = fixtures::lists_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    for (name, ordinals, starts) in [
        ("flat", vec![1, 2, 3], vec![Some(1), None, None]),
        ("start-three", vec![3, 4], vec![Some(3), None]),
        (
            "nested-run",
            vec![1, 2, 1, 2, 3],
            vec![Some(1), None, Some(1), None, None],
        ),
        ("continuation", vec![3, 4], vec![Some(3), None]),
        (
            "separated-seven",
            vec![3, 4, 7, 8],
            vec![Some(3), None, Some(7), None],
        ),
        (
            "adjacent",
            vec![1, 2, 1, 2],
            vec![Some(1), None, Some(1), None],
        ),
        (
            "sibling-nested",
            vec![1, 1, 2, 2, 1],
            vec![Some(1), Some(1), None, None, Some(1)],
        ),
        ("bullet-gap", vec![1, 2, 3], vec![Some(1), Some(2), None]),
        (
            "bare-paragraphs",
            vec![1, 2, 3, 4],
            vec![Some(1), None, None, None],
        ),
        ("deeper-bullet", vec![1, 2, 3], vec![Some(1), None, None]),
        (
            "containers",
            vec![1, 2, 1, 2],
            vec![Some(1), None, Some(1), None],
        ),
        (
            "schemes",
            vec![1, 2, 3, 4, 5, 6, 7],
            vec![Some(1), Some(2), None, Some(4), Some(5), Some(6), Some(7)],
        ),
    ] {
        assert_eq!(package.numbered_ordinals(name)?, ordinals, "{name}");
        let actual = package
            .paragraphs_named(name)?
            .into_iter()
            .filter(|p| {
                p.get("list_style").is_some()
                    && package.list_label(p).unwrap() == keyx_package::ListLabel::Number
            })
            .map(|p| p["list_start"].as_u64())
            .collect::<Vec<_>>();
        assert_eq!(actual, starts, "{name}");
    }
    let clamped = package.paragraphs_named("clamped-return")?;
    assert_eq!(clamped[11]["list_start"], 2);
    assert_eq!(clamped[12]["list_start"], 2);
    let clamped = package.paragraphs_named("clamped-count-on")?;
    let mut ordinals = vec![1; 11];
    ordinals.extend([2, 2, 2]);
    assert_eq!(package.numbered_ordinals("clamped-count-on")?, ordinals);
    for paragraph in &clamped[8..] {
        assert_eq!(paragraph["list_level"], 8);
        assert_eq!(paragraph["list_style"], clamped[8]["list_style"]);
    }
    assert!(clamped[11].get("list_start").is_none());
    assert_eq!(clamped[12]["list_start"], 2);
    assert_eq!(clamped[13]["list_start"], 2);
    package.validate_emitted(&schema::load_pinned()?)?;
    Ok(())
}

#[test]
fn keyx_lists() -> Result<(), Box<dyn Error>> {
    use keyx_package::ListLabel::{Bullet, NoLabel, Number};
    use peitho_core::export::measured::capture::DiagnosticKind;
    let output = fixtures::lists_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(package.numbered_ordinals("sequence")?, [3, 4, 5, 7, 8]);
    assert_eq!(package.numbered_ordinals("nested")?, [3, 7, 4]);
    assert_eq!(package.list_levels("nested")?, [0, 1, 0]);
    assert_eq!(package.numbered_ordinals("interrupted")?, [1, 2, 1, 2]);
    assert_eq!(package.numbered_ordinals("continuation")?, [3, 4]);
    assert_eq!(package.numbered_ordinals("bare-paragraphs")?, [1, 2, 3, 4]);
    assert_eq!(package.numbered_ordinals("deeper-bullet")?, [1, 2, 3]);
    assert_eq!(
        package.numbered_ordinals("nested-continuation")?,
        [1, 1, 2, 3, 1, 2, 4, 2]
    );
    for (name, texts, starts) in [
        (
            "bare-paragraphs",
            vec!["a", "b", "Para", "Para two", "c", "d"],
            vec![Some(1), None, None, None, None, None],
        ),
        (
            "deeper-bullet",
            vec!["a", "x", "y", "b", "c"],
            vec![Some(1), None, None, None, None],
        ),
        (
            "nested-continuation",
            vec!["P", "a", "cont", "b", "c", "deep", "deeper", "d", "Q"],
            vec![
                Some(1),
                Some(1),
                None,
                None,
                None,
                Some(1),
                None,
                None,
                None,
            ],
        ),
    ] {
        let paragraphs = package.paragraphs_named(name)?;
        assert_eq!(package.text_group_count(name)?, 1, "{name}");
        assert_eq!(
            paragraphs
                .iter()
                .map(|p| p["contents"][0]["run"]["string"].as_str().unwrap())
                .collect::<Vec<_>>(),
            texts,
            "{name}",
        );
        assert_eq!(
            paragraphs
                .iter()
                .map(|p| p["list_start"].as_u64())
                .collect::<Vec<_>>(),
            starts,
            "{name}",
        );
    }
    let bare_paragraphs = package.paragraphs_named("bare-paragraphs")?;
    assert_eq!(package.list_label(bare_paragraphs[2])?, NoLabel);
    assert!(bare_paragraphs[3].get("list_style").is_none());
    assert!(bare_paragraphs[3].get("list_level").is_none());
    let deeper_bullet = package.paragraphs_named("deeper-bullet")?;
    assert_eq!(package.list_levels("deeper-bullet")?, [0, 1, 1, 0, 0]);
    assert_eq!(package.list_label(deeper_bullet[1])?, Bullet);
    assert_eq!(package.list_label(deeper_bullet[2])?, Bullet);
    let nested_continuation = package.paragraphs_named("nested-continuation")?;
    assert_eq!(
        package.list_levels("nested-continuation")?,
        [0, 1, 1, 1, 1, 2, 2, 1, 0]
    );
    assert_eq!(package.list_label(nested_continuation[2])?, NoLabel);
    assert_eq!(package.numbered_ordinals("nested-plain")?, [3, 7, 4]);
    assert_eq!(package.numbered_ordinals("adjacent")?, [1, 2, 1, 2]);
    assert_eq!(package.numbered_ordinals("schemes")?, [1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(
        package.list_levels("clamped")?,
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 8]
    );
    assert_eq!(package.numbered_ordinals("clamped")?, [1; 11]);
    assert_eq!(
        package.list_levels("clamped-return")?,
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 8, 8, 8]
    );
    assert_eq!(
        package.numbered_ordinals("clamped-return")?,
        [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2]
    );
    assert_eq!(package.numbered_ordinals("containers")?, [1, 2, 1, 2]);
    assert_eq!(package.text_group_count("containers")?, 2);
    assert_eq!(
        package.numbered_ordinals("sibling-nested")?,
        [1, 1, 2, 2, 1]
    );
    assert_eq!(package.list_levels("sibling-nested")?, [0, 1, 1, 0, 1]);
    assert_eq!(package.text_group_count("sibling-nested")?, 1);
    let begins_plain = package.paragraphs_named("begins-plain")?;
    assert_eq!(package.list_label(begins_plain[0])?, NoLabel);
    let ended = package.paragraphs_named("ended")?;
    assert_eq!(package.list_label(ended.last().unwrap())?, NoLabel);
    assert_eq!(package.last_paragraph_list_label()?, Bullet);
    assert_eq!(
        output
            .diagnostics
            .iter()
            .filter(|d| matches!(d.kind, DiagnosticKind::ListLevelClamped { .. }))
            .count(),
        6
    );
    assert!(!output
        .diagnostics
        .iter()
        .any(|d| matches!(d.kind, DiagnosticKind::AdjacentOrderedLists)));

    let bullets = package.paragraphs_named("bullets")?;
    assert_eq!(package.list_label(bullets[0])?, Bullet);
    assert_eq!(package.list_label(bullets[3])?, NoLabel);
    let red = &package.list_properties(bullets[0])?["font_color"]["rgba"];
    assert_eq!(red["red"], 1.0);
    assert_eq!(red["green"], 0.0);
    assert_eq!(red["blue"], 0.0);
    let black = package.effective_characters(
        "Red label with black text and enough words to dominate the inherited paragraph style",
    )?;
    assert_eq!(black["character_fill"]["color"]["rgba"]["red"], 0.0);
    assert_eq!(
        package.list_properties(bullets[1])?["font_color"]["rgba"]["red"],
        0.0
    );
    assert_eq!(
        package.list_properties(bullets[1])?["font_color"]["rgba"]["blue"],
        0.0
    );
    assert_eq!(
        package.list_level_properties(bullets[0])?["label"]["string"]["string"],
        "•"
    );
    assert_eq!(
        package.list_level_properties(bullets[1])?["label"]["string"]["string"],
        "◦"
    );
    assert_eq!(
        package.list_level_properties(bullets[5])?["label"]["string"]["string"],
        "▪"
    );
    for index in [0, 1, 2, 4, 5] {
        assert_eq!(
            package.list_level_properties(bullets[index])?["text_indent"],
            1.0
        );
    }
    let paragraph_style = package.preset_properties(
        bullets[4]["style"]["preset_identifier"]
            .as_str()
            .ok_or("missing small-run paragraph preset")?,
    )?;
    assert_eq!(paragraph_style["character_properties"]["font_size"], 24.0);
    let small = package.effective_characters("Small first run")?;
    assert_eq!(small["font_size"], 18.0);
    assert_eq!(small["character_fill"]["color"]["rgba"]["blue"], 1.0);
    assert_eq!(
        package.list_properties(bullets[4])?["font_color"]["rgba"]["blue"],
        1.0
    );
    assert!(package
        .list_properties(bullets[3])?
        .get("font_color")
        .is_none());
    let indents = package.list_level_properties(bullets[2])?;
    assert_eq!(indents["label_indent"], 18.0);
    assert_eq!(indents["text_indent"], 1.0);
    let markerless = package.list_level_properties(bullets[3])?;
    assert_eq!(markerless["label_indent"], 0.0);
    assert_eq!(markerless["text_indent"], 0.0);
    let continuation = package.paragraphs_named("continuation")?;
    assert_eq!(package.list_label(continuation[1])?, NoLabel);
    assert!(continuation[1].get("list_start").is_none());
    assert_eq!(package.list_label(continuation[2])?, Number);
    let interrupted = package.paragraphs_named("interrupted")?;
    assert_eq!(package.list_label(interrupted[2])?, NoLabel);
    assert_eq!(package.list_label(interrupted[5])?, NoLabel);
    let root = package.paragraphs_named("root-ended")?;
    assert_eq!(package.text_group_count("root-ended")?, 2);
    assert_eq!(package.numbered_ordinals("root-ended")?, [1, 1, 2]);
    let root_layout = &package.layout_named("root-ended")?["identifier"];
    let root_slide = package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .find(|slide| &slide["layout"] == root_layout)
        .unwrap();
    let root_object = &root_slide["contents"][1];
    assert_eq!(root_object["source_kind"], "user");
    assert!(root_object.get("placeholder_info").is_none());
    let root_plain = root.last().unwrap();
    assert_eq!(
        root_plain["contents"][0]["run"]["string"],
        "After root list."
    );
    assert!(root_plain["list_style"]["preset_identifier"].is_string());
    assert_eq!(package.list_label(root_plain)?, NoLabel);
    assert!(root_plain.get("list_start").is_none());
    for (paragraph, count) in root[1..].iter().zip([1, 2, 1, 1]) {
        assert_eq!(
            package.list_properties(paragraph)?["levels"]
                .as_array()
                .unwrap()
                .len(),
            count
        );
    }
    fixtures::retain("lists.keyx", &output.bytes)?;
    fixtures::retain("lists.md", fixtures::lists_source().as_bytes())?;
    Ok(())
}

#[test]
fn keyx_checker_rejects_redundant_list_starts() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::lists_package()?.bytes)?;
    let schemas = schema::load_pinned()?;
    package.validate_emitted(&schemas)?;
    let layout_id = package.layout_named("flat")?["identifier"].clone();
    let slide = package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .position(|slide| slide["layout"] == layout_id)
        .unwrap();
    let paragraph = format!("/slides/{slide}/contents/0/object/textbox/text/paragraphs/1");
    let counted = package.main.pointer_mut(&paragraph).unwrap();
    assert!(counted.get("list_start").is_none());
    counted["list_start"] = json!(2);
    schemas.validate(&package)?;
    package.validate_probe(&schemas)?;
    let error = package
        .validate_emitted(&schemas)
        .expect_err("checker accepted a redundant list_start")
        .to_string();
    assert!(error.contains(&format!("main.json#{paragraph}")), "{error}");
    assert!(
        error.contains("list_start repeats the number Keynote would count itself; Keynote keeps a written start after edits"),
        "{error}"
    );
    Ok(())
}

#[test]
fn keyx_checker_enforces_list_invariants() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::lists_package()?.bytes)?;
    package.assert_all_references_resolve()?;
    let original = package.main.clone();
    let paragraph = "/slides/0/contents/0/object/textbox/text/paragraphs/0";
    let textbox_id =
        package.main["slides"][0]["contents"][0]["object"]["textbox"]["preset_identifier"].clone();
    for (field, value, message) in [
        (
            "list_style",
            json!({"preset_identifier":"missing-list"}),
            "preset",
        ),
        (
            "list_style",
            json!({"preset_identifier":textbox_id}),
            "list-style preset",
        ),
        (
            "list_style",
            json!({"levels":[{"label":"none","label_indent":0.0,"text_indent":0.0}]}),
            "list-style preset",
        ),
        ("list_level", json!(9), "list_level"),
        ("list_level", json!(-1), "list_level"),
        ("list_level", json!(1.5), "list_level"),
        ("list_start", json!(1), "numbered label"),
    ] {
        package.main = original.clone();
        package.main.pointer_mut(paragraph).unwrap()[field] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an invalid list")
            .to_string();
        assert!(error.contains(message), "{field}: {error}");
    }
    for field in ["list_style", "list_level"] {
        package.main = original.clone();
        package
            .main
            .pointer_mut(paragraph)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(field);
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted incomplete list formatting")
            .to_string();
        assert!(error.contains(field), "{field}: {error}");
    }
    package.main = original.clone();
    let list_id = original.pointer(paragraph).unwrap()["list_style"]["preset_identifier"]
        .as_str()
        .unwrap();
    let index = package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == list_id)
        .unwrap();
    let presets = package.presets.clone();
    package.presets[index]["properties"]["levels"] = json!([]);
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted a list level outside its style")
        .to_string();
    assert!(error.contains("levels"), "{error}");
    package.presets = presets;
    let numbered = "/slides/1/contents/0/object/textbox/text/paragraphs/0";
    for value in [json!(0), json!(-1), json!(4294967296_u64), json!(1.5)] {
        package.main = original.clone();
        package.main.pointer_mut(numbered).unwrap()["list_start"] = value;
        let error = package
            .assert_all_references_resolve()
            .expect_err("checker accepted an invalid ordinal")
            .to_string();
        assert!(error.contains("list_start"), "{error}");
    }
    package.main = original.clone();
    package
        .main
        .pointer_mut(numbered)
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("list_start");
    // Apple's schema makes list_start optional, including on the first item.
    // The first numbered item of a container at a level is always explicit;
    // a later list whose first number is previous + 1 with the same preset counts on.
    schema::load_pinned()?.validate(&package)?;
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted a first numbered item without list_start")
        .to_string();
    assert!(error.contains(&format!("main.json#{numbered}")), "{error}");
    assert!(error.contains("list_start"), "{error}");
    package.main = original.clone();
    package.main.pointer_mut(paragraph).unwrap()["style"]["left_indent"] = json!(24.0);
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted duplicate list and paragraph indents")
        .to_string();
    assert!(error.contains("paragraph indents"), "{error}");
    package.main = original;
    let layout_id = package.layout_named("root-ended")?["identifier"].clone();
    let slide = package.main["slides"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|slide| slide["layout"] == layout_id)
        .unwrap();
    let plain = slide["contents"][1]["object"]["textbox"]["text"]["paragraphs"]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap()
        .as_object_mut()
        .unwrap();
    for field in ["list_style", "list_level", "list_start"] {
        plain.remove(field);
    }
    let error = package
        .assert_all_references_resolve()
        .expect_err("checker accepted an implicit list terminator")
        .to_string();
    assert!(
        error.contains("paragraph after a list must explicitly select a list-style preset"),
        "{error}"
    );
    Ok(())
}

#[test]
fn keyx_list_placement_preserves_paragraphs_with_an_unrepresentable_unused_default(
) -> Result<(), Box<dyn Error>> {
    let output = fixtures::lists_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    let paragraphs = package.paragraphs_named("list-placement")?;
    assert_eq!(paragraphs.len(), 5);
    for (paragraph, (text, level, label_indent, text_indent)) in paragraphs.iter().zip([
        ("Parent", 0, 0.0, 1.0),
        ("Child", 1, 0.0, 1.0),
        ("Child", 1, 12.0, 0.5),
        ("Child", 1, 0.0, 2.0),
        ("Child", 1, 48.0, 2.0),
    ]) {
        assert_eq!(paragraph["contents"][0]["run"]["string"], text);
        assert_eq!(paragraph["list_level"], level);
        assert_eq!(
            package.list_level_properties(paragraph)?,
            &json!({"label":{"string":{"string":"•"}},"label_indent":label_indent,"text_indent":text_indent})
        );
        assert!(paragraph.get("list_start").is_none());
    }
    assert_eq!(
        package.list_properties(paragraphs[0])?["levels"][1],
        json!({"label":"none","label_indent":0.0,"text_indent":0.0})
    );
    for paragraph in &paragraphs[1..] {
        assert_eq!(
            package.list_properties(paragraph)?["levels"][0],
            json!({"label":{"string":{"string":"•"}},"label_indent":0.0,"text_indent":1.0})
        );
    }
    let layout_id = &package.layout_named("list-placement")?["identifier"];
    assert_eq!(
        &package.main["slides"].as_array().unwrap().last().unwrap()["layout"],
        layout_id
    );
    Ok(())
}

#[test]
fn keyx_schema_checks_list_preset_properties() -> Result<(), Box<dyn Error>> {
    let mut package = KeyxPackage::read(&fixtures::lists_package()?.bytes)?;
    let schemas = schema::load_pinned()?;
    schemas.validate(&package)?;
    let paragraph = "/slides/0/contents/0/object/textbox/text/paragraphs/0";
    let id = package.main.pointer(paragraph).unwrap()["list_style"]["preset_identifier"].clone();
    let list_index = package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == id)
        .unwrap();
    let original = package.presets.clone();
    for (path, value) in [
        ("/properties/levels/0/label", json!("unknown")),
        ("/properties/levels/0/label/string/string", json!(42)),
        ("/properties/levels/0/label_indent", json!(-1)),
        ("/properties/levels/0/text_indent", json!("points")),
        ("/properties/font_color", json!("red")),
    ] {
        package.presets = original.clone();
        *package.presets[list_index].pointer_mut(path).unwrap() = value;
        let error = schemas
            .validate(&package)
            .expect_err("schema accepted a malformed list preset")
            .to_string();
        assert!(
            error.contains(&format!("presets.json#/{list_index}/properties")),
            "{error}"
        );
        assert!(error.contains(".schema.json#"), "{error}");
    }
    package.presets = original;
    let box_id =
        package.main["slides"][0]["contents"][0]["object"]["textbox"]["preset_identifier"].clone();
    package.main.pointer_mut(paragraph).unwrap()["list_style"]["preset_identifier"] = box_id;
    let error = schemas
        .validate(&package)
        .expect_err("schema accepted mixed list and textbox preset use")
        .to_string();
    assert!(error.contains("more than one kind"), "{error}");
    Ok(())
}

#[test]
fn keyx_task7_list_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::task7_text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    let original = KeyxPackage::read(&fixtures::task6_text_probe_package()?)?;
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..69],
        original.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..69],
        original.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..original.presets.as_array().unwrap().len()],
        original.presets.as_array().unwrap()
    );
    assert_eq!(package.manifest, original.manifest);
    let names = [
        "list-bullet-basic",
        "list-bullet-indents",
        "list-with-left-indent",
        "list-number-starts",
        "list-number-no-start",
        "list-interrupted",
        "list-nested",
        "list-label-colour",
        "list-none-marker",
        "list-first-line-space",
    ];
    assert_eq!(package.slide_count(), 83);
    for (index, name) in names.into_iter().enumerate() {
        let slide = &package.main["slides"][69 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(objects.len(), if index == 5 { 2 } else { 1 });
        for object in objects {
            let textbox = &object["object"]["textbox"];
            assert!(textbox.is_object());
            assert!(textbox["text"].to_string().contains(name));
            let preset =
                package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
            let properties = package.preset_properties(
                preset["paragraph_properties"]["preset_identifier"]
                    .as_str()
                    .unwrap(),
            )?;
            assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
            assert_eq!(properties["character_properties"]["font_size"], 24.0);
            assert_eq!(
                properties["line_spacing"],
                json!({"kind":"exact","value":30.0})
            );
            assert_eq!(textbox["geometry"]["position"]["y"], 96.0);
            assert_eq!(
                textbox["geometry"]["size"]["width"],
                if index == 5 { 426.0 } else { 852.0 }
            );
        }
    }
    assert_eq!(
        package.probe_numbered_ordinals_in(package.paragraphs_named("list-number-starts")?)?,
        [3, 4, 5, 1, 7, 8]
    );
    assert_eq!(
        package.list_levels("list-number-starts")?,
        [0, 0, 0, 1, 0, 0]
    );
    let no_start = package.paragraphs_named("list-number-no-start")?;
    assert!(no_start.iter().all(|p| p.get("list_start").is_none()));
    for result in [
        package.numbered_ordinals("list-number-no-start"),
        package.probe_numbered_ordinals_in(no_start.iter().copied()),
    ] {
        let error = result
            .expect_err("reader accepted indeterminate probe numbering")
            .to_string();
        assert!(
            error.contains("requires list_start without an earlier compatible count"),
            "{error}"
        );
    }
    assert_eq!(package.list_levels("list-nested")?, [0, 1, 2, 1, 0]);
    for (name, label_indent) in [
        ("list-bullet-basic", 0.0),
        ("list-bullet-indents", 18.0),
        ("list-with-left-indent", 18.0),
    ] {
        let items = package.paragraphs_named(name)?;
        assert_eq!(items.len(), 3);
        for paragraph in items {
            let properties = package.list_level_properties(paragraph)?;
            assert_eq!(properties["label_indent"], label_indent);
            assert_eq!(properties["text_indent"], 1.0);
        }
    }
    let added_indents = &package.main["slides"][71]["contents"][0]["object"]["textbox"];
    let box_properties =
        package.preset_properties(added_indents["preset_identifier"].as_str().unwrap())?;
    let paragraph_properties = package.preset_properties(
        box_properties["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap(),
    )?;
    assert_eq!(paragraph_properties["left_indent"], 42.0);
    assert_eq!(paragraph_properties["first_line_indent"], 18.0);
    for paragraph in package.paragraphs_named("list-with-left-indent")? {
        assert!(paragraph["style"].get("left_indent").is_none());
        assert!(paragraph["style"].get("first_line_indent").is_none());
    }
    let interrupted = package.paragraphs_named("list-interrupted")?;
    assert_eq!(interrupted.len(), 10);
    assert_eq!(
        package.probe_numbered_ordinals_in(interrupted[..5].iter().copied())?,
        [1, 2, 1, 2]
    );
    assert!(interrupted[5..]
        .iter()
        .all(|p| p.get("list_start").is_none()));
    for index in [2, 7] {
        assert_eq!(
            package.list_label(interrupted[index])?,
            keyx_package::ListLabel::NoLabel
        );
    }
    for paragraph in package.paragraphs_named("list-label-colour")? {
        assert_eq!(
            package.list_properties(paragraph)?["font_color"],
            json!({"rgba":{"color_space":"srgb","red":1.0,"green":0.0,"blue":0.0,"alpha":1.0}})
        );
    }
    let markerless = package.paragraphs_named("list-none-marker")?;
    assert_eq!(markerless[0]["list_level"], 1);
    assert_eq!(
        package.list_label(markerless[0])?,
        keyx_package::ListLabel::NoLabel
    );
    assert_eq!(markerless[0]["style"]["left_indent"], 48.0);
    assert_eq!(markerless[0]["style"]["first_line_indent"], 48.0);
    let spacing = package.paragraphs_named("list-first-line-space")?;
    assert!(spacing[0].get("list_style").is_none());
    assert!(spacing[1..]
        .iter()
        .all(|p| p["style"]["space_before"] == 18.0));
    for (index, (name, paragraph_size, runs)) in [
        ("list-paragraph-size-48", 48.0, vec![("Probe A", None)]),
        ("list-run-size-48", 24.0, vec![("Probe B", Some(48.0))]),
        (
            "list-mixed-run-sizes",
            24.0,
            vec![("Pro", Some(12.0)), ("be C", Some(48.0))],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let slide = &package.main["slides"][79 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let objects = slide["contents"].as_array().unwrap();
        assert_eq!(objects.len(), 1);
        let textbox = &objects[0]["object"]["textbox"];
        assert_eq!(textbox["geometry"]["position"]["x"], 54.0);
        assert_eq!(
            textbox["geometry"]["position"],
            package.main["slides"][69]["contents"][0]["object"]["textbox"]["geometry"]["position"]
        );
        let paragraphs = package.paragraphs_named(name)?;
        assert_eq!(paragraphs.len(), 1);
        let paragraph = paragraphs[0];
        let properties =
            package.preset_properties(paragraph["style"]["preset_identifier"].as_str().unwrap())?;
        assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
        assert_eq!(
            properties["character_properties"]["font_size"],
            paragraph_size
        );
        assert_eq!(
            package.list_label(paragraph)?,
            keyx_package::ListLabel::Bullet
        );
        assert_eq!(paragraph["list_level"], 0);
        let level = package.list_level_properties(paragraph)?;
        assert_eq!(level["label_indent"], 0.0);
        assert_eq!(level["text_indent"], 1.0);
        let contents = paragraph["contents"].as_array().unwrap();
        assert_eq!(contents.len(), runs.len());
        for (content, (text, size)) in contents.iter().zip(runs) {
            let run = &content["run"];
            assert_eq!(run["string"], text);
            if let Some(size) = size {
                let delta = package
                    .preset_properties(run["style"]["preset_identifier"].as_str().unwrap())?;
                assert_eq!(delta, &json!({"font_size":size}));
            } else {
                assert!(run.get("style").is_none());
            }
            assert_eq!(
                package.effective_characters(text)?["font_size"],
                size.unwrap_or(paragraph_size)
            );
        }
    }
    let slide = &package.main["slides"][82];
    assert_eq!(
        slide["layout"],
        package.layout_named("list-decimal-paren-right")?["identifier"]
    );
    assert_eq!(slide["contents"].as_array().unwrap().len(), 1);
    let textbox = &slide["contents"][0]["object"]["textbox"];
    assert_eq!(
        textbox["geometry"],
        package.main["slides"][69]["contents"][0]["object"]["textbox"]["geometry"]
    );
    let paragraphs = package.paragraphs_named("list-decimal-paren-right")?;
    assert_eq!(paragraphs.len(), 3);
    assert_eq!(
        package.probe_numbered_ordinals_in(paragraphs.iter().copied())?,
        [1, 2, 3]
    );
    for result in [
        package.numbered_ordinals("list-decimal-paren-right"),
        package.numbered_ordinals_in(paragraphs.iter().copied()),
    ] {
        let error = result
            .expect_err("product reader accepted a redundant probe start")
            .to_string();
        assert!(error.contains("list_start repeats"), "{error}");
    }
    for paragraph in paragraphs {
        let properties =
            package.preset_properties(paragraph["style"]["preset_identifier"].as_str().unwrap())?;
        assert_eq!(properties["character_properties"]["font_name"], "Helvetica");
        assert_eq!(properties["character_properties"]["font_size"], 24.0);
        assert_eq!(
            package.list_level_properties(paragraph)?["label"]["number"]["number_format"],
            json!({"kind":"numeric","format":"paren","upper":false})
        );
    }
    package.validate_probe(&schema::load_pinned()?)?;
    fixtures::retain("text-probe-task7.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_breaks_before_styled_text_are_unstyled() -> Result<(), Box<dyn Error>> {
    for kind in ["break-highlight", "break-underline", "break-strike"] {
        let bytes = fixtures::unsupported_text_package(kind)?.bytes;
        let package = KeyxPackage::read(&bytes)?;
        package.assert_all_references_resolve()?;
        let textbox = package.text_placeholder(&package.main["slides"][0], "body")?;
        let contents = textbox["text"]["paragraphs"][0]["contents"]
            .as_array()
            .unwrap();
        assert_eq!(
            contents.len(),
            3,
            "{kind}: breaks must not carry the following style"
        );
        assert_eq!(contents[0], json!({"run":{"string":"first"}}));
        assert_eq!(contents[1], json!({"run":{"string":"\u{2028}"}}));
        assert_eq!(contents[2]["run"]["string"], "second");
        assert!(contents[2]["run"]["style"]["preset_identifier"].is_string());
    }
    Ok(())
}

#[test]
fn keyx_checker_enforces_paint_shape_invariants() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let mut accepted = Vec::new();
    for case in [
        "missing-geometry",
        "null-geometry",
        "missing-stroke",
        "null-stroke",
        "preset",
        "text",
        "placeholder",
        "placeholder-info-only",
        "placeholder-info-no-source",
        "order",
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let preset = package.main["slides"][1]["contents"][2]["object"]["textbox"]
            ["preset_identifier"]
            .clone();
        let shape = &mut package.main["slides"][1]["contents"][0]["object"]["shape"];
        match case {
            "missing-geometry" => {
                shape.as_object_mut().unwrap().remove("geometry");
            }
            "null-geometry" => shape["geometry"] = serde_json::Value::Null,
            "missing-stroke" => {
                shape.as_object_mut().unwrap().remove("stroke");
            }
            "null-stroke" => shape["stroke"] = serde_json::Value::Null,
            "preset" => shape["preset_identifier"] = preset,
            "text" => shape["text"] = json!({"paragraphs":[]}),
            "placeholder" => {
                let contents = package.main["slides"][1]["contents"]
                    .as_array_mut()
                    .unwrap();
                contents[0]["placeholder_info"] = contents[2]["placeholder_info"].clone();
                contents[0]["source_kind"] = json!("placeholder");
                contents[2]["source_kind"] = json!("user");
                contents[2]
                    .as_object_mut()
                    .unwrap()
                    .remove("placeholder_info");
            }
            "placeholder-info-only" | "placeholder-info-no-source" => {
                let mut object = package.main["slides"][1]["contents"][0].clone();
                object["placeholder_info"] = json!({"tagged":"paint"});
                if case == "placeholder-info-no-source" {
                    object.as_object_mut().unwrap().remove("source_kind");
                }
                package.main["theme"]["slide_layouts"][1]["contents"]
                    .as_array_mut()
                    .unwrap()
                    .insert(0, object);
            }
            "order" => package.main["slides"][1]["contents"]
                .as_array_mut()
                .unwrap()
                .swap(0, 2),
            _ => unreachable!("paint shape corruption"),
        }
        package.assert_probe_references_resolve()?;
        if package.assert_all_references_resolve().is_ok() {
            accepted.push(case);
        }
    }
    assert!(
        accepted.is_empty(),
        "accepted invalid paint shapes: {accepted:?}"
    );
    Ok(())
}

#[test]
fn keyx_checker_rejects_character_preset_parents() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let schemas = schema::load_pinned()?;
    let mut package = KeyxPackage::read(&bytes)?;
    let id = package.run_named("bold-off")?["style"]["preset_identifier"].clone();
    let parent = package.run_named("italic")?["style"]["preset_identifier"].clone();
    let preset = package
        .presets
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["identifier"] == id)
        .unwrap();
    preset["parent_identifier"] = parent;
    package.assert_probe_references_resolve()?;
    let error = package
        .assert_all_references_resolve()
        .expect_err("accepted a parented character delta");
    assert!(error.to_string().contains("parent_identifier"), "{error}");
    for parent in [json!("not-a-registered-preset"), serde_json::Value::Null] {
        let mut package = KeyxPackage::read(&bytes)?;
        let preset = package
            .presets
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|p| p["identifier"] == id)
            .unwrap();
        preset["parent_identifier"] = parent;
        let error = package
            .validate_emitted(&schemas)
            .expect_err("character parents must be rejected before schema traversal");
        assert!(
            error
                .to_string()
                .contains("must not have parent_identifier"),
            "followed a character parent before rejecting it: {error}"
        );
    }
    Ok(())
}

#[test]
fn keyx_text_fixtures_have_light_backgrounds() -> Result<(), Box<dyn Error>> {
    let white = source_support::capture_png_color(1280, 720, false, [255, 255, 255, 255]);
    for bytes in [
        fixtures::text_differences_package()?.bytes,
        fixtures::text_geometry_package()?.bytes,
    ] {
        let package = KeyxPackage::read(&bytes)?;
        assert_eq!(
            package.data_entries_with_bytes(white.bytes()),
            1,
            "dark text needs a light slide background"
        );
    }
    Ok(())
}

#[test]
fn keyx_text_differences() -> Result<(), Box<dyn Error>> {
    let output = fixtures::text_differences_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(package.plain_text()?, fixtures::expected_text());
    assert_eq!(package.character_delta("bold-off")?, json!({"bold":false}));
    assert_eq!(package.character_delta("italic")?, json!({"italic":true}));
    assert_eq!(
        package.character_delta("strike")?,
        json!({"strikethrough":"single"})
    );
    assert_eq!(
        package.character_delta("underline")?,
        json!({"underline":"single"})
    );
    assert_eq!(
        package.character_delta("super")?,
        json!({"baseline_shift":7.2})
    );
    assert_eq!(
        package.character_delta("sub")?,
        json!({"baseline_shift":-6.0})
    );
    assert_eq!(
        package.character_delta("inline-code")?,
        json!({"background_color":{"rgba":{
        "color_space":"srgb","red":1.0,"green":224.0/255.0,"blue":128.0/255.0,"alpha":0.5}}})
    );
    assert!(package
        .run_named("Inherited bold text. ")?
        .get("style")
        .is_none());
    assert_eq!(
        package.run_named("bold-off")?["style"],
        package.run_named("bold-again")?["style"]
    );
    assert_eq!(package.text_group_count("mixed")?, 3);
    // Both checked size and spacing change proportionally: their Keynote
    // tracking ratio is inherited. Baseline shift uses the effective 36 pt.
    assert_eq!(
        package.character_delta("large-super")?,
        json!({"font_size":36.0,"baseline_shift":10.8})
    );
    let base = package.effective_characters("Inherited bold text. ")?;
    assert_eq!(
        base,
        json!({"font_name":"Helvetica","font_size":24.0,"bold":true,"italic":false,
        "tracking":1.0/24.0,"character_fill":{"color":{"rgba":{"color_space":"srgb","red":17.0/255.0,"green":34.0/255.0,"blue":51.0/255.0,"alpha":1.0}}}})
    );
    for (name, key, value) in [
        ("bold-off", "bold", json!(false)),
        ("italic", "italic", json!(true)),
        ("strike", "strikethrough", json!("single")),
        ("underline", "underline", json!("single")),
        ("super", "baseline_shift", json!(7.2)),
        ("sub", "baseline_shift", json!(-6.0)),
    ] {
        let mut expected = base.clone();
        expected[key] = value;
        assert_eq!(package.effective_characters(name)?, expected, "{name}");
    }
    let keyword = package.effective_characters("    let")?;
    assert_eq!(keyword["font_name"], "Courier");
    assert_eq!(keyword["font_size"], 18.0);
    assert_eq!(
        keyword["character_fill"]["color"]["rgba"]["red"],
        190.0 / 255.0
    );
    let free = package.run_named("    second-code  \tend")?;
    assert_eq!(
        package.character_delta(free)?,
        json!({"font_name":"Courier","font_size":18.0})
    );
    assert_eq!(
        package.effective_characters("    second-code  \tend")?["bold"],
        false
    );
    let raw = std::str::from_utf8(package.main_json_bytes())?;
    assert!(raw.contains("\\u0001"));
    assert!(raw.contains("\\t"));
    assert!(!raw.contains('\u{0001}'));
    let objects = package.main["slides"][1]["contents"].as_array().unwrap();
    assert_eq!(objects.len(), 5);
    assert!(objects[..2]
        .iter()
        .all(|o| o["object"].get("shape").is_some()));
    assert!(objects[2..]
        .iter()
        .all(|o| o["object"].get("textbox").is_some()));
    let shape = &objects[0]["object"]["shape"];
    // Frames are already inset to the stroke centre by sealed derivation.
    assert_eq!(
        shape["geometry"],
        json!({"position":{"x":31.5,"y":121.5},"size":{"width":447.0,"height":162.0}})
    );
    assert_eq!(shape["stroke"]["line"]["width"], 3.0);
    assert_eq!(shape["stroke"]["line"]["color"]["rgba"]["alpha"], 0.5);
    assert_eq!(shape["fill"]["color"]["rgba"]["alpha"], 0.75);
    assert!(shape["path"]["bezier"]["path"]
        .as_str()
        .unwrap()
        .contains('A'));
    assert_eq!(objects[1]["object"]["shape"]["stroke"], "empty");
    assert_eq!(output.bytes, fixtures::text_differences_package()?.bytes);
    fixtures::retain("text.keyx", &output.bytes)?;
    Ok(())
}

#[test]
fn keyx_checker_enforces_sparse_character_presets() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::layout_binding_package()?.bytes;
    let run_path = "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run";
    for (style, properties) in [
        (json!({"bold":true}), json!({"bold":true})),
        (
            json!({"preset_identifier":"character","bold":true}),
            json!({"bold":true}),
        ),
        (json!({"preset_identifier":"character"}), json!({})),
        (
            json!({"preset_identifier":"character"}),
            json!({"alignment":"left"}),
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        package.main.pointer_mut(run_path).unwrap()["style"] = style;
        package
            .presets
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier":"character","properties":properties}));
        package.assert_probe_references_resolve()?;
        assert!(
            package.assert_all_references_resolve().is_err(),
            "accepted inline or invalid character style"
        );
    }
    let bytes = fixtures::text_differences_package()?.bytes;
    let mut package = KeyxPackage::read(&bytes)?;
    let preset = package
        .preset(
            package.run_named("bold-off")?["style"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?
        .clone();
    let mut duplicate = preset;
    duplicate["identifier"] = json!("duplicate-character");
    package.presets.as_array_mut().unwrap().push(duplicate);
    assert!(
        package.assert_all_references_resolve().is_err(),
        "accepted duplicate character delta"
    );
    Ok(())
}

#[test]
fn keyx_schema_checks_character_preset_properties() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let schemas = schema::load_pinned()?;
    for (run, property, bad) in [
        ("bold-off", "bold", json!("false")),
        ("strike", "strikethrough", json!(true)),
        ("underline", "underline", json!("bogus")),
        ("super", "baseline_shift", json!("7.2")),
        ("inline-code", "background_color", json!(42)),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let id = package.run_named(run)?["style"]["preset_identifier"].clone();
        let index = package
            .presets
            .as_array()
            .unwrap()
            .iter()
            .position(|p| p["identifier"] == id)
            .unwrap();
        package.presets[index]["properties"][property] = bad;
        let error = schemas.validate(&package).unwrap_err().to_string();
        assert!(
            error.contains(&format!("presets.json#/{index}/properties/{property}: ")),
            "{error}"
        );
        assert!(error.contains("CharacterProperties"), "{error}");
    }
    Ok(())
}

#[test]
fn keyx_script_fonts_follow_only_the_east_asian_stretches() -> Result<(), Box<dyn Error>> {
    let output = fixtures::script_runs_package(false)?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted_with_number_fonts(
        &schema::load_pinned()?,
        fixtures::SCRIPT_NUMBER_FONT_PAIRS,
    )?;
    for (index, name) in fixtures::SCRIPT_PROBES.into_iter().enumerate() {
        let slide = &package.main["slides"][index];
        let objects = slide["contents"].as_array().unwrap();
        let paragraph = if index == 4 {
            &objects[0]["object"]["table"]["content"][1]["cells"][0]["unformatted_value"]
                ["rich_text"]["paragraphs"][0]
        } else {
            &objects[0]["object"]["textbox"]["text"]["paragraphs"][0]
        };
        let runs = package.styled_runs(paragraph)?;
        assert_eq!(
            runs.iter()
                .map(|(text, _)| text.as_str())
                .collect::<String>(),
            fixtures::SCRIPT_TEXT,
            "{name}"
        );
        let expected = if index == 7 {
            vec![fixtures::SCRIPT_TEXT]
        } else {
            vec!["Latin ", "日本語", " Latin"]
        };
        assert_eq!(
            runs.iter()
                .map(|(text, _)| text.as_str())
                .collect::<Vec<_>>(),
            expected,
            "{name}"
        );
        // Count from the input's known Japanese characters, independently of
        // the emitter's classifier and its chosen stretch boundaries.
        let expected_count = if index == 7 {
            0
        } else {
            fixtures::SCRIPT_TEXT
                .chars()
                .filter(|c| "日本語".contains(*c))
                .count()
        };
        let mut count = 0;
        for (text, delta) in &runs {
            let east_asian = index != 7 && text.chars().any(|c| "日本語".contains(c));
            assert_eq!(
                delta["font_name"].as_str(),
                east_asian.then_some("Hiragino Mincho ProN"),
                "{name}: {text}"
            );
            if east_asian {
                count += text.chars().count();
            }
        }
        assert_eq!(count, expected_count, "{name}");
        if index != 7 {
            let mut inherited_delta = runs[0].1.clone();
            inherited_delta.as_object_mut().unwrap().remove("font_name");
            for (_, delta) in &runs {
                let mut delta = delta.clone();
                delta.as_object_mut().unwrap().remove("font_name");
                assert_eq!(
                    delta, inherited_delta,
                    "{name}: a stretch lost a run property"
                );
            }
        }
        if index == 2 {
            for part in paragraph["contents"].as_array().unwrap() {
                assert_eq!(
                    part["hyperlink"]["target"]["url"],
                    "https://example.com/scripts"
                );
            }
        }
        if index == 5 {
            assert!(runs
                .iter()
                .all(|(_, delta)| delta.get("background_color").is_some()));
        }
        if matches!(index, 6 | 8) {
            let number = &objects[1]["object"]["textbox"]["text"]["paragraphs"][0];
            let number_runs = package.styled_runs(number)?;
            let input = if index == 6 { "Page 7 頁" } else { " 頁" };
            assert_eq!(
                number_runs
                    .iter()
                    .map(|(s, _)| s.as_str())
                    .collect::<String>(),
                input
            );
            assert_eq!(
                number_runs
                    .iter()
                    .filter(|(_, d)| d["font_name"] == "Hiragino Mincho ProN")
                    .map(|(s, _)| s.chars().count())
                    .sum::<usize>(),
                input.matches('頁').count()
            );
            assert_eq!(number_runs.last().unwrap().0, "頁");
            for (text, delta) in number_runs {
                assert_eq!(
                    delta["font_name"].as_str(),
                    text.contains('頁').then_some("Hiragino Mincho ProN"),
                    "{name} number: {text}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_equal_script_pair_preserves_package_bytes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::script_runs_package(true)?.bytes;
    let digest = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    // Recorded by running this input through the pre-split exporter.
    assert_eq!(
        digest,
        "9a04ab5b34f9fef6b55ecda22b60d3861e1be40d7c411756cfb6e5783db01e3b"
    );
    Ok(())
}

#[test]
fn keyx_table_script_fonts_accept_inherited_and_overridden_pairs() -> Result<(), Box<dyn Error>> {
    for override_font in [false, true] {
        let output = fixtures::table_script_fonts_package(override_font)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.validate_emitted(&schema::load_pinned()?)?;
        let table = package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|object| object["object"].get("table"))
            .ok_or("missing table")?;
        let paragraph =
            &table["content"][1]["cells"][0]["unformatted_value"]["rich_text"]["paragraphs"][0];
        let runs = package.styled_runs(paragraph)?;
        assert_eq!(
            runs.iter()
                .map(|(text, _)| text.as_str())
                .collect::<Vec<_>>(),
            ["Latin ", "日本語"]
        );
        assert_eq!(runs[1].1["font_name"], "Hiragino Sans");
        assert_ne!(runs[0].1["font_name"], "Hiragino Sans");
    }
    Ok(())
}

#[test]
fn keyx_script_probes_append_after_all_existing_slides() -> Result<(), Box<dyn Error>> {
    let before_bytes = fixtures::before_script_probes_package()?;
    let before = KeyxPackage::read(&before_bytes)?;
    let bytes = fixtures::before_script_review_probes_package()?;
    assert_eq!(
        Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        "48f67ac1ee51424d35b66298a8bec0bec38a1a9e7ba2265a35aebabc427994c2"
    );
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!(
        package.slide_count(),
        before.slide_count() + fixtures::SCRIPT_PROBES.len()
    );
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..before.slide_count()],
        before.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..before.layout_count()],
        before.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..before.presets.as_array().unwrap().len()],
        before.presets.as_array().unwrap()
    );
    let old_slides = serde_json::to_string(&before.main["slides"])?;
    let mut before_zip = ZipArchive::new(Cursor::new(&before_bytes))?;
    let mut after_zip = ZipArchive::new(Cursor::new(&bytes))?;
    let mut old_main = String::new();
    let mut new_main = String::new();
    before_zip
        .by_name("main.json")?
        .read_to_string(&mut old_main)?;
    after_zip
        .by_name("main.json")?
        .read_to_string(&mut new_main)?;
    assert!(old_main.contains(&old_slides));
    assert!(new_main.contains(&old_slides[..old_slides.len() - 1]));
    assert_eq!(before_zip.len(), after_zip.len());
    for index in 0..before_zip.len() {
        let entry = before_zip.by_index(index)?;
        if matches!(entry.name(), "main.json" | "presets.json") {
            continue;
        }
        let after = after_zip.by_name(entry.name())?;
        let start = entry.data_start() as usize;
        let after_start = after.data_start() as usize;
        assert_eq!(
            before_bytes[start..start + entry.compressed_size() as usize],
            bytes[after_start..after_start + after.compressed_size() as usize]
        );
    }
    for (offset, name) in fixtures::SCRIPT_PROBES.into_iter().enumerate() {
        let index = before.slide_count() + offset;
        assert_eq!(package.main["slides"][index]["identifier"], name);
        assert_eq!(
            package.main["slides"][index]["layout"],
            package.layout_named(name)?["identifier"]
        );
    }
    Ok(())
}

#[test]
fn keyx_neutral_and_rounded_decoration_probes_preserve_slides_1_through_241(
) -> Result<(), Box<dyn Error>> {
    let before_bytes = fixtures::before_rounded_decoration_probe_package()?;
    let before_digest = Sha256::digest(&before_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let before = KeyxPackage::read(&before_bytes)?;
    assert_eq!(before.slide_count(), 241);
    let preceding = KeyxPackage::read(&fixtures::before_script_review_probes_package()?)?;
    assert_eq!(preceding.slide_count(), 239);
    assert_eq!(
        &before.main["slides"].as_array().unwrap()[..preceding.slide_count()],
        preceding.main["slides"].as_array().unwrap(),
        "appending review probes must preserve every earlier slide field"
    );
    assert_eq!(
        &before.main["theme"]["slide_layouts"].as_array().unwrap()[..preceding.layout_count()],
        preceding.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &before.presets.as_array().unwrap()[..preceding.presets.as_array().unwrap().len()],
        preceding.presets.as_array().unwrap()
    );
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    assert_eq!(package.slide_count(), 242);
    assert_eq!(
        &package.main["slides"].as_array().unwrap()[..241],
        before.main["slides"].as_array().unwrap()
    );
    assert_eq!(
        &package.main["theme"]["slide_layouts"].as_array().unwrap()[..before.layout_count()],
        before.main["theme"]["slide_layouts"].as_array().unwrap()
    );
    assert_eq!(
        &package.presets.as_array().unwrap()[..before.presets.as_array().unwrap().len()],
        before.presets.as_array().unwrap()
    );
    let old_slides = serde_json::to_string(&before.main["slides"])?;
    let mut before_zip = ZipArchive::new(Cursor::new(&before_bytes))?;
    let mut after_zip = ZipArchive::new(Cursor::new(&bytes))?;
    let mut old_main = String::new();
    let mut new_main = String::new();
    before_zip
        .by_name("main.json")?
        .read_to_string(&mut old_main)?;
    after_zip
        .by_name("main.json")?
        .read_to_string(&mut new_main)?;
    assert!(old_main.contains(&old_slides));
    assert!(new_main.contains(&old_slides[..old_slides.len() - 1]));
    assert_eq!(before_zip.len(), after_zip.len());
    for index in 0..before_zip.len() {
        let entry = before_zip.by_index(index)?;
        if matches!(entry.name(), "main.json" | "presets.json") {
            continue;
        }
        let after = after_zip.by_name(entry.name())?;
        let start = entry.data_start() as usize;
        let after_start = after.data_start() as usize;
        assert_eq!(
            before_bytes[start..start + entry.compressed_size() as usize],
            bytes[after_start..after_start + after.compressed_size() as usize]
        );
    }
    for (offset, name) in fixtures::SCRIPT_REVIEW_PROBES.into_iter().enumerate() {
        let slide = &package.main["slides"][239 + offset];
        assert_eq!(slide["identifier"], name);
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let textbox = &slide["contents"][0]["object"]["textbox"];
        let paragraph = &textbox["text"]["paragraphs"][0];
        let runs = package.styled_runs(paragraph)?;
        let text = fixtures::SCRIPT_IVS_TEXT;
        assert_eq!(
            runs.iter()
                .map(|(text, _)| text.as_str())
                .collect::<String>(),
            text
        );
        let expected = match offset {
            0 => vec!["葛\u{e0100}飾区", " ", "と", " ", "葛飾区"],
            _ => vec![text],
        };
        assert_eq!(
            runs.iter()
                .map(|(text, _)| text.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        for (text, delta) in runs {
            let east_asian =
                offset % 2 == 0 && text.chars().all(|c| "葛飾区と\u{e0100}".contains(c));
            assert_eq!(
                delta.get("font_name"),
                east_asian.then(|| json!("Hiragino Mincho ProN")).as_ref()
            );
        }
        let properties =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph = package.preset_properties(
            properties["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(paragraph["character_properties"]["font_name"], "Helvetica");
    }
    let slide = &package.main["slides"][241];
    assert_eq!(slide["identifier"], "rounded-code-decoration");
    assert_eq!(
        slide["layout"],
        package.layout_named("rounded-code-decoration")?["identifier"]
    );
    let objects = slide["contents"].as_array().unwrap();
    assert_eq!(
        objects.len(),
        3,
        "outer box, decoration and native code text"
    );
    let outer = &objects[0]["object"]["shape"];
    assert!(outer.is_object());
    assert!(outer.get("path").is_none(), "outer box must stay square");
    let decoration = &objects[1]["object"]["shape"];
    assert_eq!(
        decoration["geometry"],
        json!({"position":{"x":60.75,"y":120.75},"size":{"width":298.5,"height":88.5}})
    );
    assert_eq!(
        decoration["fill"]["color"]["rgba"],
        json!({"color_space":"srgb","red":238.0/255.0,"green":242.0/255.0,"blue":247.0/255.0,"alpha":1.0})
    );
    assert_eq!(decoration["stroke"]["line"]["width"], 1.5);
    assert_eq!(
        decoration["stroke"]["line"]["color"]["rgba"],
        json!({"color_space":"srgb","red":51.0/255.0,"green":85.0/255.0,"blue":119.0/255.0,"alpha":1.0})
    );
    // Read commands from the package independently of ShapeGeometry and ShapePath.
    assert_eq!(package.shape_path_counts(241)?, [(10, 4)]);
    let path: Vec<_> = decoration["path"]["bezier"]["path"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect();
    for arc in path.windows(3).filter(|tokens| tokens[0] == "A") {
        for radius in &arc[1..] {
            // CSS radius 16 minus half the 2px stroke, at 0.75pt/px.
            assert!((radius.parse::<f64>()? - 11.25).abs() < 0.001);
        }
    }
    let code = &objects[2]["object"]["textbox"];
    assert!(code.is_object());
    assert_eq!(code["geometry"]["position"], json!({"x":72.0,"y":90.0}));
    let paragraphs = code["text"]["paragraphs"].as_array().unwrap();
    assert_eq!(paragraphs.len(), 2);
    for (paragraph, expected) in paragraphs.iter().zip([
        "example.rs",
        "let answer = 42;\u{2028}println!(\"{answer}\");",
    ]) {
        assert_eq!(
            package
                .styled_runs(paragraph)?
                .iter()
                .map(|(text, _)| text.as_str())
                .collect::<String>(),
            expected
        );
    }
    package.validate_probe(&schema::load_pinned()?)?;
    let digest = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    println!(
        "text-probe.keyx: {} slides, sha256 {digest}",
        package.slide_count()
    );
    println!("before rounded decoration: 241 slides, sha256 {before_digest}");
    fixtures::retain("text-probe.keyx", &bytes)?;
    assert_eq!(
        before_digest,
        "2e28c60fb9b427c7714b6f6b74aba10efea37b80fb49b929713114ec36c7c385"
    );
    assert_eq!(
        digest,
        "3095e36b2067134b3d06c40c409452bbb80d687f94f604b73f0069dfe2e1ad0a"
    );
    Ok(())
}

#[test]
fn keyx_script_fonts_resolve_each_override_and_cover_prompts_code_and_numbers(
) -> Result<(), Box<dyn Error>> {
    let (output, derived) = fixtures::script_override_fixture()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted_with_number_fonts(
        &schema::load_pinned()?,
        fixtures::SCRIPT_OVERRIDE_NUMBER_FONT_PAIRS,
    )?;
    let slide = &package.main["slides"][3];
    let body = package.text_placeholder(slide, "body")?;
    let runs = package.styled_runs(&body["text"]["paragraphs"][0])?;
    let expected = [
        ("Base ", None),
        ("First ", Some("Courier")),
        ("日本語", Some("Hiragino Mincho ProN")),
        (" Second ", None),
        ("日本語", Some("Hiragino Sans")),
        (" Third ", Some("Courier")),
        ("日本語", Some("Hiragino Sans")),
        (" Equal 日本語", None),
    ];
    assert_eq!(runs.len(), expected.len());
    for ((text, delta), (expected_text, family)) in runs.iter().zip(expected) {
        assert_eq!(text, expected_text);
        assert_eq!(delta["font_name"].as_str(), family);
        if text != "Base " {
            assert_eq!(delta["bold"], true);
            assert_eq!(delta["italic"], true);
        }
    }
    let prompt = package.text_placeholder(package.layout_named("script-overrides")?, "body")?;
    let prompt_runs = package.styled_runs(&prompt["text"]["paragraphs"][0])?;
    assert_eq!(prompt_runs, [("body".to_owned(), json!({}))]);
    for index in [3, 4] {
        let number = derived.pages()[index].page_number().unwrap();
        assert_eq!(
            number.run_style().latin().map(|f| f.as_str()),
            Some("Courier")
        );
        assert_eq!(
            number.run_style().east_asian().map(|f| f.as_str()),
            Some("Hiragino Sans")
        );
        let objects = package.main["slides"][index]["contents"]
            .as_array()
            .unwrap();
        let number = &objects.last().unwrap()["object"]["textbox"];
        let runs = package.styled_runs(&number["text"]["paragraphs"][0])?;
        let expected = if index == 3 { "頁 4 頁" } else { " 頁" };
        assert_eq!(
            runs.iter().map(|(s, _)| s.as_str()).collect::<String>(),
            expected
        );
        assert_eq!(
            runs.iter()
                .filter(|(_, d)| d["font_name"] == "Hiragino Sans")
                .map(|(s, _)| s.chars().count())
                .sum::<usize>(),
            expected.matches('頁').count()
        );
    }
    let objects = package.main["slides"][4]["contents"].as_array().unwrap();
    for text in ["Block 日本語", "More 日本語"] {
        let object = objects
            .iter()
            .find(|o| {
                o["object"]["textbox"]["text"]["paragraphs"]
                    .as_array()
                    .is_some_and(|p| {
                        package.styled_runs(&p[0]).is_ok_and(|runs| {
                            runs.iter().map(|(s, _)| s.as_str()).collect::<String>() == text
                        })
                    })
            })
            .ok_or("missing code text box")?;
        assert_eq!(
            object["source_kind"],
            if text == "Block 日本語" {
                "placeholder"
            } else {
                "user"
            }
        );
        let runs = package.styled_runs(&object["object"]["textbox"]["text"]["paragraphs"][0])?;
        assert_eq!(runs.len(), 2);
        assert_eq!(
            runs[0].1["font_name"].as_str(),
            (text == "More 日本語").then_some("Courier")
        );
        assert_eq!(runs[1].1["font_name"], "Hiragino Sans");
    }
    Ok(())
}

#[test]
fn keyx_accounts_for_empty_text_and_picture_paint() -> Result<(), Box<dyn Error>> {
    fixtures::unsupported_text_package("empty-code")?;
    for kind in ["picture-decoration", "picture-box"] {
        let output = fixtures::unsupported_text_package(kind)?;
        let package = KeyxPackage::read(&output.bytes)?;
        package.assert_all_references_resolve()?;
        let objects = package.main["slides"][0]["contents"].as_array().unwrap();
        assert_eq!(
            objects
                .iter()
                .filter(|o| o["object"].get("image").is_some())
                .count(),
            1
        );
        assert_eq!(
            objects
                .iter()
                .filter(|o| o["object"].get("shape").is_some())
                .count(),
            1
        );
        assert!(
            objects[0]["object"].get("shape").is_some(),
            "paint must precede the picture"
        );
    }
    Ok(())
}

#[test]
fn keyx_mixed_slots_carry_tables_and_rasters() -> Result<(), Box<dyn Error>> {
    let table = fixtures::later_text_content_package("table")?;
    let table = KeyxPackage::read(&table.bytes)?;
    table.validate_emitted(&schema::load_pinned()?)?;
    assert!(table.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["object"].get("table").is_some()));
    let raster = fixtures::later_text_content_package("raster")?;
    let raster = KeyxPackage::read(&raster.bytes)?;
    raster.validate_emitted(&schema::load_pinned()?)?;
    assert!(raster.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["object"].get("image").is_some()));
    Ok(())
}

#[test]
fn keyx_text_probe_includes_completed_notes_and_numbers() -> Result<(), Box<dyn Error>> {
    let output = fixtures::later_text_content_package("notes")?;
    assert_eq!(
        KeyxPackage::read(&output.bytes)?.note_text(0)?.as_deref(),
        Some("Speaker note.")
    );
    let output = fixtures::later_text_content_package("numbers")?;
    KeyxPackage::read(&output.bytes)?.validate_emitted(&schema::load_pinned()?)?;
    assert!(!output.keynote_diagnostics.iter().any(|d| matches!(
        d.kind(),
        peitho_core::keyx::test_support::KeynoteDiagnosticKind::AutomaticNumberingLost { .. }
    )));
    Ok(())
}

#[test]
fn keyx_paint_rejects_inexpressible_properties_and_audits_empty_text() -> Result<(), Box<dyn Error>>
{
    for kind in ["box-thin", "box-wide", "decoration-thin"] {
        let error =
            fixtures::unsupported_text_package(kind).expect_err("approximated inexpressible paint");
        assert!(
            error
                .to_string()
                .contains("pt border cannot be written to Keynote"),
            "{kind}: {error}"
        );
        assert!(
            matches!(
                error.downcast_ref::<peitho_core::keyx::test_support::ProbeError>(),
                Some(peitho_core::keyx::test_support::ProbeError::UnsupportedContent { .. })
            ),
            "{kind}: {error}"
        );
    }
    // Sealed validation already forbids paint on a rectless fragment. Keep
    // that gate, and account for valid, positionless empty text explicitly.
    for kind in ["empty-box", "empty-decoration"] {
        let error = fixtures::unsupported_text_package(kind).expect_err("lost rectless paint");
        assert!(
            error
                .to_string()
                .contains("fragment without a rect must not carry box paint or decorations"),
            "{kind}: {error}"
        );
    }
    let output = fixtures::unsupported_text_package("empty-code")?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    assert_eq!(
        package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(package.plain_text()?, ["test", "Before."]);
    Ok(())
}

#[test]
fn keyx_rounded_decorations_match_root_box_shape_bytes() -> Result<(), Box<dyn Error>> {
    let output = fixtures::code_box_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    for (index, &(radius, border)) in source_support::CODE_BOX_CASES.iter().enumerate() {
        let shapes: Vec<_> = package.main["slides"][index]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|object| object["object"].get("shape"))
            .collect();
        assert_eq!(shapes.len(), 2);
        assert_eq!(
            serde_json::to_string(shapes[0])?,
            serde_json::to_string(shapes[1])?,
            "radius={radius}, border={border:?}"
        );
        if radius == 0.0 || radius <= border.unwrap_or(0.0) / 2.0 {
            assert!(shapes[0].get("path").is_none());
        } else {
            assert!(shapes[0]["path"]["bezier"]["path"]
                .as_str()
                .unwrap()
                .contains('A'));
        }
    }
    Ok(())
}

#[test]
fn keyx_box_audit_matches_shape_paint_ownership() -> Result<(), Box<dyn Error>> {
    for kind in ["unpainted-radius", "background-paint"] {
        let output = fixtures::unsupported_text_package(kind)?;
        let package = KeyxPackage::read(&output.bytes)?;
        assert!(
            package.main["slides"][0]["contents"]
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o["object"].get("shape").is_none()),
            "{kind}: duplicated captured paint"
        );
    }
    for kind in ["box", "box-border", "decoration"] {
        let output = fixtures::unsupported_text_package(kind)?;
        let package = KeyxPackage::read(&output.bytes)?;
        let shape = &package.main["slides"][0]["contents"][0]["object"]["shape"];
        assert!(shape.is_object(), "{kind}");
        assert!(
            shape.get("path").is_none(),
            "{kind}: rectangle acquired a radius"
        );
        if kind == "box-border" {
            assert!(shape.get("fill").is_none());
        } else {
            assert_eq!(shape["stroke"], "empty");
        }
    }
    for kind in [
        "box",
        "box-border",
        "decoration",
        "underline",
        "strike",
        "baseline",
        "highlight",
        "code",
    ] {
        fixtures::unsupported_text_package(kind)?;
    }
    Ok(())
}

#[test]
fn keyx_rejects_run_separators_at_emission() -> Result<(), Box<dyn Error>> {
    for (kind, character) in [
        ("run-newline", '\n'),
        ("run-carriage-return", '\r'),
        ("run-vertical-tab", '\u{b}'),
        ("run-form-feed", '\u{c}'),
        ("run-next-line", '\u{85}'),
        ("run-line-separator", '\u{2028}'),
        ("run-line-separator-plain", '\u{2028}'),
        ("run-paragraph-separator", '\u{2029}'),
    ] {
        let error = fixtures::unsupported_text_package(kind)
            .map(|_| ())
            .expect_err("emitted an unsupported separator in run text");
        let message = error.to_string();
        for expected in [
            "fragment 'body:0'",
            &format!("U+{:04X}", u32::from(character)),
            "which cannot be written inside Keynote text",
            "remove it from the Markdown",
        ] {
            assert!(message.contains(expected), "{kind}: {error}");
        }
        assert!(!message.contains("task "), "{message}");
    }
    Ok(())
}

#[test]
fn keyx_checker_rejects_styled_line_separators() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_differences_package()?.bytes;
    let mut package = KeyxPackage::read(&bytes)?;
    let run = &mut package.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]
        ["paragraphs"][0]["contents"][1]["run"];
    assert!(run["style"]["preset_identifier"].is_string());
    run["string"] = json!("styled\u{2028}text");
    package.assert_probe_references_resolve()?;
    let error = package
        .assert_all_references_resolve()
        .expect_err("accepted U+2028 in a styled run");
    assert!(error.to_string().contains("U+2028"), "{error}");
    Ok(())
}

#[test]
fn keyx_task6_package_hashes_are_stable() -> Result<(), Box<dyn Error>> {
    for (bytes, expected) in [
        (
            fixtures::text_differences_package()?.bytes,
            // Task 10 removed the unused image sample; content is unchanged.
            "d2ac70b944f1348b0f453f5c86e3452802508252625cac52ecc9051b064455b1",
        ),
        (
            fixtures::task6_text_probe_package()?,
            "f89af46d5d5dc12309df2883293c5325018c4ff16d87319df3ce435d55cd8669",
        ),
    ] {
        assert_eq!(
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            expected
        );
    }
    Ok(())
}

#[test]
fn keyx_deck_reuses_its_root_text_preset() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::root_preset_reuse_package()?.bytes;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_emitted(&schema::load_pinned()?)?;
    let ids = package.main["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|slide| {
            let free = slide["contents"]
                .as_array()
                .unwrap()
                .iter()
                .find(|o| o["source_kind"] == "user")
                .unwrap();
            free["object"]["textbox"]["preset_identifier"].clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    assert_eq!(
        package.presets.as_array().unwrap().len(),
        4,
        "one slot preset pair and one shared root preset pair"
    );
    Ok(())
}

#[test]
fn keyx_checker_enforces_measured_text_invariants() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::layout_binding_package()?.bytes;
    for (path, value) in [
        (
            "/slides/0/contents/0/object/textbox/geometry/height_valid",
            json!(true),
        ),
        (
            "/slides/0/contents/0/object/textbox/geometry/width_valid",
            json!(false),
        ),
        (
            "/slides/0/contents/0/object/textbox/geometry",
            serde_json::Value::Null,
        ),
        (
            "/slides/0/contents/0/object/textbox/text/paragraphs/0/style",
            json!({"space_before":18.0}),
        ),
        (
            "/slides/0/contents/0/object/textbox/layout_properties",
            json!({"vertical_alignment":"center"}),
        ),
        (
            "/slides/0/contents/0/object/textbox/layout_properties",
            json!({"shrink_to_fit":true}),
        ),
        (
            "/slides/0/contents/0/object/textbox/layout_properties",
            json!({"padding":{"left":12.0}}),
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        let (parent, field) = path.rsplit_once('/').unwrap();
        package.main.pointer_mut(parent).unwrap()[field] = value;
        package.assert_probe_references_resolve()?;
        assert!(
            package.assert_all_references_resolve().is_err(),
            "accepted {path}"
        );
    }
    // A registered paragraph preset from another slot still breaks inheritance.
    // Exercise every slide, including the three whose run styles are inherited.
    let bytes = fixtures::text_geometry_package()?.bytes;
    for index in 0..4 {
        let mut package = KeyxPackage::read(&bytes)?;
        let body = package.text_placeholder(&package.main["slides"][index], "body")?;
        let body_style = package.preset_properties(body["preset_identifier"].as_str().unwrap())?;
        let foreign = body_style["paragraph_properties"]["preset_identifier"].clone();
        package.main["slides"][index]["contents"][0]["object"]["textbox"]["text"]["paragraphs"]
            [0]["style"] = json!({"preset_identifier":foreign});
        package.assert_probe_references_resolve()?;
        assert!(
            package.assert_all_references_resolve().is_err(),
            "slide {index}"
        );
    }
    Ok(())
}

#[test]
fn keyx_checker_rejects_run_separators() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::layout_binding_package()?.bytes;
    for owner in ["/theme/slide_layouts/0", "/slides/0"] {
        let path =
            format!("{owner}/contents/0/object/textbox/text/paragraphs/0/contents/0/run/string");
        for separator in ['\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2029}'] {
            let mut package = KeyxPackage::read(&bytes)?;
            *package.main.pointer_mut(&path).unwrap() = json!(format!("first{separator}second"));
            package.assert_probe_references_resolve()?;
            let error = package
                .assert_all_references_resolve()
                .expect_err("accepted a paragraph break in a run");
            assert!(error.to_string().contains(&path), "{error}");
        }
        let mut package = KeyxPackage::read(&bytes)?;
        *package.main.pointer_mut(&path).unwrap() = json!("first\u{2028}second");
        package.assert_all_references_resolve()?;
    }
    Ok(())
}

#[test]
fn keyx_presets_and_text_geometry() -> Result<(), Box<dyn Error>> {
    let output = fixtures::text_geometry_package()?;
    let package = KeyxPackage::read(&output.bytes)?;
    for slide in package.main["slides"].as_array().unwrap() {
        let tagged = package.text_placeholder(slide, "tagged")?;
        assert_eq!(
            tagged["text"]["paragraphs"][0]["contents"][1],
            json!({"run":{"string":"\u{2028}"}})
        );
        let continuation = tagged["text"]["paragraphs"][0]["contents"][2]["run"]["string"]
            .as_str()
            .ok_or("hard line break lost its run")?;
        assert_eq!(continuation, "first line displacement.");
        assert!(!continuation.contains('\n'));
    }
    package.assert_all_references_resolve()?;
    assert_eq!((package.layout_count(), package.slide_count()), (1, 4));
    let layout = package.layout_named("text-geometry")?;
    let mut slot_presets = std::collections::BTreeSet::new();
    for slot in ["title", "body", "tagged"] {
        let textbox = package.text_placeholder(layout, slot)?;
        let box_id = textbox["preset_identifier"].as_str().unwrap();
        assert!(slot_presets.insert(box_id));
        let box_style = package.preset_properties(box_id)?;
        let paragraph_id = box_style["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap();
        assert!(slot_presets.insert(paragraph_id));
        assert!(package.preset_properties(paragraph_id)?["character_properties"].is_object());
        assert_eq!(
            box_style["layout_properties"],
            json!({
                "padding": {"left":0.0,"top":0.0,"right":0.0,"bottom":0.0},
                "vertical_alignment":"top", "shrink_to_fit":false
            })
        );
        for slide in package.main["slides"].as_array().unwrap() {
            assert_eq!(
                package.text_placeholder(slide, slot)?["preset_identifier"],
                box_id
            );
            if let Some(geometry) = match slot {
                "body" => Some(json!({"position":{"x":30.0,"y":156.0},
                    "size":{"width":840.0,"height":129.0},
                    "width_valid":true,"height_valid":false})),
                "tagged" => Some(json!({"position":{"x":30.0,"y":312.0},
                    "size":{"width":840.0,"height":138.0},
                    "width_valid":true,"height_valid":false})),
                _ => None,
            } {
                assert_eq!(
                    package.text_placeholder(slide, slot)?["geometry"],
                    geometry,
                    "{slot}"
                );
            }
        }
        // Inherited text must keep following edits to its layout's preset.
        for slide in &package.main["slides"].as_array().unwrap()[..3] {
            for paragraph in package.text_placeholder(slide, slot)?["text"]["paragraphs"]
                .as_array()
                .unwrap()
            {
                for constituent in paragraph["contents"].as_array().unwrap() {
                    assert!(
                        constituent["run"].get("style").is_none(),
                        "{slot}: {constituent}"
                    );
                }
            }
        }
    }
    let title = package.text_placeholder(layout, "title")?;
    // First-line y is fragment y (56 px) plus its measured 8 px space-before.
    // Derivation has already done that work: do not apply another inset.
    assert_eq!(title["geometry"]["position"], json!({"x":30.0,"y":48.0}));
    let title_box = package.preset_properties(title["preset_identifier"].as_str().unwrap())?;
    let title_style = package.preset_properties(
        title_box["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap(),
    )?;
    assert_eq!(title_style["alignment"], "center");
    assert_eq!(
        title_style["line_spacing"],
        json!({"kind":"exact","value":48.0})
    );
    assert_eq!(title_style["left_indent"], 24.0);
    assert_eq!(
        title_style["character_properties"]["font_name"],
        "Helvetica"
    );
    assert_eq!(title_style["character_properties"]["font_size"], 42.0);
    assert_eq!(title_style["character_properties"]["bold"], true);
    assert_eq!(title_style["character_properties"]["italic"], true);
    assert_eq!(title_style["character_properties"]["tracking"], 1.0 / 42.0);
    assert_eq!(
        title_style["character_properties"]["character_fill"]["color"]["rgba"],
        json!({
            "color_space":"srgb", "red":17.0/255.0,"green":34.0/255.0,"blue":51.0/255.0,"alpha":0.5
        })
    );
    let body = package.text_placeholder(&package.main["slides"][0], "body")?;
    let body_box = package.preset_properties(body["preset_identifier"].as_str().unwrap())?;
    let body_style = package.preset_properties(
        body_box["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap(),
    )?;
    assert_eq!(body_style["alignment"], "right");
    assert_eq!(
        body_style["character_properties"]["font_name"],
        "Hiragino Sans"
    );
    assert!(body_style.get("right_indent").is_none()); // Carried per paragraph.
    assert_eq!(body["text"]["paragraphs"][0]["style"]["right_indent"], 12.0);
    assert_eq!(body["text"]["paragraphs"][0]["style"]["space_before"], 0.0);
    assert_eq!(body_style["space_before"], 9.0);
    let tagged = package.text_placeholder(&package.main["slides"][0], "tagged")?;
    let tagged_box = package.preset_properties(tagged["preset_identifier"].as_str().unwrap())?;
    let tagged_id = tagged_box["paragraph_properties"]["preset_identifier"]
        .as_str()
        .unwrap();
    let tagged_style = package.preset_properties(tagged_id)?;
    // Keynote's first_line_indent replaces left_indent. The derived first_line
    // is an offset, so the emitter adds the checked left margin exactly once.
    assert_eq!(tagged_style["left_indent"], 18.0);
    assert_eq!(tagged_style["first_line_indent"], 48.0);

    let keyed = &package.main["slides"][3];
    let keyed_title = package.text_placeholder(keyed, "title")?;
    // Measurement 1: a paragraph style without its preset replaces the box's
    // paragraph defaults in Keynote, even when it only changes line spacing.
    assert_eq!(
        keyed_title["text"]["paragraphs"][0]["style"]["preset_identifier"],
        title_box["paragraph_properties"]["preset_identifier"]
    );
    assert_eq!(
        keyed_title["text"]["paragraphs"][0]["style"],
        json!({
            "preset_identifier":title_box["paragraph_properties"]["preset_identifier"],
            "line_spacing":{"kind":"exact","value":24.0}
        })
    );
    let delta =
        package.character_delta(&keyed_title["text"]["paragraphs"][0]["contents"][0]["run"])?;
    assert_eq!(
        delta,
        json!({"font_name":"Hiragino Sans", "font_size":30.0,"bold":false,"italic":false,"tracking":0.0,
            "character_fill":{"color":{"rgba":{"color_space":"srgb","red":1.0,"green":128.0/255.0,"blue":0.0,"alpha":0.25}}}})
    );
    assert_eq!(
        keyed_title["text"]["paragraphs"][0]["style"]["line_spacing"],
        json!({"kind":"exact","value":24.0})
    );
    let keyed_tagged = package.text_placeholder(keyed, "tagged")?;
    assert_eq!(
        keyed_tagged["text"]["paragraphs"][0]["style"]["first_line_indent"],
        0.0
    );
    assert_eq!(
        keyed_tagged["text"]["paragraphs"][0]["style"]["left_indent"],
        0.0
    );
    assert_eq!(
        package.character_delta(&keyed_tagged["text"]["paragraphs"][0]["contents"][0]["run"])?,
        json!({"font_size":30.0,"tracking":1.0/30.0})
    );
    let keyed_body = package.text_placeholder(keyed, "body")?;
    assert_eq!(
        package.character_delta(&keyed_body["text"]["paragraphs"][1]["contents"][0]["run"])?,
        json!({"bold":false})
    );
    assert_eq!(
        keyed_body["text"]["paragraphs"][1]["style"]["space_before"],
        0.0
    );
    assert_eq!(output.bytes, fixtures::text_geometry_package()?.bytes);
    fixtures::retain("text-geometry.keyx", &output.bytes)?;
    fixtures::retain("text-probe.keyx", &fixtures::text_probe_package()?)?;
    Ok(())
}

#[test]
fn keyx_text_property_probe() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.assert_probe_references_resolve()?;
    // Freeze every original object and preset, including the measured broken
    // paragraph-style control. New Measurement 1 probes are append-only.
    let mut original_main = package.main.clone();
    original_main["slides"].as_array_mut().unwrap().truncate(22);
    original_main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(22);
    let original = json!({"main":original_main,"presets":&package.presets.as_array().unwrap()[..44],"manifest":package.manifest});
    assert_eq!(
        Sha256::digest(serde_json::to_vec(&original)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "c83917dca2566db5c7bcffd49eb2237a92bdacee044f6cd6666c4e9317de30d2"
    );
    let mut task5_main = package.main.clone();
    task5_main["slides"].as_array_mut().unwrap().truncate(54);
    task5_main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(54);
    let task5 = json!({"main":task5_main,"presets":&package.presets.as_array().unwrap()[..108],"manifest":package.manifest});
    assert_eq!(
        Sha256::digest(serde_json::to_vec(&task5)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "9d2f04652e7636d4ba86c87e67cc74427dd02e90198eaf913bf610d07f0e3330"
    );
    let mut task6_main = package.main.clone();
    task6_main["slides"].as_array_mut().unwrap().truncate(64);
    task6_main["theme"]["slide_layouts"]
        .as_array_mut()
        .unwrap()
        .truncate(64);
    let task6 = json!({"main":task6_main,"presets":&package.presets.as_array().unwrap()[..115],"manifest":package.manifest});
    assert_eq!(
        Sha256::digest(serde_json::to_vec(&task6)?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        "852f8b7cd4d4e42e7e27a6aa3366339e86f5bc453dea02387d2efd87b1bcc20f"
    );
    assert_eq!((package.layout_count(), package.slide_count()), (210, 242));
    let mut texts = std::collections::BTreeSet::new();
    for (index, name) in [
        "baseline",
        "padding-left-12",
        "padding-top-12",
        "padding-right-12",
        "padding-bottom-12",
        "vertical-center",
        "vertical-bottom",
        "shrink-on",
        "space-before-18",
        "space-before-second-18",
        "line-pitch-48",
        "wrapped-width-240",
        "too-small-shrink-off",
        "too-small-shrink-on",
        "helvetica-regular",
        "helvetica-bold",
        "helvetica-italic",
        "helvetica-bold-italic",
        "hiragino-regular",
        "hiragino-bold",
        "hiragino-italic",
        "hiragino-bold-italic",
    ]
    .into_iter()
    .enumerate()
    {
        let layout = package.layout_named(name)?;
        let textbox = package.text_placeholder(&package.main["slides"][index], "title")?;
        assert_eq!(
            textbox["preset_identifier"],
            package.text_placeholder(layout, "title")?["preset_identifier"]
        );
        assert_eq!(
            package.text_placeholder(layout, "title")?["text"]["paragraphs"][0]["contents"][0]
                ["run"]["string"],
            name
        );
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        let properties = &box_style["layout_properties"];
        let mut padding = json!({"left":0.0,"top":0.0,"right":0.0,"bottom":0.0});
        for edge in ["left", "top", "right", "bottom"] {
            if name == format!("padding-{edge}-12") {
                padding[edge] = json!(12.0);
            }
        }
        assert_eq!(properties["padding"], padding, "{name}");
        assert_eq!(
            properties["vertical_alignment"],
            match name {
                "vertical-center" => "center",
                "vertical-bottom" => "bottom",
                _ => "top",
            }
        );
        assert_eq!(
            properties["shrink_to_fit"],
            matches!(name, "shrink-on" | "too-small-shrink-on")
        );
        assert_eq!(
            style["space_before"],
            if name == "space-before-18" { 18.0 } else { 0.0 }
        );
        assert_eq!(
            style["line_spacing"],
            json!({"kind":"exact","value":if name == "line-pitch-48" {48.0} else {30.0}})
        );
        let characters = &style["character_properties"];
        assert_eq!(
            characters["font_name"],
            if name.starts_with("hiragino-") {
                "Hiragino Sans"
            } else {
                "Helvetica"
            }
        );
        assert_eq!(characters["font_size"], 24.0);
        assert_eq!(
            characters["bold"],
            name.ends_with("-bold") || name.ends_with("-bold-italic")
        );
        assert_eq!(characters["italic"], name.ends_with("-italic"));
        assert_eq!(characters["tracking"], 0.0);
        let size = &textbox["geometry"]["size"];
        assert_eq!(
            size["width"],
            if name == "wrapped-width-240" {
                240.0
            } else {
                852.0
            }
        );
        assert_eq!(
            size["height"],
            if name.starts_with("too-small-") {
                24.0
            } else {
                240.0
            }
        );
        assert_eq!(textbox["geometry"]["position"], json!({"x":54.0,"y":96.0}));
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 2);
        let label = paragraphs[0]["contents"][0]["run"]["string"]
            .as_str()
            .unwrap();
        assert_eq!(
            label,
            format!("{name}\nAgjp WXYZ 0123456789 / 日本語 あいうえお 漢字")
        );
        assert_eq!(
            paragraphs[1]["contents"][0]["run"]["string"],
            "Second paragraph: Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字"
        );
        assert!(texts.insert(label));
        for paragraph in paragraphs {
            assert!(paragraph["contents"][0]["run"].get("style").is_none());
        }
        if name == "space-before-second-18" {
            assert_eq!(paragraphs[1]["style"], json!({"space_before":18.0}));
        }
    }
    let frame = |width: f64, height: f64, validity: Option<(bool, bool)>| {
        let mut geometry =
            json!({"position":{"x":54.0,"y":96.0},"size":{"width":width,"height":height}});
        if let Some((width_valid, height_valid)) = validity {
            geometry["width_valid"] = json!(width_valid);
            geometry["height_valid"] = json!(height_valid);
        }
        geometry
    };
    let small_invalid = frame(852.0, 24.0, Some((true, false)));
    let small_valid = frame(852.0, 24.0, Some((true, true)));
    let fixed_box = |width| {
        let mut geometry = frame(width, 240.0, None);
        geometry["height_valid"] = json!(true);
        geometry
    };
    for (offset, (name, layout_geometry, slide_geometry, vertical, padding, relative)) in [
        (
            "small-height-invalid",
            Some(frame(852.0, 240.0, Some((true, true)))),
            Some(small_invalid.clone()),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "small-height-invalid-layout-too",
            Some(small_invalid.clone()),
            Some(small_invalid.clone()),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "small-height-invalid-center",
            Some(small_invalid.clone()),
            Some(small_invalid.clone()),
            "center",
            [0.0; 4],
            None,
        ),
        (
            "small-height-invalid-bottom",
            Some(small_invalid.clone()),
            Some(small_invalid.clone()),
            "bottom",
            [0.0; 4],
            None,
        ),
        (
            "small-user-height-invalid",
            None,
            Some(small_invalid.clone()),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "inherit-geometry",
            Some(small_valid),
            None,
            "top",
            [0.0; 4],
            None,
        ),
        (
            "inherit-geometry-layout-invalid",
            Some(small_invalid),
            None,
            "top",
            [0.0; 4],
            None,
        ),
        (
            "width-invalid",
            Some(frame(240.0, 240.0, Some((false, true)))),
            Some(frame(240.0, 240.0, Some((false, true)))),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "padding-right-12-wrapped",
            Some(fixed_box(240.0)),
            Some(fixed_box(240.0)),
            "top",
            [0.0, 0.0, 12.0, 0.0],
            None,
        ),
        (
            "padding-bottom-12-bottom",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "bottom",
            [0.0, 0.0, 0.0, 12.0],
            None,
        ),
        (
            "para-override-with-preset",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "top",
            [0.0; 4],
            None,
        ),
        (
            "relative-line-spacing-1",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "top",
            [0.0; 4],
            Some(1.0),
        ),
        (
            "relative-line-spacing-1.25",
            Some(fixed_box(852.0)),
            Some(fixed_box(852.0)),
            "top",
            [0.0; 4],
            Some(1.25),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let layout = &package.main["theme"]["slide_layouts"][22 + offset];
        let slide = &package.main["slides"][22 + offset];
        assert_eq!(layout["name"], name);
        let object = &slide["contents"][0];
        let textbox = &object["object"]["textbox"];
        assert_eq!(textbox.get("geometry"), slide_geometry.as_ref(), "{name}");
        if let Some(geometry) = layout_geometry {
            let layout_box = package.text_placeholder(layout, "title")?;
            assert_eq!(layout_box["geometry"], geometry, "{name}");
            assert_eq!(
                layout_box["preset_identifier"],
                textbox["preset_identifier"]
            );
            assert_eq!(object["source_kind"], "placeholder");
        } else {
            assert!(layout["contents"].as_array().unwrap().is_empty());
            assert_eq!(object["source_kind"], "user");
            assert!(object.get("placeholder_info").is_none());
        }
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph_id = box_style["paragraph_properties"]["preset_identifier"]
            .as_str()
            .unwrap();
        let paragraph_style = package.preset_properties(paragraph_id)?;
        let [left, top, right, bottom] = padding;
        assert_eq!(
            box_style["layout_properties"],
            json!({"padding":{"left":left,"top":top,"right":right,"bottom":bottom},"vertical_alignment":vertical,"shrink_to_fit":false}),
            "{name}"
        );
        assert_eq!(
            paragraph_style["line_spacing"],
            if let Some(value) = relative {
                json!({"kind":"relative","value":value})
            } else {
                json!({"kind":"exact","value":30.0})
            },
            "{name}"
        );
        assert_eq!(paragraph_style["character_properties"]["font_size"], 24.0);
        assert_eq!(
            paragraph_style["character_properties"]["font_name"],
            "Helvetica"
        );
        assert_eq!(paragraph_style["space_before"], 0.0);
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        assert_eq!(paragraphs.len(), 3, "{name}");
        for (paragraph, expected) in paragraphs.iter().zip([
            name,
            "Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字",
            "Second paragraph: Agjp WXYZ 0123456789 / 日本語 あいうえお 漢字",
        ]) {
            assert_eq!(
                paragraph["contents"][0]["run"]["string"], expected,
                "{name}"
            );
            assert!(paragraph["contents"][0]["run"].get("style").is_none());
        }
        if name == "para-override-with-preset" {
            assert_eq!(
                paragraphs[1]["style"],
                json!({"preset_identifier":paragraph_id,"space_before":18.0})
            );
        }
    }
    for (offset, (name, family, bold, italic)) in [
        ("family-times-new-roman", "Times New Roman", false, false),
        (
            "family-times-new-roman-bold",
            "Times New Roman",
            true,
            false,
        ),
        (
            "family-times-new-roman-italic",
            "Times New Roman",
            false,
            true,
        ),
        ("family-courier-new-bold", "Courier New", true, false),
        (
            "family-hiragino-mincho-bold",
            "Hiragino Mincho ProN",
            true,
            false,
        ),
        ("family-missing", "Peitho Missing Family", false, false),
    ]
    .into_iter()
    .enumerate()
    {
        let layout = &package.main["theme"]["slide_layouts"][35 + offset];
        assert_eq!(layout["name"], name);
        let textbox = &package.main["slides"][35 + offset]["contents"][0]["object"]["textbox"];
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(style["character_properties"]["font_name"], family);
        assert_eq!(style["character_properties"]["bold"], bold);
        assert_eq!(style["character_properties"]["italic"], italic);
        assert!(
            textbox["text"].to_string().contains("Latin")
                || textbox["text"].to_string().contains("Agjp")
        );
        assert!(textbox["text"].to_string().contains("日本語"));
    }
    for (offset, name) in [
        "run-newline",
        "run-sparse-bold",
        "run-sparse-size",
        "run-sparse-font",
        "mixed-script-helvetica",
        "list-free-hanging",
        "run-line-separator",
        "run-vertical-tab",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            package.main["theme"]["slide_layouts"][41 + offset]["name"],
            name
        );
        let textbox = &package.main["slides"][41 + offset]["contents"][0]["object"]["textbox"];
        let paragraphs = &textbox["text"]["paragraphs"];
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph_id = &box_style["paragraph_properties"]["preset_identifier"];
        let style = package.preset_properties(paragraph_id.as_str().unwrap())?;
        match name {
            "run-newline" | "run-line-separator" | "run-vertical-tab" => {
                let first = match name {
                    "run-line-separator" => "first line\u{2028}second line",
                    "run-vertical-tab" => "first line\u{000B}second line",
                    _ => "first line\nsecond line",
                };
                assert_eq!(style["space_before"], 18.0);
                assert_eq!(
                    textbox["geometry"],
                    package.main["slides"][41]["contents"][0]["object"]["textbox"]["geometry"]
                );
                assert_eq!(
                    paragraphs,
                    &json!([
                        {"contents":[{"run":{"string":first}}]},
                        {"contents":[{"run":{"string":"third paragraph"}}]},
                    ])
                );
            }
            "run-sparse-bold" | "run-sparse-size" => {
                let delta = if name == "run-sparse-bold" {
                    json!({"bold":true})
                } else {
                    json!({"font_size":36.0})
                };
                assert_eq!(
                    paragraphs[0]["contents"],
                    json!([
                        {"run":{"string":"plain "}}, {"run":{"string":"bold","style":delta}}, {"run":{"string":" plain"}}
                    ])
                );
            }
            "run-sparse-font" => assert_eq!(
                paragraphs[0]["contents"],
                json!([
                    {"run":{"string":"Latin "}}, {"run":{"string":"日本語","style":{"font_name":"Hiragino Mincho ProN"}}}
                ])
            ),
            "mixed-script-helvetica" => assert_eq!(
                paragraphs[0]["contents"],
                json!([{"run":{"string":"Latin 日本語 Latin"}}])
            ),
            "list-free-hanging" => {
                assert_eq!(textbox["geometry"]["size"]["width"], 240.0);
                assert_eq!(
                    paragraphs[0]["style"],
                    json!({"preset_identifier":paragraph_id,"left_indent":18.0,"first_line_indent":6.0})
                );
                assert!(
                    paragraphs[0]["contents"][0]["run"]["string"]
                        .as_str()
                        .unwrap()
                        .len()
                        > 120
                );
            }
            _ => unreachable!(),
        }
    }
    for (offset, (name, alignment)) in [
        ("tracking-0.1", "left"),
        ("right-indent-100", "left"),
        ("align-center", "center"),
        ("align-right", "right"),
        ("align-justified", "justified"),
    ]
    .into_iter()
    .enumerate()
    {
        let index = 49 + offset;
        assert_eq!(package.main["theme"]["slide_layouts"][index]["name"], name);
        let textbox = &package.main["slides"][index]["contents"][0]["object"]["textbox"];
        assert_eq!(
            textbox["geometry"],
            package.main["slides"][0]["contents"][0]["object"]["textbox"]["geometry"]
        );
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(paragraph["alignment"], alignment);
        let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
        if name == "tracking-0.1" {
            assert_eq!(paragraph["character_properties"]["tracking"], 0.1);
            assert_eq!(
                paragraphs,
                &vec![
                    json!({"contents":[{"run":{"string":"Tracking AAAAAAAAAA"}}]}),
                    json!({"contents":[{"run":{"string":"Tracking AAAAAAAAAA","style":{"tracking":0.0}}}]})
                ]
            );
        } else {
            let wrapping = if matches!(name, "align-center" | "align-right") {
                assert_eq!(paragraphs.len(), 2);
                assert_eq!(
                    paragraphs[0]["contents"][0]["run"]["string"],
                    format!("{name}: short line")
                );
                &paragraphs[1]
            } else {
                assert_eq!(paragraphs.len(), 1);
                &paragraphs[0]
            };
            let run = &wrapping["contents"][0]["run"];
            let string = run["string"].as_str().unwrap();
            assert!(string.starts_with(name));
            assert!(
                string.len() > 330,
                "{name}: needs at least three lines of text"
            );
            assert!(run.get("style").is_none());
            if name == "right-indent-100" {
                assert_eq!(paragraph["right_indent"], 100.0);
            }
        }
    }
    assert_eq!(bytes, fixtures::text_probe_package_uncached()?);
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_task6_text_property_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    let names = [
        "char-preset-bold",
        "char-preset-parented",
        "strike",
        "underline",
        "superscript",
        "subscript",
        "highlight",
        "code-whitespace",
        "code-box",
        "control-chars",
    ];
    for (index, name) in names.into_iter().enumerate() {
        let slide = &package.main["slides"][54 + index];
        assert_eq!(slide["layout"], package.layout_named(name)?["identifier"]);
        let contents = slide["contents"].as_array().unwrap();
        assert_eq!(contents.len(), if name == "code-box" { 2 } else { 1 });
        let textbox = contents
            .iter()
            .find_map(|o| o["object"].get("textbox"))
            .unwrap();
        let preset = package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let paragraph = package.preset_properties(
            preset["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(paragraph["character_properties"]["font_name"], "Helvetica");
        assert_eq!(paragraph["character_properties"]["font_size"], 24.0);
        assert!(textbox["text"].to_string().contains(name));
    }
    let slide_runs = |index: usize| {
        &package.main["slides"][index]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
            ["contents"]
    };
    assert_eq!(
        package.character_delta(&slide_runs(54)[1]["run"])?,
        json!({"bold":true})
    );
    assert_eq!(
        package.character_delta(&slide_runs(55)[1]["run"])?,
        slide_runs(55)[3]["run"]["style"]
    );
    assert_eq!(
        package.character_delta(&slide_runs(56)[1]["run"])?,
        json!({"strikethrough":"single"})
    );
    assert_eq!(
        package.character_delta(&slide_runs(57)[1]["run"])?,
        json!({"underline":"single"})
    );
    assert_eq!(
        package.character_delta(&slide_runs(58)[1]["run"])?,
        json!({"baseline_shift":7.2})
    );
    assert_eq!(
        package.character_delta(&slide_runs(59)[1]["run"])?,
        json!({"baseline_shift":-6.0})
    );
    assert!(package
        .character_delta(&slide_runs(60)[1]["run"])?
        .get("background_color")
        .is_some());
    assert_eq!(
        slide_runs(61)[1]["run"]["string"],
        "    a  b\tc\u{2028}\u{2028}    a  b\tc"
    );
    assert_eq!(slide_runs(63)[1]["run"]["string"], "a\u{0001}b\u{007f}c\td");
    assert!(package.main["slides"][62]["contents"][0]["object"]
        .get("shape")
        .is_some());
    fixtures::retain("text-probe-task6.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_round1_measurement_probes() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::text_probe_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    let names = [
        "shape-border-only",
        "shape-border-alpha0",
        "shape-fill-no-stroke",
        "break-before-highlight",
        "break-before-underline",
    ];
    for (offset, name) in names.into_iter().enumerate() {
        let slide = &package.main["slides"][64 + offset];
        let layout = package.layout_named(name)?;
        assert_eq!(slide["layout"], layout["identifier"]);
        assert!(
            layout.get("background").is_none(),
            "measure on the default background"
        );
        let contents = slide["contents"].as_array().unwrap();
        let textbox = contents
            .iter()
            .find_map(|o| o["object"].get("textbox"))
            .unwrap();
        let box_style =
            package.preset_properties(textbox["preset_identifier"].as_str().unwrap())?;
        let style = package.preset_properties(
            box_style["paragraph_properties"]["preset_identifier"]
                .as_str()
                .unwrap(),
        )?;
        assert_eq!(style["character_properties"]["font_name"], "Helvetica");
        assert_eq!(style["character_properties"]["font_size"], 24.0);
        assert!(textbox["text"].to_string().contains(name));
        if offset < 3 {
            assert_eq!(contents.len(), 2);
            let shape = &contents[0]["object"]["shape"];
            assert!(shape.get("preset_identifier").is_none());
            assert!(shape.get("shadow").is_none());
            let right = shape["geometry"]["position"]["x"].as_f64().unwrap()
                + shape["geometry"]["size"]["width"].as_f64().unwrap();
            assert!(
                textbox["geometry"]["position"]["x"].as_f64().unwrap() > right,
                "label must sit beside the shape"
            );
            if offset == 0 {
                assert!(shape.get("fill").is_none());
                assert!(shape["stroke"]["line"].is_object());
            }
            if offset == 1 {
                assert_eq!(shape["fill"]["color"]["rgba"]["alpha"], 0.0);
                assert!(shape["stroke"]["line"].is_object());
            }
            if offset == 2 {
                assert!(shape["fill"].is_object());
                assert_eq!(shape["stroke"], "empty");
            }
        } else {
            assert_eq!(contents.len(), 1);
            let paragraphs = textbox["text"]["paragraphs"].as_array().unwrap();
            let current = &paragraphs[1]["contents"];
            let old = &paragraphs[2]["contents"];
            assert_eq!(current.as_array().unwrap().len(), 3);
            assert_eq!(current[0], json!({"run":{"string":"first"}}));
            assert_eq!(current[1], json!({"run":{"string":"\u{2028}"}}));
            assert_eq!(current[2]["run"]["string"], "second");
            assert_eq!(old[0], json!({"run":{"string":"first"}}));
            assert_eq!(old[1]["run"]["string"], "\u{2028}second");
            assert_eq!(old[1]["run"]["style"], current[2]["run"]["style"]);
            let delta = package.character_delta(&current[2]["run"])?;
            if offset == 3 {
                assert!(delta["background_color"].is_object());
            } else {
                assert_eq!(delta, json!({"underline":"single"}));
            }
        }
    }
    fixtures::retain("text-probe.keyx", &bytes)?;
    Ok(())
}

#[test]
fn keyx_layout_binding() -> Result<(), Box<dyn Error>> {
    use keyx_package::PlaceholderKind::{DefinedBody, DefinedTitle, Tagged};
    use peitho_core::export::measured::capture::DiagnosticKind;

    let images = fixtures::layout_binding_images()?;
    let output = fixtures::layout_binding_package_from(&images)?;
    let package = KeyxPackage::read(&output.bytes)?;
    assert_eq!(
        package.placeholder_kinds("ordered")?,
        [DefinedTitle, DefinedBody, Tagged("image"), Tagged("alpha")]
    );
    // An image before the first text slot must not consume the body role.
    assert_eq!(
        package.placeholder_kinds("untitled")?,
        [Tagged("image"), DefinedBody, Tagged("alpha")]
    );
    assert_eq!(
        package.placeholder_kinds("clash")?,
        [DefinedBody, Tagged("body")]
    );
    assert_eq!(
        package.data_entries_with_bytes(&source_support::fixture_image_bytes("native.png")),
        1
    );
    assert_eq!(
        package.slide_layout_ids()?,
        package.expected_layout_bindings(&["ordered", "untitled", "ordered", "twin", "clash"])?
    );
    package.assert_all_references_resolve()?;
    assert_eq!((package.layout_count(), package.slide_count()), (4, 5));

    let ordered = package.layout_named("ordered")?;
    let twin = package.layout_named("twin")?;
    assert_ne!(ordered["identifier"], twin["identifier"]);
    assert_eq!(ordered["background"], twin["background"]);
    assert!(ordered["background"].is_object());
    assert!(package.main["theme"]["slide_layouts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|layout| layout["contents"].as_array().unwrap())
        .all(|object| object["placeholder_info"]["tagged"] != "unused"));
    let unfilled: Vec<_> = output
        .diagnostics
        .iter()
        .filter_map(|diagnostic| match &diagnostic.kind {
            DiagnosticKind::UnfilledSlot { layout, slot } => Some((layout.as_str(), slot.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(
        unfilled,
        [
            ("ordered", "unused"),
            ("untitled", "unused"),
            ("twin", "unused")
        ]
    );

    let first = package.main["slides"][0]["contents"].as_array().unwrap();
    // zeta has two columns: only its first text group inherits. The image
    // slot contains two pictures: only its first picture inherits.
    let sources: Vec<_> = first
        .iter()
        .map(|object| object["source_kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        sources,
        [
            "placeholder",
            "placeholder",
            "user",
            "placeholder",
            "user",
            "placeholder"
        ]
    );
    for (slide_index, expected_title) in [(0, "First"), (2, "Again"), (3, "Twin")] {
        assert_eq!(
            package.main["slides"][slide_index]["contents"][0]["object"]["textbox"]["text"]
                ["paragraphs"][0]["contents"][0]["run"]["string"],
            expected_title
        );
    }
    assert_eq!(output.bytes, fixtures::layout_binding_package()?.bytes);
    // Independently read PowerPoint's transforms from the very same sealed
    // capture, checking layout order and both inherited and free geometry.
    let pptx = peitho_core::pptx::build(&images)?;
    assert_eq!(output.diagnostics, pptx.diagnostics);
    let mut zip = ZipArchive::new(Cursor::new(pptx.bytes))?;
    for (part, keyx) in (0..4)
        .map(|index| {
            (
                format!("ppt/slideLayouts/slideLayout{}.xml", index + 1),
                &package.main["theme"]["slide_layouts"][index],
            )
        })
        .chain((0..5).map(|index| {
            (
                format!("ppt/slides/slide{}.xml", index + 1),
                &package.main["slides"][index],
            )
        }))
    {
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(&part)?, &mut xml)?;
        let doc = roxmltree::Document::parse(&xml)?;
        let pptx_shapes: Vec<_> = doc
            .descendants()
            .filter(|node| matches!(node.tag_name().name(), "sp" | "pic"))
            .collect();
        let objects = keyx["contents"].as_array().unwrap();
        assert_eq!(
            pptx_shapes.len(),
            objects.len(),
            "{part}: same group partition"
        );
        for (pptx_shape, object) in pptx_shapes.into_iter().zip(objects) {
            if let Some(transform) = pptx_shape
                .descendants()
                .find(|node| node.has_tag_name("xfrm"))
            {
                let off = transform
                    .children()
                    .find(|node| node.has_tag_name("off"))
                    .unwrap();
                let ext = transform
                    .children()
                    .find(|node| node.has_tag_name("ext"))
                    .unwrap();
                let value = |node: roxmltree::Node<'_, '_>, field: &str| -> f64 {
                    node.attribute(field).unwrap().parse::<f64>().unwrap() / 12700.0
                };
                let kind = if object["object"].get("image").is_some() {
                    "image"
                } else {
                    "textbox"
                };
                let mut expected_geometry = json!({
                    "position": {"x":value(off, "x"), "y":value(off, "y")},
                    "size": {"width":value(ext, "cx"), "height":value(ext, "cy")},
                });
                if kind == "textbox" {
                    expected_geometry["width_valid"] = json!(true);
                    expected_geometry["height_valid"] = json!(false);
                }
                assert_eq!(
                    object["object"][kind]["geometry"], expected_geometry,
                    "{part}: same checked EMU geometry"
                );
            }
        }
    }
    fixtures::retain("layouts.keyx", &output.bytes)?;
    Ok(())
}

#[test]
fn keyx_schema_warm_cache() -> Result<(), Box<dyn Error>> {
    schema::load_pinned()?;
    Ok(())
}

#[test]
fn keyx_schema_emitted_packages() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for (bytes, number_fonts) in fixtures::completed_packages()? {
        KeyxPackage::read(&bytes)?.validate_emitted_with_number_fonts(&schemas, number_fonts)?;
    }
    KeyxPackage::read(&fixtures::minimal_title_package()?)?.validate_probe(&schemas)?;
    KeyxPackage::read(&fixtures::text_probe_package()?)?.validate_probe(&schemas)?;
    // Paragraph.style adopts ParagraphProperties, the same schema site already
    // used by textbox defaults. The sparse level preset and its parent must
    // both be checked through that adoption, including nested character fields.
    // Normal paragraphs cannot have a higher derived level. Exercise the
    // parent schema separately now that task 5 rejects source lists.
    use peitho_core::keyx::test_support::{
        FramePt, Package, ParagraphStyle, RgbColor, SizePt, TextLayout,
    };
    let level_bytes = Package::build(SizePt::new(960.0, 540.0)?, |mut p| {
        let base = p.add_paragraph_preset(ParagraphStyle::new(
            "Helvetica",
            24.0,
            false,
            RgbColor::new(0.0, 0.0, 0.0)?,
        )?);
        let child = p.add_paragraph_preset_with_parent(base, ParagraphStyle::default());
        let textbox = p.add_textbox_preset(child, TextLayout::new(0.0, false)?);
        let layout = p.add_probe_layout("schema-parent")?;
        let title =
            p.add_title_placeholder(layout, textbox, FramePt::new(54.0, 48.0, 852.0, 44.0)?)?;
        p.add_slide(layout)?.fill_text(title, "Parent schema")?;
        p.finish()
    })?;
    let level_package = KeyxPackage::read(&level_bytes)?;
    level_package.validate_probe(&schemas)?;
    let child = level_package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p.get("parent_identifier").is_some())
        .unwrap();
    let parent_id = level_package.presets[child]["parent_identifier"]
        .as_str()
        .unwrap();
    let parent = level_package
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["identifier"] == parent_id)
        .unwrap();
    for index in [child, parent] {
        let mut invalid = KeyxPackage::read(&level_bytes)?;
        invalid.presets[index]["properties"]["character_properties"]["font_size"] =
            json!("invalid");
        let error = schemas.validate(&invalid).unwrap_err().to_string();
        assert!(
            error.contains(&format!(
                "presets.json#/{index}/properties/character_properties/font_size: "
            )),
            "{error}"
        );
        assert!(
            error.contains("CharacterProperties.schema.json#/properties/font_size/oneOf"),
            "{error}"
        );
    }
    let bytes = fixtures::minimal_title_package()?;
    let mut invalid_manifest = KeyxPackage::read(&bytes)?;
    invalid_manifest.manifest["package_version"] = json!("invalid");
    let mut invalid_preset = KeyxPackage::read(&bytes)?;
    invalid_preset.presets[1]
        .as_object_mut()
        .unwrap()
        .remove("identifier");
    for (package, instance_pointer, schema_pointer) in [
        (
            fixtures::missing_required_field_package()?,
            "main.json#/slide_size",
            "Size.schema.json#/required",
        ),
        (
            fixtures::invalid_enum_package()?,
            "main.json#/slides/0/contents/0/source_kind",
            "SlideObject.SourceKind.schema.json#/oneOf",
        ),
        (
            invalid_manifest,
            "manifest.json#/package_version",
            "Manifest.schema.json#/properties/package_version/pattern",
        ),
        (
            invalid_preset,
            "presets.json#/1",
            "Preset.schema.json#/required",
        ),
    ] {
        let error = schemas.validate(&package).unwrap_err().to_string();
        assert!(error.contains(&format!("{instance_pointer}: ")), "{error}");
        assert!(error.contains(schema_pointer), "{error}");
    }

    for (index, preset) in KeyxPackage::read(&bytes)?
        .presets
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let mut package = KeyxPackage::read(&bytes)?;
        let (field, schema_pointer) = if preset["properties"].get("stroke").is_some() {
            (
                "stroke",
                "Stylesheet.ShapeStyle.ShapeProperties.schema.json#/properties/stroke/oneOf",
            )
        } else {
            (
                "alignment",
                "ParagraphProperties.schema.json#/properties/alignment/oneOf",
            )
        };
        package.presets[index]["properties"][field] = json!(42);
        let error = schemas.validate(&package).unwrap_err().to_string();
        assert!(
            error.contains(&format!("presets.json#/{index}/properties/{field}: ")),
            "{error}"
        );
        assert!(error.contains(schema_pointer), "{error}");
    }

    let mut orphan = KeyxPackage::read(&bytes)?;
    orphan
        .presets
        .as_array_mut()
        .unwrap()
        .push(json!({"identifier": "unused", "properties": {}}));
    let error = schemas.validate(&orphan).unwrap_err().to_string();
    assert!(error.contains("presets.json#/2"), "{error}");
    assert!(error.contains("never referenced"), "{error}");

    let mut unknown_site = KeyxPackage::read(&bytes)?;
    unknown_site.main["preset_identifier"] = unknown_site.presets[0]["identifier"].clone();
    let error = schemas.validate(&unknown_site).unwrap_err().to_string();
    assert!(error.contains("main.json#/preset_identifier"), "{error}");
    assert!(error.contains("unsupported reference site"), "{error}");

    let mut nested_unknown_site = KeyxPackage::read(&bytes)?;
    nested_unknown_site.presets[0]["properties"]["unknown/site"] =
        json!({"preset_identifier": nested_unknown_site.presets[1]["identifier"]});
    let error = schemas
        .validate(&nested_unknown_site)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("presets.json#/0/properties/unknown~1site/preset_identifier"),
        "{error}"
    );
    assert!(error.contains("unsupported reference site"), "{error}");

    let mut parent_chain = KeyxPackage::read(&bytes)?;
    let paragraph_index = parent_chain
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["properties"].get("character_properties").is_some())
        .unwrap();
    parent_chain.presets[paragraph_index]["parent_identifier"] = json!("parent");
    parent_chain
        .presets
        .as_array_mut()
        .unwrap()
        .push(json!({"identifier": "parent", "properties": {}}));
    schemas.validate(&parent_chain)?;
    parent_chain.presets[2]["properties"]["alignment"] = json!(42);
    let error = schemas.validate(&parent_chain).unwrap_err().to_string();
    assert!(
        error.contains("presets.json#/2/properties/alignment"),
        "{error}"
    );
    assert!(
        error.contains("ParagraphProperties.schema.json#/properties/alignment/oneOf"),
        "{error}"
    );

    let textbox_index = KeyxPackage::read(&bytes)?
        .presets
        .as_array()
        .unwrap()
        .iter()
        .position(|p| p["properties"].get("stroke").is_some())
        .unwrap();
    let mut regressions = Vec::new();
    let mut reject =
        |package: &KeyxPackage, pointer: &str, message: &str| match schemas.validate(package) {
            Ok(()) => regressions.push(format!("{pointer}: unexpectedly accepted")),
            Err(error) => {
                let error = error.to_string();
                if !error.contains(pointer) || !error.contains(message) {
                    regressions.push(format!("{pointer}: missing diagnostic {message:?}"));
                }
            }
        };
    let mut preset_sibling = KeyxPackage::read(&bytes)?;
    preset_sibling.presets[0]["extra"] =
        json!({"preset_identifier": preset_sibling.presets[0]["identifier"]});
    reject(
        &preset_sibling,
        "presets.json#/0/extra/preset_identifier",
        "unsupported reference site",
    );
    let mut manifest_reference = KeyxPackage::read(&bytes)?;
    manifest_reference.manifest["extra"] =
        json!({"preset_identifier": manifest_reference.presets[0]["identifier"]});
    reject(
        &manifest_reference,
        "manifest.json#/extra/preset_identifier",
        "unsupported reference site",
    );
    for site in [
        "/slides/0/contents/0/object/textbox/text/paragraphs/0",
        "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run",
    ] {
        let mut unsupported = KeyxPackage::read(&bytes)?;
        let id = unsupported.presets[paragraph_index]["identifier"].clone();
        unsupported.main.pointer_mut(site).unwrap()["preset_identifier"] = id;
        reject(
            &unsupported,
            &format!("main.json#{site}/preset_identifier"),
            "unsupported reference site",
        );
    }
    for field in ["following_style", "list_style"] {
        let mut unsupported = KeyxPackage::read(&bytes)?;
        unsupported.presets[paragraph_index]["properties"][field] =
            unsupported.presets[paragraph_index]["identifier"].clone();
        reject(
            &unsupported,
            &format!("presets.json#/{paragraph_index}/properties/{field}"),
            "unsupported reference site",
        );
    }

    let mut multiple_kinds = KeyxPackage::read(&bytes)?;
    multiple_kinds.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
        ["style"] =
        json!({"preset_identifier": multiple_kinds.presets[textbox_index]["identifier"]});
    reject(
        &multiple_kinds,
        &format!("presets.json#/{textbox_index}"),
        "used as more than one kind",
    );

    let mut deep_enum = KeyxPackage::read(&bytes)?;
    let leaf =
        "/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run/style/underline";
    deep_enum.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
        ["contents"][0]["run"]["style"] = json!({"underline": "invalid"});
    let text = "large-instance-🦀".repeat(200);
    deep_enum.main["slides"][0]["contents"][0]["object"]["textbox"]["text"]["paragraphs"][0]
        ["contents"][0]["run"]["string"] = json!(text);
    let error = schemas.validate(&deep_enum).unwrap_err().to_string();
    if !error.lines().any(|line| {
        line.starts_with(&format!("main.json#{leaf}: "))
            && line.contains("CharacterProperties.UnderlineType.schema.json#")
    }) {
        regressions.push("nested union error lost its leaf instance/schema pointers".to_owned());
    }
    if error.contains(&text) {
        regressions.push("union error dumped the whole large instance".to_owned());
    }
    assert!(regressions.is_empty(), "{}", regressions.join("\n"));
    Ok(())
}

#[test]
fn keyx_emitted_checker_rejects_missing_reference_targets() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::layout_binding_package()?.bytes;
    let schemas = schema::load_pinned()?;
    KeyxPackage::read(&bytes)?.validate_emitted(&schemas)?;
    for (pointer, target, message) in [
        (
            "/slides/0/contents/0/object/textbox/preset_identifier",
            "missing-preset",
            "missing preset target",
        ),
        (
            "/slides/0/layout",
            "missing-layout",
            "missing layout target",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        *package
            .main
            .pointer_mut(pointer)
            .ok_or_else(|| format!("missing emitted reference {pointer}"))? = json!(target);
        let error = package
            .validate_emitted(&schemas)
            .expect_err("strict checker accepted a missing reference target")
            .to_string();
        assert!(error.contains(&format!("main.json#{pointer}: ")), "{error}");
        assert!(error.contains(&format!("{message} {target:?}")), "{error}");
    }
    Ok(())
}

#[test]
fn keyx_broken_probe_packages() -> Result<(), Box<dyn Error>> {
    let schemas = schema::load_pinned()?;
    for (name, bytes) in fixtures::broken_probe_packages()? {
        let package = KeyxPackage::read(&bytes)?;
        let (pointer, message) = match name {
            "broken-preset.keyx" => (
                "main.json#/slides/0/contents/0/object/textbox/preset_identifier",
                "missing preset target",
            ),
            "broken-layout.keyx" => ("main.json#/slides/0/layout", "missing layout target"),
            "broken-resource.keyx" => (
                "main.json#/slides/0/background/standard/image/resource/indirect/filename",
                "missing resource target",
            ),
            "broken-style.keyx" => {
                package.assert_probe_references_resolve()?;
                let error = schemas.validate(&package).unwrap_err().to_string();
                assert!(
                    error.contains("main.json#/slides/0/contents/0/object/textbox/text/paragraphs/0/contents/0/run/style/underline: "),
                    "{name}: {error}"
                );
                assert!(
                    error.contains("CharacterProperties.UnderlineType.schema.json#"),
                    "{name}: {error}"
                );
                continue;
            }
            _ => panic!("unexpected broken probe {name}"),
        };
        let error = package
            .assert_probe_references_resolve()
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("{pointer}: ")), "{name}: {error}");
        assert!(error.contains(message), "{name}: {error}");
    }
    Ok(())
}

#[test]
fn keyx_minimal_package() -> Result<(), Box<dyn Error>> {
    let bytes = fixtures::minimal_title_package()?;
    let package = KeyxPackage::read(&bytes)?;
    package.validate_probe(&schema::load_pinned()?)?;
    assert_eq!((package.layout_count(), package.slide_count()), (1, 1));
    assert_eq!(bytes, fixtures::minimal_title_package()?);
    assert_eq!(
        Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        "7f841436ce4e1a54ab07daae5a9f330c3e211005ecd26ac61d8e75b7221a7c25"
    );

    let mut archive = ZipArchive::new(Cursor::new(&bytes))?;
    let names: Vec<_> = (0..archive.len())
        .map(|i| {
            let entry = archive.by_index(i).unwrap();
            assert_eq!(entry.compression(), CompressionMethod::Deflated);
            assert_eq!(entry.last_modified(), Some(DateTime::default()));
            assert_eq!(entry.unix_mode().unwrap() & 0o777, 0o644);
            entry.name().to_owned()
        })
        .collect();
    assert_eq!(names, ["main.json", "manifest.json", "presets.json"]);
    assert_eq!(package.manifest, json!({"package_version": "1.0"}));
    assert_eq!(
        package.main["slide_size"],
        json!({"width": 960.0, "height": 540.0})
    );

    let layout = &package.main["theme"]["slide_layouts"][0];
    let slide = &package.main["slides"][0];
    assert_eq!(layout["name"], "minimal");
    assert_eq!(slide["layout"], layout["identifier"]);
    for owner in [layout, slide] {
        let contents = owner["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        let title = &contents[0];
        assert_eq!(title["source_kind"], "placeholder");
        assert_eq!(
            title["placeholder_info"],
            json!({"defined": {"kind": "title"}})
        );
        let textbox = &title["object"]["textbox"];
        assert_eq!(
            textbox["geometry"],
            json!({
                "position": {"x": 54.0, "y": 48.0},
                "size": {"width": 852.0, "height": 44.0},
                "width_valid": true, "height_valid": false
            })
        );
        assert_eq!(
            textbox["text"]["paragraphs"][0]["contents"],
            json!([
                {"run": {"string": "Title"}}
            ])
        );
    }
    let layout_box = &layout["contents"][0]["object"]["textbox"];
    let slide_box = &slide["contents"][0]["object"]["textbox"];
    assert_eq!(
        slide_box["preset_identifier"],
        layout_box["preset_identifier"]
    );
    assert!(slide.get("background").is_none());
    assert!(slide.get("note").is_none());

    let presets = package.presets.as_array().unwrap();
    assert_eq!(presets.len(), 2);
    let textbox_style = presets
        .iter()
        .find(|p| p["identifier"] == slide_box["preset_identifier"])
        .unwrap();
    assert_eq!(textbox_style["properties"]["stroke"], "empty");
    assert_eq!(textbox_style["properties"].get("fill"), Some(&json!(null)));
    assert_eq!(
        textbox_style["properties"]["layout_properties"],
        json!({
            "padding": {"left": 0.0, "top": 0.0, "right": 0.0, "bottom": 0.0},
            "vertical_alignment": "top", "shrink_to_fit": false
        })
    );
    let paragraph_id = &textbox_style["properties"]["paragraph_properties"]["preset_identifier"];
    let paragraph = presets
        .iter()
        .find(|p| &p["identifier"] == paragraph_id)
        .unwrap();
    assert_eq!(
        paragraph["properties"]["character_properties"]["font_size"],
        42.0
    );
    assert_eq!(
        paragraph["properties"]["character_properties"]["font_name"],
        "Helvetica-Bold"
    );
    fixtures::retain("minimal.keyx", &bytes)?;
    fixtures::retain_minimal_source()?;
    Ok(())
}

#[test]
fn keyx_retained_minimal_source_builds_with_core() {
    let deck = source_support::render_with_layout_sources(
        fixtures::MINIMAL_DECK,
        fixtures::MINIMAL_CSS,
        &[("minimal", fixtures::MINIMAL_LAYOUT)],
    );
    assert_eq!(deck.slide_count(), 1);
    assert!(deck.slides()[0].html().contains(">Title<"));
}
