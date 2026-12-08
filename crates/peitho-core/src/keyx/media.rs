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
    Once,
    Forever,
    /// A format-specific finite count (extra repetitions in GIF, total plays
    /// in APNG). Keynote has no finite count, so these are written to play once.
    Finite(std::num::NonZeroU32),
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
/// Only an acTL before the first IDAT can animate the image. An incomplete
/// stream, including one after acTL, falls back to a still image.
fn png_frames(bytes: &[u8]) -> Media {
    (|| -> Option<Media> {
        let mut input = bytes.get(8..)?; // The format is already known.
        let mut media = Media::Still;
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
                    let frames = u32::from_be_bytes(control[..4].try_into().ok()?);
                    let plays = u32::from_be_bytes(control[4..].try_into().ok()?);
                    media = if frames >= 2 {
                        Media::Animated(
                            std::num::NonZeroU32::new(plays)
                                .map_or(AnimationLoop::Forever, AnimationLoop::Finite),
                        )
                    } else {
                        Media::Still
                    };
                }
                b"IDAT" => seen_idat = true,
                b"IEND" => return seen_idat.then_some(media),
                _ => {}
            }
        }
    })()
    .unwrap_or(Media::Still)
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
    let mut looping = AnimationLoop::Once;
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
                                    looping =
                                        std::num::NonZeroU32::new(u32::from(u16::from_le_bytes([
                                            block[1], block[2],
                                        ])))
                                        .map_or(AnimationLoop::Forever, AnimationLoop::Finite);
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

    fn png(frames: u32, plays: u32, before_idat: bool) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        png_chunk(&mut bytes, b"IHDR", &[0; 13]);
        let control = [frames.to_be_bytes(), plays.to_be_bytes()].concat();
        if before_idat {
            png_chunk(&mut bytes, b"acTL", &control);
        }
        // A fake control inside an unrelated chunk is never animation metadata.
        png_chunk(&mut bytes, b"tEXt", b"acTL\0\0\0\x02\0\0\0\0");
        png_chunk(&mut bytes, b"IDAT", b"compressed pixels are not decoded");
        if !before_idat {
            png_chunk(&mut bytes, b"acTL", &control);
        }
        png_chunk(&mut bytes, b"IEND", &[]);
        bytes
    }

    #[test]
    fn png_animation_requires_two_frames_and_control_before_idat() {
        for frames in [0, 1, 2, u32::MAX] {
            for before_idat in [false, true] {
                assert_eq!(
                    Media::classify(MediaKind::Png, &png(frames, 0, before_idat)),
                    if before_idat && frames >= 2 {
                        Media::Animated(AnimationLoop::Forever)
                    } else {
                        Media::Still
                    },
                    "{frames} frames, control before IDAT: {before_idat}"
                );
            }
        }
    }

    #[test]
    fn png_animation_records_infinite_and_finite_plays() {
        for plays in [0, 1, 3, u32::MAX] {
            assert_eq!(
                Media::classify(MediaKind::Png, &png(2, plays, true)),
                Media::Animated(if plays == 0 {
                    AnimationLoop::Forever
                } else {
                    AnimationLoop::Finite(std::num::NonZeroU32::new(plays).unwrap())
                })
            );
        }
    }

    #[test]
    fn unwalkable_png_chunk_streams_are_still_images() {
        let bytes = png(2, 0, true);
        for length in 0..bytes.len() {
            assert_eq!(
                Media::classify(MediaKind::Png, &bytes[..length]),
                Media::Still,
                "truncated prefix {length}"
            );
        }
        for length in [0, 7, 9, u32::MAX] {
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            bytes.extend_from_slice(&length.to_be_bytes());
            bytes.extend_from_slice(b"acTL");
            bytes.extend_from_slice(&[0, 0, 0, 2, 0, 0, 0, 0]);
            bytes.extend_from_slice(&[0; 4]);
            png_chunk(&mut bytes, b"IDAT", &[]);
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
        assert_eq!(gif_frames(&bytes), Media::Animated(AnimationLoop::Once));
        assert_eq!(
            Media::classify(MediaKind::Gif, &bytes),
            Media::Animated(AnimationLoop::Once)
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
                let expected = std::num::NonZeroU32::new(u32::from(count))
                    .map_or(AnimationLoop::Forever, AnimationLoop::Finite);
                assert_eq!(gif_frames(&bytes), Media::Animated(expected));
                for length in multiple().len() - 1..bytes.len() {
                    assert_eq!(
                        gif_frames(&bytes[..length]),
                        Media::Animated(if length >= bytes.len() - 2 {
                            expected
                        } else {
                            AnimationLoop::Once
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
            assert_eq!(gif_frames(&bytes), Media::Animated(AnimationLoop::Once));
        }
    }

    #[test]
    fn truncated_gifs_count_only_complete_frames() {
        for bytes in [SINGLE.to_vec(), multiple()] {
            for length in 0..bytes.len() {
                assert_eq!(
                    gif_frames(&bytes[..length]),
                    if length >= multiple().len() - 1 {
                        Media::Animated(AnimationLoop::Once)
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
                Media::Animated(AnimationLoop::Once),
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
