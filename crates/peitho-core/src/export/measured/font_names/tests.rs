use super::fixtures::*;
use super::*;

fn assert_unreadable_quickly(bytes: Vec<u8>, family: &str) {
    let started = std::time::Instant::now();
    assert!(
        parse_font_names(&bytes).is_err(),
        "the entire file must be unreadable"
    );
    assert_eq!(
        resolve(vec![bytes], family, true),
        (family.into(), Some(FontNameReason::NoReadableMatch))
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

#[test]
fn woff_declared_name_amplification_is_unreadable() {
    let mut name = name_table(&[record(3, 1, 0x409, 1, "Amplified")], false);
    name.resize(4 * 1024 * 1024 + 1, 0);
    let bytes = woff(&name, true, false);
    assert!(
        bytes.len() < 16 * 1024,
        "small zlib data declares an oversized table"
    );
    assert_unreadable_quickly(bytes, "Amplified");
}

#[test]
fn woff2_declared_name_prefix_amplification_is_unreadable() {
    let mut bytes = vec![0; 48];
    bytes[..4].copy_from_slice(b"wOF2");
    bytes[4..8].copy_from_slice(&[0, 1, 0, 0]);
    bytes[12..14].copy_from_slice(&2u16.to_be_bytes());
    bytes.extend([0, 0xa0, 0x80, 0x80, 1]); // cmap: 64 MiB + 1 before name.
    bytes.extend([5, 32]);
    let payload = brotli_stored(b"short stream");
    bytes[20..24].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    bytes.extend(payload);
    let length = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&length.to_be_bytes());
    assert_unreadable_quickly(bytes, "Amplified");
}

#[test]
fn woff2_name_stream_stops_at_the_name_end_and_checks_ceilings_before_reading() {
    struct PrefixOnly(std::io::Cursor<Vec<u8>>);
    impl std::io::Read for PrefixOnly {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            assert!(
                self.0.position() < self.0.get_ref().len() as u64,
                "the name reader must not try to reach stream EOF"
            );
            self.0.read(out)
        }
    }
    assert_eq!(
        read_woff2_name(PrefixOnly(std::io::Cursor::new(b"skipname".to_vec())), 4..8).unwrap(),
        b"name"
    );
    assert!(read_woff2_name(
        PrefixOnly(std::io::Cursor::new(vec![])),
        64 * 1024 * 1024..64 * 1024 * 1024 + 1
    )
    .is_err());
    assert!(read_woff2_name(
        PrefixOnly(std::io::Cursor::new(vec![])),
        0..4 * 1024 * 1024 + 1
    )
    .is_err());
}

#[test]
fn shared_name_storage_cannot_amplify_decoded_face_names() {
    let family = "A".repeat(2048);
    let storage = 6 + 500 * 12;
    let mut name = vec![0; storage];
    name[2..4].copy_from_slice(&500u16.to_be_bytes());
    name[4..6].copy_from_slice(&(storage as u16).to_be_bytes());
    for (index, entry) in name[6..].as_chunks_mut::<12>().0.iter_mut().enumerate() {
        for (at, value) in [(0, 3), (2, 1), (4, 0x409 + index as u16), (6, 1), (8, 4096)] {
            entry[at..at + 2].copy_from_slice(&value.to_be_bytes());
        }
    }
    name.extend(family.encode_utf16().flat_map(u16::to_be_bytes));
    assert_unreadable_quickly(sfnt(&[(*b"name", name)]), &family);
}

#[test]
fn oversized_single_name_records_and_sfnt_name_tables_are_unreadable() {
    let family = "A".repeat(2049);
    assert_unreadable_quickly(font(&[(1, &family)]), &family);
    let mut name = name_table(&[record(3, 1, 0x409, 1, "Amplified")], false);
    name.resize(4 * 1024 * 1024 + 1, 0);
    assert_unreadable_quickly(sfnt(&[(*b"name", name)]), "Amplified");
}

#[test]
fn ttc_repeated_offsets_over_the_face_ceiling_are_unreadable() {
    let face = font(&[(1, "Amplified")]);
    let mut bytes = ttc_fonts(&vec![face.clone(); 65]);
    let first = u32_at(&bytes, 12).unwrap();
    for entry in bytes[12..12 + 65 * 4].as_chunks_mut::<4>().0 {
        entry.copy_from_slice(&first.to_be_bytes());
    }
    bytes.truncate(first as usize + face.len());
    assert_unreadable_quickly(bytes, "Amplified");
}

