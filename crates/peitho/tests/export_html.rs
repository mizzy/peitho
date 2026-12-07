use std::{fs, io::Cursor, thread, time::Duration};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

mod util;
use util::test_chrome_path;

const OUTPUT_COMMANDS: [&[&str]; 2] = [&["export", "html"], &["build"]];
const OVERLAP_HELP: &str =
    "choose an output directory outside the deck's sources, e.g. the default";

use util::snapshot;

#[test]
fn overlapping_output_is_refused_before_any_mutation() {
    use assert_cmd::assert::OutputAssertExt;
    for action in OUTPUT_COMMANDS {
        for output in [".", "./missing/../."] {
            let dir = tempdir().unwrap();
            fs::write(
                dir.path().join("deck.md"),
                "---\ncss: ./peitho.css\n---\n# Source\n",
            )
            .unwrap();
            fs::write(
                dir.path().join("peitho.css"),
                ".peitho-slide { color: red; }",
            )
            .unwrap();
            fs::write(dir.path().join("index.html"), b"another page").unwrap();
            fs::write(dir.path().join("og.png"), b"another preview").unwrap();
            fs::create_dir_all(dir.path().join("assets/sibling")).unwrap();
            fs::write(
                dir.path().join("assets/sibling/unrelated.bin"),
                b"another deck's assets",
            )
            .unwrap();
            let before = snapshot(dir.path());
            let result = Command::cargo_bin("peitho")
                .unwrap()
                .current_dir(dir.path())
                .args(action)
                .args(["deck.md", "--out", output])
                .output()
                .unwrap();
            assert!(
                snapshot(dir.path()) == before,
                "refused output must not mutate sources or sibling files"
            );
            result
                .assert()
                .failure()
                .stderr(predicate::str::contains("output directory"))
                .stderr(predicate::str::contains("build input"))
                .stderr(predicate::str::contains(OVERLAP_HELP));
        }
    }
}

fn assert_shallow_css_output(action: &[&str], entry: &str) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("deck.md"), "---\ncss: .\n---\n# Source\n").unwrap();
    let css = b".peitho-slide { color: black; }";
    fs::write(dir.path().join("theme.css"), css).unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(action)
        .assert()
        .success();
    assert!(dir.path().join(entry).is_file());
    assert_eq!(fs::read(dir.path().join("theme.css")).unwrap(), css);
}

#[test]
fn shallow_css_root_allows_default_build_output() {
    assert_shallow_css_output(&["build", "deck.md"], "dist/index.html");
}

#[test]
fn shallow_css_root_allows_default_html_output() {
    assert_shallow_css_output(&["export", "html", "deck.md"], "html/index.html");
}

#[test]
fn shallow_css_root_allows_present_cache() {
    assert_shallow_css_output(
        &["present", "deck.md", "--no-serve"],
        ".peitho/present-cache/present.html",
    );
}

