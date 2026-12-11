//! Family-name evidence from the editable export's own font files.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Component, PathBuf},
};

use super::design::{InvalidDesignValue, Typeface};

// Ceiling on name-table bytes, independent of container-declared sizes.
const MAX_NAME_TABLE_BYTES: usize = 4 * 1024 * 1024;
// Ceiling on decoded WOFF2 bytes through name's end; later tables are not needed.
const MAX_WOFF2_NAME_END: usize = 64 * 1024 * 1024;
// Ceiling on one encoded or UTF-8-decoded ID 1/16/17 record.
const MAX_NAME_STRING_BYTES: usize = 4 * 1024;
// Ceiling on per-face decoded-name storage, also charging failed decoding work.
const MAX_FACE_NAME_BYTES: usize = 256 * 1024;
// Ceiling on collection faces to bound repeated-offset amplification.
const MAX_TTC_FACES: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportedFont {
    pub family: String,
    pub custom: bool,
}

impl ReportedFont {
    pub fn new(family: impl Into<String>, custom: bool) -> Self {
        Self {
            family: family.into(),
            custom,
        }
    }
}

/// Only the shared font-name decision constructs an exported font.
///
/// ```compile_fail
/// use peitho_core::export::measured::{measure::ResolvedFont, design::Typeface};
/// let font = ResolvedFont { family: Typeface::new("Raw Chrome name").unwrap(), custom: true };
/// ```
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResolvedFont {
    family: Typeface,
    custom: bool,
}

impl ResolvedFont {
    pub fn family(&self) -> &Typeface {
        &self.family
    }
    pub fn is_custom(&self) -> bool {
        self.custom
    }
    pub(super) fn merge_provenance(&mut self, other: &Self) {
        assert_eq!(self.family, other.family);
        self.custom |= other.custom;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FontNameReason {
    NoReadableMatch,
    InapplicableNames,
    ConflictingResults,
}

#[derive(Debug)]
pub(super) struct FontNameFacts {
    faces: Vec<FaceNames>,
}

impl FontNameFacts {
    pub(super) fn from_files(files: Vec<(PathBuf, Vec<u8>)>) -> Self {
        let faces = files
            .into_iter()
            .filter(|(path, _)| {
                !path.as_os_str().is_empty()
                    && path
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)))
            })
            .flat_map(|(_, bytes)| parse_font_names(&bytes).unwrap_or_default())
            .collect();
        Self { faces }
    }
    pub(super) fn resolve(
        &self,
        reported: &ReportedFont,
    ) -> Result<(ResolvedFont, Option<FontNameReason>), InvalidDesignValue> {
        let original = ResolvedFont {
            family: Typeface::new(&reported.family)?,
            custom: reported.custom,
        };
        if !reported.custom {
            return Ok((original, None));
        }
        let mut candidates = BTreeSet::new();
        let mut matched = false;
        let mut inapplicable = false;
        for face in &self.faces {
            if let Some(result) = face.family(&reported.family) {
                matched = true;
                match result {
                    Ok(name) => {
                        candidates.insert(name);
                    }
                    Err(()) => inapplicable = true,
                }
            }
        }
        let reason = if !matched {
            Some(FontNameReason::NoReadableMatch)
        } else if candidates.len() > 1 {
            Some(FontNameReason::ConflictingResults)
        } else if inapplicable || candidates.is_empty() {
            Some(FontNameReason::InapplicableNames)
        } else {
            None
        };
        if let Some(reason) = reason {
            return Ok((original, Some(reason)));
        }
        match Typeface::new(candidates.into_iter().next().expect("one agreed family")) {
            Ok(family) => Ok((
                ResolvedFont {
                    family,
                    custom: true,
                },
                None,
            )),
            Err(_) => Ok((original, Some(FontNameReason::InapplicableNames))),
        }
    }
}

/// Recognize font containers without reading the rest of a workspace asset.
pub fn is_font_magic(prefix: &[u8; 4]) -> bool {
    matches!(
        prefix,
        b"\0\x01\0\0" | b"OTTO" | b"true" | b"ttcf" | b"wOFF" | b"wOF2"
    )
}

#[derive(Debug, PartialEq, Eq)]
struct FontNameReadError;
#[derive(Debug)]
struct FaceNames {
    sets: Vec<NameSet>,
    variable: bool,
    present: [bool; 3],
}

