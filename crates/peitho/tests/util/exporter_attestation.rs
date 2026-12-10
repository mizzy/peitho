use std::{
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

pub const SHARED_RUST_SOURCE_DIRS: [&str; 2] = [
    "crates/peitho-core/src/export/measured",
    "crates/peitho/src/cdp",
];
pub const POWERPOINT_SOURCES: &str = "crates/peitho-core/src/pptx";
pub const KEYNOTE_SOURCES: &str = "crates/peitho-core/src/keyx";
pub const PAGE_SOURCE_DIR: &str = "packages/peitho-present/src";
pub const SHARED_PAGE_SOURCES: [&str; 3] = [
    "packages/peitho-present/src/exportMeasure.ts",
    "packages/peitho-present/src/exportCapture.ts",
    "packages/peitho-present/src/exportLineBoxes.ts",
];
pub const SHARED_EXTRA_SOURCES: [&str; 2] = [
    "crates/peitho-core/src/export_measure_bootstrap.js",
    "crates/peitho-core/src/image_orientation.rs",
];
pub const KEYNOTE_EXTRA_SOURCES: [&str; 3] = [
    "crates/peitho/src/export_keyx.rs",
    "scripts/keyx-keynote-check.sh",
    "scripts/keyx-keynote-check.swift",
];
pub const HASH_LABEL: &str = "Exporter source hash:";

pub fn repository_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

pub fn collect_rust_sources(path: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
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

fn regular_file(path: &Path) -> io::Result<PathBuf> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other(format!("expected regular file: {path:?}")));
    }
    Ok(path.to_owned())
}

pub fn shared_source_paths(root: &Path) -> io::Result<Vec<PathBuf>> {
    // render.rs, labels.rs, imagesReady.ts and generated artifacts deliberately
    // stay outside the attested set. Each emitter adds only its own sources.
    let mut paths = Vec::new();
    for directory in SHARED_RUST_SOURCE_DIRS {
        collect_rust_sources(&root.join(directory), &mut paths)?;
    }
    for entry in fs::read_dir(root.join(PAGE_SOURCE_DIR))? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| io::Error::other(format!("non-UTF-8 source path: {path:?}")))?;
        if name.starts_with("export")
            && name.ends_with(".ts")
            && !SHARED_PAGE_SOURCES
                .iter()
                .any(|known| path == root.join(known))
        {
            return Err(io::Error::other(format!(
                "unlisted export measurement source: {path:?}"
            )));
        }
    }
    for path in SHARED_PAGE_SOURCES.into_iter().chain(SHARED_EXTRA_SOURCES) {
        paths.push(regular_file(&root.join(path))?);
    }
    Ok(paths)
}

pub fn powerpoint_source_paths(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = shared_source_paths(root)?;
    collect_rust_sources(&root.join(POWERPOINT_SOURCES), &mut paths)?;
    Ok(paths)
}

pub fn keynote_source_paths(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = shared_source_paths(root)?;
    collect_rust_sources(&root.join(KEYNOTE_SOURCES), &mut paths)?;
    for path in KEYNOTE_EXTRA_SOURCES {
        paths.push(regular_file(&root.join(path))?);
    }
    Ok(paths)
}

