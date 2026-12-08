//! Authenticate Apple's unvendored schemas and validate declared types, enums and required fields.
//! No schema closes objects with additionalProperties/unevaluatedProperties: unknown or misspelled
//! keys pass. Reference checks and opening the package in Keynote remain separate acceptance gates.
//!
//! Preset property mappings (schema filenames below are inside SCHEMA_DIRECTORY):
//! - Textbox/Shape/ConnectionLine and ShapeStyle -> Stylesheet.ShapeStyle.ShapeProperties.schema.json
//!   (Stylesheet.ShapeStyle.schema.json description and properties; Stylesheet.schema.json styles).
//! - Paragraph and ParagraphProperties/paragraph_properties -> ParagraphProperties.schema.json;
//!   TextRun and CharacterProperties -> CharacterProperties.schema.json (Paragraph.schema.json and
//!   TextRun.schema.json style descriptions; ParagraphProperties.schema.json/CharacterProperties.schema.json).
//! - ListProperties -> ListProperties.schema.json (its stylesheet lookup description).
//! - Image/Movie and MediaStyle -> Stylesheet.MediaStyle.MediaProperties.schema.json
//!   (Stylesheet.MediaStyle.schema.json description and properties).
//! - Stylesheet ParagraphStyle/CharacterStyle/ListStyle -> their properties $ref, as defined in
//!   Stylesheet.ParagraphStyle.schema.json/Stylesheet.CharacterStyle.schema.json/Stylesheet.ListStyle.schema.json.
//! - Table stylesheet CellStyle/OverallStyle/BodyStrokeStyle/HeaderFooterStrokeStyle -> their properties
//!   $ref: Table.CellProperties.schema.json and Table.VisualProperties.{Overall,BodyStroke,HeaderFooterStroke}Properties.schema.json
//!   (the corresponding Stylesheet.TableStyleCollection.*.schema.json files).
//!
//! These property objects can themselves adopt presets of the same kind. ParagraphProperties.schema.json
//! also defines following_style/list_style string references. Preset.schema.json defines parent
//! inheritance; parent presets are checked against every use kind of their descendants.
//! Other reference sites and presets without a known use fail; no mapping is guessed from field names.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    env,
    error::Error,
    ffi::OsStr,
    fs,
    io::{Cursor, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

use jsonschema::{Draft, Registry, Retrieve, Uri, Validator};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::keyx_package::KeyxPackage;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const URL: &str =
    "https://developer.apple.com/download/files/keynote-interchange-format-json-schema.zip";
const PIN: &str = include_str!("../fixtures/keyx/schema.sha256");
const SCHEMA_DIRECTORY: &str = "KeynoteInterchangeFormat-JSONSchema/";
const BASE_URI: &str = "https://peitho.invalid/KeynoteInterchangeFormat-JSONSchema/";
const OFFLINE_MESSAGE: &str =
    "Keynote schema validation did not run: no verified cached schema and download failed.\n\
While online, warm the cache with:\n\
cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture";

// Serialize the two acquiring tests on a cold cache. Across processes, a
// same-directory temporary file and atomic rename keep readers safe.
static ACQUISITION: Mutex<()> = Mutex::new(());

const SHAPE_PROPERTIES: &str = "Stylesheet.ShapeStyle.ShapeProperties.schema.json";
const PARAGRAPH_PROPERTIES: &str = "ParagraphProperties.schema.json";
const CHARACTER_PROPERTIES: &str = "CharacterProperties.schema.json";
const LIST_PROPERTIES: &str = "ListProperties.schema.json";
const MEDIA_PROPERTIES: &str = "Stylesheet.MediaStyle.MediaProperties.schema.json";
const CELL_PROPERTIES: &str = "Table.CellProperties.schema.json";
const OVERALL_PROPERTIES: &str = "Table.VisualProperties.OverallProperties.schema.json";
const BODY_STROKE_PROPERTIES: &str = "Table.VisualProperties.BodyStrokeProperties.schema.json";
const HEADER_STROKE_PROPERTIES: &str =
    "Table.VisualProperties.HeaderFooterStrokeProperties.schema.json";
const PROPERTY_SCHEMAS: &[&str] = &[
    SHAPE_PROPERTIES,
    PARAGRAPH_PROPERTIES,
    CHARACTER_PROPERTIES,
    LIST_PROPERTIES,
    MEDIA_PROPERTIES,
    CELL_PROPERTIES,
    OVERALL_PROPERTIES,
    BODY_STROKE_PROPERTIES,
    HEADER_STROKE_PROPERTIES,
];

fn property_schema(site: &str, field: &str) -> Option<&'static str> {
    if site == PARAGRAPH_PROPERTIES {
        match field {
            "following_style" => return Some(PARAGRAPH_PROPERTIES),
            "list_style" => return Some(LIST_PROPERTIES),
            _ => {}
        }
    }
    if field != "preset_identifier" {
        return None;
    }
    match site {
        "Textbox.schema.json"
        | "Shape.schema.json"
        | "ConnectionLine.schema.json"
        | "Stylesheet.ShapeStyle.schema.json"
        | SHAPE_PROPERTIES => Some(SHAPE_PROPERTIES),
        "Paragraph.schema.json"
        | "Stylesheet.ParagraphStyle.schema.json"
        | PARAGRAPH_PROPERTIES => Some(PARAGRAPH_PROPERTIES),
        "TextRun.schema.json" | "Stylesheet.CharacterStyle.schema.json" | CHARACTER_PROPERTIES => {
            Some(CHARACTER_PROPERTIES)
        }
        "Stylesheet.ListStyle.schema.json" | LIST_PROPERTIES => Some(LIST_PROPERTIES),
        "Image.schema.json"
        | "Movie.schema.json"
        | "Stylesheet.MediaStyle.schema.json"
        | MEDIA_PROPERTIES => Some(MEDIA_PROPERTIES),
        "Stylesheet.TableStyleCollection.CellStyle.schema.json" | CELL_PROPERTIES => {
            Some(CELL_PROPERTIES)
        }
        "Stylesheet.TableStyleCollection.OverallStyle.schema.json" | OVERALL_PROPERTIES => {
            Some(OVERALL_PROPERTIES)
        }
        "Stylesheet.TableStyleCollection.BodyStrokeStyle.schema.json" | BODY_STROKE_PROPERTIES => {
            Some(BODY_STROKE_PROPERTIES)
        }
        "Stylesheet.TableStyleCollection.HeaderFooterStrokeStyle.schema.json"
        | HEADER_STROKE_PROPERTIES => Some(HEADER_STROKE_PROPERTIES),
        _ => None,
    }
}