#[cfg(unix)]
#[test]
fn lexical_symlink_input_inside_output_is_refused_without_mutation() {
    use assert_cmd::assert::OutputAssertExt;
    use std::os::unix::fs::symlink;
    for action in OUTPUT_COMMANDS {
        let dir = tempdir().unwrap();
        for name in ["layouts", "css", "out"] {
            fs::create_dir(dir.path().join(name)).unwrap();
        }
        fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
        fs::write(
            dir.path().join("css/style.css"),
            ".peitho-slide { color: black; }",
        )
        .unwrap();
        fs::write(dir.path().join("layouts/main.html"), r#"<section><slot name="title" accepts="inline" arity="1"></slot><img src="original.gif"><img src="out/linked.gif"></section>"#).unwrap();
        fs::write(dir.path().join("original.gif"), b"GIF89a original bytes").unwrap();
        symlink("../original.gif", dir.path().join("out/linked.gif")).unwrap();
        let before = snapshot(dir.path());
        let result = Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .args(action)
            .args(["deck.md", "--out", "out"])
            .output()
            .unwrap();
        assert!(
            snapshot(dir.path()) == before,
            "refused output must not change any file"
        );
        result
            .assert()
            .failure()
            .stderr(predicate::str::contains("linked.gif"))
            .stderr(predicate::str::contains(OVERLAP_HELP));
    }
}

#[cfg(unix)]
#[test]
fn nonexisting_output_under_symlinked_parent_works() {
    use std::os::unix::fs::symlink;
    for action in OUTPUT_COMMANDS {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
        fs::create_dir(dir.path().join("destination")).unwrap();
        symlink("destination", dir.path().join("linked-parent")).unwrap();
        Command::cargo_bin("peitho")
            .unwrap()
            .current_dir(dir.path())
            .args(action)
            .args(["deck.md", "--out", "linked-parent/fresh/deeper"])
            .assert()
            .success();
        assert!(dir
            .path()
            .join("destination/fresh/deeper/index.html")
            .is_file());
        assert_eq!(
            fs::read_to_string(dir.path().join("deck.md")).unwrap(),
            "# Source\n"
        );
    }
}

#[test]
fn present_cache_overlap_is_refused_before_cache_cleanup() {
    use assert_cmd::assert::OutputAssertExt;
    let dir = tempdir().unwrap();
    let cache = dir.path().join(".peitho/present-cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("deck.md"), "# Source\n").unwrap();
    fs::write(cache.join("sentinel.bin"), b"keep cache input").unwrap();
    let before = snapshot(dir.path());
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(["present", ".peitho/present-cache/deck.md", "--no-serve"])
        .output()
        .unwrap();
    assert!(
        snapshot(dir.path()) == before,
        "refused output must not change any file"
    );
    result
        .assert()
        .failure()
        .stderr(predicate::str::contains(OVERLAP_HELP));
}

#[test]
fn present_cache_overlap_with_shell_override_is_refused_before_cleanup() {
    use assert_cmd::assert::OutputAssertExt;
    let dir = tempdir().unwrap();
    let cache = dir.path().join(".peitho/present-cache");
    fs::create_dir_all(&cache).unwrap();
    fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
    fs::write(cache.join("custom.js"), b"export const marker = 'source';").unwrap();
    let before = snapshot(dir.path());
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args([
            "present",
            "deck.md",
            "--no-serve",
            "--shell",
            ".peitho/present-cache/custom.js",
        ])
        .output()
        .unwrap();
    assert!(
        snapshot(dir.path()) == before,
        "shell inputs must survive cache refusal"
    );
    result
        .assert()
        .failure()
        .stderr(predicate::str::contains("custom.js"))
        .stderr(predicate::str::contains(OVERLAP_HELP));
}

#[cfg(unix)]
#[test]
fn export_html_chrome_startup_failure_keeps_workspace_without_a_stderr_log() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
    let chrome = dir.path().join("non-executable-chrome");
    fs::write(&chrome, "#!/bin/sh\nexit 23\n").unwrap();
    fs::set_permissions(&chrome, fs::Permissions::from_mode(0o644)).unwrap();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &chrome)
        .env("NO_COLOR", "1")
        .args([
            "export",
            "html",
            "deck.md",
            "--og-slide",
            "1",
            "--base-url",
            "https://example.com/talk/",
        ])
        .assert();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr).into_owned();
    let workspace = util::retained_workspace(&stderr);
    let log_exists = workspace.join("chrome-stderr.log").exists();
    let profile_exists = workspace.join("chrome-profile").is_dir();
    util::remove_retained_workspace(&stderr);
    result
        .failure()
        .stderr(predicate::str::contains(format!(
            "failed to run Chrome at {} for ordered OG PNG capture",
            chrome.display()
        )))
        .stderr(
            predicate::str::contains(
                "install Google Chrome or set PEITHO_CHROME_PATH=<absolute-path>",
            )
            .count(1),
        )
        .stderr(predicate::str::contains("workspace kept at"))
        .stderr(predicate::str::contains("Chrome OG PNG export failed").not())
        .stderr(predicate::str::contains("chrome-stderr.log").not());
    assert!(!log_exists);
    assert!(profile_exists);
    assert!(!dir.path().join("html/og-capture.html").exists());
}

#[cfg(unix)]
#[test]
fn export_html_chrome_failure_keeps_only_profile_and_empty_stderr_log() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("css/theme.css"),
        "@import url(missing.css);\n",
    )
    .unwrap();
    let fake = dir.path().join("fake-chrome");
    fs::write(
        &fake,
        r#"#!/bin/sh
if [ -f "$PEITHO_TEST_CAPTURE" ]; then
  printf present > "$PEITHO_TEST_CAPTURE_SEEN"
fi
exit 23
"#,
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &fake)
        .env(
            "PEITHO_TEST_CAPTURE",
            dir.path().join("html/og-capture.html"),
        )
        .env("PEITHO_TEST_CAPTURE_SEEN", dir.path().join("capture-seen"))
        .env("NO_COLOR", "1")
        .args([
            "export",
            "html",
            "deck.md",
            "--og-slide",
            "1",
            "--base-url",
            "https://example.com/talk/",
        ])
        .assert();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr).into_owned();
    let workspace = util::retained_workspace(&stderr);
    let log = fs::read(workspace.join("chrome-stderr.log"));
    let mut entries = fs::read_dir(&workspace)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    entries.sort();
    util::remove_retained_workspace(&stderr);
    result
        .failure()
        .stderr(predicate::str::contains("imports \"missing.css\"").count(1))
        .stderr(predicate::str::contains("Chrome OG PNG export failed"))
        .stderr(predicate::str::contains("og-capture.html").not())
        .stderr(predicate::str::contains("chrome-stderr.log"))
        .stderr(predicate::str::contains("workspace kept at"))
        .stderr(predicate::str::contains("stderr:").not());
    assert_eq!(log.unwrap(), b"");
    assert_eq!(entries, ["chrome-profile", "chrome-stderr.log"]);
    assert_eq!(
        fs::read(dir.path().join("capture-seen")).unwrap(),
        b"present"
    );
    assert!(workspace.starts_with(std::env::temp_dir()));
    assert!(!dir.path().join("html/og-capture.html").exists());
    assert!(!dir.path().join("html/og.png").exists());
}