pub fn hash_sources(root: &Path, paths: &[PathBuf]) -> io::Result<String> {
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

pub fn hash_files(files: &[(&str, &[u8])]) -> String {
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

pub fn recorded_hash(text: &str) -> Result<String, String> {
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

#[cfg(test)]
mod source_tests {
    use super::*;

    fn fixture(root: &Path) -> Vec<(&'static str, &'static [u8])> {
        let mut files = vec![
            (
                "crates/peitho-core/src/export/measured/mod.rs",
                b"shared".as_slice(),
            ),
            (
                "crates/peitho-core/src/export/measured/nested/script.rs",
                b"script",
            ),
            ("crates/peitho/src/cdp/mod.rs", b"cdp"),
            ("crates/peitho/src/cdp/nested/future.rs", b"nested cdp"),
            ("crates/peitho-core/src/pptx/mod.rs", b"powerpoint"),
            (
                "crates/peitho-core/src/pptx/nested/future.rs",
                b"nested powerpoint",
            ),
            ("crates/peitho-core/src/keyx/mod.rs", b"keynote"),
            (
                "crates/peitho-core/src/keyx/nested/future.rs",
                b"nested keynote",
            ),
        ];
        files.extend(SHARED_PAGE_SOURCES.map(|path| (path, b"page".as_slice())));
        files.extend(SHARED_EXTRA_SOURCES.map(|path| (path, b"extra".as_slice())));
        files.extend(KEYNOTE_EXTRA_SOURCES.map(|path| (path, b"keynote extra".as_slice())));
        for (path, bytes) in &files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        files
    }
    fn hashes(root: &Path) -> (String, String) {
        (
            hash_sources(root, &powerpoint_source_paths(root).unwrap()).unwrap(),
            hash_sources(root, &keynote_source_paths(root).unwrap()).unwrap(),
        )
    }

    #[test]
    fn positive_unions_track_every_selected_file_and_only_the_own_emitter() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let files = fixture(root);
        let original = hashes(root);
        let shared = shared_source_paths(root).unwrap();
        for (path, bytes) in files {
            let path = root.join(path);
            fs::write(&path, b"changed").unwrap();
            let changed = hashes(root);
            let is_shared = shared.contains(&path);
            assert_eq!(
                changed.0 != original.0,
                is_shared || path.starts_with(root.join(POWERPOINT_SOURCES)),
                "{path:?}"
            );
            assert_eq!(
                changed.1 != original.1,
                is_shared
                    || path.starts_with(root.join(KEYNOTE_SOURCES))
                    || KEYNOTE_EXTRA_SOURCES
                        .iter()
                        .any(|extra| path == root.join(extra)),
                "{path:?}"
            );
            fs::write(path, bytes).unwrap();
        }
    }

    #[test]
    fn recursive_discovery_tracks_add_remove_and_rename() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture(root);
        let original = hashes(root);
        for directory in SHARED_RUST_SOURCE_DIRS
            .into_iter()
            .chain([POWERPOINT_SOURCES, KEYNOTE_SOURCES])
        {
            let added = root.join(directory).join("nested/added.rs");
            let renamed = root.join(directory).join("renamed.rs");
            fs::write(&added, b"new source").unwrap();
            let with_added = hashes(root);
            assert_eq!(with_added.0 != original.0, directory != KEYNOTE_SOURCES);
            assert_eq!(with_added.1 != original.1, directory != POWERPOINT_SOURCES);
            fs::rename(&added, &renamed).unwrap();
            let with_renamed = hashes(root);
            assert_eq!(with_added.0 != with_renamed.0, directory != KEYNOTE_SOURCES);
            assert_eq!(
                with_added.1 != with_renamed.1,
                directory != POWERPOINT_SOURCES
            );
            fs::remove_file(renamed).unwrap();
            assert_eq!(hashes(root), original);
        }
    }

    #[test]
    fn removing_or_renaming_an_unselected_emitter_does_not_break_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture(root);
        let original = hashes(root);
        let pptx = root.join(POWERPOINT_SOURCES);
        let renamed = root.join("renamed-emitter");
        fs::rename(&pptx, &renamed).unwrap();
        assert_eq!(
            hash_sources(root, &keynote_source_paths(root).unwrap()).unwrap(),
            original.1
        );
        fs::remove_dir_all(renamed).unwrap();
        assert_eq!(
            hash_sources(root, &keynote_source_paths(root).unwrap()).unwrap(),
            original.1
        );
        fs::create_dir_all(&pptx).unwrap();
        fs::write(pptx.join("mod.rs"), b"emitter").unwrap();
        fs::remove_dir_all(root.join(KEYNOTE_SOURCES)).unwrap();
        assert!(powerpoint_source_paths(root).is_ok());
    }

    #[test]
    fn page_inventory_requires_explicit_review_of_future_export_files() {
        let root = repository_root();
        assert!(shared_source_paths(root).is_ok());
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        let future = dir.path().join(PAGE_SOURCE_DIR).join("exportFuture.ts");
        fs::write(&future, b"future source").unwrap();
        for discover in [powerpoint_source_paths, keynote_source_paths] {
            assert!(discover(dir.path())
                .unwrap_err()
                .to_string()
                .contains("unlisted export measurement source"));
        }
    }

    #[test]
    fn unselected_sources_and_records_do_not_change_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture(root);
        let original = hashes(root);
        for path in [
            "crates/peitho-core/src/render.rs",
            "crates/peitho/src/labels.rs",
            "packages/peitho-present/src/imagesReady.ts",
            "packages/peitho-present/src/otherExport.ts",
            "docs/testing/editable-keyx-keynote.md",
            "docs/testing/editable-pptx-powerpoint.md",
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"outside the set").unwrap();
        }
        assert_eq!(hashes(root), original);
    }

    #[test]
    fn discovery_requires_regular_extras_and_page_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture(root);
        for path in SHARED_EXTRA_SOURCES
            .into_iter()
            .chain(SHARED_PAGE_SOURCES)
            .chain(KEYNOTE_EXTRA_SOURCES)
        {
            let full = root.join(path);
            let bytes = fs::read(&full).unwrap();
            fs::remove_file(&full).unwrap();
            assert_eq!(
                keynote_source_paths(root).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
            fs::create_dir(&full).unwrap();
            assert!(keynote_source_paths(root)
                .unwrap_err()
                .to_string()
                .contains("expected regular file"));
            fs::remove_dir(&full).unwrap();
            fs::write(full, bytes).unwrap();
        }
    }

    #[test]
    fn discovery_rejects_unexpected_entries() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fixture(root);
        for directory in SHARED_RUST_SOURCE_DIRS
            .into_iter()
            .chain([POWERPOINT_SOURCES, KEYNOTE_SOURCES])
        {
            for name in [".DS_Store", "mod.rs~", "nested/data.bin"] {
                let path = root.join(directory).join(name);
                fs::write(&path, b"unexpected").unwrap();
                let result = if directory == KEYNOTE_SOURCES {
                    keynote_source_paths(root)
                } else {
                    powerpoint_source_paths(root)
                };
                assert!(result.unwrap_err().to_string().contains(name));
                fs::remove_file(path).unwrap();
            }
        }
    }

    #[test]
    #[cfg(unix)]
    fn discovery_rejects_file_and_directory_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let files = fixture(root);
        let target = root.join("symlink-target");
        fs::write(&target, b"outside").unwrap();
        for (path, bytes) in files {
            let full = root.join(path);
            fs::remove_file(&full).unwrap();
            std::os::unix::fs::symlink(&target, &full).unwrap();
            let result = if full.starts_with(root.join(POWERPOINT_SOURCES)) {
                powerpoint_source_paths(root)
            } else {
                keynote_source_paths(root)
            };
            assert!(result.unwrap_err().to_string().contains(path));
            fs::remove_file(&full).unwrap();
            fs::write(full, bytes).unwrap();
        }
        for directory in SHARED_RUST_SOURCE_DIRS
            .into_iter()
            .chain([POWERPOINT_SOURCES, KEYNOTE_SOURCES])
        {
            let link = root.join(directory).join("linked-directory");
            std::os::unix::fs::symlink(root.join(directory).join("nested"), &link).unwrap();
            let result = if directory == KEYNOTE_SOURCES {
                keynote_source_paths(root)
            } else {
                powerpoint_source_paths(root)
            };
            assert!(result.unwrap_err().to_string().contains("linked-directory"));
            fs::remove_file(link).unwrap();
        }
    }

    #[test]
    fn hashing_is_independent_of_discovery_order() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        for discover in [powerpoint_source_paths, keynote_source_paths] {
            let mut paths = discover(dir.path()).unwrap();
            let original = hash_sources(dir.path(), &paths).unwrap();
            paths.reverse();
            assert_eq!(hash_sources(dir.path(), &paths).unwrap(), original);
        }
    }
}
