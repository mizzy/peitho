use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex},
    time::Instant,
};

use chrono::{Local, NaiveDateTime, SecondsFormat};
use serde_json::{json, Value};

use crate::labels::LabelStyle;

const MAX_BYTES: usize = 5 * 1024 * 1024;
// Enough for log-full's timestamp and even a 20-digit elapsed millisecond count.
const FULL_MARKER_RESERVE: usize = 128;

#[derive(Clone)]
pub struct PresentLog(Arc<Inner>);

struct Inner {
    started: Instant,
    home: Option<String>,
    state: Mutex<State>,
}

struct State {
    file: Option<File>,
    bytes: usize,
    warned: bool,
}

impl State {
    fn disable(&mut self, error: impl std::fmt::Display) {
        self.file = None;
        if !self.warned {
            self.warned = true;
            let _ = writeln!(
                io::stderr(),
                "{}present diagnostic log disabled: {error}",
                LabelStyle::for_stderr().warning()
            );
        }
    }
}

impl PresentLog {
    pub fn open(dir: impl AsRef<Path>) -> Self {
        let started = Instant::now();
        let mut state = State {
            file: None,
            bytes: 0,
            warned: false,
        };
        match open_session(dir.as_ref()) {
            Ok(file) => state.file = Some(file),
            Err(error) => state.disable(error),
        }
        let home = std::env::var("HOME")
            .ok()
            .and_then(|home| escaped_home(&home));
        Self(Arc::new(Inner {
            started,
            home,
            state: Mutex::new(state),
        }))
    }

    pub fn event(&self, name: &str, fields: Value) {
        // ponytail: synchronous append under a mutex; use a writer thread only if measured stalls warrant it.
        let mut state = match self.0.state.lock() {
            Ok(state) => state,
            Err(poisoned) => {
                poisoned.into_inner().disable("writer mutex poisoned");
                return;
            }
        };
        if state.file.is_none() {
            return;
        }
        let mut line = self.line(name, fields);
        // Reserve the final marker inside the cap, including growth of the elapsed count.
        let capped = state.bytes + line.len() > MAX_BYTES - FULL_MARKER_RESERVE;
        if capped {
            line = self.line("log-full", json!({}));
        }
        if let Some(file) = state.file.as_mut() {
            if let Err(error) = file.write_all(line.as_bytes()) {
                state.disable(error);
                return;
            }
        }
        state.bytes += line.len();
        if capped {
            state.file = None;
        }
    }

    fn line(&self, name: &str, fields: Value) -> String {
        let mut line = format!(
            "{{\"t\":{},\"ms\":{},\"event\":{}",
            json!(Local::now().to_rfc3339_opts(SecondsFormat::Millis, false)),
            self.0.started.elapsed().as_millis() as u64,
            json!(name),
        );
        if let Some(fields) = fields.as_object() {
            for (key, value) in fields {
                if !matches!(key.as_str(), "t" | "ms" | "event") {
                    line.push_str(&format!(",{}:{value}", json!(key)));
                }
            }
        }
        line.push('}');
        if let Some(home) = self
            .0
            .home
            .as_ref()
            .filter(|home| !home.is_empty() && home.as_str() != "/")
        {
            line = line.replace(&format!("{home}/"), "~/");
            // Object keys end with a colon; these delimiters follow string values.
            for end in [',', ']', '}'] {
                line = line.replace(&format!("\"{home}\"{end}"), &format!("\"~\"{end}"));
            }
        }
        line.push('\n');
        line
    }
}

fn escaped_home(home: &str) -> Option<String> {
    let home = home.trim_end_matches('/');
    if !home.starts_with('/') {
        return None;
    }
    let escaped = json!(home).to_string();
    Some(escaped[1..escaped.len() - 1].to_owned())
}

fn open_session(dir: &Path) -> io::Result<File> {
    fs::create_dir_all(dir)?;
    let mut sessions = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            if let Some(key) = entry.file_name().to_str().and_then(session_key) {
                sessions.push((key, entry.path()));
            }
        }
    }
    sessions.sort_by_key(|session| std::cmp::Reverse(session.0));
    for (_, path) in sessions.into_iter().skip(9) {
        let _ = fs::remove_file(path);
    }
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let base = format!("present-{stamp}");
    for suffix in 1_u64.. {
        let name = if suffix == 1 {
            format!("{base}.jsonl")
        } else {
            format!("{base}-{suffix}.jsonl")
        };
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(name))
        {
            Ok(file) => return Ok(file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other(
        "present diagnostic filename space exhausted",
    ))
}

