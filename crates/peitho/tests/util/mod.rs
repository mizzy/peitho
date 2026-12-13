// Shared helpers are compiled independently by each integration test.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[cfg(unix)]
#[allow(dead_code)]
pub fn fake_chrome(root: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join("fake-chrome");
    fs::write(
        &path,
        "#!/bin/sh\nprintf called > chrome-started\nprintf 'fake Chrome failure\\n' >&2\nexit 23\n",
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[allow(dead_code)]
pub fn remove_retained_workspace(stderr: &str) {
    fs::remove_dir_all(retained_workspace(stderr)).unwrap();
}

#[allow(dead_code)]
pub fn retained_workspace(stderr: &str) -> PathBuf {
    let path = stderr
        .lines()
        .find_map(|line| line.split_once("workspace kept at ").map(|(_, path)| path))
        .expect("failed Chrome operations must retain their workspace");
    let path = Path::new(path);
    assert!(
        path.is_dir(),
        "workspace was not retained: {}",
        path.display()
    );
    path.to_owned()
}

/// Clean up an unexpected failure when an export was expected to succeed.
#[allow(dead_code)]
pub fn remove_retained_workspace_if_failed(output: &std::process::Output) {
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Failures before Chrome starts do not retain a workspace.
        if stderr
            .lines()
            .any(|line| line.contains("workspace kept at "))
        {
            remove_retained_workspace(&stderr);
        }
    }
}

// Each integration-test crate compiles this shared module independently.
#[allow(dead_code)]
pub fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_owned()
}

/// Copy authored deck inputs, leaving generated distributions and caches behind.
#[allow(dead_code)]
pub fn copy_deck_dir(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        if matches!(entry.file_name().to_str(), Some("dist" | ".peitho")) {
            continue;
        }
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_deck_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[allow(dead_code)]
pub fn first_paragraph_above_box_decks() -> [tempfile::TempDir; 3] {
    [
        (
            "> First paragraph.\n>\n> Second paragraph.\n",
            "blockquote { padding-top: 1px; } blockquote p:first-child { margin-top: -10px; }\n",
        ),
        (
            "> First paragraph.\n>\n> Second paragraph.\n",
            "blockquote p:first-child { position: relative; top: -10px; }\n",
        ),
        (
            "- First paragraph.\n\n  Second paragraph.\n",
            "li { padding-top: 1px; } li > p:first-child { margin-top: -10px; }\n",
        ),
    ]
    .map(|(body, extra_css)| {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("deck.md"),
            format!("# First paragraph above box\n\n{body}\nEditable body.\n"),
        )
        .unwrap();
        let css = dir.path().join("css");
        fs::create_dir(&css).unwrap();
        fs::copy(
            workspace_root().join("themes/base.css"),
            css.join("base.css"),
        )
        .unwrap();
        fs::write(css.join("first-paragraph.css"), extra_css).unwrap();
        dir
    })
}

#[allow(dead_code)]
pub fn non_stacked_paragraph_deck() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "# Two-column list\n\n- one\n- two\n- three\n- four\n",
    )
    .unwrap();
    let css = dir.path().join("css");
    fs::create_dir(&css).unwrap();
    // A deck-adjacent css/ replaces the built-in theme, so retain its canvas sizing.
    fs::copy(
        workspace_root().join("themes/base.css"),
        css.join("base.css"),
    )
    .unwrap();
    fs::write(
        css.join("columns.css"),
        ".slot-body ul { display: flex; flex-wrap: wrap; }\n.slot-body li { width: 50%; }\n",
    )
    .unwrap();
    dir
}

#[allow(dead_code)]
pub fn footnote_separator_deck() -> tempfile::TempDir {
    body_rule_deck(
        "# Footnote separators\n\nA claim with two sources.[^a][^b]\n\n[^a]: Source A.\n[^b]: Source B.\n",
        ".peitho-footnote-ref + .peitho-footnote-ref::before { content: \",\"; }\n",
    )
}

#[allow(dead_code)]
pub fn link_icon_row_deck() -> tempfile::TempDir {
    body_rule_deck(
        "# Link icons\n\n[First](https://example.com/first) [Second](https://example.com/second) [Third](https://example.com/third)\n",
        r#".slot-body a::before {
  content: ""; display: inline-block; width: 26px; height: 26px; margin-right: 10px;
  background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='26' height='26'%3E%3Ccircle cx='13' cy='13' r='12' fill='teal'/%3E%3C/svg%3E");
}
"#,
    )
}

#[allow(dead_code)]
pub fn empty_inline_code_pseudo_deck(inline_block: bool) -> tempfile::TempDir {
    body_rule_deck(
        "# Empty inline pseudo\n\nBefore `code` after.\n",
        if inline_block {
            "code::before { content: \"\"; display: inline-block; width: 0; height: 0; }\n"
        } else {
            "code::before { content: \"\"; }\n"
        },
    )
}

