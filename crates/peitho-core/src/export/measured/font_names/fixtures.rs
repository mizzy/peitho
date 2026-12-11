//! Small byte fixtures; no font tools or compressor dependency.

#![allow(dead_code)]

pub(crate) type Record = (u16, u16, u16, u16, Vec<u8>);

pub(crate) fn record(platform: u16, encoding: u16, language: u16, id: u16, value: &str) -> Record {
    let bytes = if platform == 1 {
        value.as_bytes().to_vec()
    } else {
        value.encode_utf16().flat_map(u16::to_be_bytes).collect()
    };
    (platform, encoding, language, id, bytes)
}

pub(crate) fn name_table(records: &[Record], tagged: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let start = 6 + records.len() * 12 + if tagged { 6 } else { 0 };
    out.extend(u16::from(tagged).to_be_bytes());
    out.extend((records.len() as u16).to_be_bytes());
    out.extend((start as u16).to_be_bytes());
    let mut strings = Vec::new();
    for (platform, encoding, language, id, bytes) in records {
        for value in [
            *platform,
            *encoding,
            *language,
            *id,
            bytes.len() as u16,
            strings.len() as u16,
        ] {
            out.extend(value.to_be_bytes());
        }
        strings.extend(bytes);
    }
    if tagged {
        out.extend(1u16.to_be_bytes());
        out.extend(4u16.to_be_bytes());
        out.extend((strings.len() as u16).to_be_bytes());
        strings.extend([0, b'e', 0, b'n']);
    }
    out.extend(strings);
    out
}