#[test]
fn browser_fixture_is_variable_with_a_weight_axis() {
    let bytes = crate::export::measured::test_support::tiny_true_type_font();
    assert!(parse_font_names(&bytes).unwrap()[0].variable);
    let tables = bytes[12..12 + 16 * u16_at(&bytes, 4).unwrap() as usize]
        .as_chunks::<16>()
        .0;
    let table = |tag: &[u8; 4]| {
        let entry = tables.iter().find(|entry| &entry[..4] == tag).unwrap();
        bytes_at(
            &bytes,
            u32_at(entry, 8).unwrap() as usize,
            u32_at(entry, 12).unwrap() as usize,
        )
        .unwrap()
    };
    let fvar = table(b"fvar");
    assert_eq!(u16_at(fvar, 8).unwrap(), 1);
    assert_eq!(&fvar[16..20], b"wght");
    assert_eq!(u32_at(fvar, 20).unwrap(), 100 << 16);
    assert_eq!(u32_at(fvar, 24).unwrap(), 100 << 16);
    assert_eq!(u32_at(fvar, 28).unwrap(), 900 << 16);
    let gvar = table(b"gvar");
    assert_eq!(u16_at(gvar, 4).unwrap(), 1);
    assert_eq!(u16_at(gvar, 12).unwrap(), 3);
    assert_eq!(u16_at(table(b"STAT"), 6).unwrap(), 1);
}

#[test]
fn browser_fixture_has_a_real_outline_cmap_and_valid_checksum() {
    let bytes = crate::export::measured::test_support::tiny_true_type_font();
    assert!(bytes.len() < 2048);
    assert_eq!(u16_at(&bytes, 4).unwrap(), 13);
    let checksum = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_be_bytes(*word))
        .fold(0u32, u32::wrapping_add);
    assert_eq!(checksum, 0xb1b0afba);
    assert_eq!(
        resolve(vec![bytes], "Peitho Export Fixture Thin", true),
        ("Peitho Export Fixture".into(), None)
    );
}

#[test]
fn browser_fixture_covers_space_with_an_empty_advancing_glyph() {
    let bytes = crate::export::measured::test_support::tiny_true_type_font();
    let table = |tag: &[u8; 4]| {
        let count = u16_at(&bytes, 4).unwrap() as usize;
        let entry = bytes[12..12 + 16 * count]
            .as_chunks::<16>()
            .0
            .iter()
            .find(|entry| &entry[..4] == tag)
            .unwrap();
        bytes_at(
            &bytes,
            u32_at(entry, 8).unwrap() as usize,
            u32_at(entry, 12).unwrap() as usize,
        )
        .unwrap()
    };
    let cmap = table(b"cmap");
    let mapping = &cmap[u32_at(cmap, 8).unwrap() as usize..];
    assert_eq!(u16_at(mapping, 0).unwrap(), 4);
    let segments = u16_at(mapping, 6).unwrap() as usize / 2;
    let glyph = |character: u16| {
        (0..segments)
            .find_map(|index| {
                let start = u16_at(mapping, 16 + 2 * segments + 2 * index).unwrap();
                let end = u16_at(mapping, 14 + 2 * index).unwrap();
                if !(start..=end).contains(&character) {
                    return None;
                }
                assert_eq!(u16_at(mapping, 16 + 6 * segments + 2 * index).unwrap(), 0);
                Some(
                    character.wrapping_add(u16_at(mapping, 16 + 4 * segments + 2 * index).unwrap()),
                )
            })
            .unwrap_or(0)
    };
    let space = glyph(0x20);
    let letter_a = glyph(u16::from(b'A'));
    assert_ne!(space, 0, "space must not fall back to .notdef");
    assert_ne!(letter_a, 0, "A must still have an encoded glyph");
    assert_ne!(space, letter_a);
    assert!(space < u16_at(table(b"maxp"), 4).unwrap());
    assert!(space < u16_at(table(b"hhea"), 34).unwrap());
    let advance = u16_at(table(b"hmtx"), usize::from(space) * 4).unwrap();
    assert!(advance > 0, "the empty space glyph must advance");
    let loca = table(b"loca");
    assert_eq!(
        u16_at(loca, usize::from(space) * 2).unwrap(),
        u16_at(loca, (usize::from(space) + 1) * 2).unwrap(),
        "the space glyph must have no outline"
    );
}

