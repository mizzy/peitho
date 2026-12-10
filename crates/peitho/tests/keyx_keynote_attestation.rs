use std::{fs, io, path::Path};

#[path = "util/exporter_attestation.rs"]
mod exporter_attestation;

use exporter_attestation::{
    hash_files, hash_sources, keynote_source_paths, recorded_hash, repository_root, HASH_LABEL,
};

const DOCUMENT: &str = "docs/testing/editable-keyx-keynote.md";

fn exporter_source_hash(root: &Path) -> io::Result<String> {
    hash_sources(root, &keynote_source_paths(root)?)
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
