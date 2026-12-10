use std::{fs, io, path::Path};

#[path = "util/exporter_attestation.rs"]
mod exporter_attestation;

use exporter_attestation::{
    hash_files, hash_sources, powerpoint_source_paths, recorded_hash, repository_root, HASH_LABEL,
};

const DOCUMENT: &str = "docs/testing/editable-pptx-powerpoint.md";

fn exporter_source_hash(root: &Path) -> io::Result<String> {
    hash_sources(root, &powerpoint_source_paths(root)?)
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
