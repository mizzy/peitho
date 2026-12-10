//! Independent ZIP/JSON checks. This module must not import the emitter model.

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    io::{Cursor, Read},
};

use serde_json::Value;
use zip::ZipArchive;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Targets = BTreeMap<String, String>;
type StyleNames = BTreeMap<String, Vec<String>>;

/// Caller-authored (slide index, (Latin family, East Asian family)) expectations.
pub type NumberFontPairs<'a> = &'a [(usize, (&'a str, &'a str))];

#[path = "keyx_number_checks.rs"]
mod numbers;

#[cfg(test)]
#[path = "keyx_list_checks.rs"]
mod lists;

// Independent of the emitter: FF and NEL remain unmeasured separators.
const UNSUPPORTED_RUN_SEPARATORS: [char; 6] =
    ['\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2029}'];

#[derive(Debug, PartialEq, Eq)]
pub enum PlaceholderKind<'a> {
    DefinedTitle,
    DefinedBody,
    DefinedSlideNumber,
    Tagged(&'a str),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ListLabel {
    NoLabel,
    Bullet,
    Number,
}

#[derive(PartialEq, Eq)]
enum StartPolicy {
    Product,
    Probe,
}

struct References {
    presets: Targets,
    layout_ids: Targets,
    layout_names: Targets,
    paragraph_style_names: StyleNames,
    list_style_names: StyleNames,
}

pub struct KeyxPackage {
    pub main: Value,
    pub presets: Value,
    pub manifest: Value,
    entries: BTreeMap<String, Vec<u8>>,
}

pub enum RunLookup<'a> {
    Name(&'a str),
    Run(&'a Value),
}

impl<'a> From<&'a str> for RunLookup<'a> {
    fn from(name: &'a str) -> Self {
        Self::Name(name)
    }
}

impl<'a> From<&'a Value> for RunLookup<'a> {
    fn from(run: &'a Value) -> Self {
        Self::Run(run)
    }
}

impl KeyxPackage {
    pub fn note_text(&self, slide: usize) -> Result<Option<String>> {
        let at = format!("main.json#/slides/{slide}/note");
        let slide = self.main["slides"]
            .get(slide)
            .ok_or("missing slide for notes")?;
        let Some(note) = slide.get("note") else {
            return Ok(None);
        };
        self.assert_note(note, &at)?;
        let paragraphs = note["paragraphs"]
            .as_array()
            .ok_or("missing note paragraphs")?;
        let texts: Result<Vec<String>> = paragraphs
            .iter()
            .map(|paragraph| {
                paragraph["contents"]
                    .as_array()
                    .ok_or("missing note contents")?
                    .iter()
                    .map(|part| {
                        part["run"]["string"]
                            .as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "missing note run string".into())
                    })
                    .collect::<Result<String>>()
            })
            .collect();
        Ok(Some(texts?.join("\n")))
    }
}

fn error(location: &str, message: impl std::fmt::Display) -> Box<dyn Error> {
    format!("{location}: {message}").into()
}