fn pointer(parent: &str, key: impl std::fmt::Display) -> String {
    format!(
        "{parent}/{}",
        key.to_string().replace('~', "~0").replace('/', "~1")
    )
}

struct PresetUse {
    identifier: String,
    schema: &'static str,
    location: String,
    named_style: bool,
}

#[derive(Default)]
struct References {
    pending: VecDeque<PresetUse>,
    mapped: BTreeSet<String>,
    unmapped: BTreeSet<String>,
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn authenticate(bytes: &[u8], expected: &str, path: &Path) -> Result<()> {
    let actual = digest(bytes);
    if actual != expected {
        return Err(format!(
            "Keynote schema archive SHA-256 mismatch at {}: expected {expected}, got {actual}. \
             Refusing to use or install it; the pin is unchanged.",
            path.display()
        )
        .into());
    }
    Ok(())
}

fn archive_path(cache_root: &Path, expected: &str) -> PathBuf {
    cache_root.join(expected).join("schema.zip")
}

fn load_archive(
    cache_root: &Path,
    expected: &str,
    download: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let path = archive_path(cache_root, expected);
    match fs::read(&path) {
        Ok(bytes) => {
            // Corruption is a hard failure, never a reason to re-download.
            authenticate(&bytes, expected, &path).map_err(|error| {
                format!("{error}\nDelete {} and rerun:\ncargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture", path.display())
            })?;
            return Ok(bytes);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("read schema cache {}: {error}", path.display()).into()),
    }

    let downloaded = download().map_err(|error| {
        format!(
            "{OFFLINE_MESSAGE}\nURL: {URL}\nCache path: {}\nExpected SHA-256: {expected}\nTransport error: {error}",
            path.display()
        )
    })?;
    let directory = path.parent().expect("the archive has a digest directory");
    fs::create_dir_all(directory)?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(&downloaded)?;
    let bytes = fs::read(temporary.path())?;
    authenticate(&bytes, expected, temporary.path())?;
    // persist replaces an existing file atomically. Competing installers have
    // authenticated the same digest, so either complete archive is acceptable.
    temporary.persist(&path)?;
    Ok(bytes)
}

fn download() -> Result<Vec<u8>> {
    download_with(OsStr::new("curl"))
}

fn download_with(program: &OsStr) -> Result<Vec<u8>> {
    let output = Command::new(program)
        .args([
            "--disable", // Ignore curlrc: it could enable redirects or identifying headers.
            "--proto",
            "=https",
            "--fail",
            "--max-time",
            "30",
            "--silent",
            "--show-error",
            "--output",
            "-",
            URL,
        ])
        .output()
        .map_err(|error| {
            format!(
                "launch curl ({}) failed: {error}",
                Path::new(program).display()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "curl exited with {}; stderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(output.stdout)
}

fn cache_root(repository: &Path, value: Option<&OsStr>) -> Result<PathBuf> {
    if value.is_some_and(OsStr::is_empty) {
        return Err("PEITHO_KEYX_SCHEMA_CACHE must not be empty; unset it for the default or specify a cache directory".into());
    }
    Ok(repository.join(
        value
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(".screenshots/keyx/schema-cache")),
    ))
}

pub fn load_pinned() -> Result<Schemas> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the Peitho crate is inside the workspace");
    let cache_root = cache_root(
        repository,
        env::var_os("PEITHO_KEYX_SCHEMA_CACHE").as_deref(),
    )?;
    let bytes = {
        let _guard = ACQUISITION.lock().map_err(|error| error.to_string())?;
        load_archive(&cache_root, PIN.trim(), download)?
    };
    Schemas::from_archive(&bytes)
}

struct DenyRetrieval;

impl Retrieve for DenyRetrieval {
    fn retrieve(
        &self,
        uri: &Uri<String>,
    ) -> std::result::Result<Value, Box<dyn Error + Send + Sync>> {
        Err(format!(
            "unresolved schema reference {uri}: retrieval outside the archive is prohibited"
        )
        .into())
    }
}

pub struct Schemas {
    presentation: Validator,
    manifest: Validator,
    preset: Validator,
    properties: BTreeMap<&'static str, Validator>,
    documents: BTreeMap<String, Value>,
}

impl Schemas {
    fn from_archive(bytes: &[u8]) -> Result<Self> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))?;
        let mut documents = BTreeMap::new();
        for index in 0..archive.len() {
            let entry = archive.by_index(index)?;
            if !entry.name().ends_with(".json") {
                continue;
            }
            let name = entry
                .name()
                .strip_prefix(SCHEMA_DIRECTORY)
                .filter(|name| !name.contains(['/', '\\']))
                .ok_or_else(|| format!("unexpected schema archive path: {}", entry.name()))?
                .to_owned();
            let schema: Value = serde_json::from_reader(entry)?;
            if documents.insert(name.clone(), schema).is_some() {
                return Err(format!("duplicate schema archive entry: {name}").into());
            }
        }