fn resolve(files: Vec<Vec<u8>>, name: &str, custom: bool) -> (String, Option<FontNameReason>) {
    let facts = FontNameFacts::from_files(
        files
            .into_iter()
            .enumerate()
            .map(|(i, b)| (PathBuf::from(format!("fonts/{i}.bin")), b))
            .collect(),
    );
    let (font, note) = facts
        .resolve(&ReportedFont {
            family: name.into(),
            custom,
        })
        .unwrap();
    (font.family().as_str().into(), note)
}

#[test]
fn static_inter_woff2_names_remain_unchanged_without_notes() {
    for (bytes, family) in [
        (
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/Inter-SemiBold.woff2"
            ))
            .as_slice(),
            "Inter SemiBold",
        ),
        (
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/Inter-Regular.woff2"
            ))
            .as_slice(),
            "Inter",
        ),
    ] {
        assert_eq!(
            resolve(vec![bytes.to_vec()], family, true),
            (family.into(), None)
        );
    }
}

#[test]
fn static_faces_ignore_style_names_and_mixed_faces_require_agreement() {
    let name = name_table(
        &[
            record(3, 1, 0x409, 1, "Family Thin"),
            record(3, 1, 0x409, 16, "Family"),
            record(3, 1, 0x409, 17, "Thin"),
        ],
        false,
    );
    let static_face = sfnt(&[(*b"name", name.clone())]);
    let variable_face = sfnt(&[(*b"name", name), (*b"fvar", vec![])]);
    assert_eq!(
        resolve(vec![static_face.clone()], "Family Thin", true),
        ("Family Thin".into(), None)
    );
    assert_eq!(
        resolve(vec![variable_face.clone()], "Family Thin", true),
        ("Family".into(), None)
    );
    assert_eq!(
        resolve(
            vec![static_face.clone(), variable_face],
            "Family Thin",
            true
        ),
        (
            "Family Thin".into(),
            Some(FontNameReason::ConflictingResults)
        )
    );
    let agreeing_variable = sfnt(&[
        (
            *b"name",
            name_table(
                &[
                    record(3, 1, 0x409, 1, "Family Thin"),
                    record(3, 1, 0x409, 16, "Family Thin"),
                ],
                false,
            ),
        ),
        (*b"fvar", vec![]),
    ]);
    assert_eq!(
        resolve(vec![static_face, agreeing_variable], "Family Thin", true),
        ("Family Thin".into(), None)
    );
}

#[test]
fn fvar_presence_is_face_local_across_all_containers() {
    let name = name_table(
        &[
            record(3, 1, 0x409, 1, "Family Thin"),
            record(3, 1, 0x409, 17, "Thin"),
        ],
        false,
    );
    for variable in [false, true] {
        let face = if variable {
            variable_sfnt(&[(*b"name", name.clone())])
        } else {
            sfnt(&[(*b"name", name.clone())])
        };
        for bytes in [
            face.clone(),
            ttc_fonts(&[face]),
            woff(&name, false, variable),
            woff(&name, true, variable),
            woff2(&name, false, variable),
            woff2(&name, true, variable),
        ] {
            assert_eq!(
                resolve(vec![bytes], "Family Thin", true),
                (
                    (if variable { "Family" } else { "Family Thin" }).into(),
                    None
                )
            );
        }
    }
    let mixed = ttc_fonts(&[
        sfnt(&[(*b"name", name.clone())]),
        variable_sfnt(&[(*b"name", name)]),
    ]);
    assert_eq!(
        resolve(vec![mixed], "Family Thin", true),
        (
            "Family Thin".into(),
            Some(FontNameReason::ConflictingResults)
        )
    );
}

#[test]
fn unsupported_extended_records_block_variable_family_confirmation() {
    for (platform, encoding, language, tagged) in
        [(1, 0, 1, false), (3, 0, 0x409, false), (3, 1, 0x8000, true)]
    {
        for id in [16, 17] {
            let mut records = vec![record(3, 1, 0x409, 1, "Family Thin")];
            if id == 16 {
                records.push(record(3, 1, 0x409, 17, "Thin"));
            }
            records.push(record(platform, encoding, language, id, "Thin"));
            let bytes = sfnt(&[(*b"name", name_table(&records, tagged)), (*b"fvar", vec![])]);
            assert_eq!(
                resolve(vec![bytes], "Family Thin", true),
                (
                    "Family Thin".into(),
                    Some(FontNameReason::InapplicableNames)
                ),
                "ID {id} in ({platform},{encoding},{language}) is present even when unusable"
            );
        }
    }
}