#[cfg(unix)]
#[test]
fn export_html_reports_capture_cleanup_failure_as_warning() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("deck.md"), "# Source\n").unwrap();
    let fake = dir.path().join("fake-chrome");
    fs::write(
        &fake,
        r#"#!/bin/sh
rm -- "$PEITHO_TEST_CAPTURE"
mkdir -- "$PEITHO_TEST_CAPTURE"
exit 23
"#,
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    let capture = dir.path().join("html/og-capture.html");
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .env("PEITHO_CHROME_PATH", &fake)
        .env("PEITHO_TEST_CAPTURE", &capture)
        .env("NO_COLOR", "1")
        .args([
            "export",
            "html",
            "deck.md",
            "--og-slide",
            "1",
            "--base-url",
            "https://example.com/talk/",
        ])
        .assert();
    util::remove_retained_workspace(&String::from_utf8_lossy(&result.get_output().stderr));
    result
        .failure()
        .stderr(predicate::str::contains(
            "warning: failed to remove temporary OG capture",
        ))
        .stderr(predicate::str::contains("Chrome OG PNG export failed"));
    assert!(capture.is_dir());
    assert!(!dir.path().join("html/og.png").exists());
}

#[test]
fn export_html_separate_directory_preserves_animated_gif_bytes() {
    use base64::Engine as _;
    let dir = tempdir().unwrap();
    let deck = "# Animated\n\n![Animation](animation.gif)\n";
    let mut gif = base64::engine::general_purpose::STANDARD
        .decode("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7")
        .unwrap();
    let frame = gif[19..gif.len() - 1].to_vec();
    gif.pop();
    gif.extend_from_slice(&frame);
    gif.push(b';');
    fs::write(dir.path().join("deck.md"), deck).unwrap();
    fs::write(dir.path().join("animation.gif"), &gif).unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(dir.path().join("layouts/main.html"), r#"<section><slot name="title" accepts="inline" arity="1"></slot><slot name="image" accepts="image" arity="1"></slot></section>"#).unwrap();
    fs::write(
        dir.path().join("css/style.css"),
        ".peitho-slide { color: black; }",
    )
    .unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(["export", "html", "deck.md", "--out", "handout"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("deck.md")).unwrap(),
        deck
    );
    assert_eq!(fs::read(dir.path().join("animation.gif")).unwrap(), gif);
    let assets = fs::read_dir(dir.path().join("handout/assets"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(assets.len(), 1);
    assert_eq!(fs::read(&assets[0]).unwrap(), gif);
}

#[test]
#[ignore = "requires Chrome"]
fn export_html_og_waits_for_delayed_assets_and_layout_mount_at_exact_resolution() {
    let Some(chrome) = test_chrome_path() else {
        return;
    };
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr();
    let assets = thread::spawn(move || {
        for _ in 0..2 {
            let request = server
                .recv_timeout(Duration::from_secs(15))
                .unwrap()
                .expect("delayed asset request");
            thread::sleep(Duration::from_millis(300));
            let (data, content_type) = match request.url() {
                "/font.woff2" => (include_bytes!("../../peitho-core/assets/fonts/Inter-Regular.woff2").to_vec(), "font/woff2"),
                "/image.svg" => (br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><path fill="#00ff00" d="M0 0H100V100H0Z"/></svg>"##.to_vec(), "image/svg+xml"),
                path => panic!("unexpected asset: {path}"),
            };
            request
                .respond(
                    tiny_http::Response::from_data(data)
                        .with_header(
                            tiny_http::Header::from_bytes("Content-Type", content_type).unwrap(),
                        )
                        .with_header(
                            tiny_http::Header::from_bytes("Access-Control-Allow-Origin", "*")
                                .unwrap(),
                        ),
                )
                .unwrap();
        }
    });
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(dir.path().join("css/style.css"), format!(r#"
@font-face {{ font-family: Delayed; src: url(http://{address}/font.woff2); font-display: block; }}
.peitho-slide {{ position: relative; width: var(--peitho-canvas-width); height: var(--peitho-canvas-height); background: #ff0000; }}
h1 {{ font: 100px Delayed; position: absolute; top: 400px; }}
img {{ position: absolute; left: 200px; top: 0; width: 100px; height: 100px; }}
.font-marker {{ position: absolute; left: 0; top: 0; width: 100px; height: 100px; background: #ff0000; }}
"#)).unwrap();
    fs::write(dir.path().join("layouts/main.html"), format!(r##"<section>
<h1><slot name="title" accepts="inline" arity="1"></slot></h1>
<img src="http://{address}/image.svg"><div class="font-marker"></div>
<script>
const repeatedDeclaration = 1;
window.addEventListener("peitho:shadow-mounted", (event) => {{
  const root = event.detail.root;
  if (event.detail.index !== 1) throw new Error("capture lost the original slide index");
  root.style.background = "#0000ff";
  root.getBoundingClientRect();
  const loaded = document.fonts.ready;
  // Model font readiness that settles after the document's load event.
  Object.defineProperty(document.fonts, "ready", {{ value: loaded.then(() => new Promise((resolve) => {{
    setTimeout(() => {{
      if (!document.fonts.check("100px Delayed")) throw new Error("delayed font missing");
      root.querySelector(".font-marker").style.background = "#ff00ff";
      resolve();
    }}, 600);
  }})) }});
}});
</script></section>"##)).unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("html");
    fs::write(
        &deck,
        "---\naspect_ratio: 16:9\nresolution: 1280x720\n---\n# First\n\n---\n\n# Selected\n",
    )
    .unwrap();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "html"])
        .arg(&deck)
        .arg("-o")
        .arg(&out)
        .args([
            "--og-slide",
            "2",
            "--base-url",
            "HTTPS://Example.COM/talk?x=1#part",
        ])
        .assert();
    util::remove_retained_workspace_if_failed(result.get_output());
    result.success();
    assets.join().unwrap();
    let bytes = fs::read(out.join("og.png")).unwrap();
    let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (1280, 720));
    let channels = frame.color_type.samples();
    // Capture is 1:1 with the logical canvas: sample inside the font marker,
    // inside the image at x=200..300, and away from the heading on the blue background.
    for (x, y, expected) in [
        (50, 50, [255, 0, 255]),
        (250, 50, [0, 255, 0]),
        (1000, 600, [0, 0, 255]),
    ] {
        let offset = (y * frame.width as usize + x) * channels;
        assert_eq!(&pixels[offset..offset + 3], &expected, "pixel ({x}, {y})");
    }
    assert!(!out.join("og-capture.html").exists());
}

#[test]
#[ignore = "requires Chrome"]
fn export_html_og_initialization_failure_never_writes_a_fresh_png() {
    let Some(chrome) = test_chrome_path() else {
        return;
    };
    let dir = tempdir().unwrap();
    fs::create_dir(dir.path().join("layouts")).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::write(
        dir.path().join("css/style.css"),
        ".peitho-slide { width: 1600px; height: 900px; }",
    )
    .unwrap();
    fs::write(
        dir.path().join("layouts/main.html"),
        r#"<section>
<slot name="title" accepts="inline" arity="1"></slot>
<script>throw new Error("OG layout initialization exploded");</script></section>"#,
    )
    .unwrap();
    let deck = dir.path().join("deck.md");
    let out = dir.path().join("html");
    fs::write(&deck, "# Broken\n").unwrap();
    fs::create_dir(&out).unwrap();
    fs::write(out.join("og.png"), b"previous PNG").unwrap();
    let result = Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "html"])
        .arg(&deck)
        .arg("-o")
        .arg(&out)
        .args(["--og-slide", "1", "--base-url", "https://example.com/"])
        .assert();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
    let workspace = util::retained_workspace(&stderr);
    let log_exists = workspace.join("chrome-stderr.log").is_file();
    util::remove_retained_workspace(&stderr);
    assert!(log_exists);
    result.failure().stderr(predicate::str::contains(
        "OG layout initialization exploded",
    ));
    assert_eq!(fs::read(out.join("og.png")).unwrap(), b"previous PNG");
    assert!(!out.join("og-capture.html").exists());
}