        let registry = Registry::new()
            .draft(Draft::Draft202012)
            .retrieve_known_draft_meta_schemas(false)
            .retriever(DenyRetrieval)
            .extend(
                documents
                    .iter()
                    .map(|(name, schema)| (format!("{BASE_URI}{name}"), schema)),
            )?
            .prepare()
            .map_err(|error| format!("prepare Keynote schema registry: {error}"))?;
        let compile = |name: &str| -> Result<Validator> {
            let schema = documents
                .get(name)
                .ok_or_else(|| format!("missing schema: {SCHEMA_DIRECTORY}{name}"))?;
            jsonschema::options()
                .with_draft(Draft::Draft202012)
                .with_base_uri(format!("{BASE_URI}{name}"))
                .with_registry(&registry)
                .with_retriever(DenyRetrieval)
                .build(schema)
                .map_err(|error| format!("compile {SCHEMA_DIRECTORY}{name}: {error}").into())
        };
        let presentation = compile("Presentation.schema.json")?;
        let manifest = compile("Manifest.schema.json")?;
        let preset = compile("Preset.schema.json")?;
        // Tiny injected archives need only their own schemas. A missing body
        // schema is an error when a package actually needs that mapping.
        let properties = PROPERTY_SCHEMAS
            .iter()
            .copied()
            .filter(|name| documents.contains_key(*name))
            .map(|name| Ok((name, compile(name)?)))
            .collect::<Result<_>>()?;
        drop(registry);
        Ok(Self {
            presentation,
            manifest,
            preset,
            properties,
            documents,
        })
    }

    // Follow Apple's schema edges, not emitter types or guessed JSON paths.
    // Walking all branches is sufficient for discovery: package validation
    // has already checked the unions; only properties actually present descend.
    fn schema_sites(
        &self,
        value: &Value,
        schema: &Value,
        resource: &str,
        location: &str,
        visited: &mut BTreeSet<(String, String)>,
        sites: &mut BTreeMap<String, BTreeSet<&'static str>>,
    ) {
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            if visited.insert((reference.to_owned(), location.to_owned())) {
                if let Some(target) = self.documents.get(reference) {
                    self.schema_sites(value, target, reference, location, visited, sites);
                }
            }
        }
        if let (Some(object), Some(properties)) = (
            value.as_object(),
            schema.get("properties").and_then(Value::as_object),
        ) {
            for (field, child_schema) in properties {
                if let Some(child) = object.get(field) {
                    let child_location = pointer(location, field);
                    if let Some(kind) = property_schema(resource, field) {
                        sites
                            .entry(child_location.clone())
                            .or_default()
                            .insert(kind);
                    }
                    self.schema_sites(
                        child,
                        child_schema,
                        resource,
                        &child_location,
                        visited,
                        sites,
                    );
                }
            }
        }
        if let (Some(items), Some(item_schema)) = (value.as_array(), schema.get("items")) {
            for (index, item) in items.iter().enumerate() {
                self.schema_sites(
                    item,
                    item_schema,
                    resource,
                    &pointer(location, index),
                    visited,
                    sites,
                );
            }
        }
        for keyword in ["oneOf", "anyOf", "allOf"] {
            if let Some(branches) = schema.get(keyword).and_then(Value::as_array) {
                for branch in branches {
                    self.schema_sites(value, branch, resource, location, visited, sites);
                }
            }
        }
    }

    fn references(&self, value: &Value, schema: &str, location: &str, references: &mut References) {
        let mut sites = BTreeMap::new();
        self.schema_sites(
            value,
            &self.documents[schema],
            schema,
            location,
            &mut BTreeSet::new(),
            &mut sites,
        );
        fn walk(
            value: &Value,
            location: &str,
            sites: &BTreeMap<String, BTreeSet<&'static str>>,
            references: &mut References,
        ) {
            match value {
                Value::Object(object) => {
                    for (field, child) in object {
                        let location = pointer(location, field);
                        if let Some(identifier) = child.as_str() {
                            if let Some(kinds) = sites.get(&location) {
                                references.mapped.insert(location.clone());
                                for schema in kinds {
                                    references.pending.push_back(PresetUse {
                                        identifier: identifier.to_owned(),
                                        schema,
                                        location: location.clone(),
                                        named_style: field != "preset_identifier",
                                    });
                                }
                            } else if field == "preset_identifier" {
                                references.unmapped.insert(location.clone());
                            }
                        } else if field == "preset_identifier" {
                            references.unmapped.insert(location.clone());
                        }
                        walk(child, &location, sites, references);
                    }
                }
                Value::Array(items) => {
                    for (index, child) in items.iter().enumerate() {
                        walk(child, &pointer(location, index), sites, references);
                    }
                }
                _ => {}
            }
        }
        walk(value, location, &sites, references);
    }

    fn validate_preset_bodies(&self, package: &KeyxPackage) -> Result<()> {
        let presets = package
            .presets
            .as_array()
            .expect("preset array was checked");
        let mut targets = BTreeMap::new();
        for (index, preset) in presets.iter().enumerate() {
            let id = preset["identifier"]
                .as_str()
                .expect("Preset.schema.json checked the identifier");
            if targets.insert(id, index).is_some() {
                return Err(
                    format!("presets.json#/{index}/identifier: duplicate preset {id:?}").into(),
                );
            }
        }
        let mut references = References::default();
        self.references(
            &package.main,
            "Presentation.schema.json",
            "main.json#",
            &mut references,
        );
        let mut checked = BTreeSet::new();
        while let Some(mut reference) = references.pending.pop_front() {
            if reference.named_style && !targets.contains_key(reference.identifier.as_str()) {
                let collection = if reference.schema == LIST_PROPERTIES {
                    "list_styles"
                } else {
                    "paragraph_styles"
                };
                if let Some(styles) = package
                    .main
                    .pointer(&format!("/stylesheet/{collection}"))
                    .and_then(Value::as_array)
                {
                    // Apple's ParagraphProperties description specifies identifiers before names.
                    if let Some(style) = styles
                        .iter()
                        .find(|s| s["preset_identifier"] == reference.identifier)
                        .or_else(|| styles.iter().find(|s| s["name"] == reference.identifier))
                    {
                        if let Some(id) = style["preset_identifier"].as_str() {
                            reference.identifier = id.to_owned();
                        } else {
                            // Inline style properties were validated by Presentation.schema.json.
                            continue;
                        }
                    }
                }
            }
            let index = *targets.get(reference.identifier.as_str()).ok_or_else(|| {
                format!(
                    "{}: missing preset {:?}",
                    reference.location, reference.identifier
                )
            })?;
            if !checked.insert((index, reference.schema)) {
                continue;
            }
            let location = format!("presets.json#/{index}/properties");
            let validator = self
                .properties
                .get(reference.schema)
                .ok_or_else(|| format!("missing preset properties schema: {}", reference.schema))?;
            let errors = validation_errors(validator, &location, &presets[index]["properties"]);
            if !errors.is_empty() {
                return Err(errors.join("\n").into());
            }
            self.references(
                &presets[index]["properties"],
                reference.schema,
                &location,
                &mut references,
            );
            if let Some(parent) = presets[index]["parent_identifier"].as_str() {
                references.pending.push_back(PresetUse {
                    identifier: parent.to_owned(),
                    schema: reference.schema,
                    location: format!("presets.json#/{index}/parent_identifier"),
                    named_style: false,
                });
            }
        }
        // A body can have several kinds. A reference discovered by any of
        // them is known, even if another kind leaves that key open-world.
        if let Some(location) = references.unmapped.difference(&references.mapped).next() {
            return Err(
                format!("{location}: no known preset mapping for this reference site").into(),
            );
        }
        for (index, preset) in presets.iter().enumerate() {
            if !checked.iter().any(|(target, _)| *target == index) {
                return Err(format!(
                    "presets.json#/{index}: preset {} is never referenced from a known use",
                    preset["identifier"]
                )
                .into());
            }
        }
        Ok(())
    }

    pub fn validate(&self, package: &KeyxPackage) -> Result<()> {
        let mut errors = Vec::new();
        let mut check = |validator: &Validator, file: &str, pointer: &str, value: &Value| {
            errors.extend(validation_errors(
                validator,
                &format!("{file}#{pointer}"),
                value,
            ));
        };
        check(&self.presentation, "main.json", "", &package.main);
        check(&self.manifest, "manifest.json", "", &package.manifest);
        for (index, preset) in package
            .presets
            .as_array()
            .ok_or("presets.json#: expected an array of presets")?
            .iter()
            .enumerate()
        {
            check(&self.preset, "presets.json", &format!("/{index}"), preset);
        }
        if errors.is_empty() {
            self.validate_preset_bodies(package)
        } else {
            Err(errors.join("\n").into())
        }
    }
}