pub(crate) fn sfnt(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0; 12 + 16 * tables.len()];
    out[..4].copy_from_slice(&[0, 1, 0, 0]);
    out[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
    let power = 1usize << tables.len().ilog2();
    out[6..8].copy_from_slice(&((power * 16) as u16).to_be_bytes());
    out[8..10].copy_from_slice(&(power.ilog2() as u16).to_be_bytes());
    out[10..12].copy_from_slice(&((tables.len() * 16 - power * 16) as u16).to_be_bytes());
    for (index, (tag, bytes)) in tables.iter().enumerate() {
        let offset = out.len();
        let entry = 12 + index * 16;
        out[entry..entry + 4].copy_from_slice(tag);
        let checksum = bytes
            .chunks(4)
            .map(|chunk| {
                let mut word = [0; 4];
                word[..chunk.len()].copy_from_slice(chunk);
                u32::from_be_bytes(word)
            })
            .fold(0u32, u32::wrapping_add);
        out[entry + 4..entry + 8].copy_from_slice(&checksum.to_be_bytes());
        out[entry + 8..entry + 12].copy_from_slice(&(offset as u32).to_be_bytes());
        out[entry + 12..entry + 16].copy_from_slice(&(bytes.len() as u32).to_be_bytes());
        out.extend(bytes);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    out
}

pub(crate) fn font(names: &[(u16, &str)]) -> Vec<u8> {
    variable_sfnt(&[(
        *b"name",
        name_table(
            &names
                .iter()
                .map(|(id, s)| record(3, 1, 0x409, *id, s))
                .collect::<Vec<_>>(),
            false,
        ),
    )])
}

/// Name-parser fixtures need only fvar presence; browser fixtures use real tables.
pub(crate) fn variable_sfnt(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut tables = tables.to_vec();
    tables.push((*b"fvar", vec![]));
    sfnt(&tables)
}

/// An A rectangle, an advancing empty space, and .notdef, with no installed font input.
pub(crate) fn tiny_true_type_font() -> Vec<u8> {
    fn put16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_be_bytes());
    }
    fn put32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
    }
    let mut head = vec![0; 54];
    put32(&mut head, 0, 0x10000);
    put32(&mut head, 4, 0x10000);
    put32(&mut head, 12, 0x5f0f3cf5);
    for (at, value) in [
        (16, 3),
        (18, 1000),
        (36, 50),
        (40, 550),
        (42, 700),
        (46, 8),
        (48, 2),
    ] {
        put16(&mut head, at, value);
    }
    let mut hhea = vec![0; 36];
    put32(&mut hhea, 0, 0x10000);
    for (at, value) in [
        (4, 800),
        (6, (-200i16) as u16),
        (10, 600),
        (14, 50),
        (16, 550),
        (18, 1),
        (34, 3),
    ] {
        put16(&mut hhea, at, value);
    }
    let mut maxp = vec![0; 32];
    put32(&mut maxp, 0, 0x10000);
    for (at, value) in [(4, 3), (6, 4), (8, 1), (14, 2)] {
        put16(&mut maxp, at, value);
    }
    let hmtx = [500u16, 0, 600, 50, 250, 0]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut glyf = vec![0; 14];
    for (at, value) in [(0, 1), (2, 50), (6, 550), (8, 700), (10, 3)] {
        put16(&mut glyf, at, value);
    }
    glyf.extend([1, 1, 1, 1]);
    for delta in [50i16, 500, 0, -500, 0, 0, 700, 0] {
        glyf.extend(delta.to_be_bytes());
    }
    while !glyf.len().is_multiple_of(4) {
        glyf.push(0);
    }
    let loca = [0u16, 0, (glyf.len() / 2) as u16, (glyf.len() / 2) as u16]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut cmap = vec![0; 12];
    put16(&mut cmap, 2, 1);
    put16(&mut cmap, 4, 3);
    put16(&mut cmap, 6, 1);
    put32(&mut cmap, 8, 12);
    for value in [
        4u16,
        40,
        0,
        6,
        4,
        1,
        2,
        32,
        65,
        0xffff,
        0,
        32,
        65,
        0xffff,
        (-30i16) as u16,
        (-64i16) as u16,
        1,
        0,
        0,
        0,
    ] {
        cmap.extend(value.to_be_bytes());
    }
    let mut os2 = vec![0; 78];
    for (at, value) in [
        (2, 600),
        (4, 100),
        (6, 5),
        (62, 0x40),
        (64, 32),
        (66, 65),
        (68, 800),
        (70, (-200i16) as u16),
        (74, 800),
        (76, 200),
    ] {
        put16(&mut os2, at, value);
    }
    put32(&mut os2, 42, 1);
    os2[58..62].copy_from_slice(b"PEIT");
    let mut post = vec![0; 32];
    put32(&mut post, 0, 0x30000);
    put16(&mut post, 8, (-100i16) as u16);
    put16(&mut post, 10, 50);
    // One real weight axis; outlines and advances are constant across it.
    // Formats: learn.microsoft.com/en-us/typography/opentype/spec/{fvar,gvar,stat}.
    let mut fvar = vec![0; 36];
    for (at, value) in [
        (0, 1),
        (4, 16),
        (6, 2),
        (8, 1),
        (10, 20),
        (14, 8),
        (34, 256),
    ] {
        put16(&mut fvar, at, value);
    }
    fvar[16..20].copy_from_slice(b"wght");
    for (at, value) in [(20, 100), (24, 100), (28, 900)] {
        put32(&mut fvar, at, value << 16);
    }
    let mut gvar = vec![0; 28];
    for (at, value) in [(0, 1), (4, 1), (12, 3)] {
        put16(&mut gvar, at, value);
    }
    put32(&mut gvar, 8, 28);
    put32(&mut gvar, 16, 28);
    let mut stat = vec![0; 42];
    for (at, value) in [
        (0, 1),
        (2, 1),
        (4, 8),
        (6, 1),
        (12, 1),
        (18, 17),
        (24, 256),
        (28, 2),
        (30, 1),
        (36, 17),
    ] {
        put16(&mut stat, at, value);
    }
    put32(&mut stat, 8, 20);
    put32(&mut stat, 14, 28);
    stat[20..24].copy_from_slice(b"wght");
    put32(&mut stat, 38, 100 << 16);
    let name = name_table(
        &[
            (1, "Peitho Export Fixture Thin"),
            (2, "Regular"),
            (4, "Peitho Export Fixture Thin"),
            (6, "PeithoExportFixture-Thin"),
            (17, "Thin"),
            (256, "Weight"),
        ]
        .into_iter()
        .map(|(id, name)| record(3, 1, 0x409, id, name))
        .collect::<Vec<_>>(),
        false,
    );
    let mut tables = vec![
        (*b"head", head),
        (*b"hhea", hhea),
        (*b"maxp", maxp),
        (*b"hmtx", hmtx),
        (*b"glyf", glyf),
        (*b"loca", loca),
        (*b"cmap", cmap),
        (*b"OS/2", os2),
        (*b"post", post),
        (*b"name", name),
        (*b"fvar", fvar),
        (*b"gvar", gvar),
        (*b"STAT", stat),
    ];
    tables.sort_by_key(|(tag, _)| *tag);
    let mut bytes = sfnt(&tables);
    let checksum = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_be_bytes(*word))
        .fold(0u32, u32::wrapping_add);
    let head_entry = bytes[12..12 + 16 * tables.len()]
        .as_chunks::<16>()
        .0
        .iter()
        .find(|entry| &entry[..4] == b"head")
        .unwrap();
    let offset = u32::from_be_bytes(head_entry[8..12].try_into().unwrap()) as usize;
    put32(&mut bytes, offset + 8, 0xb1b0afbau32.wrapping_sub(checksum));
    bytes
}

pub(crate) fn ttc(names: &[Vec<u8>]) -> Vec<u8> {
    ttc_fonts(
        &names
            .iter()
            .map(|name| variable_sfnt(&[(*b"name", name.clone())]))
            .collect::<Vec<_>>(),
    )
}

