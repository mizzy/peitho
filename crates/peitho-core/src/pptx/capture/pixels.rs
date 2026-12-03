//! Encoder-independent PNG identity: dimensions and normalized RGBA16 samples.

use std::{fmt, io::Cursor};

use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PixelHash([u8; 32]);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidPng(String);

impl fmt::Display for InvalidPng {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for InvalidPng {}

/// Original encoding is retained for later package emission; identity never
/// hashes it. Eight-bit samples expand exactly to sixteen bits (v * 257), so
/// equivalent RGB, RGBA, grayscale, palette and 16-bit encodings compare equal
/// without discarding the low bits of genuine 16-bit pixels.
#[derive(Clone, Debug)]
pub struct PngImage {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    hash: PixelHash,
}

impl PngImage {
    pub fn decode(bytes: Vec<u8>) -> Result<Self, InvalidPng> {
        let decoded = DecodedPixels::decode(&bytes)?;
        let mut hasher = Sha256::new();
        hasher.update(decoded.width.to_be_bytes());
        hasher.update(decoded.height.to_be_bytes());
        let mut normalized = Vec::with_capacity(4096 * 8);
        for rgba in decoded.rgba() {
            for channel in rgba {
                normalized.extend_from_slice(&channel.to_be_bytes());
            }
            if normalized.len() == 4096 * 8 {
                hasher.update(&normalized);
                normalized.clear();
            }
        }
        hasher.update(&normalized);
        Ok(Self {
            bytes,
            width: decoded.width,
            height: decoded.height,
            hash: PixelHash(hasher.finalize().into()),
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn pixel_hash(&self) -> PixelHash {
        self.hash
    }
    /// Decode only the selected background again during design derivation.
    /// Other captures retain neither decoded pixels nor a pixel histogram.
    pub(crate) fn decoded_pixels(&self) -> Result<DecodedPixels, InvalidPng> {
        DecodedPixels::decode(&self.bytes)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DecodedPixels {
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    color_type: png::ColorType,
    sample_bytes: usize,
}

impl DecodedPixels {
    fn decode(bytes: &[u8]) -> Result<Self, InvalidPng> {
        let decode_error = |error| InvalidPng(format!("invalid capture PNG: {error}"));
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().map_err(decode_error)?;
        if reader.info().animation_control.is_some() {
            return Err(InvalidPng("capture PNG must be a still image".into()));
        }
        let size = reader
            .output_buffer_size()
            .ok_or_else(|| InvalidPng("capture PNG is too large".into()))?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(size)
            .map_err(|error| InvalidPng(format!("capture PNG is too large: {error}")))?;
        pixels.resize(size, 0);
        let info = reader.next_frame(&mut pixels).map_err(decode_error)?;
        reader.finish().map_err(decode_error)?;
        let sample_bytes = match info.bit_depth {
            png::BitDepth::Eight => 1,
            png::BitDepth::Sixteen => 2,
            png::BitDepth::One | png::BitDepth::Two | png::BitDepth::Four => {
                return Err(InvalidPng("PNG expansion left packed samples".into()))
            }
        };
        if info.color_type == png::ColorType::Indexed {
            return Err(InvalidPng("PNG expansion left indexed samples".into()));
        }
        pixels.truncate(info.buffer_size());
        Ok(Self {
            width: info.width,
            height: info.height,
            bytes: pixels,
            color_type: info.color_type,
            sample_bytes,
        })
    }

    pub(crate) fn rgba(&self) -> impl Iterator<Item = [u16; 4]> + '_ {
        let stride = self.color_type.samples() * self.sample_bytes;
        self.bytes.chunks_exact(stride).map(|pixel| {
            let read = |index: usize| -> u16 {
                if self.sample_bytes == 1 {
                    u16::from(pixel[index]) * 257
                } else {
                    u16::from_be_bytes([pixel[index * 2], pixel[index * 2 + 1]])
                }
            };
            match self.color_type {
                png::ColorType::Rgba => [read(0), read(1), read(2), read(3)],
                png::ColorType::Rgb => [read(0), read(1), read(2), u16::MAX],
                png::ColorType::GrayscaleAlpha => [read(0), read(0), read(0), read(1)],
                png::ColorType::Grayscale => [read(0), read(0), read(0), u16::MAX],
                png::ColorType::Indexed => unreachable!("indexed samples rejected during decoding"),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(
        color: png::ColorType,
        depth: png::BitDepth,
        pixels: &[u8],
        palette: Option<Vec<u8>>,
        transparency: Option<Vec<u8>>,
    ) -> PngImage {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
            encoder.set_color(color);
            encoder.set_depth(depth);
            if let Some(palette) = palette {
                encoder.set_palette(palette);
            }
            if let Some(transparency) = transparency {
                encoder.set_trns(transparency);
            }
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(pixels).unwrap();
        }
        PngImage::decode(bytes).unwrap()
    }

    #[test]
    fn png_identity_normalizes_palette_gray_alpha_and_depth_without_losing_low_bits() {
        use png::{BitDepth::*, ColorType::*};
        let rgb = png(Rgb, Eight, &[17, 17, 17], None, None);
        for equivalent in [
            png(Rgba, Eight, &[17, 17, 17, 255], None, None),
            png(Grayscale, Eight, &[17], None, None),
            png(GrayscaleAlpha, Eight, &[17, 255], None, None),
            png(Indexed, One, &[0], Some(vec![17, 17, 17]), None),
            png(
                Rgba,
                Sixteen,
                &[17, 17, 17, 17, 17, 17, 255, 255],
                None,
                None,
            ),
        ] {
            assert_eq!(rgb.pixel_hash(), equivalent.pixel_hash());
            assert_eq!(
                rgb.decoded_pixels().unwrap().rgba().collect::<Vec<_>>(),
                equivalent
                    .decoded_pixels()
                    .unwrap()
                    .rgba()
                    .collect::<Vec<_>>()
            );
        }
        assert_ne!(
            rgb.pixel_hash(),
            png(Rgb, Sixteen, &[17, 18, 17, 17, 17, 17], None, None).pixel_hash()
        );
        let translucent = png(Rgba, Eight, &[17, 17, 17, 128], None, None);
        assert_eq!(
            translucent.pixel_hash(),
            png(Indexed, One, &[0], Some(vec![17, 17, 17]), Some(vec![128])).pixel_hash()
        );
        assert_ne!(rgb.pixel_hash(), translucent.pixel_hash());
    }

    #[test]
    fn png_capture_rejects_corrupt_and_truncated_bytes() {
        assert!(PngImage::decode(Vec::new()).is_err());
        let mut encoded = png(
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &[1, 2, 3],
            None,
            None,
        )
        .bytes;
        encoded.truncate(encoded.len() - 5);
        assert!(PngImage::decode(encoded).is_err());
    }
}