#[test]
fn author_rules_and_unconfirmed_outcomes() {
    use FontNameReason::*;
    for (names, reported, expected, reason) in [
        (
            vec![(1, "Noto Sans JP Thin"), (2, "Regular"), (17, "Thin")],
            "Noto Sans JP Thin",
            "Noto Sans JP",
            None,
        ),
        (vec![(1, "Noto Sans")], "Noto Sans", "Noto Sans", None),
        (
            vec![(1, "Legacy Thin"), (16, "Typographic"), (17, "Wrong")],
            "Legacy Thin",
            "Typographic",
            None,
        ),
        (
            vec![(1, "Legacy Thin"), (16, "Typographic")],
            "Typographic",
            "Typographic",
            None,
        ),
        (
            vec![(1, "Family Extra Light"), (17, "Extra Light")],
            "Family Extra Light",
            "Family",
            None,
        ),
        (
            vec![(1, "FamilyThin"), (17, "Thin")],
            "FamilyThin",
            "FamilyThin",
            Some(InapplicableNames),
        ),
        (
            vec![(1, "Family Thin Middle"), (17, "Thin")],
            "Family Thin Middle",
            "Family Thin Middle",
            Some(InapplicableNames),
        ),
        (
            vec![(1, "Thin"), (17, "Thin")],
            "Thin",
            "Thin",
            Some(InapplicableNames),
        ),
        (
            vec![(1, "Family Thin"), (17, "")],
            "Family Thin",
            "Family Thin",
            Some(InapplicableNames),
        ),
    ] {
        assert_eq!(
            resolve(vec![font(&names)], reported, true),
            (expected.into(), reason),
            "{names:?}"
        );
    }
    assert_eq!(
        resolve(vec![], "Data font", true),
        ("Data font".into(), Some(NoReadableMatch))
    );
    assert_eq!(
        resolve(
            vec![font(&[(1, "Installed Thin"), (17, "Thin")])],
            "Installed Thin",
            false
        ),
        ("Installed Thin".into(), None)
    );
    assert_eq!(
        resolve(
            vec![
                font(&[(1, "Family Thin"), (17, "Thin")]),
                font(&[(1, "Family Thin"), (16, "Other")])
            ],
            "Family Thin",
            true
        ),
        ("Family Thin".into(), Some(ConflictingResults))
    );
    assert_eq!(
        resolve(
            vec![font(&[(1, "Family Thin"), (17, "Thin")]); 2],
            "Family Thin",
            true
        ),
        ("Family".into(), None)
    );
    assert_eq!(
        resolve(vec![b"wOF2broken".to_vec()], "Broken", true),
        ("Broken".into(), Some(NoReadableMatch))
    );
}

#[test]
fn platform_preference_alias_pairing_and_ignored_records() {
    let records = vec![
        record(1, 0, 0, 1, "Mac Thin"),
        record(1, 0, 0, 17, "Thin"),
        record(0, 4, 0, 1, "Unicode Thin"),
        record(0, 4, 0, 17, "Thin"),
        record(3, 1, 0x409, 1, "Windows Thin"),
        record(3, 1, 0x409, 17, "Thin"),
        record(3, 1, 0x411, 1, "Localized Light"),
        record(3, 1, 0x411, 17, "Light"),
    ];
    let bytes = variable_sfnt(&[(*b"name", name_table(&records, false))]);
    assert_eq!(
        resolve(vec![bytes], "Localized Light", true),
        ("Windows".into(), None)
    );
    for (platform, encoding, language) in [(3, 1, 0x411), (3, 0, 0x409), (1, 0, 1)] {
        let bytes = variable_sfnt(&[(
            *b"name",
            name_table(
                &[
                    record(platform, encoding, language, 1, "Localized Thin"),
                    record(platform, encoding, language, 17, "Thin"),
                ],
                false,
            ),
        )]);
        assert!(resolve(vec![bytes], "Localized Thin", true).1.is_some());
    }
    let mut mac = record(1, 0, 0, 1, "Mac");
    mac.4.push(0x80);
    let bytes = variable_sfnt(&[(
        *b"name",
        name_table(&[mac, record(0, 4, 0, 1, "Unicode")], false),
    )]);
    assert_eq!(
        resolve(vec![bytes], "Unicode", true),
        ("Unicode".into(), None)
    );
    let bytes = variable_sfnt(&[(
        *b"name",
        name_table(
            &[
                record(3, 1, 0x8000, 1, "Tagged Thin"),
                record(3, 1, 0x8000, 17, "Thin"),
                record(3, 1, 0x409, 1, "English"),
            ],
            true,
        ),
    )]);
    assert_eq!(
        resolve(vec![bytes.clone()], "Tagged Thin", true).1,
        Some(FontNameReason::NoReadableMatch)
    );
    assert_eq!(
        resolve(vec![bytes], "English", true),
        ("English".into(), Some(FontNameReason::InapplicableNames))
    );
    let bytes = variable_sfnt(&[(
        *b"name",
        name_table(
            &[
                record(3, 1, 0x409, 1, "Family Thin"),
                record(3, 1, 0x411, 17, "Thin"),
            ],
            false,
        ),
    )]);
    assert_eq!(
        resolve(vec![bytes], "Family Thin", true).1,
        Some(FontNameReason::InapplicableNames)
    );
}