#[allow(dead_code)]
fn body_rule_deck(markdown: &str, rule: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("deck.md"), markdown).unwrap();
    fs::create_dir(dir.path().join("css")).unwrap();
    fs::copy(
        workspace_root().join("themes/base.css"),
        dir.path().join("css/base.css"),
    )
    .unwrap();
    fs::write(dir.path().join("css/retained-content.css"), rule).unwrap();
    dir
}

#[allow(dead_code)]
pub fn clip_path_heading_deck() -> tempfile::TempDir {
    clipped_heading_deck(
        "position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%);",
    )
}

#[allow(dead_code)]
pub fn legacy_clip_heading_deck() -> tempfile::TempDir {
    let dir = clipped_heading_deck("position: absolute; clip: rect(0 0 0 0);");
    let path = dir.path().join("layouts/title-body-code.html");
    let mut layout = fs::read_to_string(&path).unwrap();
    // Exercise Chrome's computed serialization, including the older space
    // grammar and auto edges, before the shared measurement inspects the deck.
    let section_end = layout.rfind("</section>").expect("layout has a section");
    layout.insert_str(
        section_end,
        r#"<script>
{
  const heading = document.querySelector('.section-title');
  for (const [authored, expected] of [
    ['rect(0 0 0 0)', 'rect(0px, 0px, 0px, 0px)'],
    ['rect(0px, 0px, 0px, 0px)', 'rect(0px, 0px, 0px, 0px)'],
    ['rect(auto 40px auto 0)', 'rect(auto, 40px, auto, 0px)'],
    ['rect(auto, auto, auto, auto)', 'rect(auto, auto, auto, auto)'],
  ]) {
    heading.style.clip = authored;
    const computed = getComputedStyle(heading).clip;
    if (computed !== expected) throw new Error(`clip ${authored}: expected ${expected}, got ${computed}`);
  }
  heading.style.removeProperty('clip');
}
</script>
"#,
    );
    fs::write(path, layout).unwrap();
    dir
}

#[allow(dead_code)]
pub fn clipped_strong_paragraph_deck() -> tempfile::TempDir {
    body_rule_deck(
        "# Partial clip\n\nVisible start **clipped words** visible end.\n",
        ".slot-body strong { clip-path: inset(50%); }\n",
    )
}

#[allow(dead_code)]
pub fn legacy_clipped_strong_paragraph_deck() -> tempfile::TempDir {
    body_rule_deck(
        "# Legacy partial clip\n\nVisible start **clipped words** visible end.\n",
        ".slot-body strong { position: absolute; left: 0; top: 0; clip: rect(0 0 0 0); }\n",
    )
}

#[allow(dead_code)]
pub fn own_overflow_clipped_strong_paragraph_deck() -> tempfile::TempDir {
    body_rule_deck(
        "# Own overflow clip\n\nVisible start **clipped words** visible end.\n",
        ".slot-body strong { display: inline-block; width: 0; overflow: hidden; }\n",
    )
}

#[allow(dead_code)]
pub fn partially_clipped_list_deck() -> tempfile::TempDir {
    body_rule_deck(
        "# Partial list clip\n\n- first item\n- clipped item\n- third item\n",
        ".slot-body li:nth-child(2) { clip-path: inset(50%); }\n",
    )
}

#[allow(dead_code)]
fn clipped_heading_deck(rule: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "# Hidden section title\n\nVisible body.\n",
    )
    .unwrap();
    let layouts = dir.path().join("layouts");
    fs::create_dir(&layouts).unwrap();
    let layout = fs::read_to_string(workspace_root().join("layouts/title-body-code.html")).unwrap();
    fs::write(
        layouts.join("title-body-code.html"),
        layout.replace("<h1>", "<h1 class=\"section-title\">"),
    )
    .unwrap();
    let css = dir.path().join("css");
    fs::create_dir(&css).unwrap();
    fs::copy(
        workspace_root().join("themes/base.css"),
        css.join("base.css"),
    )
    .unwrap();
    fs::write(
        css.join("section-title.css"),
        format!(".peitho-slide .section-title {{ {rule} }}\n"),
    )
    .unwrap();
    dir
}

#[allow(dead_code)]
pub const GLOW_ANIMATION: &str = "animation: glow 12s ease-in-out infinite alternate;";

#[allow(dead_code)]
pub fn animated_background_deck() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "# First animated slide\n\nBody.\n\n---\n\n# Second animated slide\n\nBody.\n",
    )
    .unwrap();
    let layouts = dir.path().join("layouts");
    fs::create_dir(&layouts).unwrap();
    fs::copy(
        workspace_root().join("layouts/title-body-code.html"),
        layouts.join("title-body-code.html"),
    )
    .unwrap();
    let css = dir.path().join("css");
    fs::create_dir(&css).unwrap();
    fs::copy(
        workspace_root().join("themes/base.css"),
        css.join("base.css"),
    )
    .unwrap();
    fs::write(
        css.join("glow.css"),
        format!(
            ".peitho-slide {{ background-image: radial-gradient(circle at 25% 30%, rgb(8,142,175), rgb(15,23,42)); background-size: 180% 180%; background-position: 0% 0%; {GLOW_ANIMATION} }}\n@keyframes glow {{ from {{ background-position: 0% 0%; }} to {{ background-position: 100% 100%; }} }}\n"
        ),
    )
    .unwrap();
    dir
}