fn session_key(name: &str) -> Option<(NaiveDateTime, u64)> {
    let rest = name.strip_prefix("present-")?.strip_suffix(".jsonl")?;
    let stamp = rest.get(..15)?;
    let date = NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").ok()?;
    let suffix = match rest.get(15..)? {
        "" => 1,
        suffix => {
            let digits = suffix.strip_prefix('-')?;
            let number = digits.parse::<u64>().ok()?;
            if number < 2 || digits != number.to_string() {
                return None;
            }
            number
        }
    };
    Some((date, suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::fs;

    fn lines(dir: &Path) -> (String, Vec<Value>) {
        let file = fs::read_dir(dir).unwrap().next().unwrap().unwrap().path();
        let raw = fs::read_to_string(file).unwrap();
        let values = raw
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        (raw, values)
    }

    #[test]
    fn lines_have_local_timestamps_elapsed_time_and_fields_across_clones() {
        let dir = tempfile::tempdir().unwrap();
        let log = PresentLog::open(dir.path());
        log.event("launch", json!({"ok": true}));
        log.clone().event(
            "next",
            json!({"index": 3, "event": "cannot-override", "ms": -1}),
        );
        let (raw, values) = lines(dir.path());
        assert!(raw.ends_with('\n'));
        assert_eq!(values.len(), 2);
        assert_eq!(values[0]["event"], "launch");
        assert_eq!(values[0]["ok"], true);
        assert_eq!(values[1]["event"], "next");
        assert_eq!(values[1]["index"], 3);
        assert!(values[1]["ms"].as_u64().unwrap() >= values[0]["ms"].as_u64().unwrap());
        let stamp = values[0]["t"].as_str().unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(stamp).is_ok());
        let fraction_and_offset = stamp.split('.').nth(1).unwrap();
        assert!(matches!(fraction_and_offset.as_bytes()[3], b'+' | b'-'));
    }

    #[test]
    fn raw_lines_start_with_t_ms_event_before_caller_fields() {
        let dir = tempfile::tempdir().unwrap();
        PresentLog::open(dir.path()).event(
            "ordered",
            json!({"aaa":true,"z":2,"t":"cannot-override","ms":-1,"event":"cannot-override"}),
        );
        let (raw, values) = lines(dir.path());
        assert!(chrono::DateTime::parse_from_rfc3339(values[0]["t"].as_str().unwrap()).is_ok());
        assert!(values[0]["ms"].is_u64());
        assert_eq!(
            raw,
            format!(
                "{{\"t\":{},\"ms\":{},\"event\":\"ordered\",\"aaa\":true,\"z\":2}}\n",
                values[0]["t"], values[0]["ms"]
            )
        );
    }

    #[test]
    fn cap_writes_log_full_once_and_stays_within_five_mib() {
        let dir = tempfile::tempdir().unwrap();
        let log = PresentLog::open(dir.path());
        for _ in 0..6000 {
            log.event("request", json!({"message": "x".repeat(1024)}));
        }
        let (raw, values) = lines(dir.path());
        assert!(raw.len() <= 5 * 1024 * 1024);
        assert!(raw.len() > 5 * 1024 * 1024 - 2048);
        assert_eq!(
            values.iter().filter(|v| v["event"] == "log-full").count(),
            1
        );
        assert_eq!(values.last().unwrap()["event"], "log-full");
    }

    #[test]
    fn pruning_keeps_nine_newest_before_open_and_ignores_other_names() {
        let dir = tempfile::tempdir().unwrap();
        for suffix in 2..=13 {
            fs::write(
                dir.path()
                    .join(format!("present-20260101-120000-{suffix}.jsonl")),
                "",
            )
            .unwrap();
        }
        for name in [
            "other.jsonl",
            "present-20260101-120000-1.jsonl",
            "present-20261399-999999.jsonl",
        ] {
            fs::write(dir.path().join(name), "keep").unwrap();
        }
        fs::create_dir(dir.path().join("present-20250101-120000.jsonl")).unwrap();
        PresentLog::open(dir.path()).event("boot", json!({}));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 14);
        assert!(!dir.path().join("present-20260101-120000-4.jsonl").exists());
        assert!(dir.path().join("present-20260101-120000-5.jsonl").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("other.jsonl")).unwrap(),
            "keep"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn failed_pruning_keeps_the_new_log_and_retries_next_session() {
        let dir = tempfile::tempdir().unwrap();
        for suffix in 2..=11 {
            fs::write(
                dir.path()
                    .join(format!("present-20260101-120000-{suffix}.jsonl")),
                "",
            )
            .unwrap();
        }
        let old = dir.path().join("present-20260101-120000-2.jsonl");
        let flags = |flag| {
            assert!(std::process::Command::new("/usr/bin/chflags")
                .arg(flag)
                .arg(&old)
                .status()
                .unwrap()
                .success())
        };
        flags("uchg");
        let log = PresentLog::open(dir.path());
        // Restore the fixture before assertions so the temporary directory can be removed.
        flags("nouchg");
        assert!(old.exists());
        log.event("boot", json!({}));
        assert!(!log.0.state.lock().unwrap().warned);
        assert!(fs::read_dir(dir.path())
            .unwrap()
            .any(|entry| fs::read_to_string(entry.unwrap().path())
                .unwrap()
                .contains("\"event\":\"boot\"")));
        PresentLog::open(dir.path()).event("next", json!({}));
        assert!(!old.exists());
    }

    #[test]
    fn repeated_opens_reserve_distinct_filenames() {
        let dir = tempfile::tempdir().unwrap();
        PresentLog::open(dir.path()).event("first", json!({}));
        PresentLog::open(dir.path()).event("second", json!({}));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn trailing_slashes_are_removed_from_injected_home_before_redaction() {
        for home in ["/Users/x/", "/Users/x///"] {
            let dir = tempfile::tempdir().unwrap();
            let mut log = PresentLog::open(dir.path());
            Arc::get_mut(&mut log.0).unwrap().home = escaped_home(home);
            log.event(
                "error",
                json!({
                    "nested":["failed at /Users/x/deck.md", "/Users/x"],
                    "sibling":"/Users/x2/deck.md"
                }),
            );
            let (_, values) = lines(dir.path());
            assert_eq!(values[0]["nested"], json!(["failed at ~/deck.md", "~"]));
            assert_eq!(values[0]["sibling"], "/Users/x2/deck.md");
        }
    }

    #[test]
    fn home_redaction_matches_directory_boundaries_and_exact_string_values() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = PresentLog::open(dir.path());
        Arc::get_mut(&mut log.0).unwrap().home = escaped_home("/home/u");
        log.event(
            "error",
            json!({"fields": {
                "path": "/home/u/deck.md", "sibling": "/home/u2/deck.md",
                "message": "failed at /home/u/deck.md", "notExact": "failed at /home/u",
                "exact": "/home/u", "array": ["/home/u", "/home/u/subdir", "/home/u2"],
                "/home/u": "key is unchanged"
            }}),
        );
        let (_, values) = lines(dir.path());
        assert_eq!(
            values[0]["fields"],
            json!({
                "path": "~/deck.md", "sibling": "/home/u2/deck.md",
                "message": "failed at ~/deck.md", "notExact": "failed at /home/u",
                "exact": "~", "array": ["~", "~/subdir", "/home/u2"],
                "/home/u": "key is unchanged"
            })
        );
    }

    #[test]
    fn root_or_empty_home_does_not_redact_paths_or_other_strings() {
        for home in ["/", "///", ""] {
            let dir = tempfile::tempdir().unwrap();
            let mut log = PresentLog::open(dir.path());
            Arc::get_mut(&mut log.0).unwrap().home = escaped_home(home);
            assert!(log.0.home.is_none());
            let fields =
                json!({"path":"/sync", "file":"/assets/image.png", "root":"/", "empty":""});
            log.event("request", json!({"fields":fields}));
            let (_, values) = lines(dir.path());
            assert_eq!(values[0]["fields"], fields);
        }
    }

    #[test]
    fn relative_home_preserves_fields_and_json_escapes() {
        for home in ["n", "t", "u0000", "relative/home"] {
            let dir = tempfile::tempdir().unwrap();
            let mut log = PresentLog::open(dir.path());
            Arc::get_mut(&mut log.0).unwrap().home = escaped_home(home);
            let fields = json!({
                "newline":"\n/path", "tab":"\t/path", "control":"\0/path",
                "relative":"relative/home/file", "exact":home
            });
            log.event("request", json!({"fields":fields}));
            let (raw, values) = lines(dir.path());
            assert!(raw.contains(&format!("\"fields\":{fields}")));
            assert_eq!(values[0]["fields"], fields);
        }
    }

    #[test]
    fn an_unusable_directory_disables_logging_without_panicking() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        fs::write(&path, "keep").unwrap();
        let log = PresentLog::open(&path);
        assert!(log.0.state.lock().unwrap().warned);
        log.event("boot", json!({}));
        log.clone().event("next", json!({}));
        assert_eq!(fs::read_to_string(path).unwrap(), "keep");
    }

    #[test]
    fn write_failure_warns_once_and_disables_all_clones() {
        let dir = tempfile::tempdir().unwrap();
        let log = PresentLog::open(dir.path());
        let file = fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        log.0.state.lock().unwrap().file = Some(fs::File::open(&file).unwrap());
        log.event("first", json!({}));
        log.clone().event("second", json!({}));
        let state = log.0.state.lock().unwrap();
        assert!(state.warned);
        assert!(state.file.is_none());
        assert_eq!(fs::read_to_string(file).unwrap(), "");
    }
}