pub(crate) fn ttc_fonts(fonts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::from(*b"ttcf");
    out.extend(0x00010000u32.to_be_bytes());
    out.extend((fonts.len() as u32).to_be_bytes());
    out.resize(12 + fonts.len() * 4, 0);
    for (index, font) in fonts.iter().enumerate() {
        let offset = out.len();
        out[12 + index * 4..16 + index * 4].copy_from_slice(&(offset as u32).to_be_bytes());
        let mut face = font.clone();
        let count = u16::from_be_bytes(face[4..6].try_into().unwrap()) as usize;
        for entry in face[12..12 + count * 16].as_chunks_mut::<16>().0 {
            let relative = u32::from_be_bytes(entry[8..12].try_into().unwrap());
            entry[8..12].copy_from_slice(&(offset as u32 + relative).to_be_bytes());
        }
        out.extend(face);
    }
    out
}

pub(crate) fn woff(name: &[u8], compressed: bool, variable: bool) -> Vec<u8> {
    use std::io::Write;
    let payload = if compressed {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(name).unwrap();
        z.finish().unwrap()
    } else {
        name.to_vec()
    };
    assert!(payload.len() <= name.len());
    let mut tables = vec![(*b"name", payload, name.len())];
    if variable {
        tables.push((*b"fvar", vec![], 0));
    }
    tables.sort_by_key(|(tag, _, _)| *tag);
    let count = tables.len();
    let mut out = vec![0; 44 + 20 * count];
    out[..4].copy_from_slice(b"wOFF");
    out[4..8].copy_from_slice(&[0, 1, 0, 0]);
    out[12..14].copy_from_slice(&(count as u16).to_be_bytes());
    out[16..20]
        .copy_from_slice(&((12 + 16 * count + name.len().div_ceil(4) * 4) as u32).to_be_bytes());
    for (index, (tag, payload, original)) in tables.into_iter().enumerate() {
        let offset = out.len() as u32;
        let entry = &mut out[44 + 20 * index..64 + 20 * index];
        entry[..4].copy_from_slice(&tag);
        entry[4..8].copy_from_slice(&offset.to_be_bytes());
        entry[8..12].copy_from_slice(&(payload.len() as u32).to_be_bytes());
        entry[12..16].copy_from_slice(&(original as u32).to_be_bytes());
        out.extend(payload);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }
    let length = out.len() as u32;
    out[8..12].copy_from_slice(&length.to_be_bytes());
    out
}

pub(crate) fn brotli_stored(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bit = 0usize;
    let put = |value: usize, count: usize, out: &mut Vec<u8>, bit: &mut usize| {
        for i in 0..count {
            if (*bit).is_multiple_of(8) {
                out.push(0);
            }
            let last = out.len() - 1;
            out[last] |= (((value >> i) & 1) as u8) << (*bit % 8);
            *bit += 1;
        }
    };
    put(0, 1, &mut out, &mut bit); // WBITS=16.
    for chunk in bytes.chunks(65536) {
        put(0, 1, &mut out, &mut bit); // Not last.
        put(0, 2, &mut out, &mut bit); // Four length nibbles.
        put(chunk.len() - 1, 16, &mut out, &mut bit);
        put(1, 1, &mut out, &mut bit); // Uncompressed.
        bit = bit.div_ceil(8) * 8;
        out.extend(chunk);
        bit += chunk.len() * 8;
    }
    put(1, 1, &mut out, &mut bit);
    put(1, 1, &mut out, &mut bit);
    out
}

fn base128(value: usize, out: &mut Vec<u8>) {
    let mut bytes = vec![(value & 127) as u8];
    let mut rest = value >> 7;
    while rest > 0 {
        bytes.push((rest & 127) as u8 | 128);
        rest >>= 7;
    }
    out.extend(bytes.into_iter().rev());
}

pub(crate) fn woff2(name: &[u8], transformed: bool, variable: bool) -> Vec<u8> {
    let mut out = vec![0; 48];
    out[..4].copy_from_slice(b"wOF2");
    out[4..8].copy_from_slice(&[0, 1, 0, 0]);
    let mut stream = Vec::new();
    if transformed {
        out.push(10);
        base128(500, &mut out);
        base128(3, &mut out);
        stream.extend([1, 2, 3]);
        out.push(11);
        base128(4, &mut out);
        base128(0, &mut out);
    }
    if variable {
        out.push(47); // fvar: presence only; no name-parser fixture axis data.
        base128(0, &mut out);
    }
    out.push(5);
    base128(name.len(), &mut out);
    stream.extend(name);
    let payload = brotli_stored(&stream);
    let count = (if transformed { 3u16 } else { 1 }) + u16::from(variable);
    out[12..14].copy_from_slice(&count.to_be_bytes());
    out[16..20].copy_from_slice(
        &((12
            + 16 * usize::from(count)
            + name.len().div_ceil(4) * 4
            + if transformed { 504 } else { 0 }) as u32)
            .to_be_bytes(),
    );
    out[20..24].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend(payload);
    let length = out.len() as u32;
    out[8..12].copy_from_slice(&length.to_be_bytes());
    out
}