#[test]
fn ignored_mac_names_do_not_confirm_unusable_extended_names() {
    for id in [16, 17] {
        let mut unreadable = record(1, 0, 0, id, "Thin");
        unreadable.4.push(0x80);
        let bytes = variable_sfnt(&[(
            *b"name",
            name_table(&[record(3, 1, 0x409, 1, "Family Thin"), unreadable], false),
        )]);
        assert_eq!(
            resolve(vec![bytes], "Family Thin", true),
            (
                "Family Thin".into(),
                Some(FontNameReason::InapplicableNames)
            ),
            "an ignored ID {id} is not evidence that the file has no extended names",
        );
    }
}

#[test]
fn all_containers_and_ttc_faces_supply_the_same_names() {
    let name = name_table(
        &[
            record(3, 1, 0x409, 1, "Family Thin"),
            record(3, 1, 0x409, 17, "Thin"),
        ],
        false,
    );
    for bytes in [
        variable_sfnt(&[(*b"name", name.clone())]),
        ttc(std::slice::from_ref(&name)),
        woff(&name, false, true),
        woff(&name, true, true),
        woff2(&name, false, true),
        woff2(&name, true, true),
    ] {
        assert_eq!(
            resolve(vec![bytes], "Family Thin", true),
            ("Family".into(), None)
        );
    }
    let other = name_table(&[record(3, 1, 0x409, 1, "Other")], false);
    let bytes = ttc(&[other, name]);
    assert_eq!(parse_font_names(&bytes).unwrap().len(), 2);
    assert_eq!(
        resolve(vec![bytes], "Family Thin", true),
        ("Family".into(), None)
    );
}

#[test]
fn magic_and_malformed_fonts_never_guess_or_panic() {
    for prefix in [
        *b"OTTO",
        *b"true",
        [0, 1, 0, 0],
        *b"ttcf",
        *b"wOFF",
        *b"wOF2",
    ] {
        assert!(is_font_magic(&prefix));
    }
    for prefix in [*b"typ1", *b"body", *b"RIFF", *b"\x89PNG"] {
        assert!(!is_font_magic(&prefix));
    }
    let name = name_table(
        &[
            record(3, 1, 0x409, 1, "Family Thin"),
            record(3, 1, 0x409, 17, "Thin"),
        ],
        false,
    );
    for bytes in [
        sfnt(&[(*b"name", name.clone())]),
        ttc(std::slice::from_ref(&name)),
        woff(&name, true, true),
        woff2(&name, true, true),
    ] {
        for len in 0..bytes.len().saturating_sub(4) {
            assert!(
                parse_font_names(&bytes[..len]).is_err(),
                "accepted truncation {len}"
            );
        }
    }
    let mut collection = woff2(&name, false, true);
    collection[4..8].copy_from_slice(b"ttcf");
    assert!(parse_font_names(&collection).is_err());
    let mut offset = sfnt(&[(*b"name", name.clone())]);
    offset[20..24].fill(0xff);
    assert!(parse_font_names(&offset).is_err());
    let mut invalid = record(3, 1, 0x409, 1, "A");
    invalid.4 = vec![0xd8, 0];
    let bad = sfnt(&[(*b"name", name_table(&[invalid], false))]);
    assert!(resolve(vec![bad], "A", true).1.is_some());
    assert!(parse_font_names(b"typ1").is_err());
}
