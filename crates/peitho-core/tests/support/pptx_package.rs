//! OPC read-back checks. This module imports no exporter code; contracts are literals only.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use roxmltree::{Document, Node};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const CORE_PROPERTIES: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
    "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" ",
    "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" ",
    "xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    "<dc:creator>Peitho</dc:creator><cp:lastModifiedBy>Peitho</cp:lastModifiedBy>",
    "<dcterms:created xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:created>",
    "<dcterms:modified xsi:type=\"dcterms:W3CDTF\">1980-01-01T00:00:00Z</dcterms:modified>",
    "</cp:coreProperties>"
);

// Literal OPC contracts, deliberately independent of the exporter's enums.
const INTERNAL_TARGET_TYPES: &[(&str, &[&str])] = &[
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide",
        &["application/vnd.openxmlformats-officedocument.presentationml.slide+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout",
        &["application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster",
        &["application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster",
        &["application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
        &["application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme",
        &["application/vnd.openxmlformats-officedocument.theme+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps",
        &["application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps",
        &["application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles",
        &["application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
        &["application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
        &["application/vnd.openxmlformats-package.core-properties+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
        &["application/vnd.openxmlformats-officedocument.extended-properties+xml"],
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
        &["image/png", "image/jpeg", "image/gif"],
    ),
];

const ROOT_RELATIONSHIP_TYPES: &[&str] = &[
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
];

// Unlisted source content types permit no outgoing relationships.
const SOURCE_RELATIONSHIP_TYPES: &[(&str, &[&str])] = &[
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        &[
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/presProps",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/viewProps",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/tableStyles",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster",
        ],
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml",
        &[
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        ],
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml",
        &[
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        ],
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
        &[
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        ],
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml",
        &[
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        ],
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml",
        &[
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
        ],
    ),
];

struct XmlPartRules {
    root: (&'static str, &'static str),
    required: &'static [&'static str],
    lists: &'static [(&'static str, &'static str, &'static str)],
}

fn xml_part_rules(content_type: &str) -> Option<XmlPartRules> {
    let (root, required, lists): (_, &[&str], &[(_, _, _)]) = match content_type {
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml" => (
            (P, "presentation"),
            &[
                "theme",
                "presProps",
                "viewProps",
                "tableStyles",
                "notesMaster",
            ],
            &[
                ("sldMasterIdLst", "sldMasterId", "slideMaster"),
                ("sldIdLst", "sldId", "slide"),
                ("notesMasterIdLst", "notesMasterId", "notesMaster"),
            ],
        ),
        "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml" => (
            (P, "sldMaster"),
            &["theme"],
            &[("sldLayoutIdLst", "sldLayoutId", "slideLayout")],
        ),
        "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml" => {
            ((P, "sldLayout"), &["slideMaster"], &[])
        }
        "application/vnd.openxmlformats-officedocument.presentationml.slide+xml" => {
            ((P, "sld"), &["slideLayout"], &[])
        }
        "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml" => {
            ((P, "notesMaster"), &["theme"], &[])
        }
        "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml" => {
            ((P, "notes"), &["slide", "notesMaster"], &[])
        }
        "application/vnd.openxmlformats-officedocument.theme+xml" => ((A, "theme"), &[], &[]),
        "application/vnd.openxmlformats-officedocument.presentationml.presProps+xml" => {
            ((P, "presentationPr"), &[], &[])
        }
        "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml" => {
            ((P, "viewPr"), &[], &[])
        }
        "application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml" => {
            ((A, "tblStyleLst"), &[], &[])
        }
        "application/vnd.openxmlformats-package.core-properties+xml" => (
            (
                "http://schemas.openxmlformats.org/package/2006/metadata/core-properties",
                "coreProperties",
            ),
            &[],
            &[],
        ),
        "application/vnd.openxmlformats-officedocument.extended-properties+xml" => (
            (
                "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
                "Properties",
            ),
            &[],
            &[],
        ),
        "application/vnd.openxmlformats-package.relationships+xml" => {
            ((RELATIONSHIPS, "Relationships"), &[], &[])
        }
        _ => return None,
    };
    Some(XmlPartRules {
        root,
        required,
        lists,
    })
}

struct Relationship {
    kind: String,
    target: Option<String>,
}

/// Resolve the vendored schemas from the workspace of either including crate.
pub fn schema_root() -> PathBuf {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("including crate must be under workspace/crates");
    let schemas = workspace.join("crates/peitho-core/tests/ooxml-xsd");
    assert!(
        schemas.is_dir(),
        "OOXML schema directory not found: {}",
        schemas.display()
    );
    schemas
}

/// Run structural and XSD checks using peitho-core's vendored schemas.
pub fn assert_package_valid(bytes: &[u8]) -> Result<(), String> {
    assert_package_valid_with(bytes, &schema_root())
}

/// Run both independent checks, retaining diagnostics from each half.
pub fn assert_package_valid_with(bytes: &[u8], schema_root: &Path) -> Result<(), String> {
    let structure = assert_package_structure(bytes);
    let schema = assert_package_xsd_with(bytes, schema_root);
    match (structure, schema) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(structure), Err(schema)) => Err(format!("{structure}\n{schema}")),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
    }
}

/// Validate every XML part offline, independently of the structural checker.
/// Only the byte-pinned core properties have no schema; binary media have no XML.
///
/// Resolves peitho-core's vendored schemas regardless of which crate includes this module.
pub fn assert_package_xsd(bytes: &[u8]) -> Result<(), String> {
    assert_package_xsd_with(bytes, &schema_root())
}

/// Validate with an explicit absolute schema root.
pub fn assert_package_xsd_with(bytes: &[u8], schema_root: &Path) -> Result<(), String> {
    let parts = package_parts(bytes)?;
    let mut failures = Vec::new();
    // Keep checking other parts when content types are malformed or missing.
    // Known binary extensions identify media when its type cannot be read.
    let types = match parse_xml(&parts, "[Content_Types].xml") {
        Ok(types) => Some(types),
        Err(error) => {
            failures.push(error);
            None
        }
    };
    let mut content_types_failed = types.is_none();
    let catalog = url::Url::from_file_path(schema_root.join("catalog.xml"))
        .map_err(|()| format!("schema root must be absolute: {}", schema_root.display()))?;
    let extracted = tempfile::tempdir().map_err(|error| error.to_string())?;
    for (name, bytes) in &parts {
        if name == "[Content_Types].xml" && types.is_none() {
            continue;
        }
        if name == "docProps/core.xml" {
            if bytes == CORE_PROPERTIES.as_bytes() {
                continue;
            }
            failures.push(format!(
                "{name}: core properties differ from the expected literal"
            ));
            continue;
        }
        let extension = name.rsplit_once('.').map(|(_, extension)| extension);
        let absolute_name = format!("/{name}");
        let content_type = types.as_ref().and_then(|types| {
            types
                .root_element()
                .children()
                .find(|node| {
                    node.has_tag_name((CONTENT_TYPES, "Override"))
                        && node.attribute("PartName") == Some(absolute_name.as_str())
                })
                .or_else(|| {
                    types.root_element().children().find(|node| {
                        node.has_tag_name((CONTENT_TYPES, "Default"))
                            && node.attribute("Extension") == extension
                    })
                })
                .and_then(|node| node.attribute("ContentType"))
        });
        if !matches!(extension, Some("xml" | "rels"))
            && (matches!(content_type, Some("image/png" | "image/jpeg" | "image/gif"))
                || (content_types_failed
                    && content_type.is_none()
                    && matches!(extension, Some("png" | "jpeg" | "gif"))))
        {
            continue;
        }
        let document = match parse_xml(&parts, name) {
            Ok(document) => document,
            Err(error) => {
                failures.push(error);
                continue;
            }
        };
        let root = document.root_element();
        let schema = match root.tag_name().namespace() {
            Some(P | A) => "transitional/pml.xsd",
            Some(CONTENT_TYPES) => "opc/opc-contentTypes.xsd",
            Some(RELATIONSHIPS) => "opc/opc-relationships.xsd",
            Some("http://schemas.openxmlformats.org/officeDocument/2006/extended-properties") => {
                "transitional/shared-documentPropertiesExtended.xsd"
            }
            namespace => {
                if name == "[Content_Types].xml" {
                    content_types_failed = true;
                }
                failures.push(format!(
                    "{name}: unrecognized root namespace {namespace:?} on {}",
                    root.tag_name().name()
                ));
                continue;
            }
        };
        let path = extracted.path().join(name);
        if let Err(error) = path
            .parent()
            .ok_or_else(|| std::io::Error::other("XML part has no parent directory"))
            .and_then(std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, bytes))
        {
            failures.push(format!("{name}: cannot extract XML part: {error}"));
            continue;
        }
        let output = Command::new("xmllint")
            .args(["--nonet", "--noout", "--schema"])
            .arg(schema_root.join(schema))
            .arg(&path)
            .env("XML_CATALOG_FILES", catalog.as_str())
            .output()
            .map_err(|error| format!(
                "{name}: cannot run xmllint: {error}. Install libxml2-utils (Ubuntu: sudo apt-get install libxml2-utils). macOS provides /usr/bin/xmllint; Homebrew also offers brew install libxml2."
            ))?;
        let expected_stderr = format!("{} validates\n", path.display());
        // Require both a successful exit and the exact success line: exit 0
        // alone can still skip imports, and stderr alone cannot prove success.
        if !output.status.success() || output.stderr != expected_stderr.as_bytes() {
            if name == "[Content_Types].xml" {
                content_types_failed = true;
            }
            failures.push(format!(
                "{name}: xmllint --nonet --noout --schema {schema} failed ({}):\n{}",
                output.status,
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}

/// Ordered entries and the single test ZIP writer, shared by mutation controls.
#[allow(dead_code)]
pub fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            (file.name().to_owned(), content)
        })
        .collect()
}

#[allow(dead_code)]
pub fn zip_entries(entries: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in entries {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&body).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

#[allow(dead_code)]
pub fn change_xml(bytes: &[u8], name: &str, change: impl FnOnce(&str) -> String) -> Vec<u8> {
    let mut parts = entries(bytes);
    let entry = parts.iter_mut().find(|entry| entry.0 == name).unwrap();
    entry.1 = change(std::str::from_utf8(&entry.1).unwrap()).into_bytes();
    zip_entries(parts)
}

pub fn package_parts(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    // ZipArchive indexes by name and silently collapses duplicates. Count the
    // central-directory records before trusting that index (including ZIP64).
    let mut offset =
        usize::try_from(archive.central_directory_start()).map_err(|error| error.to_string())?;
    let mut records = 0;
    while bytes.get(offset..offset + 4) == Some(b"PK\x01\x02") {
        let header = bytes
            .get(offset..offset + 46)
            .ok_or("truncated ZIP directory")?;
        let variable_length: usize = [28, 30, 32]
            .into_iter()
            .map(|field| usize::from(u16::from_le_bytes([header[field], header[field + 1]])))
            .sum();
        offset += 46 + variable_length;
        if offset > bytes.len() {
            return Err("truncated ZIP directory entry".into());
        }
        records += 1;
    }
    if records != archive.len() {
        return Err("duplicate part name in ZIP directory".into());
    }

    let mut parts = BTreeMap::new();
    let mut part_names = BTreeSet::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = file.name().to_owned();
        if file.is_dir() {
            continue;
        }
        check_part_name(&name)?;
        if !part_names.insert(name.to_ascii_lowercase()) {
            return Err(format!("duplicate part name: {name}"));
        }
        let mut content = Vec::new();
        file.read_to_end(&mut content)
            .map_err(|error| format!("{name}: {error}"))?;
        parts.insert(name, content);
    }
    Ok(parts)
}

pub fn assert_package_structure(bytes: &[u8]) -> Result<(), String> {
    let parts = package_parts(bytes)?;
    let types = parse_xml(&parts, "[Content_Types].xml")?;
    if !types.root_element().has_tag_name((CONTENT_TYPES, "Types")) {
        return Err("invalid content types root".into());
    }
    let mut defaults = BTreeMap::new();
    let mut overrides = BTreeMap::new();
    for node in types.root_element().children().filter(Node::is_element) {
        let content_type = attribute(node, "ContentType")?;
        if content_type.is_empty() {
            return Err("empty content type".into());
        }
        match (node.tag_name().namespace(), node.tag_name().name()) {
            (Some(CONTENT_TYPES), "Default") => {
                let extension = attribute(node, "Extension")?.to_ascii_lowercase();
                if defaults.insert(extension, content_type).is_some() {
                    return Err("duplicate content type Default".into());
                }
            }
            (Some(CONTENT_TYPES), "Override") => {
                let name = attribute(node, "PartName")?
                    .strip_prefix('/')
                    .ok_or("content type Override must be absolute")?;
                check_part_name(name)?;
                if !parts.contains_key(name) {
                    return Err(format!("content type Override names missing part: {name}"));
                }
                if overrides.insert(name, content_type).is_some() {
                    return Err("duplicate content type Override".into());
                }
            }
            _ => return Err("unknown content type element".into()),
        }
    }
    let mut content_types = BTreeMap::new();
    let mut documents = BTreeMap::new();
    for name in parts.keys() {
        if name == "[Content_Types].xml" {
            continue;
        }
        let extension = name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase());
        let content_type = overrides
            .get(name.as_str())
            .or_else(|| {
                extension
                    .as_ref()
                    .and_then(|extension| defaults.get(extension))
            })
            .ok_or_else(|| format!("missing content type: {name}"))?;
        if extension.as_deref() == Some("rels")
            && *content_type != "application/vnd.openxmlformats-package.relationships+xml"
        {
            return Err(format!(
                "invalid relationships content type: {name}: {content_type}"
            ));
        }
        content_types.insert(name.as_str(), *content_type);
        let is_media = content_type.starts_with("image/");
        if extension.as_deref() == Some("rels")
            || (!is_media
                && (extension.as_deref() == Some("xml")
                    || matches!(*content_type, "application/xml" | "text/xml")
                    || content_type.ends_with("+xml")))
        {
            documents.insert(name.as_str(), parse_xml(&parts, name)?);
        }
    }

    if !parts.contains_key("_rels/.rels") {
        return Err("missing root relationships".into());
    }
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut relationships_by_source = BTreeMap::new();
    for name in parts.keys().filter(|name| name.ends_with(".rels")) {
        let source = relationship_source(name)?;
        if !source.is_empty() && !parts.contains_key(&source) {
            return Err(format!("relationship source does not exist: {name}"));
        }
        let allowed_types = if source.is_empty() {
            ROOT_RELATIONSHIP_TYPES
        } else {
            let source_content_type = content_types.get(source.as_str()).ok_or_else(|| {
                format!("relationship source has no content type: {source} (in {name})")
            })?;
            SOURCE_RELATIONSHIP_TYPES
                .iter()
                .find(|(content_type, _)| content_type == source_content_type)
                .map_or(&[][..], |(_, allowed)| *allowed)
        };
        let relationships = &documents[name.as_str()];
        if !relationships
            .root_element()
            .has_tag_name((RELATIONSHIPS, "Relationships"))
        {
            return Err(format!("invalid relationships root: {name}"));
        }
        let mut by_id = BTreeMap::new();
        for node in relationships
            .root_element()
            .children()
            .filter(Node::is_element)
        {
            if !node.has_tag_name((RELATIONSHIPS, "Relationship")) {
                return Err(format!("unknown relationship element: {name}"));
            }
            let id = attribute(node, "Id")?;
            if id.is_empty() {
                return Err(format!("empty relationship id in {name}"));
            }
            if by_id.contains_key(id) {
                return Err(format!("duplicate relationship id in {name}: {id}"));
            }
            let kind = attribute(node, "Type")?;
            if !allowed_types.contains(&kind) {
                return Err(format!(
                    "relationship type not allowed from {source:?}: {kind}"
                ));
            }
            let target = attribute(node, "Target")?;
            if kind == format!("{R}/hyperlink") && node.attribute("TargetMode") != Some("External")
            {
                return Err(format!(
                    "hyperlink relationship requires TargetMode=\"External\" in {name}: {id}"
                ));
            }
            let target = match node.attribute("TargetMode") {
                Some("External") => None,
                None | Some("Internal") => Some(resolve_target(&source, target)?),
                Some(mode) => return Err(format!("unknown relationship target mode: {mode}")),
            };
            if let Some(target) = &target {
                if !parts.contains_key(target) {
                    return Err(format!("missing target from {name}: {target}"));
                }
                if target == "[Content_Types].xml" || target.ends_with(".rels") {
                    return Err(format!("relationship targets OPC infrastructure: {target}"));
                }
                let (_, allowed) = INTERNAL_TARGET_TYPES
                    .iter()
                    .find(|(relationship_type, _)| *relationship_type == kind)
                    .ok_or_else(|| {
                        format!("unsupported internal relationship type in {name}: {kind}")
                    })?;
                let content_type = content_types[target.as_str()];
                if !allowed.contains(&content_type) {
                    return Err(format!(
                        "relationship target content type in {name}: {target} has {content_type}, incompatible with {kind}"
                    ));
                }
                edges
                    .entry(source.clone())
                    .or_default()
                    .push(target.clone());
            }
            by_id.insert(
                id.to_owned(),
                Relationship {
                    kind: kind.to_owned(),
                    target,
                },
            );
        }
        relationships_by_source.insert(source, by_id);
    }

    for kind in ROOT_RELATIONSHIP_TYPES {
        require_one_internal_relationship("_rels/.rels", &relationships_by_source[""], kind)?;
    }
    let office_document = require_one_internal_relationship(
        "_rels/.rels",
        &relationships_by_source[""],
        &format!("{R}/officeDocument"),
    )?;
    let empty_relationships = BTreeMap::new();
    let presentation_relationships = relationships_by_source
        .get(office_document)
        .unwrap_or(&empty_relationships);
    let presentation_masters: BTreeSet<_> = presentation_relationships
        .values()
        .filter(|relationship| relationship.kind == format!("{R}/slideMaster"))
        .filter_map(|relationship| relationship.target.as_deref())
        .collect();
    if presentation_masters.is_empty() {
        return Err(format!(
            "officeDocument has no slideMaster relationship: {office_document}"
        ));
    }
    let presentation_notes_master = require_one_internal_relationship(
        office_document,
        presentation_relationships,
        &format!("{R}/notesMaster"),
    )?;

    let mut slide_ids = BTreeSet::new();
    let mut master_layout_ids = BTreeSet::new();
    let mut slide_master_themes = BTreeSet::new();
    let mut notes_master_themes = BTreeSet::new();
    let mut presentation_themes = Vec::new();
    for (name, document) in &documents {
        let relationships = relationships_by_source
            .get(*name)
            .unwrap_or(&empty_relationships);
        let root = document.root_element();
        let content_type = content_types[name];
        let rules = xml_part_rules(content_type);
        if let Some(rules) = &rules {
            if !root.has_tag_name(rules.root) {
                return Err(format!(
                    "unexpected root in {name}: expected {{{}}}{}, got {{{}}}{}",
                    rules.root.0,
                    rules.root.1,
                    root.tag_name().namespace().unwrap_or_default(),
                    root.tag_name().name(),
                ));
            }
            for kind in rules.required {
                let target =
                    require_one_internal_relationship(name, relationships, &format!("{R}/{kind}"))?;
                match (content_type, *kind) {
                    ("application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml", "theme") => {
                        presentation_themes.push((name, target));
                    }
                    ("application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml", "theme") => {
                        slide_master_themes.insert(target);
                    }
                    ("application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml", "theme") => {
                        notes_master_themes.insert(target);
                    }
                    _ => {}
                }
            }
        }
        let mut listed_relationships = BTreeSet::new();
        let mut nonvisual_ids = BTreeSet::new();
        for node in document.descendants().filter(Node::is_element) {
            if node.has_tag_name((A, "hlinkClick"))
                && node.attribute((R, "id")).is_none_or(str::is_empty)
            {
                return Err(format!("hlinkClick requires a non-empty r:id in {name}"));
            }
            // Shape IDs are unique within a part, across namespace prefixes and
            // non-visual property kinds (including DrawingML pictures).
            if node.tag_name().name() == "cNvPr" && node.tag_name().namespace().is_some() {
                let id = node
                    .attribute("id")
                    .and_then(|value| value.parse::<u32>().ok())
                    .ok_or_else(|| format!("invalid cNvPr id in {name}"))?;
                if !nonvisual_ids.insert(id) {
                    return Err(format!("duplicate cNvPr id in {name}: {id}"));
                }
            }
            for attribute in node
                .attributes()
                .filter(|attribute| attribute.namespace() == Some(R))
            {
                let id = attribute.value();
                let relationship = relationships
                    .get(id)
                    .ok_or_else(|| format!("unresolved relationship in {name}: {id}"))?;
                let expected = match (
                    node.tag_name().namespace(),
                    node.tag_name().name(),
                    attribute.name(),
                ) {
                    // External linked images (a:blip/@r:link) are deliberately
                    // rejected because the exporter never writes them.
                    (Some(A), "blip", "embed" | "link") => Some("image"),
                    (Some(A), "hlinkClick" | "hlinkHover", "id") => Some("hyperlink"),
                    _ => None,
                };
                if let Some(kind) = expected {
                    if relationship.kind != format!("{R}/{kind}")
                        || (kind == "image" && relationship.target.is_none())
                    {
                        return Err(format!(
                            "{} requires {kind} relationship{} in {name}: {id}",
                            node.tag_name().name(),
                            if kind == "image" {
                                " with an internal target"
                            } else {
                                ""
                            },
                        ));
                    }
                }
            }
            if node.tag_name().namespace() != Some(P) {
                continue;
            }
            let tag = node.tag_name().name();
            if tag == "ph"
                && content_type
                    == "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"
            {
                // An omitted type defaults to obj, which is invalid on notes masters.
                let kind = node.attribute("type").unwrap_or("obj");
                if !["hdr", "dt", "sldImg", "body", "ftr", "sldNum"].contains(&kind) {
                    return Err(format!(
                        "invalid notes master placeholder type in {name}: {kind}"
                    ));
                }
            }
            let (kind, list_tag) = match tag {
                "sldId" => ("slide", "sldIdLst"),
                "sldMasterId" => ("slideMaster", "sldMasterIdLst"),
                "sldLayoutId" => ("slideLayout", "sldLayoutIdLst"),
                "notesMasterId" => ("notesMaster", "notesMasterIdLst"),
                _ => continue,
            };
            if !node.parent().is_some_and(|parent| {
                parent.has_tag_name((P, list_tag))
                    && parent.parent() == Some(root)
                    && rules
                        .as_ref()
                        .is_some_and(|rules| rules.lists.contains(&(list_tag, tag, kind)))
            }) {
                return Err(format!("{tag} outside {list_tag} in {name}"));
            }
            let id = node
                .attribute((R, "id"))
                .ok_or_else(|| format!("missing relationship id on {tag} in {name}"))?;
            let relationship = &relationships[id];
            if relationship.kind != format!("{R}/{kind}") || relationship.target.is_none() {
                return Err(format!(
                    "{tag} relationship type in {name}: {}",
                    relationship.kind
                ));
            }
            if !listed_relationships.insert(id) {
                return Err(format!("duplicate {tag} relationship id in {name}: {id}"));
            }
            let (ids, label, range) = match tag {
                "sldId" => (&mut slide_ids, "slide", 256..=2147483647),
                "sldMasterId" | "sldLayoutId" => (
                    &mut master_layout_ids,
                    "master/layout",
                    2147483648..=u32::MAX,
                ),
                _ => continue,
            };
            let id = attribute(node, "id")?
                .parse::<u32>()
                .map_err(|error| format!("invalid {label} id in {name}: {error}"))?;
            if !range.contains(&id) {
                return Err(format!("invalid {label} id in {name}: {id} out of range"));
            }
            if !ids.insert(id) {
                return Err(format!("duplicate {label} id in {name}: {id}"));
            }
        }

        let Some(rules) = rules else { continue };
        if content_type
            == "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"
            && !root.children().any(|list| {
                list.has_tag_name((P, "sldMasterIdLst"))
                    && list
                        .children()
                        .any(|entry| entry.has_tag_name((P, "sldMasterId")))
            })
        {
            return Err(format!(
                "officeDocument has no sldMasterId list entry: {name}"
            ));
        }
        for (list, entry, kind) in rules.lists {
            check_id_list(name, root, relationships, list, entry, kind)?;
        }
        if content_type
            == "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"
            && !root.children().any(|list| {
                list.has_tag_name((P, "sldLayoutIdLst"))
                    && list
                        .children()
                        .any(|entry| entry.has_tag_name((P, "sldLayoutId")))
            })
        {
            return Err(format!(
                "slide master has no sldLayoutId list entry: {name}"
            ));
        }
        if content_type == "application/vnd.openxmlformats-officedocument.presentationml.slide+xml"
        {
            let mut notes = relationships
                .values()
                .filter(|relationship| relationship.kind == format!("{R}/notesSlide"));
            let first = notes.next();
            if notes.next().is_some()
                || first.is_some_and(|relationship| relationship.target.is_none())
            {
                return Err(format!(
                    "expected at most one internal notesSlide relationship in {name}"
                ));
            }
        }
    }

    for name in documents.keys() {
        let relationships = relationships_by_source
            .get(*name)
            .unwrap_or(&empty_relationships);
        match content_types[name] {
            "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml" => {
                let notes_master = require_one_internal_relationship(
                    name,
                    relationships,
                    &format!("{R}/notesMaster"),
                )?;
                if notes_master != presentation_notes_master {
                    return Err(format!(
                        "notes slide does not use the presentation's notes master: {name}"
                    ));
                }
                let slide =
                    require_one_internal_relationship(name, relationships, &format!("{R}/slide"))?;
                if !relationships_by_source
                    .get(slide)
                    .is_some_and(|relationships| {
                        relationships.values().any(|relationship| {
                            relationship.kind == format!("{R}/notesSlide")
                                && relationship.target.as_deref() == Some(*name)
                        })
                    })
                {
                    return Err(format!("nonreciprocal notesSlide relationship in {name}"));
                }
            }
            "application/vnd.openxmlformats-officedocument.presentationml.slide+xml" => {
                for notes in relationships
                    .values()
                    .filter(|relationship| relationship.kind == format!("{R}/notesSlide"))
                {
                    let notes = notes.target.as_deref().unwrap();
                    let slide = require_one_internal_relationship(
                        notes,
                        &relationships_by_source[notes],
                        &format!("{R}/slide"),
                    )?;
                    if slide != *name {
                        return Err(format!("nonreciprocal notesSlide relationship in {name}"));
                    }
                }
            }
            "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml" => {
                let master = require_one_internal_relationship(
                    name,
                    relationships,
                    &format!("{R}/slideMaster"),
                )?;
                let master_relationships = &relationships_by_source[master];
                let listed = documents[master]
                    .root_element()
                    .children()
                    .filter(|node| node.has_tag_name((P, "sldLayoutIdLst")))
                    .flat_map(|node| node.children())
                    .filter(|node| node.has_tag_name((P, "sldLayoutId")))
                    .filter_map(|node| node.attribute((R, "id")))
                    .any(|id| master_relationships[id].target.as_deref() == Some(*name));
                if !listed {
                    return Err(format!("layout is not listed by its slide master: {name}"));
                }
            }
            _ => {}
        }
    }

    for (name, theme) in presentation_themes {
        if !slide_master_themes.contains(theme) {
            return Err(format!(
                "presentation theme is not a slide master theme: {name}"
            ));
        }
    }

    if let Some(theme) = slide_master_themes
        .intersection(&notes_master_themes)
        .next()
    {
        return Err(format!(
            "theme shared by slide master and notes master: {theme}"
        ));
    }

    let mut reached = BTreeSet::new();
    let mut queue = VecDeque::from([String::new()]);
    while let Some(source) = queue.pop_front() {
        if let Some(targets) = edges.get(&source) {
            for target in targets {
                if reached.insert(target.clone()) {
                    queue.push_back(target.clone());
                }
            }
        }
    }
    for name in parts.keys() {
        if name != "[Content_Types].xml" && !name.ends_with(".rels") && !reached.contains(name) {
            return Err(format!("unreachable part: {name}"));
        }
    }
    for (name, content_type) in &content_types {
        match *content_type {
            "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"
                if !presentation_masters.contains(name) =>
            {
                return Err(format!(
                    "slide master is not listed by the presentation: {name}"
                ));
            }
            "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"
                if *name != presentation_notes_master =>
            {
                return Err(format!(
                    "notes master is not listed by the presentation: {name}"
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn require_one_internal_relationship<'a>(
    name: &str,
    relationships: &'a BTreeMap<String, Relationship>,
    kind: &str,
) -> Result<&'a str, String> {
    let mut matching = relationships
        .values()
        .filter(|relationship| relationship.kind == kind);
    let target = matching
        .next()
        .and_then(|relationship| relationship.target.as_deref());
    match (target, matching.next()) {
        (Some(target), None) => Ok(target),
        _ => Err(format!(
            "expected exactly one internal {} relationship in {name}",
            kind.rsplit('/').next().unwrap_or(kind),
        )),
    }
}

fn check_id_list(
    name: &str,
    root: Node<'_, '_>,
    relationships: &BTreeMap<String, Relationship>,
    list: &str,
    entry: &str,
    kind: &str,
) -> Result<(), String> {
    let listed: BTreeSet<_> = root
        .children()
        .filter(|node| node.has_tag_name((P, list)))
        .flat_map(|node| node.children())
        .filter(|node| node.has_tag_name((P, entry)))
        .filter_map(|node| node.attribute((R, "id")))
        .collect();
    let expected: BTreeSet<_> = relationships
        .iter()
        .filter(|(_, relationship)| relationship.kind == format!("{R}/{kind}"))
        .map(|(id, _)| id.as_str())
        .collect();
    if listed != expected {
        return Err(format!(
            "{list} does not match {kind} relationships in {name}"
        ));
    }
    Ok(())
}

fn check_part_name(name: &str) -> Result<(), String> {
    if name.contains(['\\', '#', '?'])
        || name
            .split('/')
            .any(|component| matches!(component, "" | "." | ".."))
    {
        return Err(format!("invalid part name: {name}"));
    }
    Ok(())
}

fn parse_xml<'a>(parts: &'a BTreeMap<String, Vec<u8>>, name: &str) -> Result<Document<'a>, String> {
    let content = parts
        .get(name)
        .ok_or_else(|| format!("missing XML part: {name}"))?;
    let text = std::str::from_utf8(content).map_err(|error| format!("{name}: {error}"))?;
    let document = Document::parse(text).map_err(|error| format!("{name}: {error}"))?;
    // roxmltree consumes the declaration but ignores its encoding. Inspect its
    // raw pseudo-attributes after parsing, preserving quotes and XML whitespace.
    let without_bom = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Some(mut declaration) = without_bom
        .strip_prefix("<?xml")
        .filter(|rest| rest.starts_with([' ', '\t', '\r', '\n']))
    {
        loop {
            declaration = declaration.trim_start();
            if declaration.starts_with("?>") {
                break;
            }
            let invalid_declaration = || format!("{name}: invalid XML declaration");
            let (attribute_name, value) = declaration
                .split_once('=')
                .ok_or_else(invalid_declaration)?;
            let value = value.trim_start();
            let quote = value
                .chars()
                .next()
                .filter(|quote| matches!(quote, '\'' | '"'))
                .ok_or_else(invalid_declaration)?;
            let (value, rest) = value[quote.len_utf8()..]
                .split_once(quote)
                .ok_or_else(invalid_declaration)?;
            if attribute_name.trim_end() == "encoding" && !value.eq_ignore_ascii_case("UTF-8") {
                return Err(format!(
                    "{name}: XML declaration encoding must be UTF-8, got {value:?}"
                ));
            }
            declaration = rest;
        }
    }
    Ok(document)
}

fn attribute<'a>(node: Node<'a, '_>, name: &str) -> Result<&'a str, String> {
    node.attributes()
        .find(|attribute| attribute.namespace().is_none() && attribute.name() == name)
        .map(|attribute| attribute.value())
        .ok_or_else(|| format!("missing {name} on {}", node.tag_name().name()))
}

fn relationship_source(name: &str) -> Result<String, String> {
    if name == "_rels/.rels" {
        return Ok(String::new());
    }
    let (directory, file) = name
        .rsplit_once('/')
        .ok_or_else(|| format!("invalid relationship part: {name}"))?;
    let parent = directory
        .strip_suffix("/_rels")
        .or_else(|| (directory == "_rels").then_some(""))
        .ok_or_else(|| format!("invalid relationship part: {name}"))?;
    // The caller only visits part names ending in .rels.
    let file = &file[..file.len() - ".rels".len()];
    if parent.is_empty() {
        Ok(file.to_owned())
    } else {
        Ok(format!("{parent}/{file}"))
    }
}

fn resolve_target(source: &str, target: &str) -> Result<String, String> {
    // Decode URI escapes before checking dot segments, including encoded '..'.
    let path = target.split('#').next().unwrap_or_default();
    let mut decoded = Vec::new();
    let mut bytes = path.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = bytes.next().and_then(|byte| char::from(byte).to_digit(16));
            let low = bytes.next().and_then(|byte| char::from(byte).to_digit(16));
            match (high, low) {
                (Some(high), Some(low)) => decoded.push((high * 16 + low) as u8),
                _ => return Err(format!("invalid target URI: {target}")),
            }
        } else {
            decoded.push(byte);
        }
    }
    let path = String::from_utf8(decoded).map_err(|error| error.to_string())?;
    if path.contains(['\\', ':', '?', '\0']) || path.starts_with("//") {
        return Err(format!("invalid internal target: {target}"));
    }
    if path.is_empty() {
        return Ok(source.to_owned());
    }
    let mut components: Vec<_> = if path.starts_with('/') {
        Vec::new()
    } else {
        source
            .rsplit_once('/')
            .map(|(parent, _)| parent.split('/').collect())
            .unwrap_or_default()
    };
    for component in path.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                components
                    .pop()
                    .ok_or_else(|| format!("target escapes package root: {target}"))?;
            }
            _ => components.push(component),
        }
    }
    Ok(components.join("/"))
}
