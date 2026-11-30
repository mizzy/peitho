use std::{fs, io::Cursor, thread, time::Duration};

use assert_cmd::Command;
use predicates::prelude::*;
use tempfile::tempdir;

mod util;
use util::test_chrome_path;

#[test]
fn export_html_explicit_current_directory_preserves_source_and_gif_bytes() {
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
        ".peitho-slide { width: 1600px; height: 900px; }",
    )
    .unwrap();
    Command::cargo_bin("peitho")
        .unwrap()
        .current_dir(dir.path())
        .args(["export", "html", "deck.md", "-o", "."])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(dir.path().join("deck.md")).unwrap(),
        deck
    );
    assert_eq!(fs::read(dir.path().join("animation.gif")).unwrap(), gif);
    let assets = fs::read_dir(dir.path().join("assets"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(assets.len(), 1);
    assert_eq!(fs::read(&assets[0]).unwrap(), gif);
    assert!(dir.path().join("index.html").is_file());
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
    Command::cargo_bin("peitho")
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
        .assert()
        .success();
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
    Command::cargo_bin("peitho")
        .unwrap()
        .env("PEITHO_CHROME_PATH", chrome)
        .args(["export", "html"])
        .arg(&deck)
        .arg("-o")
        .arg(&out)
        .args(["--og-slide", "1", "--base-url", "https://example.com/"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "OG layout initialization exploded",
        ));
    assert_eq!(fs::read(out.join("og.png")).unwrap(), b"previous PNG");
    assert!(!out.join("og-capture.html").exists());
}
