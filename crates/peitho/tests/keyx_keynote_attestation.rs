use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[path = "util/exporter_attestation.rs"]
mod exporter_attestation;

use exporter_attestation::{
    collect_rust_sources, hash_files, hash_sources, powerpoint_source_paths, recorded_hash,
    repository_root, HASH_LABEL, POWERPOINT_EXTRA_SOURCES, POWERPOINT_PAGE_SOURCES,
    POWERPOINT_RUST_SOURCE_DIRS,
};

const DOCUMENT: &str = "docs/testing/editable-keyx-keynote.md";
const KEYX_SOURCES: &str = "crates/peitho-core/src/keyx";
const KEYX_EXTRA_SOURCES: [&str; 3] = [
    "crates/peitho/src/export_keyx.rs",
    "scripts/keyx-keynote-check.sh",
    "scripts/keyx-keynote-check.swift",
];
// Only these three PowerPoint-only files are excluded; decided 2026-12-10.
// links.rs handles .keyx URLs, so it stays alongside the mixed package.rs,
// layout.rs and mod.rs until Issue #852 splits the shared code.
const KEYNOTE_EXCLUDED_POWERPOINT_SOURCES: [&str; 3] = [
    "crates/peitho-core/src/pptx/slide.rs",
    "crates/peitho-core/src/pptx/master.rs",
    "crates/peitho-core/src/pptx/test_support.rs",
];

fn exporter_source_hash(root: &Path) -> io::Result<String> {
    let mut paths = powerpoint_source_paths(root)?;
    exclude_powerpoint_only_sources(root, &mut paths)?;
    collect_rust_sources(&root.join(KEYX_SOURCES), &mut paths)?;
    paths.extend(KEYX_EXTRA_SOURCES.map(|path| root.join(path)));
    hash_sources(root, &paths)
}

fn exclude_powerpoint_only_sources(root: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    for excluded in KEYNOTE_EXCLUDED_POWERPOINT_SOURCES {
        let path = root.join(excluded);
        let kind = fs::symlink_metadata(&path)
            .map_err(|error| io::Error::new(error.kind(), format!("{excluded}: {error}")))?;
        if !kind.is_file() {
            return Err(io::Error::other(format!(
                "expected regular file: {excluded}"
            )));
        }
        let index = paths
            .iter()
            .position(|candidate| candidate == &path)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Keynote exclusion is not in the PowerPoint source set: {excluded}"),
                )
            })?;
        paths.remove(index);
    }
    Ok(())
}

#[test]
fn keyx_keynote_attestation_matches_exporter_sources() {
    let root = repository_root();
    let current = exporter_source_hash(root).expect("hash exporter sources");
    let recorded = fs::read_to_string(root.join(DOCUMENT))
        .map_err(|error| error.to_string())
        .and_then(|text| recorded_hash(&text));
    assert!(
        recorded == Ok(current.clone()),
        "{DOCUMENT}: Keynote acceptance attestation is missing or invalid.\n\
         recorded: {recorded:?}\n\
         current: {current}\n\
         Rerun the checklist in {DOCUMENT} on a Mac with Keynote, record the outcomes, \
         and only then replace the hash; never update it without rerunning."
    );
}

#[test]
fn hash_tracks_changed_bytes_added_removed_and_renamed_files() {
    let original: &[(&str, &[u8])] = &[("a", b"bc"), ("d", b"ef")];
    let mutations: &[&[(&str, &[u8])]] = &[
        &[("a", b"bd"), ("d", b"ef")],
        &[("a", b"bc"), ("d", b"ef"), ("g", b"hi")],
        &[("a", b"bc")],
        &[("z", b"bc"), ("d", b"ef")],
    ];
    for files in mutations {
        assert_ne!(hash_files(original), hash_files(files), "{files:?}");
    }
}

#[test]
fn hash_length_prefixes_disambiguate_path_and_content_boundaries() {
    // Each pair would be identical if paths and contents were just concatenated.
    assert_ne!(hash_files(&[("a", b"bc")]), hash_files(&[("ab", b"c")]));
    assert_ne!(
        hash_files(&[("a", b"b"), ("c", b"d")]),
        hash_files(&[("a", b"bc"), ("d", b"")])
    );
}

