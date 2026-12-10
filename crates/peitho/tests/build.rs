use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::{tempdir, TempDir};

mod util;

#[test]
fn build_warns_for_missing_and_outside_stylesheet_imports_with_one_help_line() {
    let dir = tempdir().unwrap();
    util::copy_deck_dir(&workspace_root().join("examples/keynote"), dir.path());
    fs::create_dir_all(dir.path().join("fonts")).unwrap();
    let import = concat!(
        "@import url(\"fonts/missing/index.css\");\n",
        "@import 'fonts/other-missing.css';\n",
        "@import 'fonts/';",
    );
    fs::write(dir.path().join("css/00-missing.css"), import).unwrap();
    let outside_import = "@import '../shared.css';";
    fs::write(dir.path().join("css/00-x.css"), outside_import).unwrap();
    // It may load from a parent when served, but is never part of this output.
    fs::write(dir.path().join("shared.css"), "h1 { color: red; }").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(["build"])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "warning: 00-missing.css imports \"fonts/missing/index.css\", which is not a file in the output; browsers ignore it and the PowerPoint and Keynote exports skip it",
        ).count(1))
        .stderr(predicate::str::contains(
            "warning: 00-missing.css imports \"fonts/other-missing.css\", which is not a file in the output; browsers ignore it and the PowerPoint and Keynote exports skip it",
        ).count(1))
        .stderr(predicate::str::contains(
            "warning: 00-missing.css imports \"fonts/\", which is not a file in the output; browsers ignore it and the PowerPoint and Keynote exports skip it",
        ).count(1))
        .stderr(predicate::str::contains(
            "warning: 00-x.css imports \"../shared.css\", which points outside the output; it loads only where that path is served, and the PowerPoint and Keynote exports skip it",
        ).count(1))
        .stderr(predicate::str::contains(
            "help: relative @import URLs resolve against the output root, where fonts: assets are copied to fonts/",
        ).count(1))
        .stderr(predicate::str::contains(concat!(
            "warning: 00-x.css imports \"../shared.css\", which points outside the output; it loads only where that path is served, and the PowerPoint and Keynote exports skip it\n",
            "help: relative @import URLs resolve against the output root, where fonts: assets are copied to fonts/\n",
        )));
    let css = fs::read_to_string(dir.path().join("dist/peitho.css")).unwrap();
    assert!(css.starts_with(import));
    assert!(css.contains(outside_import));
    assert!(dir.path().join("dist/fonts").is_dir());
}

#[test]
fn build_does_not_judge_stylesheet_imports_with_percent_encoded_separators() {
    let dir = tempdir().unwrap();
    util::copy_deck_dir(&workspace_root().join("examples/keynote"), dir.path());
    let imports = concat!(
        "@import 'fonts%2Fmissing.css';\n",
        "@import 'fonts%2fmissing.css';\n",
        "@import 'fonts%5Cmissing.css';\n",
        "@import 'fonts%5cmissing.css';\n",
        "@import '../%2Fshared.css';\n",
    );
    fs::write(dir.path().join("css/00-encoded.css"), imports).unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(["build"])
        .assert()
        .success()
        .stderr(predicate::str::contains("warning: 00-encoded.css imports ").not())
        .stderr(predicate::str::contains("help:").not());
    assert!(fs::read_to_string(dir.path().join("dist/peitho.css"))
        .unwrap()
        .starts_with(imports));
}

