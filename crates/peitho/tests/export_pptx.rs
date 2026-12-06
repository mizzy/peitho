use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    net::TcpListener,
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

mod util;

#[allow(clippy::result_large_err)]
#[path = "../../peitho-core/tests/support/pptx_measure.rs"]
mod measurement_fixtures;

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
            if !name.ends_with(".xml") && !name.ends_with(".rels") {
                return None;
            }
            let mut text = String::new();
            part.read_to_string(&mut text).unwrap();
            Some((name, text))
        })
        .collect()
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
    assert_mutating_layout_rejected("interval", "setInterval(tick, 50);", None);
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
    peitho::cdp::PPTX_MEASUREMENT_PAGE_TIMEOUT * page_budgets
        + peitho::cdp::PPTX_QUIET_PERIOD
        + peitho::cdp::CHROME_STDERR_EOF_TIMEOUT
        + Duration::from_secs(30)
}

fn assert_mutating_layout_rejected(driver: &str, schedule: &str, network_origin: Option<&str>) {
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
    let exported_text = if output.exists() {
        let parts = package_xml(&fs::read(&output).unwrap());
        slides(&parts)
            .flat_map(|xml| {
                let doc = roxmltree::Document::parse(xml).unwrap();
                doc.descendants()
                    .filter(|node| {
                        node.has_tag_name((
                            "http://schemas.openxmlformats.org/drawingml/2006/main",
                            "t",
                        ))
                    })
                    .filter_map(|node| node.text().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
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
        "PptxPageUnsettledError:",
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
    assert!(!output.exists(), "{report}");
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
    Hold,
}

/// One server thread; dropping it releases even the deliberately held socket.
/// Only ignored Chrome tests call this helper.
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
                let request = String::from_utf8(request).unwrap();
                if !request.starts_with("OPTIONS ") {
                    requests_tx.send(request).unwrap();
                    match reply {
                        HttpReply::Delayed(delay) => {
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
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Private-Network: true\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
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
                .join("crates/peitho/tests/fixtures/pptx-fragment-fallback/deck.md"),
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
    let transform = picture
        .descendants()
        .find(|n| n.has_tag_name("xfrm"))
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
    let blip = picture
        .descendants()
        .find(|n| n.has_tag_name("blip"))
        .unwrap();
    let embed = blip
        .attribute((
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "embed",
        ))
        .unwrap();
    let relationships =
        roxmltree::Document::parse(&parts[&format!("ppt/slides/_rels/slide{slide}.xml.rels")])
            .unwrap();
    let target = relationships
        .descendants()
        .find(|n| n.attribute("Id") == Some(embed))
        .unwrap()
        .attribute("Target")
        .unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut png = Vec::new();
    zip.by_name(&format!("ppt/{}", target.strip_prefix("../").unwrap()))
        .unwrap()
        .read_to_end(&mut png)
        .unwrap();
    decode_pixels(&png, left, top, width, height)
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
    region: peitho_core::pptx::measure::Rect,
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
        peitho_core::render_pptx_measure_document(deck).unwrap(),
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
    cdp::wait_for_pptx_ready(&mut client, deadline).unwrap();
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
            .page_capture_screenshot(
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
    fn text_shape<'a>(doc: &'a roxmltree::Document<'a>, name: &str) -> roxmltree::Node<'a, 'a> {
        doc.descendants()
            .find(|node| {
                node.has_tag_name("sp")
                    && node
                        .descendants()
                        .any(|n| n.has_tag_name("cNvPr") && n.attribute("name") == Some(name))
            })
            .unwrap()
    }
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
}

fn pixel_diagnostics(
    test_name: &str,
    raster: &RasterPixels,
    plain: Option<&RasterPixels>,
    region: peitho_core::pptx::measure::Rect,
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
    region: peitho_core::pptx::measure::Rect,
) -> String {
    assert_same_ink_with_context(test_name, raster, plain, region, "")
}

fn assert_same_ink_with_context(
    test_name: &str,
    raster: &RasterPixels,
    plain: &RasterPixels,
    region: peitho_core::pptx::measure::Rect,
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
            "PPTX page sized step 0 slot body: Slot has no frame ancestor inside its slide",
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
        .assert()
        .failure();
    let stderr = String::from_utf8_lossy(&result.get_output().stderr);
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
        peitho_core::pptx::measure::Rect {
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
        util::workspace_root().join("crates/peitho/tests/fixtures/pptx-fragment-fallback");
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
    let region = peitho_core::pptx::measure::Rect {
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
            peitho_core::pptx::measure::Rect {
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
    region: peitho_core::pptx::measure::Rect,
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
    let region = peitho_core::pptx::measure::Rect {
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
        peitho_core::pptx::measure::Rect {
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
