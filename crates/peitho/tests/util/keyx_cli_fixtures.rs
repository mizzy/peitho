use std::{collections::BTreeSet, error::Error, fs, path::Path};

/// These fixtures have at most one image-slot name per deck. Reject a fixture
/// outside that contract rather than accepting any tag declared by a layout.
pub fn picture_slot(root: &Path) -> Result<Option<String>, Box<dyn Error>> {
    let source = fs::read_to_string(root.join("deck.md"))?;
    let frontmatter = peitho_core::parse_frontmatter(&source)?;
    let path = frontmatter
        .settings()
        .layouts()
        .map(|path| root.join(path.as_path()))
        .unwrap_or_else(|| root.join("layouts"));
    let paths = if path.is_dir() {
        fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "html")
            })
            .collect()
    } else if path.is_file() {
        vec![path]
    } else {
        vec![crate::util::workspace_root().join("layouts/title-body-code.html")]
    };
    let mut slots = BTreeSet::new();
    for path in paths {
        let layout = peitho_core::parse_layout("fixture", &fs::read_to_string(path)?)?;
        for slot in layout.slots().values() {
            if slot.accepts == peitho_core::domain::Accepts::Image {
                slots.insert(slot.name.as_str().to_owned());
            }
        }
    }
    if slots.len() > 1 {
        return Err(
            "matrix fixture has multiple image-slot names; supply per-layout expectations".into(),
        );
    }
    Ok(slots.into_iter().next())
}

// Match export_pptx's matrix, including its offline card and note fixtures.
// Expected slide counts follow each path: final, then steps.
pub const MATRIX_ROWS: &[(&str, &str, usize, usize)] = &[
    ("minimal", "examples/minimal/deck.md", 3, 3),
    ("two-column", "examples/two-column/deck.md", 3, 3),
    ("code-emphasis", "examples/code-emphasis/deck.md", 8, 18),
    ("math", "examples/math/deck.md", 3, 3),
    ("image-showcase", "examples/image-showcase/deck.md", 1, 1),
    ("footnotes", "examples/footnotes/deck.md", 4, 4),
    (
        "incremental-reveal",
        "examples/incremental-reveal/deck.md",
        3,
        11,
    ),
    (
        "notes",
        "crates/peitho/tests/fixtures/export-measure/notes.md",
        3,
        4,
    ),
    (
        "mixed",
        "crates/peitho/tests/fixtures/export-measure/mixed.md",
        3,
        3,
    ),
    (
        "cards",
        "crates/peitho/tests/fixtures/export-measure/cards.md",
        2,
        2,
    ),
];

#[path = "../../../peitho-core/tests/support/embed_card_cache_key.rs"]
mod embed_card_cache_key;
#[path = "../../../peitho-core/tests/support/generic_oembed_cache_key.rs"]
mod generic_oembed_cache_key;

fn with_setting(source: &str, key: &str, value: &str) -> String {
    let (settings, body) = source.strip_prefix("---\n").map_or(("", source), |source| {
        source
            .split_once("\n---\n")
            .expect("fixture frontmatter closes")
    });
    let mut settings: Vec<_> = settings
        .lines()
        .filter(|line| !line.starts_with(&format!("{key}:")))
        .collect();
    let setting = format!("{key}: {value}");
    settings.push(&setting);
    format!("---\n{}\n---\n{body}", settings.join("\n"))
}

pub fn matrix_deck(source: &str, mode: &str) -> tempfile::TempDir {
    let source = crate::util::workspace_root().join(source);
    let dir = tempfile::tempdir().unwrap();
    crate::util::copy_deck_dir(source.parent().unwrap(), dir.path());
    let mut markdown = with_setting(&fs::read_to_string(&source).unwrap(), "public_reveal", mode);
    if source.ends_with("incremental-reveal/deck.md") {
        markdown = with_setting(&markdown, "page_numbers", "current");
    }
    fs::write(dir.path().join("deck.md"), markdown).unwrap();
    if source.ends_with("cards.md") {
        seed_card_caches(dir.path());
    }
    dir
}

fn seed_card_caches(root: &Path) {
    let fixtures = crate::util::workspace_root().join("crates/peitho-core/tests/fixtures");
    let cache = root.join(".peitho/embeds-cache");
    fs::create_dir_all(&cache).unwrap();
    for (key, extension, fixture) in [
        (
            embed_card_cache_key::PINNED_BUILTIN_EMBED_CARD_CACHE_KEY,
            "json",
            "x-oembed-response.json",
        ),
        (
            generic_oembed_cache_key::PINNED_GENERIC_OEMBED_JSON_CACHE_KEY,
            "json",
            "youtube-oembed-response.json",
        ),
        (
            generic_oembed_cache_key::PINNED_GENERIC_OEMBED_THUMBNAIL_CACHE_KEY,
            "jpg",
            "youtube-thumbnail.jpg",
        ),
    ] {
        fs::copy(
            fixtures.join(fixture),
            cache.join(format!("{key}.{extension}")),
        )
        .unwrap();
    }
}