fn fixture_sources() -> Vec<(&'static str, &'static [u8])> {
    vec![
        ("crates/peitho-core/src/keyx/mod.rs", b"keyx"),
        ("crates/peitho-core/src/keyx/nested/mod.rs", b"nested keyx"),
        (KEYX_EXTRA_SOURCES[0], b"driver"),
        (KEYX_EXTRA_SOURCES[1], b"shell script"),
        (KEYX_EXTRA_SOURCES[2], b"swift script"),
        ("crates/peitho-core/src/pptx/mod.rs", b"pptx"),
        ("crates/peitho-core/src/pptx/package.rs", b"mixed package"),
        ("crates/peitho-core/src/pptx/layout.rs", b"mixed layout"),
        (
            "crates/peitho-core/src/pptx/links.rs",
            b"shared URL handling",
        ),
        ("crates/peitho-core/src/pptx/nested/mod.rs", b"nested pptx"),
        ("crates/peitho/src/cdp/pptx.rs", b"cdp"),
        ("crates/peitho/src/cdp/nested/future.rs", b"nested cdp"),
        (POWERPOINT_EXTRA_SOURCES[0], b"bootstrap"),
        (POWERPOINT_EXTRA_SOURCES[1], b"orientation"),
        ("packages/peitho-present/src/pptxMeasure.ts", b"measure"),
        ("packages/peitho-present/src/pptxFuture.ts", b"future"),
    ]
}

fn write_sources(root: &Path, files: &[(&str, &[u8])]) {
    for (path, bytes) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

fn write_fixture_sources(root: &Path) {
    write_sources(root, &fixture_sources());
    write_sources(
        root,
        &KEYNOTE_EXCLUDED_POWERPOINT_SOURCES.map(|path| (path, b"pptx XML".as_slice())),
    );
}

#[test]
fn source_set_excludes_the_three_powerpoint_only_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    let original = hash_files(&fixture_sources());
    assert_eq!(exporter_source_hash(root).unwrap(), original);
    for path in KEYNOTE_EXCLUDED_POWERPOINT_SOURCES {
        fs::write(root.join(path), b"changed pptx XML").unwrap();
        assert_eq!(exporter_source_hash(root).unwrap(), original, "{path}");
    }
}

#[test]
fn source_set_includes_shared_hyperlink_url_handling() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    let links = root.join("crates/peitho-core/src/pptx/links.rs");
    let mut paths = powerpoint_source_paths(root).unwrap();
    exclude_powerpoint_only_sources(root, &mut paths).unwrap();
    assert!(paths.contains(&links));
    let original = exporter_source_hash(root).unwrap();
    fs::write(links, b"changed URL classification and relationship target").unwrap();
    assert_ne!(exporter_source_hash(root).unwrap(), original);
}

#[test]
fn source_set_keeps_every_other_powerpoint_attested_path() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    let original = exporter_source_hash(root).unwrap();
    for path in powerpoint_source_paths(root).unwrap() {
        let relative = path.strip_prefix(root).unwrap().to_str().unwrap();
        if KEYNOTE_EXCLUDED_POWERPOINT_SOURCES.contains(&relative) {
            continue;
        }
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, b"changed shared source").unwrap();
        assert_ne!(exporter_source_hash(root).unwrap(), original, "{relative}");
        fs::write(path, bytes).unwrap();
    }
}

#[test]
fn source_set_rejects_a_missing_or_renamed_excluded_path() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    for path in KEYNOTE_EXCLUDED_POWERPOINT_SOURCES {
        let full_path = root.join(path);
        let bytes = fs::read(&full_path).unwrap();
        fs::remove_file(&full_path).unwrap();
        for renamed in [false, true] {
            let renamed_path = full_path.with_file_name("renamed.rs");
            if renamed {
                fs::write(&renamed_path, bytes.as_slice()).unwrap();
            }
            let error = exporter_source_hash(root).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound, "{path}");
            assert!(error.to_string().contains(path), "{error}");
            if renamed {
                fs::remove_file(renamed_path).unwrap();
            }
        }
        fs::write(full_path, bytes).unwrap();
    }
}

#[test]
fn source_set_rejects_an_exclusion_outside_the_powerpoint_set() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    for excluded in KEYNOTE_EXCLUDED_POWERPOINT_SOURCES {
        let mut paths = powerpoint_source_paths(root).unwrap();
        paths.retain(|path| path != &root.join(excluded));
        let error = exclude_powerpoint_only_sources(root, &mut paths).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains(excluded), "{error}");
    }
}

