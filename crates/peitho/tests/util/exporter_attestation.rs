use std::{
    fs, io,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

pub const POWERPOINT_RUST_SOURCE_DIRS: [&str; 2] =
    ["crates/peitho-core/src/pptx", "crates/peitho/src/cdp"];
pub const POWERPOINT_PAGE_SOURCES: &str = "packages/peitho-present/src";
pub const POWERPOINT_EXTRA_SOURCES: [&str; 2] = [
    "crates/peitho-core/src/pptx_measure_bootstrap.js",
    "crates/peitho-core/src/image_orientation.rs",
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

pub fn powerpoint_source_paths(root: &Path) -> io::Result<Vec<PathBuf>> {
    // Shared render.rs, imagesReady.ts, and labels.rs deliberately stay out.
    // Both attestations reuse this exact PPTX-specific source set.
    let mut paths = Vec::new();
    for directory in POWERPOINT_RUST_SOURCE_DIRS {
        collect_rust_sources(&root.join(directory), &mut paths)?;
    }
    paths.extend(POWERPOINT_EXTRA_SOURCES.map(|path| root.join(path)));
    for entry in fs::read_dir(root.join(POWERPOINT_PAGE_SOURCES))? {
        let entry = entry?;
        let name = entry.file_name().into_string().expect("UTF-8 source path");
        if name.starts_with("pptx") && name.ends_with(".ts") {
            paths.push(entry.path());
        }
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