#[derive(Debug)]
struct NameSet {
    key: (u16, u16, u16),
    values: [Option<String>; 3],
    present: [bool; 3],
}

impl NameSet {
    fn rank(&self) -> Option<(u8, u8)> {
        match self.key {
            (3, 10, 0x409) => Some((0, 0)),
            (3, 1, 0x409) => Some((0, 1)),
            (1, 0, 0) => Some((1, 0)),
            (0, _, 0) => Some((2, 0)),
            _ => None,
        }
    }

    fn candidate(&self, has_extended_names: bool) -> Result<String, ()> {
        if self.present[1] {
            return self.values[1]
                .clone()
                .filter(|name| !name.is_empty())
                .ok_or(());
        }
        let legacy = self.values[0].as_deref().ok_or(())?;
        if self.present[2] {
            let suffix = self.values[2]
                .as_deref()
                .filter(|name| !name.is_empty())
                .ok_or(())?;
            let rest = legacy.strip_suffix(suffix).ok_or(())?;
            if !rest.ends_with(char::is_whitespace) {
                return Err(());
            }
            let family = rest.trim_end_matches(char::is_whitespace);
            if family.is_empty() {
                return Err(());
            }
            Ok(family.into())
        } else if has_extended_names {
            Err(())
        } else {
            Ok(legacy.into())
        }
    }
}

impl FaceNames {
    fn family(&self, reported: &str) -> Option<Result<String, ()>> {
        let matching = self
            .sets
            .iter()
            .filter(|set| {
                set.values[..2]
                    .iter()
                    .any(|name| name.as_deref() == Some(reported))
            })
            .collect::<Vec<_>>();
        if matching.is_empty() {
            return None;
        }
        if !self.variable {
            return Some(Ok(reported.into()));
        }
        if matching
            .iter()
            .any(|set| set.rank().is_some() && set.values[1].as_deref() == Some(reported))
        {
            return Some(Ok(reported.into()));
        }
        let has_id16 = self.present[1];
        let has_extended_names = self.present[1] || self.present[2];
        let eligible = self
            .sets
            .iter()
            .filter(|set| {
                set.rank().is_some()
                    && if has_id16 {
                        set.present[1]
                    } else {
                        set.values[0].is_some()
                    }
            })
            .collect::<Vec<_>>();
        let Some(rank) = eligible.iter().filter_map(|set| set.rank()).min() else {
            return Some(Err(()));
        };
        // A localized alias is evidence from its own paired names, not a source
        // from which to splice a localized style into the exported English name.
        if !has_id16
            && matching
                .iter()
                .any(|set| set.rank().is_none() && set.candidate(has_extended_names).is_err())
        {
            return Some(Err(()));
        }
        let mut names = BTreeSet::new();
        for set in eligible.into_iter().filter(|set| set.rank() == Some(rank)) {
            match set.candidate(has_extended_names) {
                Ok(name) => {
                    names.insert(name);
                }
                Err(()) => return Some(Err(())),
            }
        }
        Some(if names.len() == 1 {
            Ok(names.into_iter().next().unwrap())
        } else {
            Err(())
        })
    }
}

type FontResult<T> = Result<T, FontNameReadError>;

fn bytes_at(bytes: &[u8], offset: usize, length: usize) -> FontResult<&[u8]> {
    bytes
        .get(offset..offset.checked_add(length).ok_or(FontNameReadError)?)
        .ok_or(FontNameReadError)
}
fn u16_at(bytes: &[u8], offset: usize) -> FontResult<u16> {
    Ok(u16::from_be_bytes(
        bytes_at(bytes, offset, 2)?.try_into().unwrap(),
    ))
}
fn u32_at(bytes: &[u8], offset: usize) -> FontResult<u32> {
    Ok(u32::from_be_bytes(
        bytes_at(bytes, offset, 4)?.try_into().unwrap(),
    ))
}