fn validation_errors(validator: &Validator, location: &str, value: &Value) -> Vec<String> {
    validator
        .iter_errors(value)
        .map(|error| {
            format!(
                "{location}{}: {error} (schema: {})",
                error.instance_path(),
                error
                    .absolute_keyword_location()
                    .expect("schemas have an absolute base URI")
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zip::{write::SimpleFileOptions, ZipWriter};

    #[test]
    fn keyx_schema_cache_path_resolution() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let repository = directory.path().join("checkout");
        assert_eq!(
            cache_root(&repository, None)?,
            repository.join(".screenshots/keyx/schema-cache")
        );
        assert_eq!(
            cache_root(&repository, Some(OsStr::new("relative-cache")))?,
            repository.join("relative-cache")
        );
        let shared = directory.path().join("shared-cache");
        assert_eq!(cache_root(&repository, Some(shared.as_os_str()))?, shared);
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_empty_environment_value_is_rejected() {
        let error = cache_root(Path::new(env!("CARGO_MANIFEST_DIR")), Some(OsStr::new("")))
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("PEITHO_KEYX_SCHEMA_CACHE must not be empty"),
            "{error}"
        );
    }

    #[test]
    fn keyx_schema_download_missing_curl_is_a_transport_error() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let program = directory.path().join("missing-curl");
        let error = download_with(program.as_os_str()).unwrap_err().to_string();
        assert!(error.contains("launch curl"), "{error}");
        assert!(error.contains(&program.display().to_string()), "{error}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn keyx_schema_download_curl_arguments_and_output() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir()?;
        let program = directory.path().join("curl");
        fs::write(&program, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n")?;
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700))?;
        let bytes = download_with(program.as_os_str())?;
        assert_eq!(String::from_utf8(bytes)?, format!(
            "--disable\n--proto\n=https\n--fail\n--max-time\n30\n--silent\n--show-error\n--output\n-\n{URL}\n"
        ));
        fs::write(
            &program,
            "#!/bin/sh\nprintf '%s\\n' 'injected curl stderr' >&2\nexit 22\n",
        )?;
        let error = download_with(program.as_os_str()).unwrap_err().to_string();
        assert!(error.contains("22"), "{error}");
        assert!(error.contains("injected curl stderr"), "{error}");
        Ok(())
    }

    // These are our own tiny schemas. Cache-injection tests never acquire or
    // copy Apple's material, and never use the developer's real cache.
    fn synthetic_archive(presentation: Value, omit: Option<&str>) -> Result<Vec<u8>> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, schema) in [
            ("Presentation.schema.json", presentation),
            ("Manifest.schema.json", json!({"type": "object"})),
            ("Preset.schema.json", json!({"type": "object"})),
        ] {
            if Some(name) != omit {
                archive.start_file(
                    format!("{SCHEMA_DIRECTORY}{name}"),
                    SimpleFileOptions::default(),
                )?;
                archive.write_all(&serde_json::to_vec(&schema)?)?;
            }
        }
        Ok(archive.finish()?.into_inner())
    }

    #[test]
    fn keyx_schema_cache_cold_download_failure() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let expected = PIN.trim();
        let error = load_archive(directory.path(), expected, || {
            Err("injected transport failure".into())
        })
        .unwrap_err()
        .to_string();
        assert_eq!(error, format!(
            "Keynote schema validation did not run: no verified cached schema and download failed.\n\
             While online, warm the cache with:\n\
             cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture\n\
             URL: {URL}\nCache path: {}\nExpected SHA-256: {expected}\nTransport error: injected transport failure",
            archive_path(directory.path(), expected).display()
        ));
        assert!(!archive_path(directory.path(), expected).exists());
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_warm_without_download() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let bytes = synthetic_archive(json!({}), None)?;
        let expected = digest(&bytes);
        assert_eq!(
            load_archive(directory.path(), &expected, || Ok(bytes.clone()))?,
            bytes
        );
        assert_eq!(
            load_archive(directory.path(), &expected, || panic!(
                "warm cache downloaded"
            ))?,
            bytes
        );
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_corruption_fails_without_download() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let bytes = synthetic_archive(json!({}), None)?;
        let expected = digest(&bytes);
        load_archive(directory.path(), &expected, || Ok(bytes))?;
        let path = archive_path(directory.path(), &expected);
        fs::write(&path, b"corrupted cache")?;
        let error = load_archive(directory.path(), &expected, || {
            panic!("corrupt cache downloaded")
        })
        .unwrap_err()
        .to_string();
        assert!(error.contains("SHA-256 mismatch"), "{error}");
        assert!(error.contains(&expected), "{error}");
        assert!(error.contains(&digest(b"corrupted cache")), "{error}");
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(
            error.contains(&format!("Delete {}", path.display())),
            "{error}"
        );
        assert!(error.contains("cargo test -p peitho --test export_keyx keyx_schema_warm_cache -- --exact --nocapture"), "{error}");
        assert_eq!(fs::read(path)?, b"corrupted cache");
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_fresh_hash_mismatch_installs_nothing() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let expected = PIN.trim();
        let error = load_archive(directory.path(), expected, || {
            Ok(b"changed archive".to_vec())
        })
        .unwrap_err()
        .to_string();
        assert!(error.contains("SHA-256 mismatch"), "{error}");
        assert!(error.contains(expected), "{error}");
        assert!(error.contains(&digest(b"changed archive")), "{error}");
        let path = archive_path(directory.path(), expected);
        assert!(!path.exists());
        assert!(fs::read_dir(path.parent().unwrap())?.next().is_none());
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_missing_reference_fails() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let bytes = synthetic_archive(json!({"$ref": "Missing.schema.json"}), None)?;
        let bytes = load_archive(directory.path(), &digest(&bytes), || Ok(bytes.clone()))?;
        let error = Schemas::from_archive(&bytes)
            .err()
            .ok_or("unresolved reference accepted")?
            .to_string();
        assert!(
            error.contains(&format!("{BASE_URI}Missing.schema.json")),
            "{error}"
        );
        assert!(
            error.contains("retrieval outside the archive is prohibited"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_missing_validation_target_fails() -> Result<()> {
        for name in [
            "Presentation.schema.json",
            "Manifest.schema.json",
            "Preset.schema.json",
        ] {
            let directory = tempfile::tempdir()?;
            let bytes = synthetic_archive(json!({}), Some(name))?;
            let bytes = load_archive(directory.path(), &digest(&bytes), || Ok(bytes.clone()))?;
            let error = Schemas::from_archive(&bytes)
                .err()
                .ok_or("missing schema accepted")?
                .to_string();
            assert!(
                error.contains(&format!("missing schema: {SCHEMA_DIRECTORY}{name}")),
                "{error}"
            );
        }
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_external_reference_is_not_fetched() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let url = format!("http://{}/external.schema.json", listener.local_addr()?);
        let bytes = synthetic_archive(json!({"$ref": url}), None)?;
        let bytes = load_archive(directory.path(), &digest(&bytes), || Ok(bytes.clone()))?;
        let error = Schemas::from_archive(&bytes)
            .err()
            .ok_or("external reference accepted")?
            .to_string();
        assert!(error.contains(&url), "{error}");
        assert!(
            error.contains("retrieval outside the archive is prohibited"),
            "{error}"
        );
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        Ok(())
    }

    #[test]
    fn keyx_schema_cache_concurrent_installation() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let bytes = synthetic_archive(json!({}), None)?;
        let expected = digest(&bytes);
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let installers: Vec<_> = (0..2)
                .map(|_| {
                    scope.spawn(|| {
                        load_archive(directory.path(), &expected, || {
                            barrier.wait();
                            Ok(bytes.clone())
                        })
                        .unwrap()
                    })
                })
                .collect();
            for installer in installers {
                assert_eq!(installer.join().unwrap(), bytes);
            }
        });
        assert_eq!(fs::read(archive_path(directory.path(), &expected))?, bytes);
        assert_eq!(fs::read_dir(directory.path().join(expected))?.count(), 1);
        Ok(())
    }
}
