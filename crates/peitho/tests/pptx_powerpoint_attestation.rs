use std::{
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

const DOCUMENT: &str = "docs/testing/editable-pptx-powerpoint.md";
const RUST_SOURCE_DIRS: [&str; 2] = ["crates/peitho-core/src/pptx", "crates/peitho/src/cdp"];
const PAGE_SOURCES: &str = "packages/peitho-present/src";
const EXTRA_SOURCES: [&str; 2] = [
    "crates/peitho-core/src/pptx_measure_bootstrap.js",
    "crates/peitho-core/src/image_orientation.rs",
];
const HASH_LABEL: &str = "Exporter source hash:";

fn repository_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

fn collect_rust_sources(path: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path)? {
            collect_rust_sources(&entry?.path(), paths)?;
        }
    } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "rs") {
        paths.push(path.to_owned());
    } else {
        return Err(io::Error::other(format!(
            "unexpected source entry: {path:?}"
        )));
    }
    Ok(())
}

fn exporter_source_hash(root: &Path) -> io::Result<String> {
    // Shared render.rs, imagesReady.ts, and labels.rs deliberately stay out.
    // This attestation tracks the PPTX-specific exporter sources.
    let mut paths = Vec::new();
    for directory in RUST_SOURCE_DIRS {
        collect_rust_sources(&root.join(directory), &mut paths)?;
    }
    paths.extend(EXTRA_SOURCES.map(|path| root.join(path)));
    for entry in fs::read_dir(root.join(PAGE_SOURCES))? {
        let entry = entry?;
        let name = entry.file_name().into_string().expect("UTF-8 source path");
        if name.starts_with("pptx") && name.ends_with(".ts") {
            paths.push(entry.path());
        }
    }
    let files = paths
        .iter()
        .map(|path| {
            if !fs::symlink_metadata(path)?.is_file() {
                return Err(io::Error::other(format!("expected regular file: {path:?}")));
            }
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .expect("UTF-8 source path")
                .replace(std::path::MAIN_SEPARATOR, "/");
            Ok((name, fs::read(path)?))
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok(hash_files(
        &files
            .iter()
            .map(|(path, bytes)| (path.as_str(), bytes.as_slice()))
            .collect::<Vec<_>>(),
    ))
}

fn hash_files(files: &[(&str, &[u8])]) -> String {
    let mut files = files.to_vec();
    files.sort_unstable_by_key(|(path, _)| *path);
    let mut hash = Sha256::new();
    for (path, contents) in files {
        for bytes in [path.as_bytes(), contents] {
            hash.update((bytes.len() as u64).to_be_bytes());
            hash.update(bytes);
        }
    }
    let hex: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

fn recorded_hash(text: &str) -> Result<String, String> {
    let mut lines = text.lines().filter(|line| line.starts_with(HASH_LABEL));
    let line = lines.next().ok_or("missing hash line")?;
    if lines.next().is_some() {
        return Err("multiple hash lines".into());
    }
    let hex = line
        .strip_prefix("Exporter source hash: `sha256:")
        .and_then(|value| value.strip_suffix('`'))
        .filter(|hex| {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
        .ok_or("malformed hash value")?;
    Ok(format!("sha256:{hex}"))
}

#[test]
fn pptx_powerpoint_attestation_matches_exporter_sources() {
    let root = repository_root();
    let current = exporter_source_hash(root).expect("hash exporter sources");
    let recorded = fs::read_to_string(root.join(DOCUMENT))
        .map_err(|error| error.to_string())
        .and_then(|text| recorded_hash(&text));
    assert!(
        recorded == Ok(current.clone()),
        "{DOCUMENT}: PowerPoint acceptance attestation is missing or invalid.\n\
         recorded: {recorded:?}\n\
         current: {current}\n\
         Rerun the checklist in {DOCUMENT} on a Mac with PowerPoint, record the outcomes, \
         and only then replace the hash; never update it without rerunning."
    );
}

#[test]
fn hash_tracks_bytes_files_names_and_boundaries() {
    let original: &[(&str, &[u8])] = &[("a", b"bc"), ("d", b"ef")];
    let mutations: &[&[(&str, &[u8])]] = &[
        &[("a", b"bd"), ("d", b"ef")],
        &[("a", b"bc"), ("d", b"ef"), ("g", b"hi")],
        &[("a", b"bc")],
        &[("z", b"bc"), ("d", b"ef")],
        &[("ab", b"c"), ("d", b"ef")],
    ];
    for files in mutations {
        assert_ne!(hash_files(original), hash_files(files), "{files:?}");
    }
    assert_eq!(
        hash_files(original),
        hash_files(&[("d", b"ef"), ("a", b"bc")])
    );
}

#[test]
fn parser_requires_one_well_formed_hash_line() {
    let hash = format!("sha256:{}", "0123456789abcdef".repeat(4));
    let line = format!("{HASH_LABEL} `{hash}`");
    for (text, expected) in [
        ("# Acceptance\n".to_owned(), Err("missing hash line".into())),
        (
            format!("{line}\n{HASH_LABEL} invalid"),
            Err("multiple hash lines".into()),
        ),
        (
            format!("{HASH_LABEL} invalid"),
            Err("malformed hash value".into()),
        ),
        (format!("# Acceptance\r\n{line}\r\nOutcomes\r\n"), Ok(hash)),
    ] {
        assert_eq!(recorded_hash(&text), expected, "{text:?}");
    }
}

#[test]
fn source_set_is_closed_by_kind_and_requires_extra_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let files: &[(&str, &[u8])] = &[
        ("crates/peitho-core/src/pptx/mod.rs", b"rust"),
        ("crates/peitho-core/src/pptx/nested/mod.rs", b"nested"),
        ("crates/peitho/src/cdp/pptx.rs", b"cdp"),
        ("crates/peitho/src/cdp/network.rs", b"network"),
        ("crates/peitho/src/cdp/nested/future.rs", b"future rust"),
        (EXTRA_SOURCES[0], b"bootstrap"),
        (EXTRA_SOURCES[1], b"orientation"),
        ("packages/peitho-present/src/pptxMeasure.ts", b"measure"),
        ("packages/peitho-present/src/pptxFuture.ts", b"future"),
    ];
    for (path, bytes) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fs::write(root.join(PAGE_SOURCES).join("imagesReady.ts"), b"excluded").unwrap();
    fs::write(root.join(PAGE_SOURCES).join("pptxOther.js"), b"excluded").unwrap();
    assert_eq!(exporter_source_hash(root).unwrap(), hash_files(files));
    for directory in RUST_SOURCE_DIRS {
        for name in [".DS_Store", "mod.rs~", "nested/data.bin"] {
            let path = root.join(directory).join(name);
            fs::write(&path, b"unexpected").unwrap();
            let error = exporter_source_hash(root).unwrap_err().to_string();
            assert!(error.contains(name), "{error}");
            fs::remove_file(path).unwrap();
        }
    }
    for path in EXTRA_SOURCES {
        let path = root.join(path);
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(
            exporter_source_hash(root).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        fs::write(path, bytes).unwrap();
    }
    #[cfg(unix)]
    {
        let target = root.join("symlink-target");
        fs::write(&target, b"outside the set").unwrap();
        for (path, bytes) in files {
            let full_path = root.join(path);
            fs::remove_file(&full_path).unwrap();
            std::os::unix::fs::symlink(&target, &full_path).unwrap();
            let error = exporter_source_hash(root).unwrap_err().to_string();
            assert!(error.contains(path), "{error}");
            fs::remove_file(&full_path).unwrap();
            fs::write(full_path, bytes).unwrap();
        }
        for directory in RUST_SOURCE_DIRS {
            let link = root.join(directory).join("linked-directory");
            std::os::unix::fs::symlink(root.join(directory).join("nested"), &link).unwrap();
            let error = exporter_source_hash(root).unwrap_err().to_string();
            assert!(error.contains("linked-directory"), "{error}");
            fs::remove_file(link).unwrap();
        }
    }
}