fn parse_font_names(bytes: &[u8]) -> FontResult<Vec<FaceNames>> {
    match bytes_at(bytes, 0, 4)? {
        b"\0\x01\0\0" | b"OTTO" | b"true" => Ok(vec![sfnt_names(bytes, 0)?]),
        b"ttcf" => {
            let version = u32_at(bytes, 4)?;
            if !matches!(version, 0x00010000 | 0x00020000) {
                return Err(FontNameReadError);
            }
            let count = u32_at(bytes, 8)? as usize;
            if count == 0 || count > MAX_TTC_FACES {
                return Err(FontNameReadError);
            }
            let directory_len = count.checked_mul(4).ok_or(FontNameReadError)?;
            bytes_at(
                bytes,
                12,
                directory_len
                    .checked_add(if version == 0x00020000 { 12 } else { 0 })
                    .ok_or(FontNameReadError)?,
            )?;
            (0..count)
                .map(|i| sfnt_names(bytes, u32_at(bytes, 12 + 4 * i)? as usize))
                .collect()
        }
        b"wOFF" => Ok(vec![woff_names(bytes)?]),
        b"wOF2" => Ok(vec![woff2_names(bytes)?]),
        _ => Err(FontNameReadError),
    }
}

fn sfnt_names(bytes: &[u8], offset: usize) -> FontResult<FaceNames> {
    let header = bytes_at(bytes, offset, 12)?;
    if !matches!(&header[..4], b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err(FontNameReadError);
    }
    let count = u16_at(header, 4)? as usize;
    let directory = bytes_at(
        bytes,
        offset.checked_add(12).ok_or(FontNameReadError)?,
        count * 16,
    )?;
    let mut name = None;
    let mut variable = false;
    for entry in directory.as_chunks::<16>().0 {
        variable |= &entry[..4] == b"fvar";
        let table = bytes_at(
            bytes,
            u32_at(entry, 8)? as usize,
            u32_at(entry, 12)? as usize,
        )?;
        if &entry[..4] == b"name" && name.replace(table).is_some() {
            return Err(FontNameReadError);
        }
    }
    parse_name_table(name.ok_or(FontNameReadError)?, variable)
}

fn parse_name_table(bytes: &[u8], variable: bool) -> FontResult<FaceNames> {
    if bytes.len() > MAX_NAME_TABLE_BYTES {
        return Err(FontNameReadError);
    }
    let version = u16_at(bytes, 0)?;
    if version > 1 {
        return Err(FontNameReadError);
    }
    let count = u16_at(bytes, 2)? as usize;
    let storage = u16_at(bytes, 4)? as usize;
    let records = bytes_at(bytes, 6, count * 12)?;
    let mut directory_end = 6 + count * 12;
    let tag_count = if version == 1 {
        let n = u16_at(bytes, directory_end)? as usize;
        directory_end += 2;
        let tags = bytes_at(bytes, directory_end, n * 4)?;
        directory_end += n * 4;
        for tag in tags.as_chunks::<4>().0 {
            let offset = storage
                .checked_add(u16_at(tag, 2)? as usize)
                .ok_or(FontNameReadError)?;
            bytes_at(bytes, offset, u16_at(tag, 0)? as usize)?;
        }
        n
    } else {
        0
    };
    if storage < directory_end || storage > bytes.len() {
        return Err(FontNameReadError);
    }
    let mut sets = BTreeMap::new();
    let mut present = [false; 3];
    let mut name_bytes = 0usize;
    for record in records.as_chunks::<12>().0 {
        let platform = u16_at(record, 0)?;
        let encoding = u16_at(record, 2)?;
        let language = u16_at(record, 4)?;
        let id = match u16_at(record, 6)? {
            1 => 0,
            16 => 1,
            17 => 2,
            _ => continue,
        };
        // Presence belongs to the face even when this tuple cannot supply an
        // export name. An unusable ID 16 still prevents falling back to ID 17.
        present[id] = true;
        let offset = storage
            .checked_add(u16_at(record, 10)? as usize)
            .ok_or(FontNameReadError)?;
        let length = u16_at(record, 8)? as usize;
        if length > MAX_NAME_STRING_BYTES {
            return Err(FontNameReadError);
        }
        let value = bytes_at(bytes, offset, length)?;
        if language >= 0x8000 {
            if version == 1 && (language - 0x8000) as usize >= tag_count {
                return Err(FontNameReadError);
            }
            continue;
        }
        let decoded = match (platform, encoding, language) {
            (3, 1 | 10, _) | (0, _, _) => {
                if !value.len().is_multiple_of(2) {
                    None
                } else {
                    String::from_utf16(
                        &value
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                            .collect::<Vec<_>>(),
                    )
                    .ok()
                }
            }
            // Keep the presence of an unusable extended name: ignoring its
            // bytes must not make an ID-1-only family appear confirmed.
            (1, 0, 0) => value
                .is_ascii()
                .then(|| String::from_utf8(value.to_vec()).unwrap()),
            _ => continue,
        };
        let decoded_bytes = decoded.as_ref().map_or(length, String::len);
        if decoded_bytes > MAX_NAME_STRING_BYTES {
            return Err(FontNameReadError);
        }
        name_bytes = name_bytes
            .checked_add(decoded_bytes)
            .ok_or(FontNameReadError)?;
        if name_bytes > MAX_FACE_NAME_BYTES {
            return Err(FontNameReadError);
        }
        let key = (platform, encoding, language);
        let set = sets.entry(key).or_insert_with(|| NameSet {
            key,
            values: [None, None, None],
            present: [false; 3],
        });
        if set.present[id] && set.values[id] != decoded {
            return Err(FontNameReadError);
        }
        set.present[id] = true;
        set.values[id] = decoded;
    }
    if sets.is_empty() {
        return Err(FontNameReadError);
    }
    Ok(FaceNames {
        sets: sets.into_values().collect(),
        variable,
        present,
    })
}

