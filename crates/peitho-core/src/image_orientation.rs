/// The image metadata fact retained when the resolver already has the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExifOrientation {
    Absent,
    Normal,
    Ignored,
    Transformed,
    Uncertain,
}

impl ExifOrientation {
    pub(crate) fn needs_capture(
        self,
    ) -> Option<crate::export::measured::measure::FragmentRasterReason> {
        use crate::export::measured::measure::FragmentRasterReason;
        match self {
            Self::Absent | Self::Normal | Self::Ignored => None,
            Self::Transformed => Some(FragmentRasterReason::ExifOrientation),
            Self::Uncertain => Some(FragmentRasterReason::UnreliableImageOrientation),
        }
    }
}

/// Chrome applies JPEG APP1 Exif and PNG eXIf orientation. Ambiguous metadata
/// must never certify either format as upright: an extra capture is safer.
pub(crate) fn image_orientation(bytes: &[u8]) -> ExifOrientation {
    if let Some(chunks) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n") {
        png_orientation(chunks)
    } else {
        jpeg_orientation(bytes)
    }
}

fn png_orientation(mut chunks: &[u8]) -> ExifOrientation {
    use ExifOrientation::*;
    let mut orientation = Absent;
    let mut seen_exif = false;
    let mut seen_idat = false;
    loop {
        let Some(header) = chunks.get(..8) else {
            return Uncertain;
        };
        let Ok(length) = usize::try_from(u32::from_be_bytes(header[..4].try_into().unwrap()))
        else {
            return Uncertain;
        };
        let Some(end) = 8usize.checked_add(length) else {
            return Uncertain;
        };
        let Some(chunk_end) = end.checked_add(4) else {
            return Uncertain;
        };
        let Some(chunk) = chunks.get(..chunk_end) else {
            return Uncertain;
        };
        match &header[4..8] {
            b"eXIf" if !seen_idat => {
                if seen_exif {
                    return Uncertain;
                }
                seen_exif = true;
                orientation = parse_ifd0(&chunk[8..end]).unwrap_or(Uncertain);
            }
            // Chrome applies eXIf only before the first IDAT, although PNG
            // permits it later. Ignore all orientation metadata after IDAT.
            b"IDAT" => seen_idat = true,
            b"IEND" => return if length == 0 { orientation } else { Uncertain },
            _ => {}
        }
        chunks = &chunks[chunk_end..];
    }
}

fn jpeg_orientation(bytes: &[u8]) -> ExifOrientation {
    use ExifOrientation::*;
    let Some(mut remaining) = bytes.strip_prefix(b"\xff\xd8") else {
        return Absent;
    };
    let mut orientation = Absent;
    loop {
        if !remaining.starts_with(&[0xff]) {
            return Uncertain;
        }
        // JPEG permits fill bytes before a marker.
        while let Some(tail) = remaining.strip_prefix(&[0xff]) {
            remaining = tail;
        }
        let Some((&marker, tail)) = remaining.split_first() else {
            return Uncertain;
        };
        remaining = tail;
        match marker {
            // Metadata is read from the header, before entropy-coded scans.
            0xda | 0xd9 => return orientation,
            0x01 | 0xd0..=0xd7 => continue, // Standalone markers have no length.
            0x00 | 0xd8 => return Uncertain,
            _ => {}
        }
        let Some(length) = remaining.get(..2) else {
            return Uncertain;
        };
        let length = usize::from(u16::from_be_bytes([length[0], length[1]]));
        let Some(payload) = remaining.get(2..length) else {
            return Uncertain;
        };
        remaining = &remaining[length..];
        if marker == 0xe1 && payload.starts_with(b"Exif") {
            if let Some(tiff) = payload.strip_prefix(b"Exif\0\0") {
                let parsed = parse_ifd0(tiff).unwrap_or(Uncertain);
                if parsed.needs_capture().is_some() {
                    return parsed;
                }
                if parsed != Absent {
                    orientation = parsed;
                }
            } else {
                // Do not assume browsers reject a damaged EXIF signature or
                // padding byte in the same way as this strict parser.
                return Uncertain;
            }
        }
    }
}

