//! OPC read-back checks. This module deliberately imports no exporter code.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};
use zip::ZipArchive;

const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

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
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|error| error.to_string())?;
        let name = file.name().to_owned();
        if file.is_dir() {
            continue;
        }
        check_part_name(&name)?;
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
    for name in parts
        .keys()
        .filter(|name| name.as_str() != "[Content_Types].xml")
    {
        let extension = name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase());
        if !overrides.contains_key(name.as_str())
            && !extension.is_some_and(|extension| defaults.contains_key(&extension))
        {
            return Err(format!("missing content type: {name}"));
        }
    }

    if !parts.contains_key("_rels/.rels") {
        return Err("missing root relationships".into());
    }
    let mut edges: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in parts.keys().filter(|name| name.ends_with(".rels")) {
        let source = relationship_source(name)?;
        if !source.is_empty() && !parts.contains_key(&source) {
            return Err(format!("relationship source does not exist: {name}"));
        }
        let relationships = parse_xml(&parts, name)?;
        if !relationships
            .root_element()
            .has_tag_name((RELATIONSHIPS, "Relationships"))
        {
            return Err(format!("invalid relationships root: {name}"));
        }
        let mut ids = BTreeSet::new();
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
            if !ids.insert(id) {
                return Err(format!("duplicate relationship id in {name}: {id}"));
            }
            attribute(node, "Type")?;
            let target = attribute(node, "Target")?;
            match node.attribute("TargetMode") {
                Some("External") => continue,
                None | Some("Internal") => {}
                Some(mode) => return Err(format!("unknown relationship target mode: {mode}")),
            }
            let target = resolve_target(&source, target)?;
            if !parts.contains_key(&target) {
                return Err(format!("missing target from {name}: {target}"));
            }
            if target == "[Content_Types].xml" || target.ends_with(".rels") {
                return Err(format!("relationship targets OPC infrastructure: {target}"));
            }
            edges.entry(source.clone()).or_default().push(target);
        }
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
    node.attribute(name)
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
    let file = file.strip_suffix(".rels").ok_or("missing .rels suffix")?;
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