fn inflate_exact(reader: impl Read, expected: usize) -> FontResult<Vec<u8>> {
    if expected > MAX_NAME_TABLE_BYTES {
        return Err(FontNameReadError);
    }
    let mut bytes = Vec::new();
    reader
        .take((expected as u64).checked_add(1).ok_or(FontNameReadError)?)
        .read_to_end(&mut bytes)
        .map_err(|_| FontNameReadError)?;
    if bytes.len() != expected {
        return Err(FontNameReadError);
    }
    Ok(bytes)
}

fn woff_names(bytes: &[u8]) -> FontResult<FaceNames> {
    bytes_at(bytes, 0, 44)?;
    if u32_at(bytes, 8)? as usize != bytes.len() || u16_at(bytes, 14)? != 0 {
        return Err(FontNameReadError);
    }
    if !matches!(bytes_at(bytes, 4, 4)?, b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err(FontNameReadError);
    }
    let count = u16_at(bytes, 12)? as usize;
    let directory = bytes_at(bytes, 44, count * 20)?;
    let mut name = None;
    let mut variable = false;
    let mut sfnt_size = 12usize + 16 * count;
    for entry in directory.as_chunks::<20>().0 {
        variable |= &entry[..4] == b"fvar";
        let offset = u32_at(entry, 4)? as usize;
        let compressed = u32_at(entry, 8)? as usize;
        let original = u32_at(entry, 12)? as usize;
        if offset < 44 + 20 * count || compressed > original {
            return Err(FontNameReadError);
        }
        let data = bytes_at(bytes, offset, compressed)?;
        sfnt_size = sfnt_size
            .checked_add(original.checked_add(3).ok_or(FontNameReadError)? & !3)
            .ok_or(FontNameReadError)?;
        if &entry[..4] == b"name" {
            if name.is_some() || original > MAX_NAME_TABLE_BYTES {
                return Err(FontNameReadError);
            }
            name = Some(if compressed == original {
                data.to_vec()
            } else {
                let mut decoder = flate2::read::ZlibDecoder::new(data);
                let decoded = inflate_exact(&mut decoder, original)?;
                if decoder.total_in() != compressed as u64 {
                    return Err(FontNameReadError);
                }
                decoded
            });
        }
    }
    if u32_at(bytes, 16)? as usize != sfnt_size {
        return Err(FontNameReadError);
    }
    parse_name_table(&name.ok_or(FontNameReadError)?, variable)
}

fn base128(bytes: &[u8], cursor: &mut usize) -> FontResult<usize> {
    let mut value = 0u32;
    for index in 0..5 {
        let next = *bytes.get(*cursor).ok_or(FontNameReadError)?;
        *cursor += 1;
        if (index == 0 && next == 0x80) || value & 0xfe000000 != 0 {
            return Err(FontNameReadError);
        }
        value = (value << 7) | u32::from(next & 0x7f);
        if next & 0x80 == 0 {
            return Ok(value as usize);
        }
    }
    Err(FontNameReadError)
}