fn parse_ifd0(tiff: &[u8]) -> Result<ExifOrientation, ()> {
    use ExifOrientation::*;
    let little = match tiff.get(..2).ok_or(())? {
        b"II" => true,
        b"MM" => false,
        _ => return Err(()),
    };
    let short = |offset: usize| -> Result<u16, ()> {
        let bytes = tiff
            .get(offset..offset.checked_add(2).ok_or(())?)
            .ok_or(())?;
        let value = [bytes[0], bytes[1]];
        Ok(if little {
            u16::from_le_bytes(value)
        } else {
            u16::from_be_bytes(value)
        })
    };
    let long = |offset: usize| -> Result<u32, ()> {
        let bytes = tiff
            .get(offset..offset.checked_add(4).ok_or(())?)
            .ok_or(())?;
        let value = [bytes[0], bytes[1], bytes[2], bytes[3]];
        Ok(if little {
            u32::from_le_bytes(value)
        } else {
            u32::from_be_bytes(value)
        })
    };
    if short(2)? != 42 {
        return Err(());
    }
    let directory = |start: usize| -> Result<(ExifOrientation, Option<usize>), ()> {
        if start < 8 {
            return Err(());
        }
        let count = usize::from(short(start)?);
        let entries = start.checked_add(2).ok_or(())?;
        let end = entries
            .checked_add(count.checked_mul(12).ok_or(())?)
            .ok_or(())?;
        // Require a complete directory, including its next-IFD offset. Never
        // follow that offset: IFD1 describes the thumbnail, not the main image.
        tiff.get(..end.checked_add(4).ok_or(())?).ok_or(())?;
        let mut orientation = Absent;
        let mut sub_ifd = None;
        for entry in (entries..end).step_by(12) {
            match short(entry)? {
                0x0112 => {
                    if orientation != Absent || long(entry + 4)? != 1 {
                        return Err(());
                    }
                    // Measured in Chrome: LONG tags and SHORT value 0 leave
                    // stored pixels unchanged. Other non-SHORT types remain
                    // unmeasured and cannot certify a native picture.
                    match short(entry + 2)? {
                        3 => {}
                        4 => {
                            orientation = Ignored;
                            continue;
                        }
                        _ => return Err(()),
                    }
                    orientation = match short(entry + 8)? {
                        0 => Ignored,
                        1 => Normal,
                        2..=8 => Transformed,
                        _ => return Err(()),
                    };
                }
                0x8769 => {
                    if sub_ifd.is_some() || short(entry + 2)? != 4 || long(entry + 4)? != 1 {
                        return Err(());
                    }
                    sub_ifd = Some(usize::try_from(long(entry + 8)?).map_err(|_| ())?);
                }
                _ => {}
            }
        }
        Ok((orientation, sub_ifd))
    };
    let (orientation, sub_ifd) = directory(usize::try_from(long(4)?).map_err(|_| ())?)?;
    if orientation.needs_capture().is_none() {
        if let Some(offset) = sub_ifd {
            // Whether Chrome honours orientation found only in the Exif
            // sub-IFD is unmeasured. Inspect that directory and conservatively
            // capture if it contains orientation; do not walk arbitrary graphs.
            let (nested, _) = directory(offset)?;
            if nested != Absent {
                return Ok(Uncertain);
            }
        }
    }
    Ok(orientation)
}

#[cfg(test)]
mod tests {
    use super::{image_orientation, jpeg_orientation, ExifOrientation::*};

    fn segment(jpeg: &mut Vec<u8>, marker: u8, payload: &[u8]) {
        jpeg.extend([0xff, marker]);
        jpeg.extend(u16::try_from(payload.len() + 2).unwrap().to_be_bytes());
        jpeg.extend(payload);
    }

    fn exif(value: u16, little: bool) -> Vec<u8> {
        let short = |n: u16| {
            if little {
                n.to_le_bytes()
            } else {
                n.to_be_bytes()
            }
        };
        let long = |n: u32| {
            if little {
                n.to_le_bytes()
            } else {
                n.to_be_bytes()
            }
        };
        let mut payload = b"Exif\0\0".to_vec();
        payload.extend(if little { b"II" } else { b"MM" });
        payload.extend(short(42));
        payload.extend(long(8));
        payload.extend(short(1));
        payload.extend(short(0x0112));
        payload.extend(short(3)); // SHORT, one inline value.
        payload.extend(long(1));
        payload.extend(short(value));
        payload.extend([0, 0]);
        payload.extend(long(0)); // No next IFD.
        payload
    }