fn pointer(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

// Apple's pinned schema defines none of these controls. Its open-world object
// validation accepts invented keys, so inspect keys recursively, including
// nested slide/layout objects. Text and placeholder tag values are unrestricted.
fn assert_no_reveal_controls(value: &Value, at: &str) -> Result<()> {
    match value {
        Value::Object(fields) => {
            for (key, child) in fields {
                let path = pointer(at, key);
                let lower = key.to_ascii_lowercase();
                if ["build", "transition", "animat", "skip"]
                    .iter()
                    .any(|stem| lower.contains(stem))
                {
                    return Err(error(&path, "unsupported reveal control"));
                }
                assert_no_reveal_controls(child, &path)?;
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                assert_no_reveal_controls(child, &format!("{at}/{index}"))?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn constituent_run(constituent: &Value) -> &Value {
    constituent
        .get("run")
        .unwrap_or(&constituent["hyperlink"]["run"])
}

fn explicit_rgba(color: &Value) -> bool {
    color["rgba"]["color_space"] == "srgb"
        && ["red", "green", "blue", "alpha"]
            .into_iter()
            .all(|channel| {
                color["rgba"][channel]
                    .as_f64()
                    .is_some_and(|v| v.is_finite() && (0.0..=1.0).contains(&v))
            })
}

fn filename_is_flat(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

fn string<'a>(value: &'a Value, location: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| error(location, "expected a reference string"))
}

fn picture_geometry(value: &Value, at: &str) -> Result<[f64; 4]> {
    let fields = value
        .as_object()
        .ok_or_else(|| error(at, "picture geometry required"))?;
    for key in fields.keys() {
        if !["position", "size", "width_valid", "height_valid"].contains(&key.as_str()) {
            return Err(error(
                &pointer(at, key),
                "unsupported picture geometry field",
            ));
        }
    }
    for key in ["width_valid", "height_valid"] {
        if value.get(key).is_some_and(|v| v != true) {
            return Err(error(
                &pointer(at, key),
                "picture geometry must have a fixed size",
            ));
        }
    }
    for (group, keys) in [("position", ["x", "y"]), ("size", ["width", "height"])] {
        if value[group].as_object().is_none_or(|fields| {
            fields.len() != 2 || keys.iter().any(|key| !fields.contains_key(*key))
        }) {
            return Err(error(
                &pointer(at, group),
                format!("explicit picture {group} fields required"),
            ));
        }
    }
    let number = |group: &str, field: &str, positive: bool| {
        value[group][field]
            .as_f64()
            .filter(|v| v.is_finite() && (!positive || *v > 0.0))
            .ok_or_else(|| {
                error(
                    &format!("{at}/{group}/{field}"),
                    if positive {
                        "picture dimension must be positive"
                    } else {
                        "picture position must be finite"
                    },
                )
            })
    };
    Ok([
        number("position", "x", false)?,
        number("position", "y", false)?,
        number("size", "width", true)?,
        number("size", "height", true)?,
    ])
}

fn assert_rounded_picture_path(value: &Value, width: f64, height: f64, at: &str) -> Result<()> {
    let fail = || error(at, "expected the mapped uniform rounded mask path");
    let path = value
        .pointer("/bezier/path")
        .and_then(Value::as_str)
        .ok_or_else(fail)?;
    if value.as_object().is_none_or(|o| o.len() != 1)
        || value["bezier"].as_object().is_none_or(|o| o.len() != 1)
    {
        return Err(fail());
    }
    let tokens: Vec<_> = path.split_whitespace().collect();
    let radius: f64 = tokens
        .get(1)
        .and_then(|v| v.parse().ok())
        .filter(|v: &f64| v.is_finite() && *v > 0.0)
        .ok_or_else(fail)?;
    if radius > width.min(height) / 2.0 {
        return Err(error(
            at,
            "mask radius must not exceed half the shorter mask side",
        ));
    }
    // Independent path-policy check: all four arcs must have the same radius,
    // exact frame bounds, no transform and no extra subpath.
    let right = width - radius;
    let bottom = height - radius;
    let expected = format!("M {radius} 0 L {right} 0 A {radius} {radius} 0 0 1 {width} {radius} L {width} {bottom} A {radius} {radius} 0 0 1 {right} {height} L {radius} {height} A {radius} {radius} 0 0 1 0 {bottom} L 0 {radius} A {radius} {radius} 0 0 1 {radius} 0 Z");
    let expected: Vec<_> = expected.split_whitespace().collect();
    if tokens.len() != expected.len()
        || !tokens
            .iter()
            .zip(expected)
            .all(|(a, b)| match (a.parse::<f64>(), b.parse::<f64>()) {
                (Ok(a), Ok(b)) => a.is_finite() && (a - b).abs() < 1e-8,
                _ => *a == b,
            })
    {
        return Err(fail());
    }
    Ok(())
}

// Independent resource oracle. Follow block lengths rather than looking for
// descriptor bytes inside compressed data or extension payloads.
struct GifMetadata {
    frames: usize,
    loop_count: Option<u16>,
}

fn gif_metadata(bytes: &[u8]) -> GifMetadata {
    let mut input = Cursor::new(bytes);
    let skip = |input: &mut Cursor<&[u8]>, length: usize| -> Option<()> {
        let end = input.position() + length as u64;
        if end > bytes.len() as u64 {
            return None;
        }
        input.set_position(end);
        Some(())
    };
    let mut metadata = GifMetadata {
        frames: 0,
        loop_count: None,
    };
    let _ = (|| -> Option<()> {
        let mut header = [0; 13];
        input.read_exact(&mut header).ok()?;
        if header[10] & 0x80 != 0 {
            skip(&mut input, 3 << ((header[10] & 7) + 1))?;
        }
        loop {
            let mut byte = [0];
            input.read_exact(&mut byte).ok()?;
            let mut loop_application = false;
            let image = match byte[0] {
                0x21 => {
                    input.read_exact(&mut byte).ok()?;
                    if byte[0] == 0xff {
                        input.read_exact(&mut byte).ok()?;
                        if byte[0] == 0 {
                            continue;
                        }
                        let mut application = vec![0; usize::from(byte[0])];
                        input.read_exact(&mut application).ok()?;
                        loop_application =
                            matches!(application.as_slice(), b"NETSCAPE2.0" | b"ANIMEXTS1.0");
                    }
                    false
                }
                0x2c => {
                    let mut descriptor = [0; 9];
                    input.read_exact(&mut descriptor).ok()?;
                    if descriptor[8] & 0x80 != 0 {
                        skip(&mut input, 3 << ((descriptor[8] & 7) + 1))?;
                    }
                    skip(&mut input, 1)?;
                    true
                }
                _ => return Some(()),
            };
            loop {
                input.read_exact(&mut byte).ok()?;
                if byte[0] == 0 {
                    break;
                }
                if loop_application && byte[0] == 3 {
                    let mut count = [0; 3];
                    input.read_exact(&mut count).ok()?;
                    if count[0] == 1 {
                        metadata.loop_count = Some(u16::from_le_bytes([count[1], count[2]]));
                    }
                } else {
                    skip(&mut input, usize::from(byte[0]))?;
                }
            }
            metadata.frames += usize::from(image);
        }
    })();
    metadata
}

// Independent PNG oracle: seek over complete chunks rather than sharing the
// production slice walker. No CRC checking or image decoding is needed.
fn png_animation_plays(bytes: &[u8]) -> Option<u32> {
    let mut plays = None;
    let mut frames = 0usize;
    let _ = (|| -> Option<()> {
        let mut input = Cursor::new(bytes);
        input.set_position(8);
        let mut seen_idat = false;
        loop {
            let mut header = [0; 8];
            input.read_exact(&mut header).ok()?;
            let length = u32::from_be_bytes(header[..4].try_into().ok()?);
            let end = input.position().checked_add(u64::from(length) + 4)?;
            if end > bytes.len() as u64 {
                return None;
            }
            match &header[4..] {
                b"acTL" if !seen_idat => {
                    if length != 8 {
                        return None;
                    }
                    let mut control = [0; 8];
                    input.read_exact(&mut control).ok()?;
                    plays = Some(u32::from_be_bytes(control[4..].try_into().ok()?));
                }
                b"fcTL" => {
                    if length != 26 {
                        return None;
                    }
                    frames += 1;
                }
                b"IDAT" => seen_idat = true,
                b"IEND" => return Some(()),
                _ => {}
            }
            input.set_position(end);
        }
    })();
    plays.filter(|_| frames >= 2)
}

/// None means still; Some records whether the animation repeats forever.
fn animation_repeats(filename: &str, bytes: &[u8]) -> Option<bool> {
    if filename.ends_with(".png") {
        png_animation_plays(bytes).map(|plays| plays == 0)
    } else if filename.ends_with(".gif") {
        let gif = gif_metadata(bytes);
        (gif.frames >= 2).then_some(gif.loop_count == Some(0))
    } else {
        None
    }
}

fn assert_media_magic(filename: &str, bytes: &[u8], at: &str) -> Result<()> {
    let matches = if filename.ends_with(".png") {
        bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    } else if filename.ends_with(".jpg") {
        bytes.starts_with(b"\xff\xd8\xff")
    } else if filename.ends_with(".gif") {
        bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
    } else {
        false
    };
    if !matches {
        return Err(error(
            at,
            "resource magic bytes must match its file extension",
        ));
    }
    Ok(())
}

fn target(targets: &mut Targets, name: &str, location: String) -> Result<()> {
    if let Some(previous) = targets.insert(name.to_owned(), location.clone()) {
        return Err(error(
            &location,
            format!("duplicate target {name:?}, first declared at {previous}"),
        ));
    }
    Ok(())
}

fn style_names(main: &Value, collection: &str) -> Result<StyleNames> {
    let mut names = StyleNames::new();
    let location = format!("main.json#/stylesheet/{collection}");
    if let Some(styles) = main.pointer(&format!("/stylesheet/{collection}")) {
        let styles = styles
            .as_array()
            .ok_or_else(|| error(&location, "expected an array"))?;
        for (index, style) in styles.iter().enumerate() {
            if let Some(name) = style.get("name") {
                let location = format!("{location}/{index}/name");
                names
                    .entry(string(name, &location)?.to_owned())
                    .or_default()
                    .push(location);
            }
        }
    }
    Ok(names)
}

fn check_directory(bytes: &[u8], start: u64, indexed_count: usize) -> Result<()> {
    // zip 2.x indexes entries by name, concealing duplicates. Inspect the raw
    // directory first, starting at the ZIP/ZIP64 offset computed by the reader.
    let mut offset = usize::try_from(start)?;
    let mut names = BTreeMap::new();
    let mut count = 0;
    while bytes
        .get(offset..)
        .is_some_and(|tail| tail.starts_with(b"PK\x01\x02"))
    {
        let location = format!("archive#/entries/{count}");
        let header = bytes
            .get(offset..offset + 46)
            .ok_or_else(|| error(&location, "truncated ZIP directory"))?;
        let length = |field| usize::from(u16::from_le_bytes([header[field], header[field + 1]]));
        let filename_end = offset + 46 + length(28);
        let next = filename_end + length(30) + length(32);
        let name = bytes
            .get(offset + 46..filename_end)
            .ok_or_else(|| error(&location, "truncated ZIP entry name"))?;
        if let Some(previous) = names.insert(name, count) {
            return Err(error(
                &location,
                format!("duplicate ZIP entry, first declared at archive#/entries/{previous}"),
            ));
        }
        if next > bytes.len() {
            return Err(error(&location, "truncated ZIP directory entry"));
        }
        count += 1;
        offset = next;
    }
    if count != indexed_count {
        return Err(error(
            "archive#/entries",
            "duplicate decoded ZIP entry names",
        ));
    }
    Ok(())
}

impl KeyxPackage {
    pub fn paragraphs_named(&self, layout_name: &str) -> Result<Vec<&Value>> {
        Ok(self
            .paragraph_groups_named(layout_name)?
            .into_iter()
            .flat_map(|(paragraphs, _)| paragraphs)
            .collect())
    }

    fn paragraph_groups_named(&self, layout_name: &str) -> Result<Vec<(&Vec<Value>, String)>> {
        let layout = &self.layout_named(layout_name)?["identifier"];
        Ok(self.main["slides"]
            .as_array()
            .ok_or("missing slides")?
            .iter()
            .enumerate()
            .filter(|(_, s)| &s["layout"] == layout)
            .flat_map(|(slide, s)| {
                s["contents"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .filter_map(move |(object, o)| {
                        o["object"]["textbox"]["text"]["paragraphs"]
                            .as_array()
                            .map(|paragraphs| {
                                (paragraphs, format!("main.json#/slides/{slide}/contents/{object}/object/textbox/text/paragraphs"))
                            })
                    })
            })
            .collect())
    }

    pub fn list_properties(&self, paragraph: &Value) -> Result<&Value> {
        let id = paragraph["list_style"]["preset_identifier"]
            .as_str()
            .ok_or("missing list-style preset")?;
        self.preset_properties(id)
    }

    pub fn list_level_properties(&self, paragraph: &Value) -> Result<&Value> {
        let level = paragraph["list_level"]
            .as_u64()
            .ok_or("missing list level")? as usize;
        self.list_properties(paragraph)?["levels"]
            .as_array()
            .and_then(|levels| levels.get(level))
            .ok_or_else(|| error("main.json#", "list level outside style"))
    }

    pub fn list_label(&self, paragraph: &Value) -> Result<ListLabel> {
        let label = &self.list_level_properties(paragraph)?["label"];
        if label == "none" {
            Ok(ListLabel::NoLabel)
        } else if label.get("number").is_some() {
            Ok(ListLabel::Number)
        } else if label.get("string").is_some() {
            Ok(ListLabel::Bullet)
        } else {
            Err(error("main.json#", "unknown list label"))
        }
    }

    pub fn numbered_ordinals(&self, name: &str) -> Result<Vec<u32>> {
        let mut ordinals = Vec::new();
        for (paragraphs, at) in self.paragraph_groups_named(name)? {
            ordinals.extend(self.numbered_ordinals_at(paragraphs, &at, StartPolicy::Product)?);
        }
        Ok(ordinals)
    }

    /// Interpret the measured Keynote count independently for one text container.
    pub fn numbered_ordinals_in<'paragraph>(
        &self,
        paragraphs: impl IntoIterator<Item = &'paragraph Value>,
    ) -> Result<Vec<u32>> {
        self.numbered_ordinals_at(paragraphs, "main.json#/paragraphs", StartPolicy::Product)
    }

    /// Read hand-built measurement controls, preserving even redundant starts.
    pub fn probe_numbered_ordinals_in<'paragraph>(
        &self,
        paragraphs: impl IntoIterator<Item = &'paragraph Value>,
    ) -> Result<Vec<u32>> {
        self.numbered_ordinals_at(paragraphs, "main.json#/paragraphs", StartPolicy::Probe)
    }

    /// The package gates and visible-number assertions share this wire-only walk.
    /// Start a fresh counter map for every text box or table cell.
    fn numbered_ordinals_at<'paragraph>(
        &self,
        paragraphs: impl IntoIterator<Item = &'paragraph Value>,
        location: &str,
        start_policy: StartPolicy,
    ) -> Result<Vec<u32>> {
        let mut ordinals = Vec::new();
        let mut counts = BTreeMap::new();
        for (index, paragraph) in paragraphs.into_iter().enumerate() {
            let at = format!("{location}/{index}");
            self.assert_list_paragraph(paragraph, &at)?;
            // A bare paragraph is level 0. Numbered and unlabelled paragraphs
            // clear deeper levels; bullets also clear their own level.
            let level = paragraph["list_level"].as_u64().unwrap_or(0);
            counts.retain(|&previous, _| previous <= level);
            if paragraph.get("list_style").is_none() {
                continue;
            }
            // assert_list_paragraph has checked the preset, level and start.
            let preset = paragraph["list_style"]["preset_identifier"]
                .as_str()
                .unwrap();
            let levels = self.inherited_property(preset, "/levels")?.unwrap();
            let label = &levels[level as usize]["label"];
            if let Some(scheme) = label.get("number") {
                let determined = counts
                    .get(&level)
                    .filter(|(id, format, _)| id == &preset && format == &scheme)
                    .and_then(|(_, _, ordinal): &(_, _, u32)| ordinal.checked_add(1));
                let ordinal = if let Some(start) = paragraph["list_start"].as_u64() {
                    let start = start as u32;
                    if start_policy == StartPolicy::Product && Some(start) == determined {
                        return Err(error(
                            &at,
                            "list_start repeats the number Keynote would count itself; Keynote keeps a written start after edits",
                        ));
                    }
                    start
                } else {
                    determined.ok_or_else(|| {
                        error(&at, "numbered paragraph requires list_start without an earlier compatible count")
                    })?
                };
                counts.insert(level, (preset, scheme, ordinal));
                ordinals.push(ordinal);
            } else if label.get("string").is_some() {
                counts.remove(&level);
            }
        }
        Ok(ordinals)
    }

    pub fn list_levels(&self, name: &str) -> Result<Vec<u8>> {
        self.paragraphs_named(name)?
            .into_iter()
            .filter(|p| p.get("list_style").is_some())
            .map(|p| {
                Ok(p["list_level"]
                    .as_u64()
                    .ok_or("missing list level")?
                    .try_into()?)
            })
            .collect()
    }

    pub fn last_paragraph_list_label(&self) -> Result<ListLabel> {
        let paragraph = self.main["slides"]
            .as_array()
            .ok_or("missing slides")?
            .iter()
            .flat_map(|s| s["contents"].as_array().into_iter().flatten())
            .flat_map(|o| {
                o["object"]["textbox"]["text"]["paragraphs"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .last()
            .ok_or("missing final paragraph")?;
        self.list_label(paragraph)
    }

    pub fn preset(&self, identifier: &str) -> Result<&Value> {
        self.presets
            .as_array()
            .and_then(|presets| presets.iter().find(|p| p["identifier"] == identifier))
            .ok_or_else(|| error("presets.json#", format!("missing preset {identifier:?}")))
    }

    pub fn preset_properties(&self, identifier: &str) -> Result<&Value> {
        Ok(&self.preset(identifier)?["properties"])
    }

    fn slide_constituents(&self) -> impl Iterator<Item = &Value> {
        self.main["slides"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|s| s["contents"].as_array().into_iter().flatten())
            .flat_map(|o| {
                o["object"]["textbox"]["text"]["paragraphs"]
                    .as_array()
                    .into_iter()
                    .flatten()
            })
            .flat_map(|p| p["contents"].as_array().into_iter().flatten())
    }

    pub fn hyperlink_targets(&self) -> Result<Vec<&str>> {
        self.slide_constituents()
            .filter_map(|c| c.get("hyperlink"))
            .map(|h| string(&h["target"]["url"], "main.json#/hyperlink/target/url"))
            .collect()
    }

    pub fn hyperlink_text(&self, name: &str) -> Result<Option<&str>> {
        self.run_named(name)?;
        self.slide_constituents()
            .filter_map(|c| c.get("hyperlink"))
            .find(|h| h["run"]["string"] == name)
            .map(|h| string(&h["run"]["string"], "main.json#/hyperlink/run/string"))
            .transpose()
    }

    pub fn run_named(&self, name: &str) -> Result<&Value> {
        self.slide_constituents()
            .map(constituent_run)
            .find(|r| r["string"] == name)
            .ok_or_else(|| error("main.json#", format!("missing run {name:?}")))
    }

    pub fn character_delta<'a>(&self, name_or_run: impl Into<RunLookup<'a>>) -> Result<Value> {
        let run = match name_or_run.into() {
            RunLookup::Name(name) => self.run_named(name)?,
            RunLookup::Run(run) => run,
        };
        let Some(style) = run.get("style") else {
            return Ok(serde_json::json!({}));
        };
        let identifier = string(
            &style["preset_identifier"],
            "main.json#/run/style/preset_identifier",
        )?;
        Ok(self.preset_properties(identifier)?.clone())
    }

    pub fn styled_runs(&self, paragraph: &Value) -> Result<Vec<(String, Value)>> {
        paragraph["contents"]
            .as_array()
            .ok_or("missing paragraph contents")?
            .iter()
            .map(|part| {
                let run = constituent_run(part);
                Ok((
                    string(&run["string"], "main.json#/run/string")?.to_owned(),
                    self.character_delta(run)?,
                ))
            })
            .collect()
    }

    pub fn plain_text(&self) -> Result<Vec<String>> {
        self.main["slides"]
            .as_array()
            .ok_or("missing slides")?
            .iter()
            .flat_map(|s| s["contents"].as_array().into_iter().flatten())
            .filter_map(|o| o["object"].get("textbox"))
            .map(|t| {
                t["text"]["paragraphs"]
                    .as_array()
                    .ok_or("missing paragraphs")?
                    .iter()
                    .map(|p| {
                        p["contents"]
                            .as_array()
                            .ok_or("missing contents")?
                            .iter()
                            .map(|c| {
                                constituent_run(c)["string"]
                                    .as_str()
                                    .map(str::to_owned)
                                    .ok_or("missing string")
                            })
                            .collect::<std::result::Result<Vec<_>, _>>()
                            .map(|runs| runs.concat())
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()
                    .map(|paragraphs| paragraphs.join("\n"))
                    .map_err(Into::into)
            })
            .collect()
    }

    pub fn main_json_bytes(&self) -> &[u8] {
        &self.entries["main.json"]
    }

    /// Count SVG commands in serialized native shapes without consulting the emitter.
    pub fn shape_path_counts(&self, slide_index: usize) -> Result<Vec<(usize, usize)>> {
        let at = format!("main.json#/slides/{slide_index}/contents");
        let objects = self.main["slides"][slide_index]["contents"]
            .as_array()
            .ok_or_else(|| error(&at, "missing slide contents"))?;
        let mut counts = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            let Some(path) = object.pointer("/object/shape/path") else {
                continue;
            };
            let path = path
                .pointer("/bezier/path")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    error(
                        &format!("{at}/{index}/object/shape/path"),
                        "missing SVG path",
                    )
                })?;
            let commands: Vec<_> = path
                .split_whitespace()
                .filter(|token| token.len() == 1 && token.as_bytes()[0].is_ascii_alphabetic())
                .collect();
            counts.push((
                commands.len(),
                commands.iter().filter(|&&c| c == "A").count(),
            ));
        }
        Ok(counts)
    }

    /// Independently resolve the paragraph chain and character delta, so tests
    /// compare what the reader inherits rather than only checking sparse keys.
    pub fn effective_characters(&self, name: &str) -> Result<Value> {
        fn overlay(base: &mut Value, delta: &Value) {
            if let (Some(base), Some(delta)) = (base.as_object_mut(), delta.as_object()) {
                for (key, value) in delta {
                    if let Some(inherited) = base.get_mut(key) {
                        overlay(inherited, value);
                    } else {
                        base.insert(key.clone(), value.clone());
                    }
                }
            } else {
                *base = delta.clone();
            }
        }
        let resolve = |identifier: &str| -> Result<Value> {
            let mut chain = Vec::new();
            let mut id = identifier;
            loop {
                let preset = self.preset(id)?;
                chain.push(&preset["properties"]);
                let Some(parent) = preset["parent_identifier"].as_str() else {
                    break;
                };
                id = parent;
            }
            let mut properties = serde_json::json!({});
            for delta in chain.into_iter().rev() {
                overlay(&mut properties, delta);
            }
            Ok(properties)
        };
        for slide in self.main["slides"].as_array().ok_or("missing slides")? {
            for object in slide["contents"].as_array().ok_or("missing contents")? {
                let Some(textbox) = object["object"].get("textbox") else {
                    continue;
                };
                for paragraph in textbox["text"]["paragraphs"]
                    .as_array()
                    .ok_or("missing paragraphs")?
                {
                    for constituent in paragraph["contents"].as_array().ok_or("missing runs")? {
                        let run = constituent_run(constituent);
                        if run["string"] != name {
                            continue;
                        }
                        let box_style = resolve(
                            textbox["preset_identifier"]
                                .as_str()
                                .ok_or("missing box preset")?,
                        )?;
                        let base_id = paragraph["style"]["preset_identifier"]
                            .as_str()
                            .or(box_style["paragraph_properties"]["preset_identifier"].as_str())
                            .ok_or("missing paragraph preset")?;
                        let mut style = resolve(base_id)?;
                        if let Some(delta) = paragraph.get("style") {
                            overlay(&mut style, delta);
                        }
                        let mut characters = style["character_properties"].clone();
                        if let Some(id) = run["style"]["preset_identifier"].as_str() {
                            overlay(&mut characters, &resolve(id)?);
                        }
                        return Ok(characters);
                    }
                }
            }
        }
        Err(error("main.json#", format!("missing run {name:?}")))
    }

    pub fn text_group_count(&self, layout_name: &str) -> Result<usize> {
        let layout = &self.layout_named(layout_name)?["identifier"];
        Ok(self.main["slides"]
            .as_array()
            .ok_or("missing slides")?
            .iter()
            .filter(|s| &s["layout"] == layout)
            .flat_map(|s| s["contents"].as_array().into_iter().flatten())
            .filter(|o| o["object"].get("textbox").is_some())
            .count())
    }

    pub fn text_placeholder<'a>(&self, owner: &'a Value, slot: &str) -> Result<&'a Value> {
        owner["contents"]
            .as_array()
            .and_then(|objects| {
                objects.iter().find(|object| {
                    object["placeholder_info"]["defined"]["kind"] == slot
                        || object["placeholder_info"]["tagged"] == slot
                })
            })
            .and_then(|object| object["object"].get("textbox"))
            .ok_or_else(|| error("main.json#", format!("missing text placeholder {slot:?}")))
    }

    pub fn data_entries_with_bytes(&self, bytes: &[u8]) -> usize {
        self.entries
            .iter()
            .filter(|(name, content)| {
                name.starts_with("Data/") && name.as_str() != "Data/" && content.as_slice() == bytes
            })
            .count()
    }

    pub fn picture_bytes(&self, image: &Value) -> Result<&[u8]> {
        let filename = image["resource"]["indirect"]["filename"]
            .as_str()
            .ok_or("missing picture filename")?;
        self.entries
            .get(&format!("Data/{filename}"))
            .map(Vec::as_slice)
            .ok_or_else(|| "missing picture bytes".into())
    }

    pub fn layout_named(&self, name: &str) -> Result<&Value> {
        self.main
            .pointer("/theme/slide_layouts")
            .and_then(Value::as_array)
            .and_then(|layouts| layouts.iter().find(|layout| layout["name"] == name))
            .ok_or_else(|| {
                error(
                    "main.json#/theme/slide_layouts",
                    format!("missing layout {name:?}"),
                )
            })
    }

    pub fn placeholder_kinds(&self, name: &str) -> Result<Vec<PlaceholderKind<'_>>> {
        self.layout_named(name)?["contents"]
            .as_array()
            .ok_or_else(|| error("main.json#/theme/slide_layouts", "missing contents"))?
            .iter()
            .map(|object| {
                let info = &object["placeholder_info"];
                match info["defined"]["kind"].as_str() {
                    Some("title") => Ok(PlaceholderKind::DefinedTitle),
                    Some("body") => Ok(PlaceholderKind::DefinedBody),
                    Some("slide_number") => Ok(PlaceholderKind::DefinedSlideNumber),
                    _ => info["tagged"]
                        .as_str()
                        .map(PlaceholderKind::Tagged)
                        .ok_or_else(|| {
                            error("main.json#/theme/slide_layouts", "unknown placeholder kind")
                        }),
                }
            })
            .collect()
    }

    pub fn slide_layout_ids(&self) -> Result<Vec<&str>> {
        self.main["slides"]
            .as_array()
            .ok_or_else(|| error("main.json#/slides", "expected an array"))?
            .iter()
            .enumerate()
            .map(|(index, slide)| {
                string(
                    &slide["layout"],
                    &format!("main.json#/slides/{index}/layout"),
                )
            })
            .collect()
    }

    pub fn expected_layout_bindings(&self, source_layouts: &[&str]) -> Result<Vec<&str>> {
        source_layouts
            .iter()
            .map(|name| {
                string(
                    &self.layout_named(name)?["identifier"],
                    "main.json#/theme/slide_layouts/identifier",
                )
            })
            .collect()
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut zip = ZipArchive::new(Cursor::new(bytes))?;
        check_directory(bytes, zip.central_directory_start(), zip.len())?;
        let mut entries = BTreeMap::new();
        let mut resource_names = Targets::new();
        for index in 0..zip.len() {
            let mut file = zip.by_index(index)?;
            let name = file.name().to_owned();
            let location = format!("archive#/entries/{index}");
            if entries.contains_key(&name) {
                return Err(error(&location, format!("duplicate ZIP entry {name:?}")));
            }
            let valid = matches!(
                name.as_str(),
                "main.json" | "presets.json" | "manifest.json" | "Data/"
            ) || name.strip_prefix("Data/").is_some_and(filename_is_flat);
            if !valid {
                return Err(error(
                    &location,
                    format!("invalid package path {name:?}; resources must be flat"),
                ));
            }
            if name.starts_with("Data/") && name != "Data/" {
                target(
                    &mut resource_names,
                    &name.to_ascii_lowercase(),
                    location.clone(),
                )?;
            }
            let mut content = Vec::new();
            file.read_to_end(&mut content)?;
            entries.insert(name, content);
        }
        let document = |name: &str| -> Result<Value> {
            let bytes = entries
                .get(name)
                .ok_or_else(|| error("archive#", format!("missing {name}")))?;
            serde_json::from_slice(bytes).map_err(|e| error(&format!("{name}#"), e))
        };
        let manifest = document("manifest.json")?;
        if manifest != serde_json::json!({"package_version": "1.0"}) {
            return Err(error(
                "manifest.json#",
                "expected only package_version = \"1.0\"",
            ));
        }
        Ok(Self {
            main: document("main.json")?,
            presets: document("presets.json")?,
            manifest,
            entries,
        })
    }

    pub fn layout_count(&self) -> usize {
        self.main
            .pointer("/theme/slide_layouts")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }

    pub fn slide_count(&self) -> usize {
        self.main
            .get("slides")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }

    pub fn assert_all_references_resolve(&self) -> Result<()> {
        self.assert_all_references_resolve_with_number_fonts(&[])
    }

    pub fn assert_all_references_resolve_with_number_fonts(
        &self,
        number_fonts: NumberFontPairs<'_>,
    ) -> Result<()> {
        self.assert_all_references_resolve_with_picture_slot(number_fonts, Some("image"))
    }

    fn assert_all_references_resolve_with_picture_slot(
        &self,
        number_fonts: NumberFontPairs<'_>,
        image_slot: Option<&str>,
    ) -> Result<()> {
        for (index, slide) in self.main["slides"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            if let Some(note) = slide.get("note") {
                self.assert_note(note, &format!("main.json#/slides/{index}/note"))?;
            }
        }
        self.assert_backgrounds(false)?;
        self.assert_character_presets()?;
        self.assert_pictures(&self.main, "main.json#", image_slot)?;
        for (filename, bytes) in &self.entries {
            if filename.starts_with("Data/") && filename != "Data/" {
                assert_media_magic(filename, bytes, &format!("archive#/{filename}"))?;
            }
        }
        self.assert_references_resolve(false)?;
        self.assert_paint_shapes()?;
        self.assert_tables(&self.main, "main.json#")?;
        let numbers = self.assert_page_numbers(number_fonts)?;
        self.assert_measured_text(&self.main, "main.json#", &numbers, false)
    }

    /// The supported note form is deliberately narrower than Apple's open schema.
    fn assert_note(&self, note: &Value, at: &str) -> Result<()> {
        fn fields(value: &Value, at: &str, expected: &[&str]) -> Result<()> {
            let object = value
                .as_object()
                .ok_or_else(|| error(at, "expected a note object"))?;
            for key in object.keys() {
                if !expected.contains(&key.as_str()) {
                    return Err(error(&pointer(at, key), "unexpected note field"));
                }
            }
            for key in expected {
                if !object.contains_key(*key) {
                    return Err(error(&pointer(at, key), "missing note field"));
                }
            }
            Ok(())
        }
        let preset = |reference: &Value, at: &str| -> Result<&Value> {
            fields(reference, at, &["preset_identifier"])?;
            let id = string(&reference["preset_identifier"], at)?;
            let preset = self.preset(id).map_err(|e| error(at, e))?;
            fields(preset, at, &["identifier", "properties"])?;
            Ok(&preset["properties"])
        };
        fields(note, at, &["paragraphs"])?;
        let paragraphs = note["paragraphs"]
            .as_array()
            .filter(|p| !p.is_empty())
            .ok_or_else(|| error(at, "note requires a nonempty paragraphs array"))?;
        for (index, paragraph) in paragraphs.iter().enumerate() {
            let at = format!("{at}/paragraphs/{index}");
            fields(paragraph, &at, &["contents", "list_style", "list_level"])?;
            if paragraph["list_level"].as_u64() != Some(0) {
                return Err(error(&at, "note list_level must be zero"));
            }
            let list_at = pointer(&at, "list_style");
            let properties = preset(&paragraph["list_style"], &list_at)?;
            fields(properties, &list_at, &["levels"])?;
            let levels = properties["levels"]
                .as_array()
                .filter(|v| v.len() == 1)
                .ok_or_else(|| error(&list_at, "note requires one no-label list level"))?;
            fields(
                &levels[0],
                &list_at,
                &["label", "label_indent", "text_indent"],
            )?;
            if levels[0]["label"] != "none"
                || levels[0]["label_indent"].as_f64() != Some(0.0)
                || levels[0]["text_indent"].as_f64() != Some(0.0)
            {
                return Err(error(&list_at, "note list must have no label or indent"));
            }
            let contents_at = pointer(&at, "contents");
            let contents = paragraph["contents"]
                .as_array()
                .filter(|v| v.len() == 1)
                .ok_or_else(|| error(&contents_at, "note paragraph requires one unstyled run"))?;
            fields(&contents[0], &contents_at, &["run"])?;
            let run = &contents[0]["run"];
            fields(run, &contents_at, &["string"])?;
            let text = run["string"]
                .as_str()
                .ok_or_else(|| error(&contents_at, "note run string required"))?;
            if text.contains(UNSUPPORTED_RUN_SEPARATORS) || text.contains('\u{2028}') {
                return Err(error(
                    &contents_at,
                    "note run contains a paragraph or line separator",
                ));
            }
        }
        Ok(())
    }

    fn assert_backgrounds(&self, probe: bool) -> Result<()> {
        let mut checked_pngs = BTreeSet::new();
        for (path, owners) in [
            (
                "/theme/slide_layouts",
                self.main.pointer("/theme/slide_layouts"),
            ),
            ("/slides", self.main.get("slides")),
        ] {
            for (index, owner) in owners
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                if let Some(background) = owner.get("background") {
                    self.assert_background(
                        background,
                        &format!("main.json#{path}/{index}/background"),
                        probe,
                        &mut checked_pngs,
                    )?;
                } else if !probe && path == "/theme/slide_layouts" {
                    return Err(error(
                        &format!("main.json#{path}/{index}/background"),
                        "emitted layout requires a background",
                    ));
                }
            }
        }
        Ok(())
    }

    fn assert_background(
        &self,
        background: &Value,
        at: &str,
        probe: bool,
        checked_pngs: &mut BTreeSet<String>,
    ) -> Result<()> {
        let fields = background
            .as_object()
            .ok_or_else(|| error(at, "expected background object"))?;
        for key in fields.keys() {
            if key != "standard" {
                return Err(error(&pointer(at, key), "unsupported background field"));
            }
        }
        let standard = background
            .get("standard")
            .ok_or_else(|| error(at, "background requires standard"))?;
        let fill_at = format!("{at}/standard");
        let fields = standard
            .as_object()
            .filter(|fields| fields.len() == 1)
            .ok_or_else(|| {
                error(
                    &fill_at,
                    "background fill must be exactly one image or colour",
                )
            })?;
        if let Some(color) = fields.get("color") {
            if !explicit_rgba(color)
                || color["rgba"]["alpha"].as_f64() != Some(1.0)
                || color.as_object().is_none_or(|o| o.len() != 1)
                || color["rgba"].as_object().is_none_or(|o| o.len() != 5)
            {
                return Err(error(
                    &format!("{fill_at}/color"),
                    "background colour requires explicit sRGB channels and alpha = 1",
                ));
            }
            return Ok(());
        }
        let image = fields.get("image").ok_or_else(|| {
            error(
                &fill_at,
                "background fill must be exactly one image or colour",
            )
        })?;
        let at = format!("{fill_at}/image");
        let fields = image
            .as_object()
            .ok_or_else(|| error(&at, "expected image fill"))?;
        for key in fields.keys() {
            if !(["resource", "technique"].contains(&key.as_str())
                || probe && key == "scale_percent")
            {
                return Err(error(
                    &pointer(&at, key),
                    "unsupported background image fill field",
                ));
            }
        }
        let technique = image["technique"].as_str();
        if if probe {
            !matches!(
                technique,
                Some("stretch" | "natural_size" | "scale_to_fill" | "scale_to_fit" | "tile")
            )
        } else {
            technique != Some("stretch")
        } {
            return Err(error(&format!("{at}/technique"), "background technique must be stretch in emitted packages or a schema technique in probes"));
        }
        if matches!(technique, Some("natural_size" | "tile")) {
            if !image["scale_percent"]
                .as_f64()
                .is_some_and(|n| n.is_finite() && (10.0..=200.0).contains(&n))
            {
                return Err(error(
                    &format!("{at}/scale_percent"),
                    "natural-size and tiled probes require an explicit scale_percent in 10..=200",
                ));
            }
        } else if image.get("scale_percent").is_some() {
            return Err(error(
                &format!("{at}/scale_percent"),
                "unsupported background image fill field",
            ));
        }
        let resource = &image["resource"];
        let resource_at = format!("{at}/resource");
        if resource
            .as_object()
            .is_none_or(|o| o.len() != 1 || !o.contains_key("indirect"))
        {
            return Err(error(
                &resource_at,
                "background requires one indirect PNG resource",
            ));
        }
        if resource["indirect"]
            .as_object()
            .is_none_or(|o| o.len() != 1 || !o.contains_key("filename"))
        {
            return Err(error(
                &format!("{resource_at}/indirect"),
                "unsupported background resource field; filename required",
            ));
        }
        let at = format!("{resource_at}/indirect/filename");
        let filename = string(&resource["indirect"]["filename"], &at)?;
        if !filename_is_flat(filename) {
            return Err(error(&at, "background resource filename must be flat"));
        }
        if !filename.ends_with(".png") {
            return Err(error(&at, "background resource must be a PNG"));
        }
        let bytes = self
            .entries
            .get(&format!("Data/{filename}"))
            .ok_or_else(|| error(&at, format!("missing resource target {filename:?}: background resource does not resolve")))?;
        if !checked_pngs.insert(filename.to_owned()) {
            return Ok(());
        }
        assert_media_magic(filename, bytes, &at)?;
        let decode = || -> Result<()> {
            let mut reader = png::Decoder::new(Cursor::new(bytes)).read_info()?;
            let size = reader
                .output_buffer_size()
                .ok_or("PNG dimensions exceed decoder limits")?;
            reader.next_frame(&mut vec![0; size])?;
            Ok(())
        };
        decode().map_err(|cause| {
            error(
                &at,
                format!("background resource must be a valid PNG: {cause}"),
            )
        })?;
        if png_animation_plays(bytes).is_some() {
            return Err(error(
                &at,
                "background resource must be a still PNG capture",
            ));
        }
        Ok(())
    }

    fn assert_pictures(
        &self,
        value: &Value,
        location: &str,
        image_slot: Option<&str>,
    ) -> Result<()> {
        match value {
            Value::Object(object) => {
                if object
                    .get("object")
                    .is_some_and(|v| v.get("image").or_else(|| v.get("movie")).is_some())
                {
                    let expected_tag = if object
                        .get("source_kind")
                        .is_some_and(|v| v == "placeholder")
                    {
                        Some(image_slot.ok_or_else(|| {
                            error(
                                &format!("{location}/placeholder_info"),
                                "picture placeholder requires an image slot in the source layout",
                            )
                        })?)
                    } else {
                        None
                    };
                    self.assert_picture_object(value, expected_tag, location)?;
                }
                for (key, child) in object {
                    self.assert_pictures(child, &pointer(location, key), image_slot)?;
                }
            }
            Value::Array(items) => {
                for (i, child) in items.iter().enumerate() {
                    self.assert_pictures(child, &format!("{location}/{i}"), image_slot)?;
                }
            }
            _ => (),
        }
        Ok(())
    }

    pub fn assert_picture_object(
        &self,
        object: &Value,
        expected_tag: Option<&str>,
        at: &str,
    ) -> Result<()> {
        let expected_info = expected_tag.map(|tag| serde_json::json!({"tagged":tag}));
        if object.get("placeholder_info") != expected_info.as_ref() {
            return Err(error(
                &format!("{at}/placeholder_info"),
                match expected_tag {
                    Some(tag) => format!("picture requires the expected image slot tag {tag:?}"),
                    None => "free picture must not have placeholder_info".into(),
                },
            ));
        }
        if expected_tag.is_some() && object["source_kind"] != "placeholder" {
            return Err(error(
                &format!("{at}/source_kind"),
                "image slot target must be a placeholder",
            ));
        }
        if let Some(image) = object["object"].get("image") {
            self.assert_picture(
                image,
                object.get("source_kind"),
                &format!("{at}/object/image"),
            )
        } else if let Some(movie) = object["object"].get("movie") {
            self.assert_movie(movie, &format!("{at}/object/movie"))
        } else {
            Err(error(&format!("{at}/object"), "expected image or movie"))
        }
    }

    fn assert_picture(&self, image: &Value, source: Option<&Value>, at: &str) -> Result<()> {
        let fields = image
            .as_object()
            .ok_or_else(|| error(at, "expected picture object"))?;
        for key in fields.keys() {
            if ![
                "geometry",
                "resource",
                "is_placeholder",
                "opacity",
                "description",
                "mask",
            ]
            .contains(&key.as_str())
            {
                return Err(error(&pointer(at, key), "unsupported image field"));
            }
        }
        let frame = picture_geometry(&image["geometry"], &format!("{at}/geometry"))?;
        if image["is_placeholder"].as_bool() != Some(source.is_some_and(|v| v == "placeholder")) {
            return Err(error(
                &format!("{at}/is_placeholder"),
                "is_placeholder must agree with source_kind",
            ));
        }
        if let Some(opacity) = image.get("opacity") {
            if !opacity
                .as_f64()
                .is_some_and(|v| v.is_finite() && (0.0..=1.0).contains(&v))
            {
                return Err(error(
                    &format!("{at}/opacity"),
                    "opacity must be a fraction in 0..=1",
                ));
            }
        }
        if image.get("description").is_some_and(|v| !v.is_string()) {
            return Err(error(
                &format!("{at}/description"),
                "description must be a string",
            ));
        }
        let resource = image["resource"]
            .as_object()
            .filter(|o| o.len() == 1 && o.contains_key("indirect"))
            .ok_or_else(|| {
                error(
                    &format!("{at}/resource"),
                    "picture requires one indirect registered resource",
                )
            })?;
        let indirect = resource["indirect"].as_object().ok_or_else(|| {
            error(
                &format!("{at}/resource/indirect"),
                "indirect resource object required",
            )
        })?;
        if indirect.len() != 1 || !indirect.contains_key("filename") {
            return Err(error(
                &format!("{at}/resource/indirect"),
                "unsupported resource field",
            ));
        }
        let filename = indirect["filename"].as_str().ok_or_else(|| {
            error(
                &format!("{at}/resource/indirect/filename"),
                "resource filename required",
            )
        })?;
        if ![".png", ".jpg", ".gif"]
            .iter()
            .any(|ext| filename.ends_with(ext))
        {
            return Err(error(
                &format!("{at}/resource/indirect/filename"),
                "unsupported picture media extension",
            ));
        }
        let resource_at = format!("{at}/resource/indirect/filename");
        let bytes = self
            .entries
            .get(&format!("Data/{filename}"))
            .ok_or_else(|| error(&resource_at, "picture resource does not resolve"))?;
        assert_media_magic(filename, bytes, &resource_at)?;
        if animation_repeats(filename, bytes).is_some() {
            return Err(error(
                &resource_at,
                "image resource must be single-frame; an animated image requires a movie",
            ));
        }
        if let Some(mask) = image.get("mask") {
            let fields = mask
                .as_object()
                .ok_or_else(|| error(&format!("{at}/mask"), "mask geometry required"))?;
            for key in fields.keys() {
                if !["geometry", "path"].contains(&key.as_str()) {
                    return Err(error(&format!("{at}/mask/{key}"), "unsupported mask field"));
                }
            }
            if !fields.contains_key("geometry") {
                return Err(error(&format!("{at}/mask"), "mask geometry required"));
            }
            let visible = picture_geometry(&mask["geometry"], &format!("{at}/mask/geometry"))?;
            let [x, y, w, h] = frame;
            let [mx, my, mw, mh] = visible;
            if mx < x - 1e-8 || my < y - 1e-8 || mx + mw > x + w + 1e-8 || my + mh > y + h + 1e-8 {
                return Err(error(
                    &format!("{at}/mask/geometry"),
                    "mask must be inside the resource frame",
                ));
            }
            if let Some(path) = mask.get("path") {
                assert_rounded_picture_path(path, mw, mh, &format!("{at}/mask/path"))?;
            }
        }
        Ok(())
    }

    fn assert_movie(&self, movie: &Value, at: &str) -> Result<()> {
        let fields = movie
            .as_object()
            .ok_or_else(|| error(at, "expected movie object"))?;
        for key in fields.keys() {
            if matches!(key.as_str(), "title" | "caption") {
                return Err(error(
                    &pointer(at, key),
                    "movie must not show a title or caption",
                ));
            }
            if ![
                "geometry",
                "resource",
                "opacity",
                "description",
                "aspect_ratio_locked",
                "playback_options",
                "poster_time",
                "stroke",
                "title_is_positioned_on_top",
            ]
            .contains(&key.as_str())
            {
                return Err(error(&pointer(at, key), "unsupported movie field"));
            }
        }
        picture_geometry(&movie["geometry"], &format!("{at}/geometry"))?;
        if !movie["opacity"]
            .as_f64()
            .is_some_and(|v| v.is_finite() && (0.0..=1.0).contains(&v))
        {
            return Err(error(
                &format!("{at}/opacity"),
                "movie opacity must be a fraction in 0..=1",
            ));
        }
        if movie.get("description").is_some_and(|v| !v.is_string()) {
            return Err(error(
                &format!("{at}/description"),
                "description must be a string",
            ));
        }
        for (field, expected) in [
            ("stroke", Value::from("empty")),
            ("aspect_ratio_locked", Value::from(true)),
            ("title_is_positioned_on_top", Value::from(true)),
        ] {
            if movie.get(field) != Some(&expected) {
                return Err(error(
                    &pointer(at, field),
                    format!("movie {field} must be {expected}"),
                ));
            }
        }
        let poster = &movie["poster_time"];
        if poster.as_object().is_none_or(|v| v.len() != 1)
            || poster["seconds"].as_f64() != Some(0.0)
        {
            return Err(error(
                &format!("{at}/poster_time"),
                "movie poster_time must be zero seconds",
            ));
        }
        let resource_at = format!("{at}/resource");
        let resource = &movie["resource"];
        if resource
            .as_object()
            .is_none_or(|v| v.len() != 1 || !v.contains_key("indirect"))
            || resource["indirect"]
                .as_object()
                .is_none_or(|v| v.len() != 1 || !v.contains_key("filename"))
        {
            return Err(error(
                &resource_at,
                "movie requires one indirect registered resource",
            ));
        }
        let filename_at = format!("{resource_at}/indirect/filename");
        let filename = resource["indirect"]["filename"]
            .as_str()
            .filter(|v| v.ends_with(".gif") || v.ends_with(".png"))
            .ok_or_else(|| {
                error(
                    &filename_at,
                    "movie resource must be an animated image (GIF or PNG)",
                )
            })?;
        let bytes = self
            .entries
            .get(&format!("Data/{filename}"))
            .ok_or_else(|| error(&filename_at, "movie resource does not resolve"))?;
        assert_media_magic(filename, bytes, &filename_at)?;
        let repeating = animation_repeats(filename, bytes).ok_or_else(|| {
            error(
                &filename_at,
                "movie resource must be an animated image (GIF or PNG)",
            )
        })?;
        let playback_at = format!("{at}/playback_options");
        let playback = &movie["playback_options"];
        let keys = ["loop_option", "plays_across_slides", "volume"];
        if playback
            .as_object()
            .is_none_or(|v| v.len() != keys.len() || keys.iter().any(|key| !v.contains_key(*key)))
        {
            return Err(error(
                &playback_at,
                "movie requires exactly loop_option, plays_across_slides and volume",
            ));
        }
        if playback["volume"].as_f64() != Some(0.0) {
            return Err(error(
                &format!("{playback_at}/volume"),
                "movie volume must be 0",
            ));
        }
        if playback["plays_across_slides"] != false {
            return Err(error(
                &format!("{playback_at}/plays_across_slides"),
                "movie plays_across_slides must be false",
            ));
        }
        let expected_loop = if repeating { "repeating" } else { "none" };
        if playback["loop_option"] != expected_loop {
            return Err(error(
                &format!("{playback_at}/loop_option"),
                "movie loop_option must follow the animated image metadata; finite counts play once",
            ));
        }
        Ok(())
    }

    fn assert_tables(&self, value: &Value, location: &str) -> Result<()> {
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    let at = pointer(location, key);
                    if key == "table" {
                        self.assert_table(child, &at)?;
                    }
                    self.assert_tables(child, &at)?;
                }
            }
            Value::Array(items) => {
                for (i, child) in items.iter().enumerate() {
                    self.assert_tables(child, &format!("{location}/{i}"))?;
                }
            }
            _ => (),
        }
        Ok(())
    }

    fn assert_table(&self, table: &Value, location: &str) -> Result<()> {
        let fail = |message: &str| error(location, message);
        let positive = |value: &Value| value.as_f64().is_some_and(|v| v.is_finite() && v > 0.0);
        let columns = table["column_headers"]
            .as_array()
            .ok_or_else(|| fail("explicit column headers required"))?;
        if columns.is_empty() || table["number_of_columns"].as_u64() != Some(columns.len() as u64) {
            return Err(fail("table column count differs from explicit headers"));
        }
        let rows = table["content"]
            .as_array()
            .ok_or_else(|| fail("explicit rows required"))?;
        if rows.is_empty() || table["number_of_rows"].as_u64() != Some(rows.len() as u64) {
            return Err(fail("table row count differs from content"));
        }
        for column in columns {
            if !positive(&column["column_width"]) {
                return Err(fail("column width must be explicit and positive"));
            }
            if column["kind"] != "body" || column["visibility_state"] != "visible" {
                return Err(fail("explicit table policy requires visible body columns"));
            }
        }
        if rows.iter().any(|row| !positive(&row["row_height"])) {
            return Err(fail("row height must be explicit and positive"));
        }
        let width: f64 = columns
            .iter()
            .map(|c| c["column_width"].as_f64().unwrap())
            .sum();
        let height: f64 = rows.iter().map(|r| r["row_height"].as_f64().unwrap()).sum();
        for (field, sum) in [("width", width), ("height", height)] {
            if !table["geometry"]["size"][field]
                .as_f64()
                .is_some_and(|v| (v - sum).abs() < 1e-8)
            {
                return Err(fail("table geometry differs from explicit grid size"));
            }
        }
        for (path, expected) in [
            ("/number_of_header_rows", serde_json::json!(0)),
            ("/number_of_header_columns", serde_json::json!(0)),
            ("/number_of_footer_rows", serde_json::json!(0)),
            ("/aspect_ratio_locked", serde_json::json!(false)),
            ("/table_name_border_enabled", serde_json::json!(false)),
            ("/title", serde_json::json!({"is_visible":false})),
            ("/caption", serde_json::json!({"is_visible":false})),
            ("/default_column_width", columns[0]["column_width"].clone()),
            ("/default_row_height", rows[0]["row_height"].clone()),
            (
                "/visual_properties/overall_properties/auto_resize",
                serde_json::json!(false),
            ),
            (
                "/visual_properties/overall_properties/has_alternating_rows",
                serde_json::json!(false),
            ),
            (
                "/visual_properties/overall_properties/alternating_rows_fill",
                Value::Null,
            ),
            (
                "/visual_properties/overall_properties/behaves_like_spreadsheet",
                serde_json::json!(false),
            ),
            (
                "/visual_properties/overall_properties/rounded_corners",
                serde_json::json!(false),
            ),
            (
                "/visual_properties/overall_properties/writing_direction",
                serde_json::json!("left_to_right"),
            ),
        ] {
            if table.pointer(path) != Some(&expected) {
                return Err(error(
                    &format!("{location}{path}"),
                    "explicit table policy differs",
                ));
            }
        }
        let body = &table["visual_properties"]["body_stroke_properties"];
        for field in [
            "horizontal_border_stroke",
            "vertical_border_stroke",
            "horizontal_stroke",
            "vertical_stroke",
        ] {
            if body[field] != "empty" {
                return Err(fail("explicit table policy requires empty region strokes"));
            }
        }
        for field in [
            "border_strokes_visible",
            "horizontal_strokes_visible",
            "vertical_strokes_visible",
        ] {
            if body[field] != true {
                return Err(fail("explicit table policy requires enabled cell strokes"));
            }
        }
        for (r, row) in rows.iter().enumerate() {
            let at = format!("{location}/content/{r}");
            let cells = row["cells"]
                .as_array()
                .ok_or_else(|| error(&at, "explicit cell count required"))?;
            if cells.len() != columns.len() {
                return Err(error(&at, "row cell count differs from columns"));
            }
            if row.get("row_index").is_some()
                || row["kind"] != "body"
                || row["visibility_state"] != "visible"
            {
                return Err(error(
                    &at,
                    "explicit table policy requires dense visible body rows",
                ));
            }
            for (c, cell) in cells.iter().enumerate() {
                let at = format!("{at}/cells/{c}");
                self.assert_cell(cell, &at)?;
                if c > 0 && cells[c - 1]["strokes"]["right"] != cell["strokes"]["left"] {
                    return Err(error(&at, "shared edge differs between adjacent columns"));
                }
                if r > 0 && rows[r - 1]["cells"][c]["strokes"]["bottom"] != cell["strokes"]["top"] {
                    return Err(error(&at, "shared edge differs between adjacent rows"));
                }
            }
        }
        Ok(())
    }

    fn assert_cell(&self, cell: &Value, location: &str) -> Result<()> {
        let fail = |message: &str| error(location, message);
        if cell.get("column_index").is_some() || cell.get("formula").is_some() {
            return Err(fail("cells must be dense authored text without formulas"));
        }
        if cell["cell_format"] != serde_json::json!({"format_type":"text"}) {
            return Err(fail("cell requires explicit text format"));
        }
        let props = &cell["cell_properties"];
        if !props
            .get("fill")
            .is_some_and(|f| f.is_null() || explicit_rgba(&f["color"]))
        {
            return Err(fail("cell fill must be explicit color or null"));
        }
        for edge in ["left", "top", "right", "bottom"] {
            if !props["padding"][edge]
                .as_f64()
                .is_some_and(|v| v.is_finite() && (0.0..=50_000_000.0).contains(&v))
            {
                return Err(fail("cell padding must be explicit on all four edges"));
            }
            // Measurement 2: Keynote enforces 2 pt horizontally; vertical
            // padding has no minimum. Keep this oracle independent of emission.
            if matches!(edge, "left" | "right") && props["padding"][edge].as_f64().unwrap() < 2.0 {
                return Err(fail(
                    "Measurement 2 requires horizontal padding of at least 2 pt",
                ));
            }
            let stroke = &cell["strokes"][edge];
            if stroke != "empty" {
                let line = stroke
                    .get("line")
                    .ok_or_else(|| fail("cell stroke must be explicit on all four edges"))?;
                if !line["width"]
                    .as_f64()
                    .is_some_and(|v| (0.25..=100.0).contains(&v))
                {
                    return Err(fail("cell stroke width out of range"));
                }
                if line["pattern"] != "solid" || !explicit_rgba(&line["color"]) {
                    return Err(fail("cell stroke must have explicit solid color"));
                }
            }
        }
        if props["vertical_alignment"] != "top" {
            return Err(fail("cell requires explicit top alignment"));
        }
        if props["text_wrap"] != true {
            return Err(fail("cell requires explicit text wrapping"));
        }
        let base = cell["text_properties"]["preset_identifier"]
            .as_str()
            .ok_or_else(|| {
                fail("cell requires explicit text_properties with a paragraph preset")
            })?;
        for field in [
            "font_name",
            "font_size",
            "character_fill",
            "bold",
            "italic",
            "tracking",
        ] {
            let property =
                self.inherited_property(base, &format!("/character_properties/{field}"))?;
            let explicit = property.is_some_and(|v| match field {
                "font_name" => v.as_str().is_some_and(|v| !v.is_empty()),
                "font_size" => v.as_f64().is_some_and(|v| v.is_finite() && v > 0.0),
                "character_fill" => explicit_rgba(&v["color"]),
                "bold" | "italic" => v.is_boolean(),
                "tracking" => v.as_f64().is_some_and(f64::is_finite),
                _ => unreachable!("closed character property list"),
            });
            if !explicit {
                return Err(fail(
                    "cell text preset must supply explicit root font and character properties",
                ));
            }
        }
        let paragraphs = cell
            .pointer("/unformatted_value/rich_text/paragraphs")
            .and_then(Value::as_array)
            .filter(|p| !p.is_empty())
            .ok_or_else(|| fail("cell requires explicit rich text paragraphs"))?;
        self.numbered_ordinals_at(
            paragraphs,
            &format!("{location}/unformatted_value/rich_text/paragraphs"),
            StartPolicy::Product,
        )?;
        let empty = cell["value"] == ""
            && paragraphs.len() == 1
            && paragraphs[0] == serde_json::json!({"contents":[]});
        if !empty && paragraphs[0].get("style") != cell.get("text_properties") {
            return Err(fail(
                "cell text_properties must match the first inline paragraph style",
            ));
        }
        let mut root = base;
        while let Some(parent) = self.preset(root)?["parent_identifier"].as_str() {
            root = parent;
        }
        let mut plain = Vec::new();
        let mut labeled = false;
        for (i, p) in paragraphs.iter().enumerate() {
            let at = format!("{location}/unformatted_value/rich_text/paragraphs/{i}");
            let label = self.assert_list_paragraph(p, &at)?;
            if labeled && label.is_none() {
                return Err(error(
                    &at,
                    "paragraph after a list must explicitly select a list-style preset",
                ));
            }
            labeled = label == Some(true);
            if !empty {
                let style = p.get("style").ok_or_else(|| {
                    error(&at, "cell paragraph requires an explicit inline style")
                })?;
                let mut id = string(&style["preset_identifier"], &at)?;
                while id != root {
                    id = self.preset(id)?["parent_identifier"]
                        .as_str()
                        .ok_or_else(|| {
                            error(&at, "paragraph preset is not the cell root or a child")
                        })?;
                }
            }
            let contents = p["contents"]
                .as_array()
                .ok_or_else(|| error(&at, "rich text contents required"))?;
            let text = contents
                .iter()
                .map(|c| {
                    constituent_run(c)["string"]
                        .as_str()
                        .ok_or_else(|| error(&at, "rich text run string required"))
                })
                .collect::<Result<Vec<_>>>()?
                .concat();
            plain.push(text);
        }
        if cell["value"].as_str() != Some(plain.join("\n").as_str()) {
            return Err(fail("cell value differs from rich text"));
        }
        Ok(())
    }

    fn assert_paint_shapes(&self) -> Result<()> {
        for (owners, path) in [
            (&self.main["slides"], "main.json#/slides"),
            (
                &self.main["theme"]["slide_layouts"],
                "main.json#/theme/slide_layouts",
            ),
        ] {
            for (owner_index, owner) in owners
                .as_array()
                .ok_or("missing slides or layouts")?
                .iter()
                .enumerate()
            {
                let mut content_seen = false;
                for (index, object) in owner["contents"]
                    .as_array()
                    .ok_or("missing contents")?
                    .iter()
                    .enumerate()
                {
                    let Some(shape) = object["object"].get("shape") else {
                        content_seen = true;
                        continue;
                    };
                    let location = format!("{path}/{owner_index}/contents/{index}/object/shape");
                    if content_seen {
                        return Err(error(
                            &location,
                            "paint shapes must precede every content object",
                        ));
                    }
                    if !shape.get("geometry").is_some_and(Value::is_object) {
                        return Err(error(
                            &pointer(&location, "geometry"),
                            "paint shape must carry geometry",
                        ));
                    }
                    if shape.get("stroke").is_none_or(Value::is_null) {
                        return Err(error(
                            &pointer(&location, "stroke"),
                            "paint shape must carry an explicit stroke",
                        ));
                    }
                    for field in ["preset_identifier", "text"] {
                        if shape.get(field).is_some() {
                            return Err(error(
                                &pointer(&location, field),
                                "paint shapes have no preset or text",
                            ));
                        }
                    }
                    if object["source_kind"] == "placeholder"
                        || object.get("placeholder_info").is_some()
                    {
                        return Err(error(&location, "paint shape cannot be a placeholder"));
                    }
                }
            }
        }
        Ok(())
    }

    fn assert_character_presets(&self) -> Result<()> {
        const KEYS: &[&str] = &[
            "font_name",
            "font_size",
            "bold",
            "italic",
            "tracking",
            "character_fill",
            "strikethrough",
            "underline",
            "baseline_shift",
            "background_color",
        ];
        fn runs(value: &Value, location: &str, targets: &mut BTreeSet<String>) -> Result<()> {
            match value {
                Value::Object(object) => {
                    if let Some(run) = object.get("run") {
                        let at = pointer(location, "run");
                        if run.get("preset_identifier").is_some() {
                            return Err(error(
                                &at,
                                "run adopts character presets through style only",
                            ));
                        }
                        if let Some(style) = run.get("style") {
                            let fields = style.as_object().ok_or_else(|| {
                                error(&at, "run style must be a preset reference")
                            })?;
                            if fields.len() != 1 || !fields.contains_key("preset_identifier") {
                                return Err(error(
                                    &at,
                                    "run style must contain only preset_identifier",
                                ));
                            }
                            targets.insert(string(&style["preset_identifier"], &at)?.to_owned());
                        }
                    }
                    for (key, child) in object {
                        runs(child, &pointer(location, key), targets)?;
                    }
                }
                Value::Array(items) => {
                    for (i, child) in items.iter().enumerate() {
                        runs(child, &format!("{location}/{i}"), targets)?;
                    }
                }
                _ => {}
            }
            Ok(())
        }
        let mut targets = BTreeSet::new();
        runs(&self.main, "main.json#", &mut targets)?;
        for id in targets {
            let preset = self.preset(&id)?;
            let properties = preset["properties"]
                .as_object()
                .ok_or("missing character properties")?;
            if properties.is_empty() || properties.keys().any(|key| !KEYS.contains(&key.as_str())) {
                return Err(error(
                    "presets.json#",
                    format!("character preset {id:?} must contain a nonempty character delta"),
                ));
            }
            if preset.get("parent_identifier").is_some() {
                return Err(error(
                    "presets.json#",
                    format!("character preset {id:?} must not have parent_identifier"),
                ));
            }
        }
        let mut deltas = BTreeMap::new();
        for (index, preset) in self
            .presets
            .as_array()
            .ok_or("missing presets")?
            .iter()
            .enumerate()
        {
            let Some(properties) = preset["properties"].as_object() else {
                continue;
            };
            // Include orphan character presets, so an unused duplicate cannot
            // evade the independent uniqueness gate.
            if !properties.is_empty() && properties.keys().all(|key| KEYS.contains(&key.as_str())) {
                if preset.get("parent_identifier").is_some() {
                    return Err(error(
                        &format!("presets.json#/{index}/parent_identifier"),
                        "character preset cannot have a parent",
                    ));
                }
                let key = serde_json::to_string(properties)?;
                if let Some(previous) = deltas.insert(key, index) {
                    return Err(error(
                        &format!("presets.json#/{index}"),
                        format!("duplicate character delta from preset {previous}"),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Product entry: Apple schemas, structure and the measured text policy.
    pub fn validate_emitted(&self, schemas: &crate::schema::Schemas) -> Result<()> {
        self.assert_all_references_resolve()?;
        schemas.validate(self)
    }

    /// The expected slot comes from the source fixture, never the emitted tags.
    pub fn validate_emitted_with_picture_slot(
        &self,
        schemas: &crate::schema::Schemas,
        image_slot: Option<&str>,
    ) -> Result<()> {
        self.assert_all_references_resolve_with_picture_slot(&[], image_slot)?;
        schemas.validate(self)
    }

    pub fn validate_emitted_with_number_fonts(
        &self,
        schemas: &crate::schema::Schemas,
        number_fonts: NumberFontPairs<'_>,
    ) -> Result<()> {
        self.assert_all_references_resolve_with_number_fonts(number_fonts)?;
        schemas.validate(self)
    }

    /// Measurement controls deliberately violate the product text policy.
    pub fn validate_probe(&self, schemas: &crate::schema::Schemas) -> Result<()> {
        self.assert_backgrounds(true)?;
        schemas.validate(self)?;
        self.assert_probe_references_resolve()
    }

    pub fn assert_probe_references_resolve(&self) -> Result<()> {
        self.assert_references_resolve(true)
    }

    fn assert_references_resolve(&self, probe: bool) -> Result<()> {
        assert_no_reveal_controls(&self.main, "main.json#")?;
        let presets = self
            .presets
            .as_array()
            .ok_or_else(|| error("presets.json#", "expected an array"))?;
        let mut preset_targets = Targets::new();
        let mut parents = BTreeMap::new();
        for (index, preset) in presets.iter().enumerate() {
            let location = format!("presets.json#/{index}/identifier");
            let identifier = string(&preset["identifier"], &location)?;
            target(&mut preset_targets, identifier, location)?;
            if let Some(parent) = preset.get("parent_identifier") {
                let location = format!("presets.json#/{index}/parent_identifier");
                parents.insert(
                    identifier.to_owned(),
                    (string(parent, &location)?.to_owned(), location),
                );
            }
        }
        let mut layout_ids = Targets::new();
        let mut layout_names = Targets::new();
        if let Some(layouts) = self.main.pointer("/theme/slide_layouts") {
            let layouts = layouts
                .as_array()
                .ok_or_else(|| error("main.json#/theme/slide_layouts", "expected an array"))?;
            for (index, layout) in layouts.iter().enumerate() {
                for (field, targets) in
                    [("identifier", &mut layout_ids), ("name", &mut layout_names)]
                {
                    if let Some(value) = layout.get(field) {
                        let location = format!("main.json#/theme/slide_layouts/{index}/{field}");
                        target(targets, string(value, &location)?, location)?;
                    }
                }
            }
        }
        let slides = self
            .main
            .get("slides")
            .and_then(Value::as_array)
            .ok_or_else(|| error("main.json#/slides", "expected an array"))?;
        let mut slide_ids = Targets::new();
        for (index, slide) in slides.iter().enumerate() {
            if let Some(identifier) = slide.get("identifier") {
                let location = format!("main.json#/slides/{index}/identifier");
                target(&mut slide_ids, string(identifier, &location)?, location)?;
            }
            if slide.get("layout").is_none() {
                return Err(error(
                    &format!("main.json#/slides/{index}/layout"),
                    "missing explicit layout reference",
                ));
            }
        }
        let references = References {
            presets: preset_targets,
            layout_ids,
            layout_names,
            paragraph_style_names: style_names(&self.main, "paragraph_styles")?,
            list_style_names: style_names(&self.main, "list_styles")?,
        };
        for (document, root) in [("main.json", &self.main), ("presets.json", &self.presets)] {
            self.walk(root, &format!("{document}#"), &references)?;
        }
        self.assert_slide_placeholders(slides, probe)?;
        // Parents can point forward in a hand-written package, so cycle
        // detection is independent of the emitter's registration order.
        let mut completed = BTreeSet::new();
        for start in parents.keys() {
            let mut path = BTreeSet::new();
            let mut current = start.as_str();
            while let Some((parent, location)) = parents.get(current) {
                if completed.contains(current) {
                    break;
                }
                if !path.insert(current) {
                    return Err(error(
                        location,
                        format!("preset parent cycle through {current:?}"),
                    ));
                }
                current = parent;
            }
            completed.extend(path);
        }
        Ok(())
    }

    fn inherited_property<'a>(&'a self, identifier: &str, path: &str) -> Result<Option<&'a Value>> {
        let mut current = identifier.to_owned();
        loop {
            let preset = self.preset(&current)?;
            if let Some(value) = preset["properties"].pointer(path) {
                return Ok(Some(value));
            }
            let Some(parent) = preset["parent_identifier"].as_str() else {
                return Ok(None);
            };
            current = parent.to_owned();
        }
    }

    fn assert_measured_text(
        &self,
        value: &Value,
        location: &str,
        number_paths: &BTreeSet<String>,
        number: bool,
    ) -> Result<()> {
        let number = number || number_paths.contains(location);
        match value {
            Value::Object(object) => {
                // Images keep their own fixed-size policy; every placeholder
                // still needs geometry, and every text box needs the text policy.
                if object
                    .get("source_kind")
                    .is_some_and(|kind| kind == "placeholder")
                {
                    for payload in object
                        .get("object")
                        .and_then(Value::as_object)
                        .into_iter()
                        .flat_map(|o| o.values())
                    {
                        if !payload.get("geometry").is_some_and(Value::is_object) {
                            return Err(error(location, "placeholder must carry geometry"));
                        }
                    }
                }
                for (key, child) in object {
                    let location = pointer(location, key);
                    if key == "textbox" {
                        self.assert_textbox_policy(
                            child,
                            &location,
                            number_paths.contains(&location),
                        )?;
                    }
                    if key == "hyperlink" {
                        Self::assert_hyperlink(child, &location)?;
                    }
                    if key == "run"
                        && child["string"]
                            .as_str()
                            .is_some_and(|text| text.contains(UNSUPPORTED_RUN_SEPARATORS))
                    {
                        return Err(error(
                            &pointer(&location, "string"),
                            "run string contains a paragraph break or unmeasured separator; use separate paragraphs or U+2028 line breaks",
                        ));
                    }
                    if key == "run"
                        && (number || child.get("style").is_some())
                        && child["string"]
                            .as_str()
                            .is_some_and(|text| text.contains('\u{2028}'))
                    {
                        return Err(error(
                            &pointer(&location, "string"),
                            "number or styled run must not contain U+2028",
                        ));
                    }
                    self.assert_measured_text(child, &location, number_paths, number)?;
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    self.assert_measured_text(
                        child,
                        &format!("{location}/{index}"),
                        number_paths,
                        number,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn assert_hyperlink(field: &Value, location: &str) -> Result<()> {
        let field_object = field
            .as_object()
            .ok_or_else(|| error(location, "hyperlink must be an object"))?;
        if field_object
            .keys()
            .any(|key| key != "target" && key != "run")
        {
            return Err(error(
                location,
                "hyperlink must contain only target and run",
            ));
        }
        let target = field["target"].as_object().ok_or_else(|| {
            error(
                &pointer(location, "target"),
                "hyperlink must have a URL target",
            )
        })?;
        if target.keys().any(|key| key != "url") {
            return Err(error(location, "hyperlink target must contain only url"));
        }
        let at = pointer(&pointer(location, "target"), "url");
        let url = field["target"]["url"]
            .as_str()
            .ok_or_else(|| error(&at, "hyperlink must have a url string"))?;
        let url = url::Url::parse(url)
            .map_err(|_| error(&at, "hyperlink url must be absolute and valid"))?;
        if !matches!(url.scheme(), "http" | "https" | "mailto" | "tel") {
            return Err(error(&at, "hyperlink url has an unsupported scheme"));
        }
        let at = pointer(location, "run");
        let run = field["run"]
            .as_object()
            .ok_or_else(|| error(&at, "hyperlink must contain one run"))?;
        let text = run
            .get("string")
            .and_then(Value::as_str)
            .ok_or_else(|| error(&at, "hyperlink run must have a string"))?;
        if text.is_empty() {
            return Err(error(&at, "hyperlink run string must not be empty"));
        }
        if text.contains('\u{2028}') {
            return Err(error(&at, "hyperlink run must not contain U+2028"));
        }
        Ok(())
    }

    fn assert_textbox_policy(&self, textbox: &Value, location: &str, number: bool) -> Result<()> {
        let geometry = textbox
            .get("geometry")
            .filter(|g| g.is_object())
            .ok_or_else(|| error(location, "text box must carry geometry"))?;
        for (field, required) in [("width_valid", true), ("height_valid", false)] {
            if number && field == "width_valid" {
                continue;
            }
            if geometry[field].as_bool() != Some(required) {
                return Err(error(
                    &format!("{location}/geometry/{field}"),
                    format!("measured text policy requires {required}"),
                ));
            }
        }
        let box_id = string(
            &textbox["preset_identifier"],
            &format!("{location}/preset_identifier"),
        )?;
        for (field, required) in [
            ("vertical_alignment", serde_json::json!("top")),
            ("shrink_to_fit", serde_json::json!(false)),
        ] {
            let path = format!("/layout_properties/{field}");
            let actual = textbox
                .pointer(&path)
                .or(self.inherited_property(box_id, &path)?);
            if actual != Some(&required) {
                return Err(error(
                    location,
                    format!("measured text policy requires {field} = {required}"),
                ));
            }
        }
        for edge in ["left", "top", "right", "bottom"] {
            let path = format!("/layout_properties/padding/{edge}");
            let actual = textbox
                .pointer(&path)
                .or(self.inherited_property(box_id, &path)?);
            if actual.and_then(Value::as_f64) != Some(0.0) {
                return Err(error(
                    location,
                    format!("measured text policy requires zero {edge} padding"),
                ));
            }
        }
        let path = "/paragraph_properties/preset_identifier";
        let base = textbox
            .pointer(path)
            .or(self.inherited_property(box_id, path)?)
            .and_then(Value::as_str)
            .ok_or_else(|| error(location, "text box must name its paragraph preset"))?;
        self.numbered_ordinals_at(
            textbox["text"]["paragraphs"]
                .as_array()
                .into_iter()
                .flatten(),
            &format!("{location}/text/paragraphs"),
            StartPolicy::Product,
        )?;
        let mut labeled = false;
        for (index, paragraph) in textbox["text"]["paragraphs"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            let paragraph_location = format!("{location}/text/paragraphs/{index}");
            let label = self.assert_list_paragraph(paragraph, &paragraph_location)?;
            if label.is_none() && labeled {
                return Err(error(
                    &format!("{paragraph_location}/list_style"),
                    "paragraph after a list must explicitly select a list-style preset",
                ));
            }
            labeled = label == Some(true);
            if let Some(style) = paragraph.get("style") {
                let location =
                    format!("{location}/text/paragraphs/{index}/style/preset_identifier");
                let mut current = string(&style["preset_identifier"], &location)?.to_owned();
                loop {
                    if current == base {
                        break;
                    }
                    let preset = self.preset(&current)?;
                    let Some(parent) = preset["parent_identifier"].as_str() else {
                        return Err(error(
                            &location,
                            "paragraph preset is not the box's base or a child of it",
                        ));
                    };
                    current = parent.to_owned();
                }
            }
            if labeled {
                let id = paragraph["style"]["preset_identifier"]
                    .as_str()
                    .unwrap_or(base);
                for field in ["left_indent", "first_line_indent"] {
                    let path = format!("/{field}");
                    let value = paragraph["style"]
                        .get(field)
                        .or(self.inherited_property(id, &path)?);
                    if value.is_some_and(|value| value.as_f64() != Some(0.0)) {
                        return Err(error(
                            &paragraph_location,
                            "native list placement must not add paragraph indents",
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn assert_list_paragraph(&self, paragraph: &Value, location: &str) -> Result<Option<bool>> {
        let Some(style) = paragraph.get("list_style") else {
            if paragraph.get("list_level").is_some() || paragraph.get("list_start").is_some() {
                return Err(error(
                    &format!("{location}/list_style"),
                    "list_level/list_start require a list-style preset",
                ));
            }
            return Ok(None);
        };
        let style_location = format!("{location}/list_style");
        let fields = style
            .as_object()
            .ok_or_else(|| error(&style_location, "expected a list-style preset reference"))?;
        if fields.len() != 1 || !fields.contains_key("preset_identifier") {
            return Err(error(
                &style_location,
                "expected only a list-style preset reference",
            ));
        }
        let id = string(&style["preset_identifier"], &style_location)?;
        let levels = self
            .inherited_property(id, "/levels")?
            .and_then(Value::as_array)
            .ok_or_else(|| {
                error(
                    &style_location,
                    "reference does not resolve to a list-style preset with levels",
                )
            })?;
        if levels.is_empty() || levels.len() > 9 {
            return Err(error(
                &style_location,
                "list-style levels must contain 1 through 9 entries",
            ));
        }
        let level = paragraph["list_level"]
            .as_u64()
            .filter(|&level| level <= 8)
            .ok_or_else(|| {
                error(
                    &format!("{location}/list_level"),
                    "list_level must be an explicit integer in 0..=8",
                )
            })? as usize;
        let level = levels.get(level).ok_or_else(|| {
            error(
                &format!("{location}/list_level"),
                "list_level is outside its style's levels",
            )
        })?;
        let label = &level["label"];
        let numbered = label.get("number").is_some();
        if let Some(start) = paragraph.get("list_start") {
            if !numbered {
                return Err(error(
                    &format!("{location}/list_start"),
                    "list_start is allowed only on a numbered label",
                ));
            }
            if !start
                .as_u64()
                .is_some_and(|start| (1..=u64::from(u32::MAX)).contains(&start))
            {
                return Err(error(
                    &format!("{location}/list_start"),
                    "list_start must be an explicit positive u32 ordinal",
                ));
            }
        }
        if label != "none" && !numbered && label.get("string").is_none() {
            return Err(error(&style_location, "unknown list label"));
        }
        Ok(Some(label != "none"))
    }

    fn assert_slide_placeholders(&self, slides: &[Value], probe: bool) -> Result<()> {
        for (slide_index, slide) in slides.iter().enumerate() {
            let Some(contents) = slide.get("contents") else {
                continue;
            };
            let location = format!("main.json#/slides/{slide_index}/contents");
            let contents = contents
                .as_array()
                .ok_or_else(|| error(&location, "expected an array"))?;
            let mut claimed = BTreeSet::new();
            for (object_index, object) in contents.iter().enumerate() {
                let object_location = format!("{location}/{object_index}");
                let location = format!("{object_location}/placeholder_info");
                // Absence is a user object; null and non-string values are invalid.
                match object.get("source_kind").map(Value::as_str) {
                    Some(Some("placeholder")) => {
                        let info = object
                            .get("placeholder_info")
                            .filter(|info| info.is_object())
                            .ok_or_else(|| {
                                error(&location, "placeholder object requires placeholder_info")
                            })?;
                        let layouts = self
                            .main
                            .pointer("/theme/slide_layouts")
                            .and_then(Value::as_array)
                            .ok_or_else(|| error(&location, "missing attached layout"))?;
                        let candidates: Vec<_> = layouts
                            .iter()
                            .filter(|layout| {
                                layout.get("identifier") == slide.get("layout")
                                    || layout.get("name") == slide.get("layout")
                            })
                            .collect();
                        let [layout] = candidates.as_slice() else {
                            return Err(error(
                                &location,
                                "placeholder requires exactly one attached layout",
                            ));
                        };
                        let matches: Vec<_> = layout["contents"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .enumerate()
                            .filter(|(_, object)| {
                                object.get("placeholder_info").is_some_and(|candidate| {
                                    numbers::same_placeholder(candidate, info)
                                })
                            })
                            .map(|(index, _)| index)
                            .collect();
                        let [matched] = matches.as_slice() else {
                            if probe && matches.is_empty() && numbers::is_number(object) {
                                continue;
                            }
                            return Err(error(&location, format!("placeholder_info must match exactly one object in the attached layout; found {}", matches.len())));
                        };
                        if !claimed.insert(*matched) {
                            return Err(error(&location, "layout placeholder is already claimed by another object on this slide"));
                        }
                    }
                    Some(Some("user")) | None => {
                        if object.get("placeholder_info").is_some() {
                            return Err(error(
                                &location,
                                "user object must not have placeholder_info",
                            ));
                        }
                    }
                    Some(_) => {
                        return Err(error(
                            &format!("{object_location}/source_kind"),
                            "source_kind must be \"placeholder\", \"user\", or absent",
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn walk(&self, value: &Value, location: &str, references: &References) -> Result<()> {
        match value {
            Value::Object(object) => {
                for (key, child) in object {
                    let location = pointer(location, key);
                    match key.as_str() {
                        "preset_identifier" | "parent_identifier" => {
                            let reference = string(child, &location)?;
                            if !references.presets.contains_key(reference) {
                                return Err(error(
                                    &location,
                                    format!("missing preset target {reference:?}"),
                                ));
                            }
                        }
                        // ParagraphProperties also contains bare style
                        // references, resolved by preset ID or stylesheet name.
                        "following_style" | "list_style" if child.is_string() => {
                            let reference = string(child, &location)?;
                            let names = if key == "following_style" {
                                &references.paragraph_style_names
                            } else {
                                &references.list_style_names
                            };
                            if !references.presets.contains_key(reference) {
                                match names.get(reference) {
                                    None => {
                                        return Err(error(
                                            &location,
                                            format!("missing style target {reference:?}"),
                                        ))
                                    }
                                    Some(matches) if matches.len() > 1 => {
                                        return Err(error(
                                            &location,
                                            format!(
                                            "ambiguous style name {reference:?}, declared at {}",
                                            matches.join(", "),
                                        ),
                                        ));
                                    }
                                    Some(_) => {}
                                }
                            }
                        }
                        "layout" => {
                            let reference = string(child, &location)?;
                            if !references.layout_ids.contains_key(reference)
                                && !references.layout_names.contains_key(reference)
                            {
                                return Err(error(
                                    &location,
                                    format!("missing layout target {reference:?}"),
                                ));
                            }
                        }
                        "indirect" => {
                            // identifier selects Data/<identifier>; filename is
                            // the fallback only when identifier is absent.
                            let field = if child.get("identifier").is_some() {
                                "identifier"
                            } else {
                                "filename"
                            };
                            let location = pointer(&location, field);
                            let reference = string(&child[field], &location)?;
                            if !filename_is_flat(reference) {
                                return Err(error(
                                    &location,
                                    format!("escaping or non-flat resource path {reference:?}"),
                                ));
                            }
                            if !self.entries.contains_key(&format!("Data/{reference}")) {
                                return Err(error(
                                    &location,
                                    format!("missing resource target {reference:?}"),
                                ));
                            }
                        }
                        _ => {}
                    }
                    self.walk(child, &location, references)?;
                }
            }
            Value::Array(array) => {
                for (index, child) in array.iter().enumerate() {
                    self.walk(child, &pointer(location, &index.to_string()), references)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use serde_json::{json, Value};
    use zip::{write::SimpleFileOptions, ZipWriter};

    use super::KeyxPackage;

    #[test]
    fn keyx_background_resources_reject_mutations() {
        let bytes = crate::fixtures::layout_binding_package().unwrap().bytes;
        let original = KeyxPackage::read(&bytes).unwrap();
        let root = "/theme/slide_layouts/0/background/standard/image/resource/indirect/filename";
        let filename = original.main.pointer(root).unwrap().as_str().unwrap();
        let png = &original.entries[&format!("Data/{filename}")];
        for (name, replacement, rule) in [
            (filename, b"\xff\xd8\xff".to_vec(), "magic bytes"),
            (filename, b"\x89PNG\r\n\x1a\n".to_vec(), "valid PNG"),
            (filename, png[..png.len() - 12].to_vec(), "valid PNG"),
            (
                "resolved.jpg",
                crate::source_support::fixture_image_bytes("native.jpg"),
                "must be a PNG",
            ),
            (
                "resolved.gif",
                crate::source_support::fixture_image_bytes("native.gif"),
                "must be a PNG",
            ),
            (
                filename,
                crate::fixtures::animated_probe_png().unwrap(),
                "still PNG",
            ),
        ] {
            let mut package = KeyxPackage::read(&bytes).unwrap();
            *package.main.pointer_mut(root).unwrap() = json!(name);
            package.entries.insert(format!("Data/{name}"), replacement);
            let message = package
                .assert_all_references_resolve()
                .expect_err("accepted invalid background resource")
                .to_string();
            assert!(
                message.contains(&format!("main.json#{root}")) && message.contains(rule),
                "{message}"
            );
        }
    }

    #[test]
    fn independent_gif_metadata_counts_complete_frames_before_any_stop() {
        const STILL: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
        let mut animated = STILL[..STILL.len() - 1].to_vec();
        animated.extend_from_slice(&STILL[19..]);
        for length in 0..animated.len() {
            let metadata = super::gif_metadata(&animated[..length]);
            let complete =
                usize::from(length >= STILL.len() - 1) + usize::from(length >= animated.len() - 1);
            assert_eq!(metadata.frames, complete, "prefix {length}");
            assert_eq!(metadata.loop_count, None);
        }
        for count in [0u16, 1, 256, u16::MAX] {
            let mut bytes = animated[..animated.len() - 1].to_vec();
            let start = bytes.len();
            bytes.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
            bytes.extend_from_slice(&count.to_le_bytes());
            bytes.extend_from_slice(b"\x00;");
            for length in start..bytes.len() {
                let metadata = super::gif_metadata(&bytes[..length]);
                assert_eq!(metadata.frames, 2);
                assert_eq!(
                    metadata.loop_count,
                    (length >= bytes.len() - 2).then_some(count)
                );
            }
        }
        for (mut bytes, expected) in [(STILL.to_vec(), 1), (animated.clone(), 2)] {
            bytes.pop();
            bytes.push(b'?');
            bytes.extend_from_slice(&animated[19..]);
            assert_eq!(super::gif_metadata(&bytes).frames, expected);
        }
        let mut bytes = STILL.to_vec();
        bytes.extend_from_slice(&animated[19..]);
        assert_eq!(super::gif_metadata(&bytes).frames, 1);
    }

    #[test]
    fn keyx_checker_rejects_picture_magic_extension_mismatches() {
        let bytes = crate::fixtures::pictures_package().unwrap().bytes;
        let original = KeyxPackage::read(&bytes).unwrap();
        original.assert_all_references_resolve().unwrap();
        for extension in ["png", "jpg", "gif"] {
            let filename = original
                .entries
                .keys()
                .find(|name| name.ends_with(&format!(".{extension}")))
                .unwrap();
            for replacement in [b"\x89PNG\r\n\x1a\n".as_slice(), b"\xff\xd8\xff", b"GIF89a"] {
                if original.entries[filename].starts_with(replacement) {
                    continue;
                }
                let mut package = KeyxPackage::read(&bytes).unwrap();
                package
                    .entries
                    .insert(filename.clone(), replacement.to_vec());
                let error = package
                    .assert_all_references_resolve()
                    .expect_err("accepted bytes of another media kind")
                    .to_string();
                assert!(
                    error.contains("magic") && error.contains("extension"),
                    "{extension}: {error}"
                );
            }
        }
        let bytes =
            crate::fixtures::gif_emission_package(&crate::fixtures::animated_probe_gif(), true)
                .unwrap()
                .bytes;
        let mut package = KeyxPackage::read(&bytes).unwrap();
        let filename = package
            .entries
            .keys()
            .find(|name| name.ends_with(".gif"))
            .unwrap()
            .clone();
        package
            .entries
            .insert(filename, b"\x89PNG\r\n\x1a\n".to_vec());
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted PNG movie resource")
            .to_string();
        assert!(
            error.contains("magic") && error.contains("extension"),
            "{error}"
        );
    }

    #[test]
    fn keyx_checker_rejects_wrong_picture_and_movie_tags_even_when_layout_matches() {
        for animated in [false, true] {
            let gif = if animated {
                crate::fixtures::animated_probe_gif()
            } else {
                crate::source_support::fixture_image_bytes("native.gif")
            };
            let bytes = crate::fixtures::gif_emission_package(&gif, true)
                .unwrap()
                .bytes;
            for tag in [
                json!({"tagged":"wrong-slot"}),
                json!({"defined":{"kind":"body"}}),
                json!({}),
            ] {
                let mut package = KeyxPackage::read(&bytes).unwrap();
                for path in ["/slides/0", "/theme/slide_layouts/0"] {
                    let owner = package.main.pointer_mut(path).unwrap();
                    for object in owner["contents"].as_array_mut().unwrap() {
                        if object["object"]
                            .get("image")
                            .or_else(|| object["object"].get("movie"))
                            .is_some()
                        {
                            object["placeholder_info"] = tag.clone();
                        }
                    }
                }
                let error = package
                    .assert_all_references_resolve()
                    .expect_err("accepted the wrong image slot tag")
                    .to_string();
                assert!(
                    error.contains("placeholder_info") && error.contains("image"),
                    "{error}"
                );
            }
            let bytes = crate::fixtures::gif_emission_package(&gif, false)
                .unwrap()
                .bytes;
            let mut package = KeyxPackage::read(&bytes).unwrap();
            let object = package.main["slides"][0]["contents"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|o| {
                    o["source_kind"] == "user"
                        && o["object"]
                            .get("image")
                            .or_else(|| o["object"].get("movie"))
                            .is_some()
                })
                .unwrap();
            object["placeholder_info"] = json!({"tagged":"image"});
            let error = package
                .assert_all_references_resolve()
                .expect_err("accepted tag on free picture")
                .to_string();
            assert!(error.contains("placeholder_info"), "{error}");
        }
    }

    fn documents() -> (Value, Value) {
        (
            json!({
                "theme": {"slide_layouts": [{"identifier": "layout", "name": "minimal"}]},
                "slides": [{"layout": "layout"}]
            }),
            json!([]),
        )
    }

    fn placeholder_documents() -> (Value, Value) {
        let (mut main, presets) = documents();
        let info = json!({"defined": {"kind": "body"}});
        let contents = json!([
            {"source_kind": "placeholder", "placeholder_info": info, "object": {}}
        ]);
        main["theme"]["slide_layouts"][0]["contents"] = contents.clone();
        main["slides"][0]["contents"] = contents;
        (main, presets)
    }

    fn archive(main: Value, presets: Value, extras: &[(&str, &[u8])]) -> Vec<u8> {
        archive_with_manifest(main, presets, json!({"package_version": "1.0"}), extras)
    }

    fn archive_with_manifest(
        main: Value,
        presets: Value,
        manifest: Value,
        extras: &[(&str, &[u8])],
    ) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in [
            ("main.json", serde_json::to_vec(&main).unwrap()),
            ("presets.json", serde_json::to_vec(&presets).unwrap()),
            ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
        ] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(&bytes).unwrap();
        }
        for (name, bytes) in extras {
            if name.ends_with('/') {
                zip.add_directory(*name, SimpleFileOptions::default())
                    .unwrap();
            } else {
                zip.start_file(*name, SimpleFileOptions::default()).unwrap();
                zip.write_all(bytes).unwrap();
            }
        }
        zip.finish().unwrap().into_inner()
    }

    fn rejection(main: Value, presets: Value, pointer: &str, message: &str) {
        let error = KeyxPackage::read(&archive(main, presets, &[]))
            .and_then(|p| p.assert_probe_references_resolve())
            .unwrap_err()
            .to_string();
        let (location, detail) = error.split_once(": ").expect("a located checker error");
        assert!(location.contains(pointer), "{error}");
        assert!(detail.contains(message), "{error}");
    }

    #[test]
    fn keyx_checker_requires_unique_attached_placeholder_and_no_user_placeholder() {
        let (main, presets) = placeholder_documents();
        KeyxPackage::read(&archive(main.clone(), presets.clone(), &[]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();

        for (changed, message) in [
            (json!({"tagged": "body"}), "must match exactly one"),
            (Value::Null, "requires placeholder_info"),
        ] {
            let mut invalid = main.clone();
            invalid["slides"][0]["contents"][0]["placeholder_info"] = changed;
            rejection(
                invalid,
                presets.clone(),
                "main.json#/slides/0/contents/0/placeholder_info",
                message,
            );
        }
        let mut missing = main.clone();
        missing["slides"][0]["contents"][0]
            .as_object_mut()
            .unwrap()
            .remove("placeholder_info");
        rejection(
            missing,
            presets.clone(),
            "main.json#/slides/0/contents/0/placeholder_info",
            "requires placeholder_info",
        );
        let mut duplicate = main.clone();
        let repeated = duplicate["theme"]["slide_layouts"][0]["contents"][0].clone();
        duplicate["theme"]["slide_layouts"][0]["contents"]
            .as_array_mut()
            .unwrap()
            .push(repeated);
        rejection(
            duplicate,
            presets.clone(),
            "main.json#/slides/0/contents/0/placeholder_info",
            "must match exactly one",
        );

        let mut foreign = main.clone();
        foreign["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "identifier": "foreign", "name": "other", "contents": []
            }));
        foreign["slides"][0]["layout"] = json!("foreign");
        rejection(
            foreign,
            presets.clone(),
            "main.json#/slides/0/contents/0/placeholder_info",
            "must match exactly one",
        );

        for source in [Some("user"), None] {
            let mut user = main.clone();
            if let Some(source) = source {
                user["slides"][0]["contents"][0]["source_kind"] = json!(source);
            } else {
                user["slides"][0]["contents"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("source_kind");
            }
            rejection(
                user.clone(),
                presets.clone(),
                "main.json#/slides/0/contents/0/placeholder_info",
                "user object must not have placeholder_info",
            );
            user["slides"][0]["contents"][0]
                .as_object_mut()
                .unwrap()
                .remove("placeholder_info");
            KeyxPackage::read(&archive(user, presets.clone(), &[]))
                .unwrap()
                .assert_probe_references_resolve()
                .unwrap();
        }
    }

    #[test]
    fn keyx_checker_rejects_unsupported_source_kinds() {
        let (main, presets) = placeholder_documents();
        for source in [
            json!("layout"),
            json!("unknown"),
            json!("user "),
            Value::Null,
            json!(0),
            json!(true),
            json!([]),
            json!({}),
        ] {
            for with_info in [true, false] {
                let mut invalid = main.clone();
                invalid["slides"][0]["contents"][0]["source_kind"] = source.clone();
                if !with_info {
                    invalid["slides"][0]["contents"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("placeholder_info");
                }
                rejection(
                    invalid,
                    presets.clone(),
                    "main.json#/slides/0/contents/0/source_kind",
                    "source_kind must be \"placeholder\", \"user\", or absent",
                );
            }
        }
    }

    #[test]
    fn keyx_checker_rejects_repeated_placeholder_claims_per_slide() {
        let (main, presets) = placeholder_documents();
        let mut duplicate = main.clone();
        let mut repeated = duplicate["slides"][0]["contents"][0].clone();
        repeated["object"] = json!({"different_content": true});
        duplicate["slides"][0]["contents"]
            .as_array_mut()
            .unwrap()
            .push(repeated);
        rejection(
            duplicate,
            presets.clone(),
            "main.json#/slides/0/contents/1/placeholder_info",
            "layout placeholder is already claimed by another object on this slide",
        );

        // Claims are scoped to one slide, and different placeholders on the
        // same slide can each be claimed once.
        let mut valid = main;
        let second = json!({"source_kind": "placeholder", "placeholder_info": {"tagged": "body"}, "object": {}});
        valid["theme"]["slide_layouts"][0]["contents"]
            .as_array_mut()
            .unwrap()
            .push(second.clone());
        valid["slides"][0]["contents"]
            .as_array_mut()
            .unwrap()
            .push(second);
        let next_slide = valid["slides"][0].clone();
        valid["slides"].as_array_mut().unwrap().push(next_slide);
        KeyxPackage::read(&archive(valid, presets, &[]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();
    }

    #[test]
    fn keyx_checker_rejects_duplicate_zip_entries() {
        let (main, presets) = documents();
        let mut bytes = archive(main, presets, &[("dupe.json", b"{}")]);
        // ZIP writers reject duplicate names. Rewrite both filename headers in
        // this hand-built archive; filenames do not participate in data CRCs.
        for i in 0..bytes.len() - 8 {
            if &bytes[i..i + 9] == b"dupe.json" {
                bytes[i..i + 9].copy_from_slice(b"main.json");
            }
        }
        let error = KeyxPackage::read(&bytes).err().unwrap().to_string();
        assert!(error.contains("/entries/3"), "{error}");
        assert!(error.contains("duplicate"), "{error}");
    }

    #[test]
    fn keyx_checker_rejects_duplicate_preset_targets() {
        let (main, _) = documents();
        rejection(
            main,
            json!([
                {"identifier": "p", "properties": {}},
                {"identifier": "p", "properties": {}}
            ]),
            "presets.json#/1/identifier",
            "duplicate",
        );
    }

    #[test]
    fn keyx_checker_rejects_duplicate_layout_targets() {
        let (mut main, presets) = documents();
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier": "layout", "name": "other"}));
        rejection(
            main,
            presets,
            "main.json#/theme/slide_layouts/1/identifier",
            "duplicate",
        );
    }

    #[test]
    fn keyx_checker_rejects_duplicate_layout_names() {
        let (mut main, presets) = documents();
        main["theme"]["slide_layouts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"identifier": "other", "name": "minimal"}));
        rejection(
            main,
            presets,
            "main.json#/theme/slide_layouts/1/name",
            "duplicate",
        );
    }

    #[test]
    fn keyx_checker_rejects_duplicate_slide_targets() {
        let (mut main, presets) = documents();
        main["slides"] = json!([
            {"identifier": "slide", "layout": "layout"},
            {"identifier": "slide", "layout": "layout"}
        ]);
        rejection(main, presets, "main.json#/slides/1/identifier", "duplicate");
    }

    #[test]
    fn keyx_checker_rejects_slides_without_an_explicit_layout() {
        let (mut main, presets) = documents();
        main["slides"][0].as_object_mut().unwrap().remove("layout");
        rejection(main, presets, "main.json#/slides/0/layout", "missing");
    }

    #[test]
    fn keyx_checker_rejects_missing_layout() {
        let (mut main, presets) = documents();
        main["slides"][0]["layout"] = json!("missing");
        rejection(main, presets, "main.json#/slides/0/layout", "missing");
    }

    #[test]
    fn keyx_checker_walks_nested_preset_payloads() {
        let (main, _) = documents();
        rejection(
            main,
            json!([{"identifier": "box", "properties": {
                "paragraph_properties": {"preset_identifier": "missing"}
            }}]),
            "presets.json#/0/properties/paragraph_properties/preset_identifier",
            "missing",
        );
    }

    #[test]
    fn keyx_checker_rejects_missing_string_style_references_in_presets() {
        for field in ["following_style", "list_style"] {
            let properties = serde_json::Map::from_iter([(field.to_owned(), json!("missing"))]);
            rejection(
                documents().0,
                json!([{"identifier": "p", "properties": properties}]),
                &format!("presets.json#/0/properties/{field}"),
                "missing",
            );
        }
    }

    #[test]
    fn keyx_checker_resolves_stylesheet_style_names() {
        let (mut main, _) = documents();
        main["stylesheet"] = json!({
            "paragraph_styles": [{"name": "Next", "properties": {}}],
            "list_styles": [{"name": "Plain", "properties": {"levels": [{"label": "none"}]}}]
        });
        let presets = json!([{"identifier": "p", "properties": {
            "following_style": "Next", "list_style": "Plain"
        }}]);
        KeyxPackage::read(&archive(main, presets, &[]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();
    }

    #[test]
    fn keyx_checker_accepts_duplicate_style_names_without_by_name_references() {
        let (mut main, presets) = documents();
        main["stylesheet"] = json!({
            "paragraph_styles": [{"name": "Shared", "properties": {}}, {"name": "Shared", "properties": {}}],
            "list_styles": [{"name": "Shared", "properties": {}}, {"name": "Shared", "properties": {}}]
        });
        KeyxPackage::read(&archive(main, presets, &[]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();
    }

    #[test]
    fn keyx_checker_rejects_ambiguous_by_name_style_references() {
        for (field, collection) in [
            ("following_style", "paragraph_styles"),
            ("list_style", "list_styles"),
        ] {
            let (mut main, _) = documents();
            main["stylesheet"] = json!({collection: [
                {"name": "Shared", "properties": {}},
                {"name": "Shared", "properties": {}}
            ]});
            let properties = serde_json::Map::from_iter([(field.to_owned(), json!("Shared"))]);
            rejection(
                main,
                json!([{"identifier": "p", "properties": properties}]),
                &format!("presets.json#/0/properties/{field}"),
                "ambiguous",
            );
        }
    }

    #[test]
    fn keyx_checker_resolves_style_preset_identifiers_before_names() {
        let (mut main, _) = documents();
        main["stylesheet"] = json!({
            "paragraph_styles": [{"name": "style-id", "properties": {}}, {"name": "style-id", "properties": {}}],
            "list_styles": [{"name": "style-id", "properties": {}}, {"name": "style-id", "properties": {}}]
        });
        let presets = json!([
            {"identifier": "style-id", "properties": {}},
            {"identifier": "p", "properties": {"following_style": "style-id", "list_style": "style-id"}}
        ]);
        KeyxPackage::read(&archive(main, presets, &[]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();
    }

    #[test]
    fn keyx_checker_rejects_case_colliding_resource_entries() {
        let (main, presets) = documents();
        let error = KeyxPackage::read(&archive(
            main,
            presets,
            &[("Data/image.png", b"first"), ("Data/IMAGE.PNG", b"second")],
        ))
        .err()
        .unwrap()
        .to_string();
        assert!(error.contains("archive#/entries/4"), "{error}");
        assert!(error.contains("duplicate"), "{error}");
    }

    #[test]
    fn keyx_checker_rejects_unsupported_manifest_version() {
        let (main, presets) = documents();
        let error = KeyxPackage::read(&archive_with_manifest(
            main,
            presets,
            json!({"package_version": "2.0"}),
            &[],
        ))
        .and_then(|p| p.assert_probe_references_resolve())
        .unwrap_err()
        .to_string();
        assert!(error.contains("manifest.json#"), "{error}");
    }

    #[test]
    fn keyx_checker_rejects_extra_manifest_keys() {
        let (main, presets) = documents();
        let error = KeyxPackage::read(&archive_with_manifest(
            main,
            presets,
            json!({"package_version": "1.0", "extra": true}),
            &[],
        ))
        .and_then(|p| p.assert_probe_references_resolve())
        .unwrap_err()
        .to_string();
        assert!(error.contains("manifest.json#"), "{error}");
    }

    #[test]
    fn keyx_checker_accepts_an_explicit_data_directory_entry() {
        let (main, presets) = documents();
        KeyxPackage::read(&archive(main, presets, &[("Data/", b"")]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();
    }

    #[test]
    fn keyx_checker_rejects_control_characters_in_resource_names() {
        let (mut main, presets) = documents();
        let error = KeyxPackage::read(&archive(
            main.clone(),
            presets.clone(),
            &[("Data/line\nbreak.png", b"x")],
        ))
        .err()
        .unwrap()
        .to_string();
        assert!(error.contains("archive#/entries/3"), "{error}");
        assert!(error.contains("path"), "{error}");
        main["slides"][0]["resource"] = json!({"indirect": {"filename": "line\nbreak.png"}});
        rejection(
            main,
            presets,
            "main.json#/slides/0/resource/indirect/filename",
            "resource path",
        );
    }

    #[test]
    fn keyx_checker_walks_nested_main_references_with_escaped_pointers() {
        let (mut main, presets) = documents();
        main["slides"][0]["a/b~c"] = json!({"preset_identifier": "missing"});
        rejection(
            main,
            presets,
            "main.json#/slides/0/a~1b~0c/preset_identifier",
            "missing",
        );
    }

    #[test]
    fn keyx_checker_rejects_missing_parent() {
        let (main, _) = documents();
        rejection(
            main,
            json!([{"identifier": "p", "parent_identifier": "missing", "properties": {}}]),
            "presets.json#/0/parent_identifier",
            "missing",
        );
    }

    #[test]
    fn keyx_checker_rejects_parent_cycles() {
        for presets in [
            json!([
                {"identifier": "a", "parent_identifier": "b", "properties": {}},
                {"identifier": "b", "parent_identifier": "a", "properties": {}}
            ]),
            json!([{"identifier": "a", "parent_identifier": "a", "properties": {}}]),
        ] {
            rejection(documents().0, presets, "/parent_identifier", "cycle");
        }
    }

    #[test]
    fn keyx_checker_rejects_missing_resources_in_presets() {
        let (main, _) = documents();
        rejection(
            main,
            json!([{"identifier": "p", "properties": {"image": {
                "resource": {"indirect": {"filename": "missing.png"}}
            }}}]),
            "presets.json#/0/properties/image/resource/indirect/filename",
            "missing",
        );
    }

    #[test]
    fn keyx_checker_rejects_missing_resource_identifier_even_if_filename_exists() {
        let (mut main, presets) = documents();
        main["slides"][0]["resource"] = json!({"indirect": {
            "identifier": "missing.png", "filename": "present.png"
        }});
        let package =
            KeyxPackage::read(&archive(main, presets, &[("Data/present.png", b"png")])).unwrap();
        let error = package
            .assert_probe_references_resolve()
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("main.json#/slides/0/resource/indirect/identifier"),
            "{error}"
        );
        assert!(error.contains("missing"), "{error}");
    }

    #[test]
    fn keyx_checker_rejects_escaping_resource_paths() {
        for name in [
            "../outside.png",
            "/outside.png",
            "..\\outside.png",
            "sub/file.png",
            "C:outside.png",
            "..",
            "",
        ] {
            let (mut main, presets) = documents();
            main["slides"][0]["resource"] = json!({"indirect": {"filename": name}});
            rejection(
                main,
                presets,
                "main.json#/slides/0/resource/indirect/filename",
                "resource path",
            );
        }
        let (mut main, presets) = documents();
        main["slides"][0]["resource"] =
            json!({"indirect": {"filename": "safe.png", "identifier": "../escape"}});
        rejection(
            main,
            presets,
            "main.json#/slides/0/resource/indirect/identifier",
            "resource path",
        );
    }

    #[test]
    fn keyx_checker_rejects_escaping_zip_paths() {
        for name in ["Data/../outside.png", "Data/sub/file.png", "../main.json"] {
            let (main, presets) = documents();
            let error = KeyxPackage::read(&archive(main, presets, &[(name, b"x")]))
                .err()
                .unwrap()
                .to_string();
            assert!(error.contains("/entries/3"), "{error}");
            assert!(error.contains("path"), "{error}");
        }
    }

    #[test]
    fn keyx_checker_accepts_parent_chains_layout_names_and_both_resource_forms() {
        let (mut main, _) = documents();
        main["slides"][0] = json!({"layout": "minimal", "object": {
            "preset_identifier": "child",
            "image": {"resource": {"indirect": {"filename": "display.png", "identifier": "actual.png"}}}
        }});
        let presets = json!([
            {"identifier": "parent", "properties": {"resource": {"indirect": {"filename": "actual.png"}}}},
            {"identifier": "child", "parent_identifier": "parent", "properties": {}}
        ]);
        KeyxPackage::read(&archive(main, presets, &[("Data/actual.png", b"png")]))
            .unwrap()
            .assert_probe_references_resolve()
            .unwrap();
    }
}
#[test]
fn keyx_png_image_resources_reject_animation_before_idat_only() -> Result<()> {
    let still = crate::source_support::fixture_image_bytes("native.png");
    let bytes = crate::fixtures::png_emission_package(&still, true)?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    original.assert_all_references_resolve()?;
    let image = original.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|o| o["object"].get("image"))
        .unwrap();
    let filename = image["resource"]["indirect"]["filename"].as_str().unwrap();
    for plays in [0, 3] {
        let animated = crate::fixtures::animated_probe_png_with_plays(plays)?;
        let control = animated.windows(4).position(|w| w == b"acTL").unwrap() - 4;
        let second_frame = animated.windows(4).rposition(|w| w == b"fcTL").unwrap() - 4;
        let mut declared_one_frame = animated.clone();
        declared_one_frame[control + 8..control + 12].copy_from_slice(&1u32.to_be_bytes());
        let mut one_frame = animated[..second_frame].to_vec();
        one_frame.extend_from_slice(&animated[animated.len() - 12..]);
        let mut late_control = animated.clone();
        let chunk: Vec<_> = late_control.drain(control..control + 20).collect();
        let end = late_control.len() - 12; // Move acTL just before IEND, after IDAT.
        late_control.splice(end..end, chunk);
        for (replacement, is_animated) in [
            (animated.clone(), true),
            (declared_one_frame, true),
            (one_frame, false),
            (late_control, false),
            (animated[..animated.len() - 12].to_vec(), true),
            (animated[..animated.len() - 1].to_vec(), true),
            (animated[..animated.len() - 13].to_vec(), true),
            (animated[..second_frame + 37].to_vec(), false),
            (animated[..second_frame + 38].to_vec(), true),
        ] {
            let mut package = KeyxPackage::read(&bytes)?;
            *package
                .entries
                .get_mut(&format!("Data/{filename}"))
                .unwrap() = replacement;
            let result = package.assert_all_references_resolve();
            if is_animated {
                let error = result
                    .expect_err("accepted an APNG referenced by an image")
                    .to_string();
                assert!(
                    error.contains("/object/image/resource/indirect/filename")
                        && error.contains("single-frame"),
                    "{error}"
                );
            } else {
                result?;
            }
        }
    }
    Ok(())
}

#[test]
fn keyx_picture_resources_follow_complete_frame_classification() -> Result<()> {
    let bytes = crate::fixtures::pictures_package()?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    original.assert_all_references_resolve()?;
    let index = original.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .position(|o| o["object"]["image"]["description"] == "GIF")
        .unwrap();
    let root = format!("/slides/0/contents/{index}/object/image");
    let filename = original.main.pointer(&root).unwrap()["resource"]["indirect"]["filename"]
        .as_str()
        .unwrap();
    let animated = crate::fixtures::animated_probe_gif();
    let mut stray = animated[..animated.len() - 1].to_vec();
    stray.extend_from_slice(b"?ignored");
    for replacement in [
        animated.clone(),
        animated[..animated.len() - 1].to_vec(),
        stray,
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        *package
            .entries
            .get_mut(&format!("Data/{filename}"))
            .unwrap() = replacement;
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted invalid image resource")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{root}/resource/indirect/filename"))
                && error.contains("single-frame"),
            "{error}"
        );
    }
    let still = crate::source_support::fixture_image_bytes("native.gif");
    let mut stray = still[..still.len() - 1].to_vec();
    stray.extend_from_slice(b"?ignored");
    for replacement in [
        b"GIF89a".to_vec(),
        animated[..animated.len() - 2].to_vec(),
        still[..still.len() - 1].to_vec(),
        stray,
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        *package
            .entries
            .get_mut(&format!("Data/{filename}"))
            .unwrap() = replacement;
        package.assert_all_references_resolve()?;
    }
    // A renamed resource cannot evade the frame policy through its extension.
    for extension in ["png", "jpg"] {
        let mut package = KeyxPackage::read(&bytes)?;
        let filename = package.main["slides"][0]["contents"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["object"].get("image"))
            .filter_map(|image| image["resource"]["indirect"]["filename"].as_str())
            .find(|name| name.ends_with(&format!(".{extension}")))
            .unwrap()
            .to_owned();
        *package
            .entries
            .get_mut(&format!("Data/{filename}"))
            .unwrap() = animated.clone();
        let error = package
            .assert_all_references_resolve()
            .expect_err("animated GIF hidden under a still extension")
            .to_string();
        assert!(
            error.contains("/object/image/resource/indirect/filename")
                && error.contains("magic bytes must match its file extension"),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn keyx_movie_resources_require_animated_gifs_with_matching_loop_options() -> Result<()> {
    let bytes =
        crate::fixtures::gif_emission_package(&crate::fixtures::animated_probe_gif(), false)?.bytes;
    let original = KeyxPackage::read(&bytes)?;
    original.assert_all_references_resolve()?;
    let index = original.main["slides"][0]["contents"]
        .as_array()
        .unwrap()
        .iter()
        .position(|o| o["object"].get("movie").is_some())
        .unwrap();
    let root = format!("/slides/0/contents/{index}/object/movie");
    let filename = original.main.pointer(&root).unwrap()["resource"]["indirect"]["filename"]
        .as_str()
        .unwrap();
    let animated = crate::fixtures::animated_probe_gif();
    let static_gif = crate::source_support::fixture_image_bytes("native.gif");
    let mut invalid_header = animated.clone();
    invalid_header[..6].copy_from_slice(b"PNG89a");
    for (replacement, rule) in [
        (static_gif, "must be an animated image"),
        (
            crate::source_support::fixture_image_bytes("native.png"),
            "magic bytes must match its file extension",
        ),
        (invalid_header, "magic bytes must match its file extension"),
        (
            animated[..animated.len() - 2].to_vec(),
            "must be an animated image",
        ),
        (
            crate::fixtures::animated_probe_gif_with_loop(None),
            "finite counts play once",
        ),
        (
            crate::fixtures::animated_probe_gif_with_loop(Some(1)),
            "finite counts play once",
        ),
        (
            crate::fixtures::animated_probe_gif_with_loop(Some(256)),
            "finite counts play once",
        ),
    ] {
        let mut package = KeyxPackage::read(&bytes)?;
        *package
            .entries
            .get_mut(&format!("Data/{filename}"))
            .unwrap() = replacement;
        let error = package
            .assert_all_references_resolve()
            .expect_err("accepted invalid movie resource or loop")
            .to_string();
        assert!(
            error.contains(&format!("main.json#{root}")) && error.contains(rule),
            "{error}"
        );
    }
    let mut stray = animated[..animated.len() - 1].to_vec();
    stray.extend_from_slice(b"?ignored");
    for replacement in [animated[..animated.len() - 1].to_vec(), stray] {
        let mut package = KeyxPackage::read(&bytes)?;
        *package
            .entries
            .get_mut(&format!("Data/{filename}"))
            .unwrap() = replacement;
        package.assert_all_references_resolve()?;
    }
    Ok(())
}
