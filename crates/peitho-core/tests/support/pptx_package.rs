//! OPC read-back checks with literal contracts independent of exporter code.
//! Shared emitter-based fixtures live in the separate `fixtures` module below.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use zip::ZipArchive;

const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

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

pub fn assert_package_structure(bytes: &[u8]) -> Result<(), String> {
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
        for node in document.descendants().filter(Node::is_element) {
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
    Document::parse(text).map_err(|error| format!("{name}: {error}"))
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

/// Fixtures shared with the later schema and visual checks. Slide emission is
/// deliberately test-local until its own implementation task.
pub mod fixtures {
    use peitho_core::pptx::design::{
        self, Bullet, BulletCharacter, DesignInput, FontPair, FontSize, LayoutInput, ListLevel,
        Name, PageNumberInput, ParagraphIndent, PlaceholderContent, PlaceholderInput, Rect,
        RgbColor, SlideSize, TextAlignment, TextSpacing, TextStyle, TextStyles, ThemeColors,
        ThemeFonts, ThemeInput, Typeface,
    };

    // A real 1x1 RGB PNG, so the fixture can also be opened by desktop renderers.
    const BACKGROUND: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 248, 255, 255, 63,
        0, 5, 254, 2, 254, 13, 239, 70, 184, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    const GROUP: &str = concat!(
        "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>",
        "<p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/>",
        "<a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>"
    );

    pub fn text_style() -> TextStyle {
        TextStyle {
            font_size: FontSize::new(2400).unwrap(),
            color: RgbColor::new(0x12, 0x34, 0x56),
            bold: false,
            italic: false,
            fonts: FontPair {
                latin: Typeface::new("Arial").unwrap(),
                east_asian: Typeface::new("Hiragino Sans").unwrap(),
            },
            alignment: TextAlignment::Left,
            line_spacing: TextSpacing::new(3000).unwrap(),
            space_before: TextSpacing::new(600).unwrap(),
            indent: ParagraphIndent::new(0, 0).unwrap(),
            bullet: Bullet::None,
        }
    }

    pub fn design_input() -> DesignInput {
        let mut title = text_style();
        title.font_size = FontSize::new(4400).unwrap();
        title.bold = true;
        let mut body_styles = TextStyles::new(ListLevel::One, text_style());
        let mut nested = text_style();
        nested.font_size = FontSize::new(2100).unwrap();
        nested.italic = true;
        nested.alignment = TextAlignment::Center;
        nested.line_spacing = TextSpacing::new(2700).unwrap();
        nested.space_before = TextSpacing::new(300).unwrap();
        nested.indent = ParagraphIndent::new(457200, -228600).unwrap();
        nested.bullet = Bullet::Character(BulletCharacter::new('•').unwrap());
        body_styles.add_level(ListLevel::Two, nested).unwrap();
        let mut deepest = text_style();
        deepest.font_size = FontSize::new(1200).unwrap();
        body_styles.add_level(ListLevel::Nine, deepest).unwrap();
        let title = PlaceholderInput {
            name: Name::new("title").unwrap(),
            frame: Rect {
                x: 457200,
                y: 457200,
                width: 11277600,
                height: 914400,
            },
            content: PlaceholderContent::Title(TextStyles::new(ListLevel::One, title)),
        };
        let body = PlaceholderInput {
            name: Name::new("zeta").unwrap(),
            frame: Rect {
                x: 457200,
                y: 1600200,
                width: 11277600,
                height: 4572000,
            },
            content: PlaceholderContent::Body(body_styles),
        };
        let picture = PlaceholderInput {
            name: Name::new("alpha").unwrap(),
            frame: Rect {
                x: 9601200,
                y: 457200,
                width: 914400,
                height: 914400,
            },
            content: PlaceholderContent::Picture,
        };
        DesignInput {
            slide_size: SlideSize::new(12192000, 6858000).unwrap(),
            theme: ThemeInput {
                fonts: ThemeFonts {
                    major: title.content.text_styles().unwrap().levels()[&ListLevel::One]
                        .fonts
                        .clone(),
                    minor: text_style().fonts,
                },
                colors: ThemeColors {
                    dark1: RgbColor::new(0x12, 0x34, 0x56),
                    light1: RgbColor::new(0xff, 0xff, 0xff),
                    dark2: RgbColor::new(0x23, 0x45, 0x67),
                    light2: RgbColor::new(0xee, 0xee, 0xee),
                    accents: [
                        RgbColor::new(0x25, 0x63, 0xeb),
                        RgbColor::new(0x16, 0xa3, 0x4a),
                        RgbColor::new(0xdc, 0x26, 0x26),
                        RgbColor::new(0x7c, 0x3a, 0xed),
                        RgbColor::new(0x08, 0x91, 0xb2),
                        RgbColor::new(0xca, 0x8a, 0x04),
                    ],
                    hyperlink: RgbColor::new(0x25, 0x63, 0xeb),
                    followed_hyperlink: RgbColor::new(0x7c, 0x3a, 0xed),
                },
            },
            first_layout: LayoutInput {
                name: Name::new("Title & Body").unwrap(),
                background_png: Some(BACKGROUND.to_vec()),
                placeholders: vec![title.clone(), body.clone(), picture],
                page_number: Some(PageNumberInput {
                    frame: Rect {
                        x: 10668000,
                        y: 6400800,
                        width: 1066800,
                        height: 228600,
                    },
                    style: text_style(),
                }),
            },
            remaining_layouts: vec![LayoutInput {
                name: Name::new("Body before title").unwrap(),
                background_png: None,
                placeholders: vec![body, title],
                page_number: None,
            }],
        }
    }

    pub fn design_only_package() -> Vec<u8> {
        design::build(&design_input(), |package, _| Ok(package.finish().unwrap())).unwrap()
    }

    /// All slide text inherits its position and styles from the first layout.
    pub fn minimal_package(with_notes: bool) -> Vec<u8> {
        design::build(&design_input(), |mut package, parts| {
            let layout = parts.first_layout();
            let slide = package.add_slide(layout.handle(), |_| {
                let mut shapes = String::new();
                for (placeholder, text) in layout.placeholders().iter().take(2).zip([
                    "Inherited title", "Editable body inheriting layout geometry and text styles.",
                ]) {
                    shapes.push_str(&format!(
                        "<p:sp><p:nvSpPr><p:cNvPr id=\"{}\" name=\"{}\"/><p:cNvSpPr/>",
                        placeholder.index() + 2, placeholder.name().as_str(),
                    ));
                    shapes.push_str(&format!(
                        "<p:nvPr><p:ph type=\"{}\" idx=\"{}\"/></p:nvPr></p:nvSpPr><p:spPr/>",
                        placeholder.kind().as_str(), placeholder.index(),
                    ));
                    shapes.push_str(&format!(
                        "<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>"
                    ));
                }
                format!("<p:cSld><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>")
            });
            if with_notes {
                package.add_notes(slide, |_| format!(
                    "<p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Notes\"/><p:cNvSpPr/><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Speaker notes</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"
                )).unwrap();
            }
            Ok(package.finish().unwrap())
        }).unwrap()
    }

    pub fn save_artifact(name: &str, bytes: &[u8]) {
        if let Some(directory) = std::env::var_os("PPTX_ARTIFACT_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::write(directory.join(name), bytes).unwrap();
        }
    }
}
