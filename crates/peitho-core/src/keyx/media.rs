//! Frame and loop facts, computed together once when validated media is registered.

use std::fmt;

use super::model::InvalidValue;
use super::package::MediaKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Media {
    Still,
    Animated(AnimationLoop),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AnimationLoop {
    Forever,
    /// No loop metadata or a finite count; Keynote plays these once.
    NotForever,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageMediaError {
    AnimatedMask,
    InvalidValue(InvalidValue),
}

impl fmt::Display for ImageMediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::AnimatedMask => "an animated image that is cropped or has rounded corners cannot be written to Keynote: a Keynote movie has no mask",
            Self::InvalidValue(value) => return value.fmt(f),
        })
    }
}

impl std::error::Error for ImageMediaError {}

impl Media {
    pub(super) fn classify(kind: MediaKind, bytes: &[u8]) -> Self {
        match kind {
            // NativeImage::kind already decided the format. Only walk its
            // metadata; neither signatures nor payload bytes decide kind.
            MediaKind::Png => png_frames(bytes),
            MediaKind::Jpeg => Self::Still,
            MediaKind::Gif => gif_frames(bytes),
        }
    }
}

/// Walk complete PNG chunks without checking CRCs or decoding pixel data.
/// Animation needs an acTL before the first IDAT and two complete fcTL chunks.
/// A partial or malformed chunk ends the walk, preserving earlier facts.
fn png_frames(bytes: &[u8]) -> Media {
    let mut frames = 0usize;
    let mut looping = None;
    let _ = (|| -> Option<()> {
        let mut input = bytes.get(8..)?; // The format is already known.
        let mut seen_idat = false;
        loop {
            let (header, tail) = input.split_at_checked(8)?;
            let length = usize::try_from(u32::from_be_bytes(header[..4].try_into().ok()?)).ok()?;
            let (data, tail) = tail.split_at_checked(length)?;
            let (_, tail) = tail.split_at_checked(4)?; // Skip CRC.
            input = tail;
            match &header[4..] {
                b"acTL" if !seen_idat => {
                    let control: &[u8; 8] = data.try_into().ok()?;
                    let plays = u32::from_be_bytes(control[4..].try_into().ok()?);
                    looping = Some(if plays == 0 {
                        AnimationLoop::Forever
                    } else {
                        AnimationLoop::NotForever
                    });
                }
                b"fcTL" => {
                    let _: &[u8; 26] = data.try_into().ok()?;
                    frames += 1;
                }
                b"IDAT" => seen_idat = true,
                b"IEND" => return Some(()),
                _ => {}
            }
        }
    })();
    match looping {
        Some(looping) if frames >= 2 => Media::Animated(looping),
        _ => Media::Still,
    }
}