#[test]
fn build_does_not_warn_for_copied_stylesheet_import() {
    let dir = tempdir().unwrap();
    util::copy_deck_dir(&workspace_root().join("examples/keynote"), dir.path());
    fs::create_dir_all(dir.path().join("fonts/present")).unwrap();
    let stylesheet = ".peitho-slide { color: #211f1c; }";
    fs::write(dir.path().join("fonts/present/index.css"), stylesheet).unwrap();
    fs::write(
        dir.path().join("css/00-present.css"),
        r#"@import url("fonts/present/index.css");"#,
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(["build"])
        .assert()
        .success()
        .stderr(predicate::str::contains("warning: 00-present.css imports ").not())
        .stderr(predicate::str::contains("help:").not());
    assert_eq!(
        fs::read_to_string(dir.path().join("dist/fonts/present/index.css")).unwrap(),
        stylesheet
    );
}

#[test]
fn build_writes_index_html_and_css() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("title-body-code.html");
    let css_dir = dir.path().join("css");
    fs::create_dir_all(&css_dir).unwrap();
    let base = css_dir.join("base.css");
    let overrides = css_dir.join("overrides.css");
    let out = dir.path().join("dist");

    fs::write(
        &deck,
        deck_with_assets(
            "./title-body-code.html",
            "<!-- {\"key\":\"arch-1\"} -->\n# Architecture\n\nBody\n\n```rust\nfn main() {}\n```",
        ),
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section class="slide"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..1"></slot></section>"#,
    )
    .unwrap();
    fs::write(&base, ".slot-title { font-weight: 700; }").unwrap();
    fs::write(
        &overrides,
        r#"[data-slide-key="arch-1"] .slot-code { outline: 3px solid #f40; }"#,
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let index = fs::read_to_string(out.join("index.html")).unwrap();
    let first = fs::read_to_string(out.join("slides/000-arch-1.html")).unwrap();
    assert!(index.contains("fetchOk('manifest.json')"));
    assert!(!index.contains(r#"data-slide-key="arch-1""#));
    assert!(first.contains(r#"data-slide-key="arch-1""#));
    assert!(fs::read_to_string(out.join("peitho.css"))
        .unwrap()
        .contains(r#"[data-slide-key="arch-1"] .slot-code"#));
}

#[test]
fn build_keeps_theme_import_before_static_emphasis_css() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let css_dir = dir.path().join("css");
    let out = dir.path().join("dist");
    fs::create_dir_all(&css_dir).unwrap();
    fs::write(
        &deck,
        "# Code\n\n```rust {2}\nlet first = 1;\nlet second = 2;\n```\n",
    )
    .unwrap();
    let import = r#"@import url("https://fonts.googleapis.com/css2?family=Inter");"#;
    fs::write(css_dir.join("00-fonts.css"), import).unwrap();
    fs::write(
        css_dir.join("base.css"),
        ".theme-base-rule { font-family: Inter, sans-serif; }",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let css = fs::read_to_string(out.join("peitho.css")).unwrap();
    let emphasis = css.find(".code-line-emphasis {").unwrap();
    let base_rule = css.find(".theme-base-rule {").unwrap();

    assert!(
        css.starts_with(import),
        "theme import must stay first: {css}"
    );
    assert!(
        emphasis < base_rule,
        "static-emphasis CSS must precede the first theme rule: {css}"
    );
}

#[test]
fn build_distribution_omits_preview_edit_annotations() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, "# Intro\n\nEditable **body**.\n").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let slide = fs::read_to_string(out.join("slides/000-intro.html")).unwrap();
    for forbidden in ["data-peitho-src", "data-peitho-md"] {
        assert!(!slide.contains(forbidden), "{forbidden} found in {slide}");
    }
}

#[test]
fn build_emits_highlighted_code_inside_body_list() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");

    fs::write(
        &deck,
        "<!-- {\"key\":\"container-code\"} -->\n# Container code\n\n- ```rust\n  // visible comment\n  fn answer() -> usize { 42 }\n  ```",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let slide = fs::read_to_string(out.join("slides/000-container-code.html")).unwrap();
    assert!(
        slide.contains(r#"<pre><code class="language-rust">"#),
        "{slide}"
    );
    assert!(slide.contains(r#"class="hl-comment "#), "{slide}");

    let css = fs::read_to_string(out.join("peitho.css")).unwrap();
    assert!(
        css.contains(
            r#".slot-code,
.slot-body pre {
  display: block;
  margin: 0;
  font-family: "JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace;
  font-size: 22px;
  line-height: 1.35;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.slot-body pre {
  margin-bottom: 24px;
}

.peitho-slide code {
  font-family: "JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace;
}"#
        ),
        "{css}"
    );
    assert!(!css.contains("--peitho-code-"), "{css}");
    assert!(css.contains(".peitho-slide .hl-comment {"), "{css}");
    assert!(css.contains(".peitho-slide .hl-keyword,"), "{css}");
}

#[test]
fn build_renders_footnote_reference_and_footnotes_block() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");

    fs::write(
        &deck,
        "<!-- {\"key\":\"footnote-demo\"} -->\n# Title\n\nClaim[^a].\n\n[^a]: Supporting **note**.",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let slide = fs::read_to_string(out.join("slides/000-footnote-demo.html")).unwrap();
    assert!(slide.contains(r#"<sup class="peitho-footnote-ref">1</sup>"#));
    assert!(slide.contains(
        r#"<div class="slot-footnotes"><div class="peitho-footnotes"><ol><li><p>Supporting <strong>note</strong>.</p>"#
    ));
    let body_start = slide.find(r#"<div class="body">"#).unwrap();
    let figure_start = slide.find(r#"<figure class="code">"#).unwrap();
    let footer_start = slide.find(r#"<footer class="footnotes">"#).unwrap();
    let footnotes_start = slide.find(r#"<div class="slot-footnotes">"#).unwrap();
    assert!(body_start < figure_start, "{slide}");
    assert!(figure_start < footer_start, "{slide}");
    assert!(footer_start < footnotes_start, "{slide}");
    assert!(!slide[body_start..figure_start].contains("peitho-footnotes"));
    assert!(!slide.contains("<a href=\"#fn-"), "{slide}");
    assert!(!slide.contains(r#"<li id="fn-"#), "{slide}");
}

#[test]
fn build_fails_for_undefined_footnote_reference_with_line_and_help() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");

    fs::write(&deck, "# Title\n\nClaim[^missing].").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("line 3"))
        .stderr(predicate::str::contains(
            "undefined footnote reference `[^missing]`",
        ))
        .stderr(predicate::str::contains(
            "help: add `[^missing]: ...` on the same slide",
        ));
}

#[test]
fn build_reports_parse_errors_from_included_file_with_file_and_line() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, "<!-- {\"include\":\"shared.md\"} -->\n").unwrap();
    fs::write(
        dir.path().join("shared.md"),
        "<!-- {\"key\":\"Bad Key\"} -->\n# Included\n",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("shared.md:1"))
        .stderr(predicate::str::contains(
            "slide key must use lowercase ascii",
        ))
        .stderr(predicate::str::contains("help: use lowercase ascii"));
}

#[test]
fn build_reports_section_total_mismatch_from_included_file_with_file_and_line() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\ntime: 5m\n---\n<!-- {\"include\":\"shared.md\"} -->\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("shared.md"),
        "<!-- {\"section\":\"Foo\",\"time\":\"1m\"} -->\n# Included\n",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("shared.md:1"))
        .stderr(predicate::str::contains(
            "frontmatter time 300000ms does not match section total",
        ))
        .stderr(predicate::str::contains("60000ms"))
        .stderr(predicate::str::contains(
            "help: adjust frontmatter time or section times so the totals match",
        ));
}

#[test]
fn build_fails_for_root_class_width_override_with_line_and_help() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("title-body.html");
    let css_dir = dir.path().join("css");
    fs::create_dir_all(&css_dir).unwrap();
    let out = dir.path().join("dist");

    fs::write(
        &deck,
        deck_with_assets("./title-body.html", "# Architecture\n\nBody"),
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section class="code-images"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
    )
    .unwrap();
    fs::write(
        css_dir.join("base.css"),
        ".peitho-slide { width: var(--peitho-canvas-width, 1280px); height: var(--peitho-canvas-height, 720px); }",
    )
    .unwrap();
    fs::write(
        css_dir.join("overrides.css"),
        "/* reintroduced root sizing collision */\n.code-images { width: 100%; }",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("line 2"))
        .stderr(predicate::str::contains(
            "overrides.css: root class '.code-images' sets width",
        ))
        .stderr(predicate::str::contains("root <section>"))
        .stderr(predicate::str::contains("help: remove width"))
        .stderr(predicate::str::contains("match .peitho-slide's width"))
        .stderr(predicate::str::contains(
            "var(--peitho-canvas-width, 1280px)",
        ));
}

#[test]
fn build_fails_with_line_and_help_for_contract_violation() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("title-body-code.html");
    let css_dir = dir.path().join("css");
    fs::create_dir_all(&css_dir).unwrap();
    let base = css_dir.join("base.css");
    let overrides = css_dir.join("overrides.css");
    let out = dir.path().join("dist");

    fs::write(
        &deck,
        deck_with_assets(
            "./title-body-code.html",
            "# Architecture\n\n```rust\nfn a() {}\n```\n\n```rust\nfn b() {}\n```",
        ),
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="code" accepts="code" arity="0..1"></slot></section>"#,
    )
    .unwrap();
    fs::write(&base, "").unwrap();
    fs::write(&overrides, "").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("line 7"))
        .stderr(predicate::str::contains("slot 'code' got 2 item(s)"))
        .stderr(predicate::str::contains(
            "help: use a layout with more code capacity or remove one code block",
        ));
}

#[cfg(unix)]
#[test]
fn build_with_code_images_writes_svg_asset_and_references_it() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("title-image.html");
    let command = dir.path().join("svg-command");
    let out = dir.path().join("dist");
    fs::write(
        &command,
        "#!/bin/sh\ncat >/dev/null\nprintf '<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"></svg>'\n",
    )
    .unwrap();
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(
        &deck,
        format!(
            "---\nlayouts: ./title-image.html\ncss: ./css\ncode_images:\n  mermaid: {}\n---\n# Diagram\n\n```mermaid\ngraph TD\n```",
            command.display()
        ),
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><figure><slot name="image" accepts="image" arity="1"></slot></figure></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    assert_eq!(
        assets[0].extension().and_then(|ext| ext.to_str()),
        Some("svg")
    );
    assert_eq!(
        fs::read(&assets[0]).unwrap(),
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"></svg>"#
    );
    let slide = fs::read_to_string(out.join("slides/000-diagram.html")).unwrap();
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    assert!(slide.contains(&format!(r#"src="assets/{asset_name}""#)));
}

#[test]
fn build_with_builtin_mermaid_writes_svg_asset_and_references_it() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("title-image.html");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\nlayouts: ./title-image.html\ncss: ./css\n---\n# Diagram\n\n```mermaid\ngraph TD\n  A-->B\n```",
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><figure><slot name="image" accepts="image" arity="1"></slot></figure></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    assert_eq!(
        assets[0].extension().and_then(|ext| ext.to_str()),
        Some("svg")
    );
    assert!(fs::read_to_string(&assets[0]).unwrap().contains("<svg"));
    let slide = fs::read_to_string(out.join("slides/000-diagram.html")).unwrap();
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    assert!(slide.contains(&format!(r#"src="assets/{asset_name}""#)));
    assert!(slide.contains(r#"alt="diagram (mermaid)""#));
}

#[test]
fn build_with_builtin_math_writes_html_css_and_katex_fonts() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, "# Math\n\n```math\n\\frac{1}{2}\n```\n").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let slide = fs::read_to_string(out.join("slides/000-math.html")).unwrap();
    assert!(slide.contains(r#"<div class="peitho-math"><span class="katex-display""#));
    assert!(slide.contains("mfrac"));
    assert!(!slide.contains("<img "));

    let css = fs::read_to_string(out.join("peitho.css")).unwrap();
    assert!(css.contains(".katex"));
    assert!(css.contains("url(katex-fonts/"));
    assert!(!css.contains("url(fonts/KaTeX_"));
    assert!(out.join("katex-fonts/KaTeX_Main-Regular.woff2").is_file());
}

#[test]
fn build_with_missing_code_images_command_reports_code_block_line() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("title-image.html");
    let missing = dir.path().join("missing-svg-command");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        format!(
            "---\nlayouts: ./title-image.html\ncss: ./css\ncode_images:\n  mermaid: {}\n---\n# Diagram\n\n```mermaid\ngraph TD\n```",
            missing.display()
        ),
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><figure><slot name="image" accepts="image" arity="1"></slot></figure></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("line 9"))
        .stderr(predicate::str::contains("code_images 'mermaid' failed"))
        .stderr(predicate::str::contains("missing-svg-"))
        .stderr(predicate::str::contains(
            "command': No such file or directory",
        ))
        .stderr(predicate::str::contains(
            "help: install the command or fix the code_images frontmatter",
        ));
}

#[test]
fn contract_error_uses_layout_file_stem_as_layout_name() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let layout = dir.path().join("custom-layout.html");
    let css_dir = dir.path().join("css");
    fs::create_dir_all(&css_dir).unwrap();
    let base = css_dir.join("base.css");
    let overrides = css_dir.join("overrides.css");
    let out = dir.path().join("dist");

    fs::write(
        &deck,
        deck_with_assets(
            "./custom-layout.html",
            "# Architecture\n\n```rust\nfn a() {}\n```\n\n```rust\nfn b() {}\n```",
        ),
    )
    .unwrap();
    fs::write(
        &layout,
        r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="code" accepts="code" arity="0..1"></slot></section>"#,
    )
    .unwrap();
    fs::write(&base, "").unwrap();
    fs::write(&overrides, "").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("layout"))
        .stderr(predicate::str::contains("custom-layout"))
        .stderr(predicate::str::contains("allows 0..1"));
}

#[test]
fn build_dispatches_slides_across_multiple_layouts() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "<!-- {\"key\":\"cover\"} -->\n# Cover Only\n\n---\n<!-- {\"key\":\"body\"} -->\n# Statement\n\nBody paragraph\n",
    )
    .unwrap();
    let layouts_dir = dir.path().join("layouts");
    fs::create_dir_all(&layouts_dir).unwrap();
    fs::write(
        layouts_dir.join("cover.html"),
        r#"<section class="cover"><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
    )
    .unwrap();
    fs::write(
        layouts_dir.join("statement.html"),
        r#"<section class="statement"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="1..*"></slot></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 2 slide(s)"));

    let cover_html = fs::read_to_string(out.join("slides/000-cover.html")).unwrap();
    let body_html = fs::read_to_string(out.join("slides/001-body.html")).unwrap();
    assert!(cover_html.contains(r#"class="cover peitho-slide""#));
    assert!(body_html.contains(r#"class="statement peitho-slide""#));
}

#[test]
fn build_zero_config_uses_layouts_and_css_dirs_next_to_the_deck() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, "# Zero Config\n\nBody\n").unwrap();
    let layouts_dir = dir.path().join("layouts");
    fs::create_dir_all(&layouts_dir).unwrap();
    fs::write(
        layouts_dir.join("statement.html"),
        r#"<section class="zero-config"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot></section>"#,
    )
    .unwrap();
    let css_dir = dir.path().join("css");
    fs::create_dir_all(&css_dir).unwrap();
    fs::write(css_dir.join("base.css"), ".zero-config { color: teal; }").unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let html = fs::read_to_string(out.join("slides/000-zero-config.html")).unwrap();
    assert!(html.contains(r#"class="zero-config peitho-slide""#));
    assert!(fs::read_to_string(out.join("peitho.css"))
        .unwrap()
        .contains(".zero-config { color: teal; }"));
}

#[test]
fn build_rejects_ambiguous_slide_with_disambiguation_help() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    fs::write(&deck, "# Title Only\n").unwrap();
    let layouts_dir = dir.path().join("layouts");
    fs::create_dir_all(&layouts_dir).unwrap();
    for name in ["cover-a.html", "cover-b.html"] {
        fs::write(
            layouts_dir.join(name),
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
        )
        .unwrap();
    }
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            dir.path().join("dist").to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide matches multiple layouts"))
        .stderr(predicate::str::contains("cover-a"))
        .stderr(predicate::str::contains("cover-b"))
        .stderr(predicate::str::contains(r#"{"layout":"…"}"#));
}

#[test]
fn build_writes_slide_fragments_in_slides_directory() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    write_multi_slide_fixture(&deck);
    write_layout(dir.path());
    write_base_css(dir.path());
    write_overrides_css(
        dir.path(),
        r#"[data-slide-key="arch-1"] .slot-code { outline: 3px solid #f40; }"#,
    );

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    assert!(out.join("slides/000-arch-1.html").exists());
    assert!(out.join("slides/001-convention-mapping.html").exists());
    assert!(out.join("slides/002-dist-1.html").exists());
    assert!(fs::read_to_string(out.join("slides/000-arch-1.html"))
        .unwrap()
        .contains(r#"data-slide-key="arch-1""#));
}

#[test]
fn build_writes_manifest_json_with_refs_not_html() {
    let (_dir, out) = build_multi_slide_fixture();
    let manifest = fs::read_to_string(out.join("manifest.json")).unwrap();

    assert!(manifest.contains(r#""version": 1"#));
    assert!(manifest.contains(&format!(
        r#""peithoVersion": "{}""#,
        env!("CARGO_PKG_VERSION")
    )));
    assert!(manifest.contains(r#""title": "Peitho Architecture""#));
    assert!(manifest.contains(r#""slideCount": 3"#));
    assert!(manifest.contains(r#""aspectRatio": "16:9""#));
    assert!(manifest.contains(r#""canvasWidth": 1280"#));
    assert!(manifest.contains(r#""canvasHeight": 720"#));
    assert!(manifest.contains(r#""src": "slides/000-arch-1.html""#));
    assert!(manifest.contains(r#""hasNotes": false"#));
    assert!(!manifest.contains("<section"));
}

#[test]
fn build_drops_draft_slides_from_dist_and_manifest() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-body-code.html",
            "# Public\n\n---\n\
             <!-- {\"draft\":true} -->\n# Draft\n\n<!-- draft note -->\n\n---\n\
             # Final",
        ),
    )
    .unwrap();
    write_layout(dir.path());
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 2 slide(s)"));

    assert!(out.join("slides/000-public.html").exists());
    assert!(out.join("slides/001-final.html").exists());
    assert!(!out.join("slides/001-draft.html").exists());

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["slideCount"].as_u64(), Some(2));
    let slides = manifest["slides"].as_array().unwrap();
    assert_eq!(slides.len(), 2);
    assert_eq!(slides[0]["key"].as_str(), Some("public"));
    assert_eq!(slides[1]["key"].as_str(), Some("final"));
    assert!(slides
        .iter()
        .all(|slide| slide["key"].as_str() != Some("draft")));
}

#[test]
fn build_keeps_skip_slides_counted_and_marks_manifest() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-body-code.html",
            "# Intro\n\n---\n\
             <!-- {\"skip\":true} -->\n# Appendix\n\n---\n\
             # End",
        ),
    )
    .unwrap();
    write_layout(dir.path());
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 3 slide(s)"));

    assert!(out.join("slides/000-intro.html").exists());
    assert!(out.join("slides/001-appendix.html").exists());
    assert!(out.join("slides/002-end.html").exists());

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["slideCount"].as_u64(), Some(3));
    let slides = manifest["slides"].as_array().unwrap();
    assert_eq!(slides[0]["skip"].as_bool(), Some(false));
    assert_eq!(slides[1]["key"].as_str(), Some("appendix"));
    assert_eq!(slides[1]["skip"].as_bool(), Some(true));
    assert_eq!(slides[2]["skip"].as_bool(), Some(false));
}

#[test]
fn build_still_writes_distribution_after_pipeline_refactor() {
    let (_dir, out) = build_multi_slide_fixture();

    assert!(out.join("index.html").exists());
    assert!(out.join("manifest.json").exists());
    assert!(out.join("peitho.css").exists());
    assert!(out.join("slides/000-arch-1.html").exists());
    assert!(!out.join("present.html").exists());
    assert!(!out.join("notes.json").exists());
    assert!(!out.join("sources.json").exists());
}

#[test]
fn build_writes_fetching_index_without_embedded_slide_html() {
    let (_dir, out) = build_multi_slide_fixture();
    let index = fs::read_to_string(out.join("index.html")).unwrap();

    assert!(index.contains("fetchOk('manifest.json')"));
    assert!(index.contains("fetchOk(slide.src)"));
    assert!(index.contains(r#"<main id="peitho-slides">"#));
    assert!(index.contains(r#"<div id="peitho-canvas"></div>"#));
    assert!(index.contains("--peitho-canvas-width: 1280px;"));
    assert!(index.contains("--peitho-canvas-height: 720px;"));
    assert!(index.contains("width: 1280px; height: 720px;"));
    assert!(index.contains("const CANVAS_WIDTH = 1280"));
    assert!(index.contains("const CANVAS_HEIGHT = 720"));
    assert!(!index.contains("shell.js"));
    assert!(!index.contains("Peitho Architecture"));
    assert!(!index.contains("data-slide-key=\"arch-1\""));
}

#[test]
fn build_copies_markdown_image_to_dist_assets() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# Visual\n\n![Architecture](img/arch.png)",
        ),
    )
    .unwrap();
    write_test_png(&dir.path().join("img/arch.png"), TEST_PNG);
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    assert!(asset_name.ends_with("-arch.png"));
    let slide = fs::read_to_string(out.join("slides/000-visual.html")).unwrap();
    assert!(slide.contains(&format!(r#"<img src="assets/{asset_name}""#)));
}

#[test]
fn build_accepts_zero_byte_markdown_images_and_layout_scripts() {
    for (image, script) in [(true, false), (false, true), (true, true)] {
        let dir = tempdir().unwrap();
        let deck = dir.path().join("deck.md");
        let out = dir.path().join("dist");
        fs::write(
            &deck,
            deck_with_assets(
                "./empty.html",
                if image {
                    "# Empty\n\n![x](empty.png)\n"
                } else {
                    "# Empty\n"
                },
            ),
        )
        .unwrap();
        fs::write(
            dir.path().join("empty.html"),
            format!(
                r#"<section>{}<h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="hero" accepts="image" arity="0..1"></slot></section>"#,
                if script { r#"<script src="empty.js"></script>"# } else { "" },
            ),
        )
        .unwrap();
        fs::write(dir.path().join("empty.png"), []).unwrap();
        fs::write(dir.path().join("empty.js"), []).unwrap();
        write_base_css(dir.path());

        Command::cargo_bin("peitho")
            .unwrap()
            .args(["build"])
            .arg(&deck)
            .arg("--out")
            .arg(&out)
            .assert()
            .success();

        let assets = asset_files(&out);
        assert_eq!(assets.len(), 1, "empty assets share their content hash");
        assert!(fs::read(&assets[0]).unwrap().is_empty());
        let asset_name = assets[0].file_name().unwrap().to_string_lossy();
        let slide = fs::read_to_string(out.join("slides/000-empty.html")).unwrap();
        if image {
            assert!(
                slide.contains(&format!(r#"<img src="assets/{asset_name}" alt="x">"#)),
                "{slide}"
            );
        }
        if script {
            assert!(
                slide.contains(&format!(r#"<script src="assets/{asset_name}">"#)),
                "{slide}"
            );
        }
    }
}

#[test]
fn build_copies_sized_svg_markdown_image_byte_for_byte() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let source = dir.path().join("img/d.svg");
    let out = dir.path().join("dist");
    let svg = br#"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
  <rect width="400" height="300" fill="rebeccapurple"/>
</svg>
"#;
    fs::write(
        &deck,
        deck_with_assets("./title-image.html", "# Visual\n\n![Diagram](img/d.svg)"),
    )
    .unwrap();
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, svg).unwrap();
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    let asset = &assets[0];
    let asset_name = asset.file_name().unwrap().to_string_lossy();
    assert!(asset_name.ends_with("-d.svg"));
    assert_eq!(fs::read(asset).unwrap(), svg);
    let slide = fs::read_to_string(out.join("slides/000-visual.html")).unwrap();
    assert!(slide.contains(&format!(r#"<img src="assets/{asset_name}" alt="Diagram">"#)));
}

#[test]
fn build_rejects_unsized_svg_markdown_image_with_line() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let source = dir.path().join("img/d.svg");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets("./title-image.html", "# Visual\n\n![Diagram](img/d.svg)"),
    )
    .unwrap();
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(
        &source,
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 400 300"></svg>"#,
    )
    .unwrap();
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide 1 ('visual'), line 7"))
        .stderr(predicate::str::contains(
            "SVG image 'img/d.svg' has no usable intrinsic size (the root <svg> needs absolute width and height)",
        ))
        .stderr(predicate::str::contains(
            "help: add width and height attributes to the root <svg>; the viewBox's width and height are the right values",
        ));
}

#[test]
fn build_copies_nested_unicode_markdown_image_path() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# Visual\n\n![Diagram](./img/deep/画像.png)",
        ),
    )
    .unwrap();
    write_test_png(&dir.path().join("img/deep/画像.png"), TEST_PNG);
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    assert!(asset_name.ends_with("-画像.png"));
    let slide = fs::read_to_string(out.join("slides/000-visual.html")).unwrap();
    assert!(slide.contains(&format!(r#"<img src="assets/{asset_name}" alt="Diagram">"#)));
}

#[test]
fn build_copies_and_rewrites_assets_a_layout_references_directly() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, deck_with_assets("./cover.html", "# Cover\n")).unwrap();
    write_video_background_layout(dir.path());
    write_base_css(dir.path());
    fs::create_dir_all(dir.path().join("media")).unwrap();
    fs::write(dir.path().join("media/hero.mp4"), b"fake video bytes").unwrap();
    write_test_png(&dir.path().join("media/still.png"), TEST_PNG);

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    // Both files are copied under hashed names, even though no Markdown image
    // syntax references either one.
    let assets = asset_files(&out);
    assert_eq!(assets.len(), 2, "assets: {assets:?}");
    let video = assets
        .iter()
        .find(|path| path.to_string_lossy().ends_with("-hero.mp4"))
        .expect("video copied");
    let poster = assets
        .iter()
        .find(|path| path.to_string_lossy().ends_with("-still.png"))
        .expect("poster copied");
    assert_eq!(fs::read(video).unwrap(), b"fake video bytes");

    // The emitted HTML points at the copies, not at the author's raw paths.
    let video_name = video.file_name().unwrap().to_string_lossy();
    let poster_name = poster.file_name().unwrap().to_string_lossy();
    let slide = fs::read_to_string(out.join("slides/000-cover.html")).unwrap();
    assert!(
        slide.contains(&format!(r#"src="assets/{video_name}""#)),
        "slide: {slide}"
    );
    assert!(
        slide.contains(&format!(r#"poster="assets/{poster_name}""#)),
        "slide: {slide}"
    );
    assert!(!slide.contains("media/hero.mp4"), "slide: {slide}");
    assert!(slide.contains("autoplay"), "slide: {slide}");

    // In the manifest, so `peitho publish` validates their presence in dist.
    let manifest = fs::read_to_string(out.join("manifest.json")).unwrap();
    assert!(manifest.contains(video_name.as_ref()), "{manifest}");
    assert!(manifest.contains(poster_name.as_ref()), "{manifest}");
}

#[test]
fn build_fails_for_a_missing_layout_asset_naming_the_layout_and_attribute() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, deck_with_assets("./cover.html", "# Cover\n")).unwrap();
    write_video_background_layout(dir.path());
    write_base_css(dir.path());
    fs::create_dir_all(dir.path().join("media")).unwrap();
    fs::write(dir.path().join("media/hero.mp4"), b"fake video bytes").unwrap();
    // media/still.png is deliberately absent.

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "file not found: media/still.png (referenced by <video poster=\"media/still.png\"> in layout 'cover')",
        ))
        .stderr(predicate::str::contains(
            "help: place the file at the deck-relative path or fix the path; the path comes from the poster attribute in layout 'cover'",
        ));
}

#[test]
fn build_fails_for_a_missing_layout_script_without_calling_it_an_image() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, deck_with_assets("./cover.html", "# Cover\n")).unwrap();
    fs::write(
        dir.path().join("cover.html"),
        r#"<section><script src="lib.js"></script><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "file not found: lib.js (referenced by <script src=\"lib.js\"> in layout 'cover')",
        ))
        .stderr(predicate::str::contains("image").not());
}

#[test]
fn build_fails_for_a_layout_srcset_rather_than_dropping_it_silently() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(&deck, deck_with_assets("./cover.html", "# Cover\n")).unwrap();
    fs::write(
        dir.path().join("cover.html"),
        r#"<section><img src="a.png" srcset="a.png 1x, a2.png 2x"><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("srcset"))
        .stderr(predicate::str::contains("cover"));
}

#[test]
fn build_deduplicates_a_file_referenced_by_both_a_layout_and_markdown() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets("./cover.html", "# Cover\n\n![Same](media/still.png)\n"),
    )
    .unwrap();
    fs::write(
        dir.path().join("cover.html"),
        r#"<section><img src="media/still.png"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><figure><slot name="hero" accepts="image" arity="1"></slot></figure></section>"#,
    )
    .unwrap();
    write_base_css(dir.path());
    write_test_png(&dir.path().join("media/still.png"), TEST_PNG);

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    // One file on disk, one manifest entry: the shared hash table dedupes across
    // both reference sources.
    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1, "assets: {assets:?}");
    let manifest = fs::read_to_string(out.join("manifest.json")).unwrap();
    let name = assets[0].file_name().unwrap().to_string_lossy();
    assert_eq!(manifest.matches(name.as_ref()).count(), 1, "{manifest}");
}

#[test]
fn build_fails_for_missing_markdown_image_with_line_and_help() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets("./title-image.html", "# Visual\n\n![Missing](missing.png)"),
    )
    .unwrap();
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide 1 ('visual'), line 7"))
        .stderr(predicate::str::contains("file not found:"))
        .stderr(predicate::str::contains("image file").not())
        .stderr(predicate::str::contains("missing.png"))
        .stderr(predicate::str::contains(
            "help: place the file at the deck-relative path or fix the path",
        ));
}

#[cfg(unix)]
#[test]
fn build_fails_for_unreadable_markdown_image_with_line_and_help() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    let image = dir.path().join("img/locked.png");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# Visual\n\n![Locked](img/locked.png)",
        ),
    )
    .unwrap();
    write_test_png(&image, TEST_PNG);
    fs::set_permissions(&image, fs::Permissions::from_mode(0o000)).unwrap();
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide 1 ('visual'), line 7"))
        .stderr(predicate::str::contains("file unreadable:"))
        .stderr(predicate::str::contains("image file").not())
        .stderr(predicate::str::contains("img/locked.png"))
        .stderr(predicate::str::contains("help: make the file readable"));
}

#[cfg(unix)]
#[test]
fn build_fails_for_symlinked_markdown_image_outside_deck_dir() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let outside_dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    let outside = outside_dir.path().join("arch.png");
    let link = dir.path().join("img/link.png");
    fs::write(
        &deck,
        deck_with_assets("./title-image.html", "# Visual\n\n![Leaked](img/link.png)"),
    )
    .unwrap();
    write_test_png(&outside, TEST_PNG);
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(&outside, &link).unwrap();
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide 1 ('visual'), line 7"))
        .stderr(predicate::str::contains("path escapes deck directory"))
        .stderr(predicate::str::contains("image path").not())
        .stderr(predicate::str::contains("img/"))
        .stderr(predicate::str::contains("link.png"))
        .stderr(predicate::str::contains(
            "help: keep referenced files inside the deck directory",
        ));
}

#[test]
fn build_deduplicates_images_by_content_hash() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# Gallery\n\n![First](img/arch.png)\n\n![Second](img/copy.png)",
        ),
    )
    .unwrap();
    write_test_png(&dir.path().join("img/arch.png"), TEST_PNG);
    write_test_png(&dir.path().join("img/copy.png"), TEST_PNG);
    write_image_layout(dir.path(), "1..*");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    assert!(asset_name.ends_with("-arch.png"));
    let slide = fs::read_to_string(out.join("slides/000-gallery.html")).unwrap();
    assert_eq!(slide.matches(&format!("assets/{asset_name}")).count(), 2);
}

#[test]
fn build_deduplicates_same_image_across_slides_by_content_hash() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# First\n\n![Diagram](img/arch.png)\n\n---\n# Second\n\n![Diagram](img/arch.png)",
        ),
    )
    .unwrap();
    write_test_png(&dir.path().join("img/arch.png"), TEST_PNG);
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    for slide in ["slides/000-first.html", "slides/001-second.html"] {
        let html = fs::read_to_string(out.join(slide)).unwrap();
        assert!(html.contains(&format!("assets/{asset_name}")));
    }
}

#[test]
fn build_replaces_stale_image_assets_when_image_content_changes() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let image = dir.path().join("img/arch.png");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets("./title-image.html", "# Visual\n\n![Diagram](img/arch.png)"),
    )
    .unwrap();
    write_test_png(&image, TEST_PNG);
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();
    let old_asset = asset_files(&out)[0].file_name().unwrap().to_owned();

    let mut changed_png = TEST_PNG.to_vec();
    let last = changed_png.last_mut().unwrap();
    *last ^= 0x01;
    write_test_png(&image, &changed_png);
    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 1);
    let new_asset = assets[0].file_name().unwrap();
    assert_ne!(new_asset, old_asset.as_os_str());
    assert!(!out.join("assets").join(&old_asset).exists());
    let slide = fs::read_to_string(out.join("slides/000-visual.html")).unwrap();
    assert!(slide.contains(&format!("assets/{}", new_asset.to_string_lossy())));
}

#[test]
fn build_keeps_same_basename_images_distinct_when_content_differs() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# Gallery\n\n![First](img/a/arch.png)\n\n![Second](img/b/arch.png)",
        ),
    )
    .unwrap();
    let mut other_png = TEST_PNG.to_vec();
    let last = other_png.last_mut().unwrap();
    *last ^= 0x01;
    write_test_png(&dir.path().join("img/a/arch.png"), TEST_PNG);
    write_test_png(&dir.path().join("img/b/arch.png"), &other_png);
    write_image_layout(dir.path(), "1..*");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let assets = asset_files(&out);
    assert_eq!(assets.len(), 2);
    let asset_names = assets
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_ne!(asset_names[0], asset_names[1]);
    assert!(asset_names.iter().all(|name| name.ends_with("-arch.png")));
    let slide = fs::read_to_string(out.join("slides/000-gallery.html")).unwrap();
    for asset_name in asset_names {
        assert!(slide.contains(&format!("assets/{asset_name}")));
    }
}

#[test]
fn build_rejects_two_image_paragraphs_when_image_slot_allows_one() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        deck_with_assets(
            "./title-image.html",
            "# Gallery\n\n![First](a.png)\n\n![Second](b.png)",
        ),
    )
    .unwrap();
    write_image_layout(dir.path(), "1");
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide 1 ('gallery'), line 7"))
        .stderr(predicate::str::contains("slot 'hero' got 2 item(s)"))
        .stderr(predicate::str::contains("allows 1"))
        .stderr(predicate::str::contains(
            "help: use a layout with more hero capacity or remove one hero block",
        ));
}

#[test]
fn build_accepts_override_targeting_derived_second_slide_key() {
    let (_dir, out) = build_multi_slide_fixture_with_override(
        r#"[data-slide-key="convention-mapping"] .slot-body { color: red; }"#,
    );

    let css = fs::read_to_string(out.join("peitho.css")).unwrap();
    assert!(css.contains(r#"[data-slide-key="convention-mapping"] .slot-body"#));
}

#[test]
fn build_fails_on_duplicate_slide_keys_with_line_help_and_slide_context() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    fs::write(
        &deck,
        deck_with_assets("./title-body-code.html", "# Intro\n\n---\n# Intro"),
    )
    .unwrap();
    write_layout(dir.path());
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");
    let out = dir.path().join("dist");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("slide 2 ('intro'), line 8"))
        .stderr(predicate::str::contains("duplicate slide key 'intro'"))
        .stderr(predicate::str::contains(
            "help: add an explicit unique key comment before this slide",
        ));
}

#[test]
fn repository_example_builds_three_slide_distribution() {
    let dir = tempdir().unwrap();
    let deck = write_repository_example_deck_with_assets(dir.path());
    let out = dir.path().join("dist");

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 3 slide(s)"));

    assert!(out.join("slides/000-arch-1.html").exists());
    assert!(out.join("slides/001-convention-mapping.html").exists());
    assert!(out.join("slides/002-dist-1.html").exists());
    assert!(fs::read_to_string(out.join("manifest.json"))
        .unwrap()
        .contains(r#""slideCount": 3"#));
}

#[test]
fn repository_example_css_is_root_size_lint_clean() {
    let root = workspace_root();
    let mut examples = fs::read_dir(root.join("examples"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .filter(|path| path.join("deck.md").is_file())
        .collect::<Vec<_>>();
    examples.sort();
    assert!(!examples.is_empty(), "expected at least one example deck");

    let mut linted_examples = 0;
    for example_dir in examples {
        let example = example_dir.file_name().unwrap().to_string_lossy();
        let Some(layouts) = example_lint_layouts(&example_dir) else {
            continue;
        };
        linted_examples += 1;
        let css_files = read_example_css_files(&example_dir.join("css"));
        let layout_slots = layouts.slot_classes();
        let override_keys = peitho_core::OverrideKeys::without_deck(
            broad_slide_slots_for_css_keys(&css_files, &layout_slots),
        );

        peitho_core::build_theme_css(
            &css_files,
            &override_keys,
            &layout_slots,
            &layouts.root_classes(),
        )
        .unwrap_or_else(|err| panic!("{example} CSS should be lint-clean: {err}"));
    }
    assert!(
        linted_examples > 0,
        "expected at least one example with deck CSS to lint"
    );
}

#[test]
fn lightning_talk_example_declares_five_minute_planned_duration() {
    let out = tempdir().unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/lightning-talk/deck.md",
            "--out",
            out.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 5 slide(s)"));

    assert!(fs::read_to_string(out.path().join("manifest.json"))
        .unwrap()
        .contains(r#""plannedDurationMs": 300000"#));
}

#[test]
fn two_column_example_preserves_blocks_slot_paragraph_after_heading() {
    let out = tempdir().unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/two-column/deck.md",
            "--out",
            out.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 3 slide(s)"));

    let html = fs::read_to_string(
        out.path()
            .join("slides/001-compare-convention-vs-explicit.html"),
    )
    .unwrap();
    assert!(html.contains("<h2>Convention mapping</h2>"));
    assert!(html.contains(
        "Headings go to <code>title</code>, code goes to <code>code</code>, \
         everything else goes to <code>body</code>."
    ));
    assert!(html.contains("<h2>Explicit selection</h2>"));
    assert!(html.contains(
        "Use it when a layout has multiple <code>blocks</code> slots and \
         convention cannot resolve the ambiguity."
    ));
}

#[test]
fn lightning_talk_example_declares_agenda_sections() {
    let out = tempdir().unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/lightning-talk/deck.md",
            "--out",
            out.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 5 slide(s)"));

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.path().join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["plannedDurationMs"].as_u64(), Some(300_000));
    let sections = manifest["sections"].as_array().unwrap();
    let expected = [
        ("Setup", 0, 0, 60_000),
        ("Problem", 1, 1, 60_000),
        ("Approach", 2, 3, 120_000),
        ("Wrap-up", 4, 4, 60_000),
    ];
    assert_eq!(sections.len(), expected.len());
    for (section, (name, start, end, planned)) in sections.iter().zip(expected) {
        assert_eq!(section["name"].as_str(), Some(name));
        assert_eq!(section["startIndex"].as_u64(), Some(start));
        assert_eq!(section["endIndex"].as_u64(), Some(end));
        assert_eq!(section["plannedDurationMs"].as_u64(), Some(planned));
    }
}

#[test]
fn peitho_tour_example_exercises_dispatch_and_agenda_sections() {
    let out = tempdir().unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/peitho-tour/deck.md",
            "--out",
            out.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 26 slide(s)"));

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.path().join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["plannedDurationMs"].as_u64(), Some(1_500_000));
    let sections = manifest["sections"].as_array().unwrap();
    let expected = [
        ("Intro", 0, 3, 180_000),
        ("Install", 4, 4, 60_000),
        ("Write", 5, 13, 480_000),
        ("Design", 14, 17, 300_000),
        ("Run", 18, 24, 420_000),
        ("Close", 25, 25, 60_000),
    ];
    assert_eq!(sections.len(), expected.len());
    for (section, (name, start, end, planned)) in sections.iter().zip(expected) {
        assert_eq!(section["name"].as_str(), Some(name));
        assert_eq!(section["startIndex"].as_u64(), Some(start));
        assert_eq!(section["endIndex"].as_u64(), Some(end));
        assert_eq!(section["plannedDurationMs"].as_u64(), Some(planned));
    }

    // The GFM showcase is body-only, so type-driven dispatch must select the
    // `topic` layout while preserving the rendered table.
    let gfm_body = fs::read_to_string(out.path().join("slides/006-gfm-body.html")).unwrap();
    assert!(gfm_body.contains("guide-topic"));
    assert!(gfm_body.contains("<table>"));

    // The top-level source fence selects `code`; the TOML fence inside the
    // blockquote must still run through the highlighting pipeline.
    let container_code =
        fs::read_to_string(out.path().join("slides/007-container-code.html")).unwrap();
    assert!(container_code.contains("guide-code"));
    let quote_start = container_code.find("<blockquote>").unwrap();
    let quote_end = container_code[quote_start..].find("</blockquote>").unwrap() + quote_start;
    assert!(container_code[quote_start..quote_end].contains("hl-toml"));

    // The preview slide holds only text + a single image; type-driven dispatch
    // must land it on the `shot` layout (with the image slot) instead of
    // `topic`, without any explicit `layout` pin.
    let preview = fs::read_to_string(out.path().join("slides/018-preview.html")).unwrap();
    assert!(preview.contains("guide-shot"));
}

#[test]
fn peitho_tour_or_new_image_example_builds() {
    let out = tempdir().unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/image-showcase/deck.md",
            "--out",
            out.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide(s)"));

    let assets = asset_files(out.path());
    assert_eq!(assets.len(), 1);
    let asset_name = assets[0].file_name().unwrap().to_string_lossy();
    assert!(asset_name.ends_with("-arch.png"));
    let slide = fs::read_to_string(out.path().join("slides/000-image-showcase.html")).unwrap();
    assert!(slide.contains(&format!(r#"<img src="assets/{asset_name}""#)));

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.path().join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["images"].as_array().unwrap().len(), 1);
    let expected_src = format!("assets/{asset_name}");
    assert_eq!(
        manifest["images"][0]["src"].as_str(),
        Some(expected_src.as_str())
    );
}

#[test]
fn aspect_ratio_4_3_example_builds_with_960_canvas() {
    let out = tempdir().unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/aspect-ratio-4-3/deck.md",
            "--out",
            out.path().to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 2 slide(s)"));

    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.path().join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["aspectRatio"].as_str(), Some("4:3"));
    assert_eq!(manifest["canvasWidth"].as_u64(), Some(960));
    assert_eq!(manifest["canvasHeight"].as_u64(), Some(720));

    let index = fs::read_to_string(out.path().join("index.html")).unwrap();
    assert!(index.contains("--peitho-canvas-width: 960px;"));
    assert!(index.contains("--peitho-canvas-height: 720px;"));
    assert!(index.contains("width: 960px; height: 720px;"));
    assert!(index.contains("const CANVAS_WIDTH = 960"));
    assert!(index.contains("const CANVAS_HEIGHT = 720"));
}

#[test]
fn build_keeps_slide_html_only_in_fragment_files() {
    let (_dir, out) = build_multi_slide_fixture();
    let index = fs::read_to_string(out.join("index.html")).unwrap();
    let first = fs::read_to_string(out.join("slides/000-arch-1.html")).unwrap();

    assert!(!index.contains(r#"data-slide-key=""#));
    assert!(first.contains(r#"data-slide-key="arch-1""#));
}

#[test]
fn build_clears_stale_slide_fragments_before_writing_new_ones() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    write_layout(dir.path());
    write_base_css(dir.path());
    write_overrides_css(dir.path(), "");
    let out = dir.path().join("dist");

    write_multi_slide_fixture(&deck);
    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();
    assert_eq!(slide_fragment_count(&out), 3);

    fs::write(&deck, deck_with_assets("./title-body-code.html", "# Solo")).unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    assert_eq!(slide_fragment_count(&out), 1);
    assert!(out.join("slides/000-solo.html").exists());
}

#[test]
fn base_theme_reads_canvas_dimensions_from_css_variables_with_16_9_fallback() {
    let css = fs::read_to_string(workspace_root().join("themes/base.css")).unwrap();

    assert!(css.contains("width: var(--peitho-canvas-width, 1280px);"));
    assert!(css.contains("height: var(--peitho-canvas-height, 720px);"));
    assert!(css.contains("url(\"theme-fonts/Inter-Regular.woff2\")"));
    assert!(css.contains("url(\"theme-fonts/Inter-SemiBold.woff2\")"));
    assert!(css.contains("url(\"theme-fonts/Inter-Bold.woff2\")"));
    assert!(css.contains("url(\"theme-fonts/JetBrainsMono-Regular.woff2\")"));
    assert!(css.contains("font-family: \"Inter\", system-ui"));
    assert!(css.contains("font-family: \"JetBrains Mono\", ui-monospace"));
    assert!(css.contains("font-size: 56px;"));
    assert!(!css.contains("min-height: 100vh"));
    assert!(!css.contains("font-size: 1.4rem"));
}

#[test]
fn base_theme_gives_code_titles_code_typography() {
    let css = fs::read_to_string(workspace_root().join("themes/base.css")).unwrap();

    assert!(
        css.contains(
            r#".slot-body pre {
  margin-bottom: 24px;
}

.peitho-slide code {
  font-family: "JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace;
}

.code-title {
  font-family: "JetBrains Mono", ui-monospace, "SF Mono", Menlo, Consolas, monospace;
  font-size: 22px;
}"#
        ),
        "{css}"
    );
}

#[test]
fn base_theme_contains_footnote_rules() {
    let css = fs::read_to_string(workspace_root().join("themes/base.css")).unwrap();
    let rule_block = |selector: &str| {
        let start = css
            .find(selector)
            .unwrap_or_else(|| panic!("missing {selector} rule"));
        let rest = &css[start..];
        let open = rest.find('{').unwrap();
        let close = rest[open..].find('}').unwrap() + open;
        &rest[open + 1..close]
    };

    assert!(css.contains(".footnotes"));
    assert!(css.contains("margin-top: auto;"));
    assert!(
        rule_block(r#".peitho-slide[data-empty-slots~="footnotes"] .footnotes"#)
            .contains("display: none;")
    );
    assert!(css.contains(".peitho-footnotes"));
    let footnote_ref = rule_block(".peitho-footnote-ref");
    assert!(footnote_ref.contains("font-size: 0.62em;"));
    assert!(!footnote_ref.contains("color:"), "{footnote_ref}");
    assert!(!css.contains(".peitho-footnote-ref a"));
}

#[test]
fn build_emits_page_number_section_attributes_and_base_css_rules() {
    fn build_page_number_mode(
        dir: &TempDir,
        deck: &Path,
        out_name: &str,
        frontmatter: &str,
    ) -> (String, String) {
        let out = dir.path().join(out_name);
        fs::write(
            deck,
            format!("---\npage_numbers: {frontmatter}\n---\n# One\n\n---\n# Two"),
        )
        .unwrap();

        Command::cargo_bin("peitho")
            .unwrap()
            .args([
                "build",
                deck.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
            ])
            .assert()
            .success();

        let first_slide = fs::read_to_string(out.join("slides/000-one.html")).unwrap();
        let css = fs::read_to_string(out.join("peitho.css")).unwrap();
        (first_slide, css)
    }

    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let (current_first, current_css) =
        build_page_number_mode(&dir, &deck, "dist-current", "current");

    assert!(current_first.contains(r#"data-peitho-page-number="1""#));
    assert!(!current_first.contains("data-peitho-page-total"));
    assert!(current_css.contains(".peitho-slide[data-peitho-page-number]::after"));
    assert!(current_css.contains("content: attr(data-peitho-page-number);"));

    let (total_first, total_css) =
        build_page_number_mode(&dir, &deck, "dist-total", "current_of_total");

    assert!(total_first.contains(r#"data-peitho-page-number="1""#));
    assert!(total_first.contains(r#"data-peitho-page-total="2""#));
    assert!(total_css.contains(".peitho-slide[data-peitho-page-total]::after"));
    assert!(total_css
        .contains(r#"content: attr(data-peitho-page-number) " / " attr(data-peitho-page-total);"#));
}

#[test]
fn build_reads_layouts_from_frontmatter() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\nlayouts: ./custom-layouts\n---\n# Frontmatter Layout\n\nBody",
    )
    .unwrap();
    write_layout_dir(dir.path(), "custom-layouts", "frontmatter-layout");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let html = fs::read_to_string(out.join("slides/000-frontmatter-layout.html")).unwrap();
    assert!(html.contains(r#"class="frontmatter-layout peitho-slide""#));
}

#[test]
fn build_reads_layouts_from_absolute_path_in_frontmatter() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    let layouts = write_layout_dir(dir.path(), "absolute-layouts", "absolute-layout");
    fs::write(
        &deck,
        format!("---\nlayouts: {}\n---\n# Intro\n", layouts.display()),
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let html = fs::read_to_string(out.join("slides/000-intro.html")).unwrap();
    assert!(html.contains(r#"class="absolute-layout peitho-slide""#));
}

#[test]
fn build_reads_css_from_frontmatter() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\ncss: ./custom-css\n---\n# Frontmatter CSS\n\nBody",
    )
    .unwrap();
    let css_dir = dir.path().join("custom-css");
    fs::create_dir_all(&css_dir).unwrap();
    fs::write(
        css_dir.join("theme.css"),
        ".slot-title { color: rebeccapurple; }",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let css = fs::read_to_string(out.join("peitho.css")).unwrap();
    assert!(css.contains(".slot-title { color: rebeccapurple; }"));
    assert!(!css.contains("font-family: \"Inter\", system-ui"));
    for font in peitho_core::theme_fonts() {
        assert_eq!(
            fs::read(out.join("theme-fonts").join(font.file_name())).unwrap(),
            font.bytes()
        );
    }
}

#[test]
fn build_reads_syntaxes_from_frontmatter() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\nsyntaxes: ./custom-syntaxes\n---\n# Custom Syntax\n\n```crn\nresource \"site\" {}\n```",
    )
    .unwrap();
    let syntaxes_dir = dir.path().join("custom-syntaxes");
    fs::create_dir_all(&syntaxes_dir).unwrap();
    fs::write(
        syntaxes_dir.join("carina.sublime-syntax"),
        CARINA_SUBLIME_SYNTAX,
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let html = fs::read_to_string(out.join("slides/000-custom-syntax.html")).unwrap();
    assert!(html.contains("hl-keyword"));
}

#[test]
fn build_reads_syntaxes_file_from_frontmatter() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\nsyntaxes: ./carina.sublime-syntax\n---\n# Custom Syntax\n\n```crn\nresource \"site\" {}\n```",
    )
    .unwrap();
    fs::write(
        dir.path().join("carina.sublime-syntax"),
        CARINA_SUBLIME_SYNTAX,
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("built 1 slide"));

    let html = fs::read_to_string(out.join("slides/000-custom-syntax.html")).unwrap();
    assert!(html.contains("hl-keyword"));
}

#[test]
fn build_frontmatter_layouts_overrides_deck_adjacent() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\nlayouts: ./other-layouts\n---\n# Override Layout\n\nBody",
    )
    .unwrap();
    write_layout_dir(dir.path(), "layouts", "deck-adjacent-layout");
    write_layout_dir(dir.path(), "other-layouts", "frontmatter-layout");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    let html = fs::read_to_string(out.join("slides/000-override-layout.html")).unwrap();
    assert!(html.contains(r#"class="frontmatter-layout peitho-slide""#));
    assert!(!html.contains("deck-adjacent-layout"));
}

#[test]
fn build_frontmatter_non_existent_path_errors_with_line_and_help() {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("dist");
    fs::write(
        &deck,
        "---\nlayouts: ./nope-does-not-exist\n---\n# Missing Layouts",
    )
    .unwrap();

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("layouts path does not exist"))
        .stderr(predicate::str::contains("line 2"))
        .stderr(predicate::str::contains(
            "check the layouts: value in the frontmatter",
        ));
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned()
}

fn example_lint_layouts(example_dir: &Path) -> Option<peitho_core::Layouts> {
    let example = example_dir.file_name().unwrap().to_string_lossy();
    let has_layouts_dir = example_dir.join("layouts").is_dir();
    let has_css_dir = example_dir.join("css").is_dir();
    let (layouts_key, css_key) = example_frontmatter_asset_values(example_dir);

    if let Some(value) = layouts_key.as_deref() {
        assert_conventional_frontmatter_asset(&example, "layouts", value, "./layouts");
    }
    if let Some(value) = css_key.as_deref() {
        assert_conventional_frontmatter_asset(&example, "css", value, "./css");
    }

    if css_key.is_none() && !has_css_dir {
        return None;
    }
    assert!(
        has_css_dir,
        "{example} has css: frontmatter but no css/ directory; extend repository_example_css_is_root_size_lint_clean if this example intentionally diverges from the convention"
    );

    if layouts_key.is_some() {
        assert!(
            has_layouts_dir,
            "{example} has layouts: frontmatter but no layouts/ directory; extend repository_example_css_is_root_size_lint_clean if this example intentionally diverges from the convention"
        );
    }

    if has_layouts_dir {
        Some(read_example_layouts(&example_dir.join("layouts")))
    } else {
        Some(read_builtin_example_layout())
    }
}

fn read_builtin_example_layout() -> peitho_core::Layouts {
    let html = fs::read_to_string(workspace_root().join("layouts/title-body-code.html")).unwrap();
    peitho_core::Layouts::single(peitho_core::parse_layout("title-body-code", &html).unwrap())
}

fn example_frontmatter_asset_values(example_dir: &Path) -> (Option<String>, Option<String>) {
    let deck = fs::read_to_string(example_dir.join("deck.md")).unwrap();
    let mut lines = deck.lines();
    if lines.next() != Some("---") {
        return (None, None);
    }

    let mut layouts = None;
    let mut css = None;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(value) = frontmatter_asset_value(line, "layouts") {
            layouts = Some(value);
        } else if let Some(value) = frontmatter_asset_value(line, "css") {
            css = Some(value);
        }
    }

    (layouts, css)
}

fn frontmatter_asset_value(line: &str, key: &str) -> Option<String> {
    let (name, value) = line.trim_start().split_once(':')?;
    (name == key).then(|| value.split('#').next().unwrap_or(value).trim().to_owned())
}

fn assert_conventional_frontmatter_asset(example: &str, key: &str, value: &str, expected: &str) {
    assert_eq!(
        value, expected,
        "{example} frontmatter {key}: must point at {expected}; extend repository_example_css_is_root_size_lint_clean if this example intentionally diverges from the convention"
    );
}

fn read_example_layouts(layouts_dir: &Path) -> peitho_core::Layouts {
    let mut files = fs::read_dir(layouts_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("html"))
        .collect::<Vec<_>>();
    files.sort();
    let layouts = files
        .into_iter()
        .map(|path| {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let html = fs::read_to_string(path).unwrap();
            peitho_core::parse_layout(name, &html).unwrap()
        })
        .collect();
    peitho_core::Layouts::new(layouts).unwrap()
}

fn read_example_css_files(css_dir: &Path) -> Vec<peitho_core::CssFile> {
    let mut files = fs::read_dir(css_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("css"))
        .collect::<Vec<_>>();
    files.sort();
    files
        .into_iter()
        .map(|path| peitho_core::CssFile {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            content: fs::read_to_string(path).unwrap(),
        })
        .collect()
}

fn broad_slide_slots_for_css_keys(
    css_files: &[peitho_core::CssFile],
    layout_slots: &BTreeSet<String>,
) -> BTreeMap<String, BTreeSet<String>> {
    css_files
        .iter()
        .flat_map(|file| extract_data_slide_keys(&file.content))
        .map(|key| (key, layout_slots.clone()))
        .collect()
}

fn extract_data_slide_keys(css: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut offset = 0;
    const ATTR: &str = "[data-slide-key";

    while let Some(relative_start) = css[offset..].find(ATTR) {
        let attr_start = offset + relative_start;
        let Some(close_relative) = css[attr_start..].find(']') else {
            break;
        };
        let close_index = attr_start + close_relative;
        let body = &css[attr_start + ATTR.len()..close_index];
        if let Some((_, value)) = body.split_once('=') {
            let value = value
                .trim()
                .trim_matches(|ch| matches!(ch, '"' | '\''))
                .to_owned();
            if !value.is_empty() {
                keys.push(value);
            }
        }
        offset = close_index + 1;
    }

    keys
}

/// A layout that references a video and its poster directly, the shape from
/// Issue #529 — no Markdown image syntax anywhere.
fn write_video_background_layout(dir: &Path) -> PathBuf {
    let path = dir.join("cover.html");
    fs::write(
        &path,
        r#"<section><video src="media/hero.mp4" poster="media/still.png" autoplay muted loop></video><h1><slot name="title" accepts="inline" arity="1"></slot></h1></section>"#,
    )
    .unwrap();
    path
}

fn deck_with_assets(layouts: &str, body: &str) -> String {
    format!("---\nlayouts: {layouts}\ncss: ./css\n---\n{body}")
}

fn write_repository_example_deck_with_assets(dir: &Path) -> PathBuf {
    let root = workspace_root();
    let deck = dir.join("deck.md");
    let body = fs::read_to_string(root.join("examples/minimal/deck.md")).unwrap();
    fs::write(
        &deck,
        format!(
            "---\nlayouts: {}\ncss: {}\n---\n{body}",
            root.join("layouts/title-body-code.html").display(),
            root.join("themes/base.css").display()
        ),
    )
    .unwrap();
    deck
}

fn write_multi_slide_fixture(path: &Path) {
    fs::write(
        path,
        deck_with_assets(
            "./title-body-code.html",
            r#"<!-- {"key":"arch-1"} -->
# Peitho Architecture

Body

```rust
fn main() {}
```

---

# Convention Mapping

- title
- body

---
<!-- {"key":"dist-1"} -->
# Distribution

Fragments and manifest.
"#,
        ),
    )
    .unwrap();
}

fn write_layout(dir: &Path) -> PathBuf {
    let path = dir.join("title-body-code.html");
    fs::write(
        &path,
        r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..1"></slot></section>"#,
    )
    .unwrap();
    path
}

fn write_image_layout(dir: &Path, image_arity: &str) -> PathBuf {
    let path = dir.join("title-image.html");
    fs::write(
        &path,
        format!(
            r#"<section><h1><slot name="title" accepts="inline" arity="1"></slot></h1><figure><slot name="hero" accepts="image" arity="{image_arity}"></slot></figure></section>"#
        ),
    )
    .unwrap();
    path
}

fn write_layout_dir(root: &Path, name: &str, class: &str) -> PathBuf {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("statement.html"),
        format!(
            r#"<section class="{class}"><h1><slot name="title" accepts="inline" arity="1"></slot></h1><slot name="body" accepts="blocks" arity="0..*"></slot><slot name="code" accepts="code" arity="0..1"></slot><footer class="footnotes"><slot name="footnotes" accepts="blocks" arity="0..1"></slot></footer></section>"#
        ),
    )
    .unwrap();
    dir
}

fn write_test_png(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn asset_files(out: &Path) -> Vec<PathBuf> {
    let mut files = fs::read_dir(out.join("assets"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    files.sort();
    files
}

const TEST_PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H', b'D', b'R',
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae,
    0x42, 0x60, 0x82,
];

const CARINA_SUBLIME_SYNTAX: &str = r#"%YAML 1.2
---
name: Carina
file_extensions: [crn]
scope: source.carina
contexts:
  main:
    - match: '\b(resource|provider|module)\b'
      scope: keyword.control.carina
"#;

fn write_base_css(dir: &Path) -> PathBuf {
    let css_dir = dir.join("css");
    fs::create_dir_all(&css_dir).unwrap();
    fs::write(
        css_dir.join("base.css"),
        ".slot-title { font-weight: 700; }",
    )
    .unwrap();
    css_dir
}

fn write_overrides_css(dir: &Path, css: &str) -> PathBuf {
    let css_dir = dir.join("css");
    fs::create_dir_all(&css_dir).unwrap();
    fs::write(css_dir.join("overrides.css"), css).unwrap();
    css_dir
}

fn slide_fragment_count(out: &Path) -> usize {
    fs::read_dir(out.join("slides")).unwrap().count()
}

fn build_multi_slide_fixture() -> (TempDir, PathBuf) {
    build_multi_slide_fixture_with_override(
        r#"[data-slide-key="arch-1"] .slot-code { outline: 3px solid #f40; }"#,
    )
}

fn build_multi_slide_fixture_with_override(override_css: &str) -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let deck = dir.path().join("deck.md");
    write_multi_slide_fixture(&deck);
    write_layout(dir.path());
    write_base_css(dir.path());
    write_overrides_css(dir.path(), override_css);
    let out = dir.path().join("dist");

    Command::cargo_bin("peitho")
        .unwrap()
        .args([
            "build",
            deck.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .assert()
        .success();

    (dir, out)
}