#[allow(dead_code)]
pub fn entrance_animation_deck() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("deck.md"),
        "# Entrance animation\n\nEditable entrance body.\n",
    )
    .unwrap();
    let css = dir.path().join("css");
    fs::create_dir(&css).unwrap();
    fs::copy(
        workspace_root().join("themes/base.css"),
        css.join("base.css"),
    )
    .unwrap();
    fs::write(
        css.join("fade.css"),
        ".slot-body > * { animation: fade .4s both; }\n@keyframes fade { from { opacity: 0; } }\n",
    )
    .unwrap();
    dir
}

#[allow(dead_code)]
pub fn test_chrome_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("PEITHO_CHROME_PATH").map(PathBuf::from) {
        if path.is_file() {
            return Some(path);
        }
        panic!(
            "PEITHO_CHROME_PATH is set but does not point to a file: {}",
            path.display()
        );
    }

    let mac_chrome = PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
    if mac_chrome.is_file() {
        return Some(mac_chrome);
    }

    for program in [
        "google-chrome",
        "google-chrome-stable",
        "chromium",
        "chromium-browser",
    ] {
        if let Some(path) = find_in_path(program) {
            return Some(path);
        }
    }

    None
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path).find_map(|dir| {
        let candidate = dir.join(program);
        candidate.is_file().then_some(candidate)
    })
}

/// File-backed output avoids pipe deadlocks and preserves diagnostics on timeout.
/// A fresh process group also lets a timed-out soffice launcher lose its children.
#[allow(dead_code)]
pub fn run_logged(command: &mut std::process::Command, log: &Path, timeout: std::time::Duration) {
    use std::{io::Write, process::Stdio, time::Instant};
    let mut output = fs::File::create(log)
        .unwrap_or_else(|error| panic!("cannot create tool log {}: {error}", log.display()));
    writeln!(output, "command={command:?}\ntimeout={timeout:?}").unwrap();
    command
        .stdout(Stdio::from(output.try_clone().unwrap()))
        .stderr(Stdio::from(output.try_clone().unwrap()));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .unwrap_or_else(|error| panic!("cannot run {command:?}: {error}; log={}", log.display()));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap_or_else(|error| {
            panic!(
                "cannot wait for {command:?}: {error}; log={}\n{}",
                log.display(),
                fs::read_to_string(log).unwrap_or_else(|error| format!("cannot read log: {error}"))
            )
        }) {
            break status;
        }
        if started.elapsed() >= timeout {
            #[cfg(unix)]
            {
                let group_kill = std::process::Command::new("kill")
                    .args(["-KILL", "--", &format!("-{}", child.id())])
                    .status();
                writeln!(output, "process-group kill result={group_kill:?}").unwrap();
            }
            let killed = child.kill();
            let reaped = child.wait();
            writeln!(
                output,
                "TIMEOUT after {:?}: child kill={killed:?}; reap={reaped:?}",
                started.elapsed(),
            )
            .unwrap();
            panic!(
                "timed out after {:?}: {command:?}; log={}\n{}",
                started.elapsed(),
                log.display(),
                fs::read_to_string(log).unwrap()
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    writeln!(
        output,
        "status={status}; exit_code={:?}; elapsed={:?}",
        status.code(),
        started.elapsed()
    )
    .unwrap();
    assert!(
        status.success(),
        "{command:?} failed: {status}; log={}\n{}",
        log.display(),
        fs::read_to_string(log).unwrap()
    );
}

#[derive(Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum TreeEntry {
    Directory,
    File(Vec<u8>),
    Symlink(std::path::PathBuf),
}

#[allow(dead_code)]
pub fn snapshot(
    root: &std::path::Path,
) -> std::collections::BTreeMap<std::path::PathBuf, TreeEntry> {
    fn visit(
        root: &std::path::Path,
        dir: &std::path::Path,
        result: &mut std::collections::BTreeMap<std::path::PathBuf, TreeEntry>,
    ) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            let value = if kind.is_symlink() {
                TreeEntry::Symlink(fs::read_link(&path).unwrap())
            } else if kind.is_dir() {
                visit(root, &path, result);
                TreeEntry::Directory
            } else {
                TreeEntry::File(fs::read(&path).unwrap())
            };
            result.insert(path.strip_prefix(root).unwrap().to_path_buf(), value);
        }
    }
    let mut result = std::collections::BTreeMap::new();
    visit(root, root, &mut result);
    result
}