/// Walk complete GIF blocks, including colour tables and data sub-blocks.
/// Neither descriptor bytes nor application names inside payloads are facts.
fn gif_frames(bytes: &[u8]) -> Media {
    fn take<'a>(input: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
        let (head, tail) = input.split_at_checked(length)?;
        *input = tail;
        Some(head)
    }
    fn colour_table(input: &mut &[u8], packed: u8) -> Option<()> {
        if packed & 0x80 != 0 {
            take(input, 3 * (1 << ((packed & 7) + 1)))?;
        }
        Some(())
    }
    fn sub_blocks(input: &mut &[u8], mut block: impl FnMut(&[u8])) -> Option<()> {
        loop {
            let length = usize::from(take(input, 1)?[0]);
            if length == 0 {
                return Some(());
            }
            block(take(input, length)?);
        }
    }

    let mut frames = 0usize;
    let mut looping = AnimationLoop::NotForever;
    // This is a best-effort metadata walk over upstream-validated media.
    // A partial block ends the walk without discarding earlier complete frames
    // or loop metadata. It must never prevent those bytes from being embedded.
    let _ = (|| -> Option<()> {
        let mut input = bytes;
        take(&mut input, 6)?; // Kind is already known; do not sniff the header.
        let screen = take(&mut input, 7)?;
        colour_table(&mut input, screen[4])?;
        loop {
            match take(&mut input, 1)?[0] {
                0x21 => {
                    let label = take(&mut input, 1)?[0];
                    if label == 0xff {
                        let length = usize::from(take(&mut input, 1)?[0]);
                        if length != 0 {
                            let application = take(&mut input, length)?;
                            sub_blocks(&mut input, |block| {
                                if matches!(application, b"NETSCAPE2.0" | b"ANIMEXTS1.0")
                                    && block.len() == 3
                                    && block[0] == 1
                                {
                                    looping = if u16::from_le_bytes([block[1], block[2]]) == 0 {
                                        AnimationLoop::Forever
                                    } else {
                                        AnimationLoop::NotForever
                                    };
                                }
                            })?;
                        }
                    } else {
                        sub_blocks(&mut input, |_| {})?;
                    }
                }
                0x2c => {
                    let descriptor = take(&mut input, 9)?;
                    colour_table(&mut input, descriptor[8])?;
                    take(&mut input, 1)?; // LZW minimum code size.
                    sub_blocks(&mut input, |_| {})?;
                    frames += 1;
                }
                // A trailer, unknown block, EOF or truncation ends the walk.
                _ => return Some(()),
            }
        }
    })();
    match frames {
        0 | 1 => Media::Still,
        _ => Media::Animated(looping),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_chunk(bytes: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        bytes.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
        bytes.extend_from_slice(kind);
        bytes.extend_from_slice(data);
        bytes.extend_from_slice(&[0; 4]); // CRCs are deliberately not validated.
    }

    fn png(declared_frames: u32, frames: u8, plays: u32, before_idat: bool) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        png_chunk(&mut bytes, b"IHDR", &[0; 13]);
        let control = [declared_frames.to_be_bytes(), plays.to_be_bytes()].concat();
        if before_idat {
            png_chunk(&mut bytes, b"acTL", &control);
        }
        // A fake control inside an unrelated chunk is never animation metadata.
        png_chunk(&mut bytes, b"tEXt", b"acTL\0\0\0\x02\0\0\0\0fcTLfcTL");
        if frames != 0 {
            png_chunk(&mut bytes, b"fcTL", &[0; 26]);
        }
        png_chunk(&mut bytes, b"IDAT", b"compressed pixels are not decoded");
        if !before_idat {
            png_chunk(&mut bytes, b"acTL", &control);
        }
        for _ in 1..frames {
            png_chunk(&mut bytes, b"fcTL", &[0; 26]);
            png_chunk(&mut bytes, b"fdAT", &[0; 4]);
        }
        png_chunk(&mut bytes, b"IEND", &[]);
        bytes
    }

    #[test]
    fn png_animation_requires_two_frames_and_control_before_idat() {
        for declared_frames in [0, 1, 2, u32::MAX] {
            for frames in [0, 1, 2, 3] {
                for before_idat in [false, true] {
                    assert_eq!(
                        Media::classify(
                            MediaKind::Png,
                            &png(declared_frames, frames, 0, before_idat)
                        ),
                        if before_idat && frames >= 2 {
                            Media::Animated(AnimationLoop::Forever)
                        } else {
                            Media::Still
                        },
                        "{declared_frames} declared, {frames} observed, control before IDAT: {before_idat}"
                    );
                }
            }
        }
    }

    #[test]
    fn png_animation_records_infinite_and_finite_plays() {
        for plays in [0, 1, 3, u32::MAX] {
            assert_eq!(
                Media::classify(MediaKind::Png, &png(2, 2, plays, true)),
                Media::Animated(if plays == 0 {
                    AnimationLoop::Forever
                } else {
                    AnimationLoop::NotForever
                })
            );
        }
    }

    #[test]
    fn truncated_pngs_retain_complete_frame_and_loop_facts() {
        for plays in [0, 3] {
            let bytes = png(2, 2, plays, true);
            let second_control_end = bytes.windows(4).rposition(|w| w == b"fcTL").unwrap() + 34;
            let animated = Media::Animated(if plays == 0 {
                AnimationLoop::Forever
            } else {
                AnimationLoop::NotForever
            });
            for length in 0..bytes.len() {
                assert_eq!(
                    Media::classify(MediaKind::Png, &bytes[..length]),
                    if length >= second_control_end {
                        animated
                    } else {
                        Media::Still
                    },
                    "{plays} plays, truncated prefix {length}"
                );
            }
        }
    }

    #[test]
    fn png_frame_walk_stops_at_iend_and_malformed_chunks() {
        for frames in [1, 2] {
            let bytes = png(2, frames, 0, true);
            let expected = if frames == 2 {
                Media::Animated(AnimationLoop::Forever)
            } else {
                Media::Still
            };
            let mut after_iend = bytes.clone();
            png_chunk(&mut after_iend, b"fcTL", &[0; 26]);
            assert_eq!(png_frames(&after_iend), expected);

            for length in [0, 25, 27, u32::MAX] {
                let mut malformed = bytes[..bytes.len() - 12].to_vec();
                malformed.extend_from_slice(&length.to_be_bytes());
                malformed.extend_from_slice(b"fcTL");
                malformed.extend_from_slice(&[0; 31]);
                png_chunk(&mut malformed, b"fcTL", &[0; 26]);
                assert_eq!(
                    png_frames(&malformed),
                    expected,
                    "{frames} frames, length {length}"
                );
            }
        }
    }

    #[test]
    fn png_animation_requires_control_but_not_idat() {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        png_chunk(&mut bytes, b"fcTL", &[0; 26]);
        png_chunk(&mut bytes, b"fcTL", &[0; 26]);
        assert_eq!(png_frames(&bytes), Media::Still);
        png_chunk(&mut bytes, b"acTL", &[0; 8]);
        assert_eq!(png_frames(&bytes), Media::Animated(AnimationLoop::Forever));
    }

    #[test]
    fn malformed_initial_png_controls_are_still_images() {
        for length in [0, 7, 9, u32::MAX] {
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(b"acTL");
            bytes.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 0]);
            bytes.extend_from_slice(&[0; 4]);
            png_chunk(&mut bytes, b"IDAT", &[]);
            png_chunk(&mut bytes, b"fcTL", &[0; 26]);
            png_chunk(&mut bytes, b"fcTL", &[0; 26]);
            png_chunk(&mut bytes, b"IEND", &[]);
            assert_eq!(
                Media::classify(MediaKind::Png, &bytes),
                Media::Still,
                "invalid control length {length}"
            );
        }
    }

    const SINGLE: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";

    fn multiple() -> Vec<u8> {
        let mut bytes = SINGLE[..SINGLE.len() - 1].to_vec();
        // Comment data contains a false descriptor; a local colour table on
        // the real second frame also contains delimiter bytes.
        bytes.extend_from_slice(b"\x21\xfe\x03,;!\x00");
        bytes.extend_from_slice(
            b",\x00\x00\x00\x00\x01\x00\x01\x00\x80,;!\xff\xff\xff\x02\x02L\x01\x00;",
        );
        bytes
    }

    #[test]
    fn single_frame_gif_is_an_image() {
        assert_eq!(gif_frames(SINGLE), Media::Still);
        assert_eq!(Media::classify(MediaKind::Gif, SINGLE), Media::Still);
    }

    #[test]
    fn multiple_frames_are_animated_even_without_a_loop_extension() {
        let bytes = multiple();
        assert_eq!(
            gif_frames(&bytes),
            Media::Animated(AnimationLoop::NotForever)
        );
        assert_eq!(
            Media::classify(MediaKind::Gif, &bytes),
            Media::Animated(AnimationLoop::NotForever)
        );
    }

    #[test]
    fn loop_counts_are_read_in_the_frame_walk() {
        for application in [b"NETSCAPE2.0", b"ANIMEXTS1.0"] {
            for count in [0u16, 1, 2, 256, u16::MAX] {
                let mut bytes = multiple();
                bytes.pop();
                bytes.extend_from_slice(b"\x21\xff\x0b");
                bytes.extend_from_slice(application);
                bytes.extend_from_slice(b"\x03\x01");
                bytes.extend_from_slice(&count.to_le_bytes());
                bytes.extend_from_slice(b"\x00;");
                let expected = if count == 0 {
                    AnimationLoop::Forever
                } else {
                    AnimationLoop::NotForever
                };
                assert_eq!(gif_frames(&bytes), Media::Animated(expected));
                for length in multiple().len() - 1..bytes.len() {
                    assert_eq!(
                        gif_frames(&bytes[..length]),
                        Media::Animated(if length >= bytes.len() - 2 {
                            expected
                        } else {
                            AnimationLoop::NotForever
                        }),
                        "loop count {count}, prefix {length}"
                    );
                }
            }
        }
    }

    #[test]
    fn unrelated_application_and_comment_payloads_do_not_set_looping() {
        for extension in [
            b"\x21\xfe\x13\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00\x00".as_slice(),
            b"\x21\xff\x0bNOTSCAPE2.0\x03\x01\x00\x00\x00",
            b"\x21\xff\x0bNETSCAPE2.0\x03\x02\x00\x00\x00",
        ] {
            let mut bytes = multiple();
            bytes.pop();
            bytes.extend_from_slice(extension);
            bytes.push(b';');
            assert_eq!(
                gif_frames(&bytes),
                Media::Animated(AnimationLoop::NotForever)
            );
        }
    }

    #[test]
    fn truncated_gifs_count_only_complete_frames() {
        for bytes in [SINGLE.to_vec(), multiple()] {
            for length in 0..bytes.len() {
                assert_eq!(
                    gif_frames(&bytes[..length]),
                    if length >= multiple().len() - 1 {
                        Media::Animated(AnimationLoop::NotForever)
                    } else {
                        Media::Still
                    },
                    "prefix {length}"
                );
            }
        }
        assert_eq!(
            gif_frames(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;"),
            Media::Still
        );
    }

    #[test]
    fn unknown_blocks_and_trailers_end_the_frame_walk() {
        for (mut bytes, expected) in [
            (SINGLE[..SINGLE.len() - 1].to_vec(), Media::Still),
            (
                multiple()[..multiple().len() - 1].to_vec(),
                Media::Animated(AnimationLoop::NotForever),
            ),
        ] {
            bytes.push(b'?');
            bytes.extend_from_slice(&multiple()[19..]);
            assert_eq!(gif_frames(&bytes), expected);
        }
        let mut bytes = SINGLE.to_vec();
        bytes.extend_from_slice(&multiple()[19..]);
        assert_eq!(gif_frames(&bytes), Media::Still);
    }
}
