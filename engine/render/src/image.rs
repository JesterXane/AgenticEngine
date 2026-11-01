//! Images handed to atlases (`DECISIONS.md`, "Sprites and atlases"): straight-alpha sRGB
//! RGBA8, given as bytes or decoded from PNG. Atlases premultiply them in linear light.

use crate::color::Color;
use std::sync::OnceLock;

/// Straight-alpha sRGB RGBA8 pixels, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    size: (u32, u32),
    rgba: Vec<u8>,
}

impl Image {
    /// Needs a nonzero size and four bytes per pixel.
    pub fn new(size: (u32, u32), rgba: Vec<u8>) -> Result<Image, String> {
        if size.0 == 0 || size.1 == 0 {
            return Err(format!("an image can't be {}x{}", size.0, size.1));
        }
        let expected = size.0 as usize * size.1 as usize * 4;
        if rgba.len() != expected {
            return Err(format!(
                "a {}x{} image needs {expected} bytes, not {}",
                size.0,
                size.1,
                rgba.len()
            ));
        }
        Ok(Image { size, rgba })
    }

    /// Decodes a PNG of any color type, expanded to RGBA8 and treated as sRGB: 16-bit
    /// channels keep their high byte, and gAMA and iCCP are ignored.
    pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
        let error = |e: png::DecodingError| format!("bad PNG: {e}");
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(error)?;
        let mut buffer = vec![
            0;
            reader
                .output_buffer_size()
                .ok_or("bad PNG: too big to decode")?
        ];
        let info = reader.next_frame(&mut buffer).map_err(error)?;
        let pixels = info.width as usize * info.height as usize;
        let data = &buffer[..info.buffer_size()];
        let rows = data.chunks_exact(info.line_size);
        let mut rgba = Vec::with_capacity(pixels * 4);
        for row in rows {
            let row = &row[..info.width as usize * info.color_type.samples()];
            match info.color_type {
                png::ColorType::Rgba => rgba.extend_from_slice(row),
                png::ColorType::Rgb => {
                    for &[r, g, b] in row.as_chunks::<3>().0 {
                        rgba.extend([r, g, b, 255]);
                    }
                }
                png::ColorType::GrayscaleAlpha => {
                    for &[v, a] in row.as_chunks::<2>().0 {
                        rgba.extend([v, v, v, a]);
                    }
                }
                png::ColorType::Grayscale => {
                    for &v in row {
                        rgba.extend([v, v, v, 255]);
                    }
                }
                png::ColorType::Indexed => return Err("bad PNG: palette not expanded".into()),
            }
        }
        Image::new((info.width, info.height), rgba)
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The image as an 8-bit RGBA PNG (`png`), for reports such as the overdraw heatmap.
    pub fn encode_png(&self) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.size.0, self.size.1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&self.rgba)
            .map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// Every (alpha, channel) pair premultiplied, computed once: 64 KiB.
fn table() -> &'static [u8] {
    static TABLE: OnceLock<Vec<u8>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Vec::with_capacity(256 * 256);
        for a in 0..=255u8 {
            for v in 0..=255u8 {
                t.push(Color::srgb8(v, 0, 0, a).to_srgb8_premultiplied()[0]);
            }
        }
        t
    })
}

/// A straight-alpha sRGB pixel premultiplied in linear light and stored as sRGB again.
pub fn premultiply([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let row = &table()[a as usize * 256..][..256];
    [row[r as usize], row[g as usize], row[b as usize], a]
}