    fn jpeg(payload: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8];
        segment(&mut bytes, 0xe1, payload);
        bytes.extend([0xff, 0xd9]);
        bytes
    }

    #[test]
    fn jpeg_without_app1_has_no_orientation() {
        let mut bytes = vec![0xff, 0xd8];
        segment(&mut bytes, 0xe0, b"JFIF\0");
        bytes.extend([0xff, 0xda]);
        assert_eq!(jpeg_orientation(&bytes), Absent);
        assert_eq!(jpeg_orientation(b"not a JPEG"), Absent);
    }

    #[test]
    fn jpeg_orientation_one_is_upright_in_both_byte_orders() {
        for little in [true, false] {
            let bytes = jpeg(&exif(1, little));
            assert_eq!(jpeg_orientation(&bytes), Normal);
            let path = crate::ResolvedImagePath::from_hashed_asset("one.jpg", &bytes).unwrap();
            assert_eq!(
                crate::export::measured::export_image_kind(&path),
                Some(crate::export::measured::ExportImageKind::Native)
            );
        }
    }

    #[test]
    fn jpeg_orientations_two_through_eight_in_both_byte_orders() {
        for little in [true, false] {
            for value in 2..=8 {
                assert_eq!(
                    jpeg_orientation(&jpeg(&exif(value, little))),
                    Transformed,
                    "orientation {value}, little endian: {little}"
                );
            }
        }
    }

    #[test]
    fn truncated_jpeg_segment_cannot_be_assumed_upright() {
        let bytes = jpeg(&exif(6, true));
        for end in 2..bytes.len() - 2 {
            assert_eq!(jpeg_orientation(&bytes[..end]), Uncertain, "length {end}");
        }
        // A complete APP1 with an incomplete TIFF header/IFD is also uncertain.
        let payload = exif(6, false);
        for end in 6..payload.len() {
            assert_eq!(
                jpeg_orientation(&jpeg(&payload[..end])),
                Uncertain,
                "EXIF length {end}"
            );
        }
    }

    #[test]
    fn exif_after_other_app_segments_is_found() {
        let mut bytes = vec![0xff, 0xd8];
        segment(&mut bytes, 0xe0, b"JFIF\0");
        segment(&mut bytes, 0xe2, b"ICC_PROFILE\0");
        segment(&mut bytes, 0xe1, b"http://ns.adobe.com/xap/1.0/\0");
        segment(&mut bytes, 0xe1, &exif(6, false));
        bytes.extend([0xff, 0xda]);
        assert_eq!(jpeg_orientation(&bytes), Transformed);
    }

    #[test]
    fn non_exif_app1_and_ifd0_without_orientation_are_ignored() {
        assert_eq!(jpeg_orientation(&jpeg(b"not EXIF")), Absent);
        let mut payload = exif(6, true);
        payload[16..18].copy_from_slice(&0x0110u16.to_le_bytes());
        assert_eq!(jpeg_orientation(&jpeg(&payload)), Absent);
    }

    #[test]
    fn malformed_exif_cannot_be_assumed_upright() {
        for (offset, replacement) in [
            (5, vec![1]),          // EXIF signature padding is not uniformly checked by decoders.
            (6, vec![b'X', b'X']), // Byte order.
            (8, vec![43, 0]),      // TIFF magic.
            (10, u32::MAX.to_le_bytes().to_vec()), // IFD offset.
            (14, u16::MAX.to_le_bytes().to_vec()), // Truncated IFD table.
            (18, vec![2, 0]),      // Only SHORT and measured LONG are understood.
            (20, vec![2, 0, 0, 0]), // Orientation must be a singleton.
            (24, vec![9, 0]),
        ] {
            let mut payload = exif(1, true);
            payload[offset..offset + replacement.len()].copy_from_slice(&replacement);
            assert_eq!(
                jpeg_orientation(&jpeg(&payload)),
                Uncertain,
                "offset {offset}"
            );
        }
        for length in [0u16, 1, u16::MAX] {
            let mut bytes = jpeg(&exif(1, true));
            bytes[4..6].copy_from_slice(&length.to_be_bytes());
            assert_eq!(jpeg_orientation(&bytes), Uncertain);
        }
    }

    #[test]
    fn duplicate_tags_and_later_app1_cannot_hide_a_transform() {
        let mut payload = exif(1, true);
        payload[14..16].copy_from_slice(&2u16.to_le_bytes());
        let entry = exif(6, true)[16..28].to_vec();
        payload.splice(28..28, entry);
        assert_eq!(jpeg_orientation(&jpeg(&payload)), Uncertain);

        let mut bytes = jpeg(&exif(1, true));
        bytes.truncate(bytes.len() - 2);
        segment(&mut bytes, 0xe1, &exif(8, false));
        bytes.extend([0xff, 0xd9]);
        assert_eq!(jpeg_orientation(&bytes), Transformed);
    }

    #[test]
    fn orientation_is_read_only_from_ifd0_not_a_thumbnail() {
        let mut payload = exif(1, true);
        payload[16..18].copy_from_slice(&0x0110u16.to_le_bytes());
        payload[28..32].copy_from_slice(&26u32.to_le_bytes());
        payload.extend(&exif(6, true)[14..]);
        assert_eq!(jpeg_orientation(&jpeg(&payload)), Absent);
    }

    #[test]
    fn an_exif_sub_ifd_cannot_hide_orientation_from_the_strict_ifd0_parser() {
        for little in [true, false] {
            let short = |value: u16| {
                if little {
                    value.to_le_bytes()
                } else {
                    value.to_be_bytes()
                }
            };
            let long = |value: u32| {
                if little {
                    value.to_le_bytes()
                } else {
                    value.to_be_bytes()
                }
            };
            let mut payload = exif(1, little);
            payload[16..18].copy_from_slice(&short(0x8769));
            payload[18..20].copy_from_slice(&short(4));
            payload[24..28].copy_from_slice(&long(26));
            payload.extend(&exif(6, little)[14..]);
            assert_eq!(jpeg_orientation(&jpeg(&payload)), Uncertain);
            // A valid EXIF directory without an Orientation tag stays native.
            payload[34..36].copy_from_slice(&short(0x0110));
            assert_eq!(jpeg_orientation(&jpeg(&payload)), Absent);
            payload.truncate(32);
            assert_eq!(jpeg_orientation(&jpeg(&payload)), Uncertain);
        }
    }

    #[test]
    fn camera_header_with_jfif_then_little_endian_ifd0_orientation() {
        let mut bytes = vec![0xff, 0xd8];
        segment(&mut bytes, 0xe0, b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        let mut payload = exif(6, true);
        payload[14..16].copy_from_slice(&2u16.to_le_bytes());
        let mut pointer = Vec::new();
        pointer.extend(0x8769u16.to_le_bytes());
        pointer.extend(4u16.to_le_bytes());
        pointer.extend(1u32.to_le_bytes());
        pointer.extend(38u32.to_le_bytes());
        payload.splice(28..28, pointer);
        payload.extend(0u16.to_le_bytes()); // Empty Exif sub-IFD.
        payload.extend(0u32.to_le_bytes());
        segment(&mut bytes, 0xe1, &payload);
        bytes.extend([0xff, 0xda]);
        assert_eq!(image_orientation(&bytes), Transformed);
    }

    #[test]
    fn measured_image_fixtures_control_export_classification() {
        use crate::export::measured::{
            export_image_kind, measure::FragmentRasterReason, ExportImageKind,
        };
        for (name, bytes, expected) in [
            (
                "rot.jpg",
                include_bytes!("../tests/fixtures/exif-jpeg/rot.jpg").as_slice(),
                Transformed,
            ),
            (
                "up.jpg",
                include_bytes!("../tests/fixtures/exif-jpeg/up.jpg").as_slice(),
                Absent,
            ),
            (
                "o0.jpg",
                include_bytes!("../tests/fixtures/exif-jpeg/o0.jpg").as_slice(),
                Ignored,
            ),
            (
                "long6.jpg",
                include_bytes!("../tests/fixtures/exif-jpeg/long6.jpg").as_slice(),
                Ignored,
            ),
            (
                "rot.png",
                include_bytes!("../tests/fixtures/exif-jpeg/rot.png").as_slice(),
                Transformed,
            ),
            (
                "one.png",
                include_bytes!("../tests/fixtures/exif-jpeg/one.png").as_slice(),
                Normal,
            ),
            (
                "late.png",
                include_bytes!("../tests/fixtures/exif-jpeg/late.png").as_slice(),
                Absent,
            ),
            (
                "o9.jpg",
                include_bytes!("../tests/fixtures/exif-jpeg/o9.jpg").as_slice(),
                Uncertain,
            ),
            (
                "up.png",
                include_bytes!("../tests/fixtures/exif-jpeg/up.png").as_slice(),
                Absent,
            ),
        ] {
            assert_eq!(image_orientation(bytes), expected, "{name}");
            let path = crate::ResolvedImagePath::from_hashed_asset(name, bytes).unwrap();
            assert_eq!(
                export_image_kind(&path),
                Some(if expected == Transformed {
                    ExportImageKind::NeedsCapture {
                        reason: FragmentRasterReason::ExifOrientation,
                    }
                } else if expected == Uncertain {
                    ExportImageKind::NeedsCapture {
                        reason: FragmentRasterReason::UnreliableImageOrientation,
                    }
                } else {
                    ExportImageKind::Native
                }),
                "{name}"
            );
        }
    }

    #[test]
    fn zero_and_long_are_native_in_both_byte_orders() {
        use crate::export::measured::{export_image_kind, ExportImageKind};
        for little in [true, false] {
            for long in [false, true] {
                let mut payload = exif(if long { 6 } else { 0 }, little);
                if long {
                    payload[18..20].copy_from_slice(&if little {
                        4u16.to_le_bytes()
                    } else {
                        4u16.to_be_bytes()
                    });
                    payload[24..28].copy_from_slice(&if little {
                        6u32.to_le_bytes()
                    } else {
                        6u32.to_be_bytes()
                    });
                }
                let bytes = jpeg(&payload);
                assert_eq!(image_orientation(&bytes), Ignored);
                let path =
                    crate::ResolvedImagePath::from_hashed_asset("ignored.jpg", &bytes).unwrap();
                assert_eq!(export_image_kind(&path), Some(ExportImageKind::Native));
            }
        }
    }

    #[test]
    fn undecidable_jpeg_has_its_own_required_capture_reason() {
        use crate::export::measured::{
            export_image_kind, measure::FragmentRasterReason, ExportImageKind,
        };
        let mut count_zero = exif(6, true);
        count_zero[20..24].copy_from_slice(&0u32.to_le_bytes());
        let mut count_two = exif(6, true);
        count_two[20..24].copy_from_slice(&2u32.to_le_bytes());
        for bytes in [
            vec![0xff, 0xd8, 0xff],
            jpeg(&exif(9, true)),
            jpeg(&count_zero),
            jpeg(&count_two),
        ] {
            let path =
                crate::ResolvedImagePath::from_hashed_asset("undecidable.jpg", &bytes).unwrap();
            assert_eq!(
                export_image_kind(&path),
                Some(ExportImageKind::NeedsCapture {
                    reason: FragmentRasterReason::UnreliableImageOrientation,
                })
            );
        }
    }

    fn png_chunks(bytes: &[u8]) -> Vec<&[u8]> {
        let mut remaining = &bytes[8..];
        let mut chunks = Vec::new();
        while !remaining.is_empty() {
            let length = u32::from_be_bytes(remaining[..4].try_into().unwrap()) as usize;
            let (chunk, rest) = remaining.split_at(length + 12);
            chunks.push(chunk);
            remaining = rest;
        }
        chunks
    }

    #[test]
    fn measured_png_exif_after_idat_is_ignored() {
        let bytes = include_bytes!("../tests/fixtures/exif-jpeg/late.png");
        let chunks = png_chunks(bytes);
        let idat = chunks
            .iter()
            .position(|chunk| &chunk[4..8] == b"IDAT")
            .unwrap();
        let exif = chunks
            .iter()
            .position(|chunk| &chunk[4..8] == b"eXIf")
            .unwrap();
        assert!(idat < exif);
        let exif = chunks[exif];
        assert_eq!(super::parse_ifd0(&exif[8..exif.len() - 4]), Ok(Transformed));
        assert_eq!(image_orientation(bytes), Absent);
        let path = crate::ResolvedImagePath::from_hashed_asset("late.png", bytes).unwrap();
        assert_eq!(
            crate::export::measured::export_image_kind(&path),
            Some(crate::export::measured::ExportImageKind::Native)
        );
    }

    #[test]
    fn incomplete_png_chunks_cannot_certify_orientation() {
        let bytes = include_bytes!("../tests/fixtures/exif-jpeg/up.png");
        for end in 8..bytes.len() {
            assert_eq!(image_orientation(&bytes[..end]), Uncertain, "length {end}");
        }
        let mut invalid_length = bytes.to_vec();
        invalid_length[8..12].copy_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(image_orientation(&invalid_length), Uncertain);
    }
}
