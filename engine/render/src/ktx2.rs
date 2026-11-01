//! A KTX2 reader for the files `cargo xtask pack-atlas` writes (`DECISIONS.md`, "Texture
//! compression"): BC7 and ASTC 4×4 pages, sRGB or linear, with their mip levels, stored plainly
//! or zstd-compressed level by level. Anything else is an error. The layout (an 80-byte header,
//! then a 24-byte entry per level, level 0 the largest) and the Vulkan format numbers follow the
//! `ktx2` 0.5.0 crate (`src/lib.rs`, `src/enums.rs`).

const MAGIC: [u8; 12] = [
    0xAB, 0x4B, 0x54, 0x58, 0x20, 0x32, 0x30, 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
];
const HEADER: usize = 80;
const LEVEL_ENTRY: usize = 24;
const ZSTANDARD: u32 = 2;

/// A read KTX2 file: its texture format, size, and each mip level's blocks, largest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Ktx2 {
    pub format: wgpu::TextureFormat,
    pub size: (u32, u32),
    pub levels: Vec<Vec<u8>>,
}

fn format(number: u32) -> Option<wgpu::TextureFormat> {
    let astc = |channel| wgpu::TextureFormat::Astc {
        block: wgpu::AstcBlock::B4x4,
        channel,
    };
    Some(match number {
        145 => wgpu::TextureFormat::Bc7RgbaUnorm,
        146 => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        157 => astc(wgpu::AstcChannel::Unorm),
        158 => astc(wgpu::AstcChannel::UnormSrgb),
        151 => wgpu::TextureFormat::Etc2Rgba8Unorm,
        152 => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
        _ => return None,
    })
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

/// The bytes of level `level` of a `width` × `height` texture in 16-byte 4×4 blocks.
pub fn level_bytes((width, height): (u32, u32), level: u32) -> usize {
    let side = |v: u32| (v >> level).max(1).div_ceil(4) as usize;
    side(width) * side(height) * 16
}

/// Reads a KTX2 file we write.
pub fn parse(bytes: &[u8]) -> Result<Ktx2, String> {
    if bytes.len() < HEADER || bytes[..12] != MAGIC {
        return Err("not a KTX2 file".into());
    }
    let number = u32_at(bytes, 12);
    let format = format(number).ok_or_else(|| {
        format!("format {number} isn't one we write (BC7 or ASTC 4x4, sRGB or linear)")
    })?;
    let size = (u32_at(bytes, 20), u32_at(bytes, 24));
    let (depth, layers, faces) = (u32_at(bytes, 28), u32_at(bytes, 32), u32_at(bytes, 36));
    if depth != 0 || layers != 0 || faces != 1 {
        return Err(format!(
            "only plain 2D textures are read, not depth {depth}, {layers} layers, {faces} faces"
        ));
    }
    if size.0 == 0 || size.1 == 0 || !size.0.is_multiple_of(4) || !size.1.is_multiple_of(4) {
        return Err(format!(
            "the size must be positive multiples of 4, not {}x{}",
            size.0, size.1
        ));
    }
    let count = u32_at(bytes, 40);
    let full = 32 - size.0.max(size.1).leading_zeros();
    if count == 0 || count > full {
        return Err(format!(
            "{count} levels: a {}x{} texture has 1 to {full}",
            size.0, size.1
        ));
    }
    let scheme = u32_at(bytes, 44);
    if scheme != 0 && scheme != ZSTANDARD {
        return Err(format!(
            "supercompression {scheme} isn't read (only none, or zstd: 2)"
        ));
    }
    if bytes.len() < HEADER + LEVEL_ENTRY * count as usize {
        return Err("not a KTX2 file: its level index is cut short".into());
    }
    let mut levels = Vec::with_capacity(count as usize);
    for level in 0..count {
        let entry = HEADER + LEVEL_ENTRY * level as usize;
        let (offset, length) = (u64_at(bytes, entry), u64_at(bytes, entry + 8));
        let expected = level_bytes(size, level);
        let stored = usize::try_from(offset)
            .ok()
            .zip(usize::try_from(length).ok())
            .and_then(|(o, l)| bytes.get(o..o.checked_add(l)?))
            .ok_or_else(|| format!("level {level} runs past the end of the file"))?;
        let data = if scheme == ZSTANDARD {
            let mut out = vec![0; expected];
            let written = ruzstd::decoding::FrameDecoder::new()
                .decode_all(stored, &mut out)
                .map_err(|e| format!("level {level}: its zstd data is broken: {e}"))?;
            if written != expected {
                return Err(format!(
                    "level {level} holds {written} bytes, not {expected}"
                ));
            }
            out
        } else {
            if stored.len() != expected {
                return Err(format!(
                    "level {level} holds {} bytes, not {expected}",
                    stored.len()
                ));
            }
            stored.to_vec()
        };
        levels.push(data);
    }
    Ok(Ktx2 {
        format,
        size,
        levels,
    })
}