#[test]
fn source_set_includes_keynote_and_powerpoint_sources_and_excludes_the_record() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let files = fixture_sources();
    write_fixture_sources(root);
    write_sources(
        root,
        &[
            (DOCUMENT, b"unattested acceptance record"),
            ("packages/peitho-present/src/imagesReady.ts", b"excluded"),
            ("packages/peitho-present/src/pptxOther.js", b"excluded"),
        ],
    );
    let original = hash_files(&files);
    assert_eq!(exporter_source_hash(root).unwrap(), original);
    fs::write(root.join(DOCUMENT), b"changed acceptance record").unwrap();
    assert_eq!(exporter_source_hash(root).unwrap(), original);
    for (path, bytes) in files {
        let full_path = root.join(path);
        fs::write(&full_path, b"changed bytes").unwrap();
        assert_ne!(exporter_source_hash(root).unwrap(), original, "{path}");
        fs::write(full_path, bytes).unwrap();
    }
}

#[test]
fn source_discovery_tracks_added_removed_and_renamed_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    let original = exporter_source_hash(root).unwrap();
    for directory in POWERPOINT_RUST_SOURCE_DIRS
        .into_iter()
        .chain([KEYX_SOURCES])
    {
        let added = root.join(directory).join("nested/added.rs");
        let renamed = root.join(directory).join("renamed.rs");
        fs::write(&added, b"new source").unwrap();
        let with_added = exporter_source_hash(root).unwrap();
        assert_ne!(with_added, original, "{added:?}");
        fs::rename(&added, &renamed).unwrap();
        let with_renamed = exporter_source_hash(root).unwrap();
        assert_ne!(with_renamed, with_added, "{renamed:?}");
        assert_ne!(with_renamed, original, "{renamed:?}");
        fs::remove_file(&renamed).unwrap();
        assert_eq!(exporter_source_hash(root).unwrap(), original);
    }
    let added = root.join(POWERPOINT_PAGE_SOURCES).join("pptxAdded.ts");
    let renamed = root.join(POWERPOINT_PAGE_SOURCES).join("pptxRenamed.ts");
    fs::write(&added, b"new page source").unwrap();
    let with_added = exporter_source_hash(root).unwrap();
    assert_ne!(with_added, original);
    fs::rename(added, &renamed).unwrap();
    assert_ne!(exporter_source_hash(root).unwrap(), with_added);
    fs::remove_file(renamed).unwrap();
    assert_eq!(exporter_source_hash(root).unwrap(), original);
}

#[test]
fn hash_is_independent_of_discovery_and_creation_order() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut files = fixture_sources();
    write_fixture_sources(first.path());
    let original = hash_files(&files);
    files.reverse();
    write_sources(second.path(), &files);
    write_sources(
        second.path(),
        &KEYNOTE_EXCLUDED_POWERPOINT_SOURCES.map(|path| (path, b"pptx XML".as_slice())),
    );
    let paths: Vec<_> = files
        .iter()
        .map(|(path, _)| first.path().join(path))
        .collect();
    assert_eq!(hash_files(&files), original);
    assert_eq!(hash_sources(first.path(), &paths).unwrap(), original);
    assert_eq!(exporter_source_hash(first.path()).unwrap(), original);
    assert_eq!(exporter_source_hash(second.path()).unwrap(), original);
}

#[test]
fn source_set_rejects_unexpected_entries_and_requires_extra_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_fixture_sources(root);
    for directory in POWERPOINT_RUST_SOURCE_DIRS
        .into_iter()
        .chain([KEYX_SOURCES])
    {
        for name in [".DS_Store", "mod.rs~", "nested/data.bin"] {
            let path = root.join(directory).join(name);
            fs::write(&path, b"unexpected").unwrap();
            let error = exporter_source_hash(root).unwrap_err().to_string();
            assert!(error.contains(name), "{error}");
            fs::remove_file(path).unwrap();
        }
    }
    for path in KEYX_EXTRA_SOURCES
        .into_iter()
        .chain(POWERPOINT_EXTRA_SOURCES)
    {
        let full_path = root.join(path);
        let bytes = fs::read(&full_path).unwrap();
        fs::remove_file(&full_path).unwrap();
        assert_eq!(
            exporter_source_hash(root).unwrap_err().kind(),
            io::ErrorKind::NotFound,
            "{path}"
        );
        fs::create_dir(&full_path).unwrap();
        let error = exporter_source_hash(root).unwrap_err().to_string();
        assert!(error.contains("expected regular file"), "{error}");
        assert!(error.contains(path), "{error}");
        fs::remove_dir(&full_path).unwrap();
        fs::write(full_path, bytes).unwrap();
    }
    let directory = root.join(POWERPOINT_PAGE_SOURCES).join("pptxDirectory.ts");
    fs::create_dir(&directory).unwrap();
    let error = exporter_source_hash(root).unwrap_err().to_string();
    assert!(error.contains("expected regular file"), "{error}");
    assert!(error.contains("pptxDirectory.ts"), "{error}");
}