fn woff2_names(bytes: &[u8]) -> FontResult<FaceNames> {
    const TAGS: [[u8; 4]; 63] = [
        *b"cmap", *b"head", *b"hhea", *b"hmtx", *b"maxp", *b"name", *b"OS/2", *b"post", *b"cvt ",
        *b"fpgm", *b"glyf", *b"loca", *b"prep", *b"CFF ", *b"VORG", *b"EBDT", *b"EBLC", *b"gasp",
        *b"hdmx", *b"kern", *b"LTSH", *b"PCLT", *b"VDMX", *b"vhea", *b"vmtx", *b"BASE", *b"GDEF",
        *b"GPOS", *b"GSUB", *b"EBSC", *b"JSTF", *b"MATH", *b"CBDT", *b"CBLC", *b"COLR", *b"CPAL",
        *b"SVG ", *b"sbix", *b"acnt", *b"avar", *b"bdat", *b"bloc", *b"bsln", *b"cvar", *b"fdsc",
        *b"feat", *b"fmtx", *b"fvar", *b"gvar", *b"hsty", *b"just", *b"lcar", *b"mort", *b"morx",
        *b"opbd", *b"prop", *b"trak", *b"Zapf", *b"Silf", *b"Glat", *b"Gloc", *b"Feat", *b"Sill",
    ];
    bytes_at(bytes, 0, 48)?;
    if u32_at(bytes, 8)? as usize != bytes.len() || u16_at(bytes, 14)? != 0 {
        return Err(FontNameReadError);
    }
    if !matches!(bytes_at(bytes, 4, 4)?, b"\0\x01\0\0" | b"OTTO" | b"true") {
        return Err(FontNameReadError);
    }
    let count = u16_at(bytes, 12)? as usize;
    let mut cursor = 48;
    let mut length = 0usize;
    let mut name = None;
    let mut seen = BTreeSet::new();
    for _ in 0..count {
        let flags = *bytes.get(cursor).ok_or(FontNameReadError)?;
        cursor += 1;
        let index = usize::from(flags & 63);
        let tag = if index == 63 {
            let tag = bytes_at(bytes, cursor, 4)?.try_into().unwrap();
            cursor += 4;
            tag
        } else {
            TAGS[index]
        };
        if !seen.insert(tag) {
            return Err(FontNameReadError);
        }
        let original = base128(bytes, &mut cursor)?;
        let transformed = match (&tag, flags >> 6) {
            (b"glyf" | b"loca", 0) | (b"hmtx", 1) => true,
            (b"glyf" | b"loca", 3) => false,
            (b"glyf" | b"loca", _) => return Err(FontNameReadError),
            (_, 0) => false,
            _ => return Err(FontNameReadError),
        };
        let stored = if transformed {
            base128(bytes, &mut cursor)?
        } else {
            original
        };
        if tag == *b"loca" && transformed && stored != 0 {
            return Err(FontNameReadError);
        }
        let end = length.checked_add(stored).ok_or(FontNameReadError)?;
        if tag == *b"name" {
            name = Some(length..end);
        }
        length = end;
    }
    let compressed = bytes_at(bytes, cursor, u32_at(bytes, 20)? as usize)?;
    let name = read_woff2_name(
        brotli_decompressor::Decompressor::new(compressed, 4096),
        name.ok_or(FontNameReadError)?,
    )?;
    parse_name_table(&name, seen.contains(b"fvar"))
}

fn read_woff2_name(mut reader: impl Read, name: std::ops::Range<usize>) -> FontResult<Vec<u8>> {
    let length = name.end.checked_sub(name.start).ok_or(FontNameReadError)?;
    if name.end > MAX_WOFF2_NAME_END || length > MAX_NAME_TABLE_BYTES {
        return Err(FontNameReadError);
    }
    let mut remaining = name.start;
    let mut scratch = [0; 8192];
    while remaining > 0 {
        let requested = remaining.min(scratch.len());
        let read = reader
            .read(&mut scratch[..requested])
            .map_err(|_| FontNameReadError)?;
        if read == 0 {
            return Err(FontNameReadError);
        }
        remaining -= read;
    }
    let mut bytes = vec![0; length];
    reader
        .read_exact(&mut bytes)
        .map_err(|_| FontNameReadError)?;
    Ok(bytes)
}

#[cfg(any(test, feature = "export-test-support"))]
pub(super) mod fixtures;
#[cfg(test)]
mod tests;