#[test]
#[cfg(unix)]
fn source_set_rejects_file_and_directory_symlinks() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let files = fixture_sources();
    write_fixture_sources(root);
    let target = root.join("symlink-target");
    fs::write(&target, b"outside the source set").unwrap();
    for (path, bytes) in files {
        let full_path = root.join(path);
        fs::remove_file(&full_path).unwrap();
        std::os::unix::fs::symlink(&target, &full_path).unwrap();
        let error = exporter_source_hash(root).unwrap_err().to_string();
        assert!(error.contains(path), "{error}");
        fs::remove_file(&full_path).unwrap();
        fs::write(full_path, bytes).unwrap();
    }
    for directory in POWERPOINT_RUST_SOURCE_DIRS
        .into_iter()
        .chain([KEYX_SOURCES])
    {
        let link = root.join(directory).join("linked-directory");
        std::os::unix::fs::symlink(root.join(directory).join("nested"), &link).unwrap();
        let error = exporter_source_hash(root).unwrap_err().to_string();
        assert!(error.contains("linked-directory"), "{error}");
        fs::remove_file(link).unwrap();
    }
}

#[test]
fn parser_accepts_the_powerpoint_record_grammar() {
    let hash = format!("sha256:{}", "0123456789abcdef".repeat(4));
    let line = format!("{HASH_LABEL} `{hash}`");
    for text in [
        line.clone(),
        format!("# Acceptance\n{line}\nOutcomes\n"),
        format!("# Acceptance\r\n{line}\r\nOutcomes\r\n"),
    ] {
        assert_eq!(recorded_hash(&text), Ok(hash.clone()), "{text:?}");
    }
}

#[test]
fn parser_rejects_missing_and_duplicate_hash_lines() {
    for text in ["", "# Acceptance\n", "Export source hash: invalid"] {
        assert_eq!(
            recorded_hash(text),
            Err("missing hash line".into()),
            "{text:?}"
        );
    }
    let line = format!("{HASH_LABEL} `sha256:{}`", "a".repeat(64));
    for second in [line.clone(), format!("{HASH_LABEL} invalid")] {
        let text = format!("{line}\n{second}\n");
        assert_eq!(recorded_hash(&text), Err("multiple hash lines".into()));
    }
}

#[test]
fn parser_rejects_malformed_hash_lines() {
    let hex = "0123456789abcdef".repeat(4);
    for value in [
        "invalid".into(),
        format!("`sha512:{hex}`"),
        format!("`SHA256:{hex}`"),
        format!("`sha256:{}`", "a".repeat(63)),
        format!("`sha256:{}`", "a".repeat(65)),
        format!("`sha256:{}g`", "a".repeat(63)),
        format!("`sha256:{}`", hex.to_uppercase()),
        format!("sha256:{hex}"),
        format!("`sha256:{hex}` "),
        format!("`sha256:{hex}"),
    ] {
        let text = format!("{HASH_LABEL} {value}");
        assert_eq!(
            recorded_hash(&text),
            Err("malformed hash value".into()),
            "{text:?}"
        );
    }
}

#[test]
fn parser_ignores_hash_lines_in_indented_code_blocks() {
    let hash = format!("sha256:{}", "a".repeat(64));
    let line = format!("{HASH_LABEL} `{hash}`");
    for indentation in ["    ", "\t"] {
        let code_block = format!("# Pasted output\n\n{indentation}{line}\n");
        assert_eq!(recorded_hash(&code_block), Err("missing hash line".into()));
        assert_eq!(
            recorded_hash(&format!("{code_block}\n{line}\n")),
            Ok(hash.clone())
        );
    }
}
