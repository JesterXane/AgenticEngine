//! Reading FLAC files (track G, M15 wave 2): a generated sound's samples, for the level critic.
//!
//! Decided in `DECISIONS.md`, 2026-11-11, "Track G, M15 generated sound arrives as FLAC": the
//! ComfyUI on the model machine saves sound as FLAC, so the engine reads FLAC, written from the
//! published format, and a generated sound's master is the FLAC file as it arrived.
//!
//! The format is RFC 9639, "Free Lossless Audio Codec (FLAC)" (M.Q.C. van Beurden and A.
//! Weaver, December 2024), read on 2026-11-11: the stream marker and metadata blocks (section
//! 8), frames, subframes and the coded residual (section 9), and stereo decorrelation (section
//! 4.2). Section numbers in the comments below are that RFC's. MD5 is RFC 1321.
//!
//! A plain FLAC stream is read: one with the `fLaC` marker first, not FLAC inside Ogg or
//! another container. Every frame's two check sums are verified, and so is the file's MD5 of
//! its samples where it records one, so a file that reads has the samples it was made from.
//! A file whose sampling rate, channels or bit depth change part-way is refused; the RFC lets
//! a decoder stop there (section 9). What is refused, and the wording, are the builder's.

use crate::wav::Sound;

/// What a FLAC file's stream information says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlacInfo {
    /// Samples a second.
    pub rate: u32,
    pub channels: u8,
    /// Bits in a sample, from 4 to 32.
    pub bits: u8,
    /// How many samples each channel has; 0 where the file doesn't say.
    pub frames: u64,
}

const UNREADABLE: &str = "not a FLAC the engine can read: ";

fn fault(what: impl std::fmt::Display) -> String {
    format!("{UNREADABLE}{what}")
}

/// Reads bits from the most significant end of each byte, as FLAC stores them.
struct Bits<'a> {
    bytes: &'a [u8],
    /// The place of the next bit, counted from the start of `bytes`.
    at: usize,
}

impl<'a> Bits<'a> {
    fn cut_short() -> String {
        fault("the file is cut short in the middle of a frame")
    }

    /// The next `count` bits as an unsigned number; `count` is at most 56.
    fn read(&mut self, count: u32) -> Result<u64, String> {
        let mut value = 0u64;
        let mut left = count;
        while left > 0 {
            let byte = *self.bytes.get(self.at / 8).ok_or_else(Self::cut_short)?;
            let free = 8 - (self.at % 8) as u32;
            let take = free.min(left);
            let part = (u32::from(byte) >> (free - take)) & ((1 << take) - 1);
            value = (value << take) | u64::from(part);
            self.at += take as usize;
            left -= take;
        }
        Ok(value)
    }

    /// The next `count` bits as a signed two's complement number; `count` is at most 56.
    fn signed(&mut self, count: u32) -> Result<i64, String> {
        if count == 0 {
            return Ok(0);
        }
        let raw = self.read(count)?;
        let shift = 64 - count;
        Ok(((raw << shift) as i64) >> shift)
    }

    /// How many zero bits come before the next one bit, which is read too.
    fn unary(&mut self) -> Result<u64, String> {
        let mut zeros = 0u64;
        loop {
            let byte = *self.bytes.get(self.at / 8).ok_or_else(Self::cut_short)?;
            let used = (self.at % 8) as u32;
            // The bits of this byte not yet read, moved to the top.
            let rest = byte << used;
            if rest == 0 {
                zeros += u64::from(8 - used);
                self.at += (8 - used) as usize;
            } else {
                let lead = rest.leading_zeros();
                zeros += u64::from(lead);
                self.at += lead as usize + 1;
                return Ok(zeros);
            }
        }
    }

    fn byte_at(&self) -> usize {
        self.at.div_ceil(8)
    }
}

/// The 8-bit check sum of a frame's header: polynomial x^8 + x^2 + x + 1, starting from 0
/// (section 9.1.8).
fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &byte in bytes {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// The 16-bit check sum of a whole frame: polynomial x^16 + x^15 + x^2 + 1, starting from 0
/// (section 9.3).
fn crc16(bytes: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// MD5 (RFC 1321), for the check sum a FLAC file keeps of its samples.
fn md5(message: &[u8]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    // RFC 1321's table T: the whole part of 2^32 times abs(sin(i)), i from 1 to 64.
    const SINES: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    let mut padded = message.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend(((message.len() as u64).wrapping_mul(8)).to_le_bytes());
    for block in padded.as_chunks::<64>().0 {
        let mut words = [0u32; 16];
        for (word, four) in words.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_le_bytes(*four);
        }
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (mix, word) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let sum = a
                .wrapping_add(mix)
                .wrapping_add(SINES[i])
                .wrapping_add(words[word]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(sum.rotate_left(SHIFTS[i]));
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (four, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        four.copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// The stream information and where the first frame starts (section 8).
fn stream_info(bytes: &[u8]) -> Result<(FlacInfo, [u8; 16], usize), String> {
    if bytes.len() < 4 || &bytes[0..4] != b"fLaC" {
        return Err(fault("it doesn't start with the `fLaC` marker"));
    }
    let mut at = 4;
    let mut found: Option<(FlacInfo, [u8; 16])> = None;
    loop {
        let header = bytes
            .get(at..at + 4)
            .ok_or_else(|| fault("the file is cut short in its metadata"))?;
        let last = header[0] & 0x80 != 0;
        let kind = header[0] & 0x7f;
        let length =
            usize::from(header[1]) << 16 | usize::from(header[2]) << 8 | usize::from(header[3]);
        let block = bytes
            .get(at + 4..at + 4 + length)
            .ok_or_else(|| fault("the file is cut short in its metadata"))?;
        if found.is_none() {
            // "It MUST be present as the first metadata block in the stream" (8.2).
            if kind != 0 || length != 34 {
                return Err(fault(
                    "its first metadata block isn't the stream information",
                ));
            }
            let packed = u64::from_be_bytes([
                block[10], block[11], block[12], block[13], block[14], block[15], block[16],
                block[17],
            ]);
            let info = FlacInfo {
                rate: (packed >> 44) as u32,
                channels: ((packed >> 41) & 0x7) as u8 + 1,
                bits: ((packed >> 36) & 0x1f) as u8 + 1,
                frames: packed & 0xf_ffff_ffff,
            };
            if info.rate == 0 {
                return Err(fault("it gives a sampling rate of 0"));
            }
            if info.bits < 4 {
                return Err(fault(format!("it has {}-bit samples", info.bits)));
            }
            let mut sum = [0u8; 16];
            sum.copy_from_slice(&block[18..34]);
            found = Some((info, sum));
        } else if kind == 0 {
            return Err(fault("it has more than one stream information block"));
        } else if kind == 127 {
            return Err(fault("it has a metadata block of the forbidden type 127"));
        }
        at += 4 + length;
        if last {
            break;
        }
    }
    let (info, sum) = found.ok_or_else(|| fault("it has no stream information"))?;
    Ok((info, sum, at))
}

/// What a FLAC file's stream information says, without decoding its samples.
pub fn flac_info(bytes: &[u8]) -> Result<FlacInfo, String> {
    stream_info(bytes).map(|(info, _, _)| info)
}

/// A frame's header, as far as decoding needs it (section 9.1).
struct Frame {
    block: usize,
    /// 0 to 7: that many channels less one, coded apart. 8: left and side. 9: side and right.
    /// 10: mid and side.
    channels_code: u8,
}

fn frame_header(bits: &mut Bits<'_>, info: &FlacInfo) -> Result<Frame, String> {
    let start = bits.at / 8;
    let sync = bits.read(15)?;
    if sync != 0b111_1111_1111_1100 {
        return Err(fault(format!(
            "what follows at byte {start} isn't the start of a frame"
        )));
    }
    let _blocking = bits.read(1)?;
    let block_code = bits.read(4)? as u32;
    let rate_code = bits.read(4)? as u32;
    let channels_code = bits.read(4)? as u8;
    let depth_code = bits.read(3)? as u32;
    if bits.read(1)? != 0 {
        return Err(fault("a frame header's reserved bit is set"));
    }
    // The coded number, like UTF-8 but up to seven bytes (9.1.5). Its value isn't needed.
    let first = bits.read(8)? as u8;
    let more = match first.leading_ones() {
        0 => 0,
        1 => {
            return Err(fault(
                "a frame's coded number starts with a continuation byte",
            ));
        }
        n @ 2..=7 => n - 1,
        _ => return Err(fault("a frame's coded number is too long")),
    };
    for _ in 0..more {
        if bits.read(8)? & 0xc0 != 0x80 {
            return Err(fault("a frame's coded number is malformed"));
        }
    }
    let block = match block_code {
        0 => return Err(fault("a frame uses the reserved block size")),
        1 => 192,
        2..=5 => 144usize << block_code,
        6 => bits.read(8)? as usize + 1,
        7 => bits.read(16)? as usize + 1,
        _ => 1usize << block_code,
    };
    let rate = match rate_code {
        0 => info.rate,
        1 => 88_200,
        2 => 176_400,
        3 => 192_000,
        4 => 8_000,
        5 => 16_000,
        6 => 22_050,
        7 => 24_000,
        8 => 32_000,
        9 => 44_100,
        10 => 48_000,
        11 => 96_000,
        12 => bits.read(8)? as u32 * 1000,
        13 => bits.read(16)? as u32,
        14 => bits.read(16)? as u32 * 10,
        _ => return Err(fault("a frame uses the forbidden sampling rate code")),
    };
    let depth = match depth_code {
        0 => u32::from(info.bits),
        1 => 8,
        2 => 12,
        4 => 16,
        5 => 20,
        6 => 24,
        7 => 32,
        _ => return Err(fault("a frame uses the reserved bit depth")),
    };
    let channels = match channels_code {
        0..=7 => channels_code + 1,
        8..=10 => 2,
        _ => return Err(fault("a frame uses a reserved channel layout")),
    };
    let end = bits.at / 8;
    let stated = bits.read(8)? as u8;
    if crc8(&bits.bytes[start..end]) != stated {
        return Err(fault(format!(
            "the frame header at byte {start} fails its check sum: the file is damaged"
        )));
    }
    if rate != info.rate || depth != u32::from(info.bits) || channels != info.channels {
        return Err(fault(
            "its sampling rate, channels or bit depth change part-way, which isn't read",
        ));
    }
    Ok(Frame {
        block,
        channels_code,
    })
}

/// The coded residual of a subframe: `block - order` values (section 9.2.7).
fn residual(
    bits: &mut Bits<'_>,
    block: usize,
    order: usize,
    out: &mut Vec<i64>,
) -> Result<(), String> {
    let width = match bits.read(2)? {
        0 => 4,
        1 => 5,
        _ => return Err(fault("a residual uses a reserved coding method")),
    };
    let partition_order = bits.read(4)? as u32;
    let partitions = 1usize << partition_order;
    let each = block >> partition_order;
    if each << partition_order != block || each < order || (each == order && partitions > 1) {
        return Err(fault("a residual's partitions don't fit its block"));
    }
    let escape = (1u64 << width) - 1;
    for partition in 0..partitions {
        let count = if partition == 0 { each - order } else { each };
        let parameter = bits.read(width)?;
        if parameter == escape {
            // An escaped partition: plain signed numbers of a stated width (9.2.7.1).
            let size = bits.read(5)? as u32;
            for _ in 0..count {
                out.push(bits.signed(size)?);
            }
        } else {
            let low = parameter as u32;
            for _ in 0..count {
                let folded = (bits.unary()? << low) | bits.read(low)?;
                // Zigzag: even is positive, odd is negative (9.2.7.2).
                out.push(if folded & 1 == 0 {
                    (folded >> 1) as i64
                } else {
                    -((folded >> 1) as i64) - 1
                });
            }
        }
    }
    Ok(())
}

/// One subframe: a channel's samples for this block, at `depth` bits (section 9.2).
fn subframe(bits: &mut Bits<'_>, block: usize, depth: u32) -> Result<Vec<i64>, String> {
    if bits.read(1)? != 0 {
        return Err(fault("a subframe doesn't start with a zero bit"));
    }
    let kind = bits.read(6)? as u32;
    let wasted = if bits.read(1)? == 1 {
        bits.unary()? as u32 + 1
    } else {
        0
    };
    if wasted >= depth {
        return Err(fault("a subframe wastes every bit it has"));
    }
    let depth = depth - wasted;
    let mut samples: Vec<i64> = Vec::with_capacity(block);
    match kind {
        // Constant: one sample for the whole block (9.2.3).
        0 => {
            let value = bits.signed(depth)?;
            samples.resize(block, value);
        }
        // Verbatim: every sample as it is (9.2.4).
        1 => {
            for _ in 0..block {
                samples.push(bits.signed(depth)?);
            }
        }
        // A fixed predictor of order 0 to 4 (9.2.5, Table 20).
        8..=12 => {
            let order = (kind - 8) as usize;
            if order > block {
                return Err(fault("a subframe's predictor is longer than its block"));
            }
            for _ in 0..order {
                samples.push(bits.signed(depth)?);
            }
            let mut rest = Vec::with_capacity(block - order);
            residual(bits, block, order, &mut rest)?;
            for value in rest {
                let n = samples.len();
                let past = |back: usize| samples[n - back];
                let predicted = match order {
                    0 => 0,
                    1 => past(1),
                    2 => 2 * past(1) - past(2),
                    3 => 3 * past(1) - 3 * past(2) + past(3),
                    _ => 4 * past(1) - 6 * past(2) + 4 * past(3) - past(4),
                };
                samples.push(predicted + value);
            }
        }
        // A linear predictor of order 1 to 32 (9.2.6).
        32..=63 => {
            let order = (kind - 31) as usize;
            if order > block {
                return Err(fault("a subframe's predictor is longer than its block"));
            }
            for _ in 0..order {
                samples.push(bits.signed(depth)?);
            }
            let precision = bits.read(4)? as u32 + 1;
            if precision == 16 {
                return Err(fault("a subframe uses the forbidden coefficient precision"));
            }
            let shift = bits.signed(5)?;
            if shift < 0 {
                return Err(fault("a subframe's prediction shift is negative"));
            }
            let mut coefficients = Vec::with_capacity(order);
            for _ in 0..order {
                coefficients.push(bits.signed(precision)?);
            }
            let mut rest = Vec::with_capacity(block - order);
            residual(bits, block, order, &mut rest)?;
            for value in rest {
                let n = samples.len();
                // The first coefficient goes with the sample just before, and so on back.
                let sum: i64 = coefficients
                    .iter()
                    .enumerate()
                    .map(|(back, coefficient)| coefficient * samples[n - 1 - back])
                    .sum();
                samples.push((sum >> shift) + value);
            }
        }
        _ => return Err(fault("a subframe is of a reserved type")),
    }
    if wasted > 0 {
        for sample in &mut samples {
            *sample <<= wasted;
        }
    }
    Ok(samples)
}

/// Decodes a FLAC file: its stream information and each channel's samples as whole numbers of
/// the file's bit depth. Errors are in words and start "not a FLAC the engine can read".
pub fn decode(bytes: &[u8]) -> Result<(FlacInfo, Vec<Vec<i32>>), String> {
    let (mut info, sum, start) = stream_info(bytes)?;
    let count = usize::from(info.channels);
    let depth = u32::from(info.bits);
    let mut channels: Vec<Vec<i32>> = vec![Vec::new(); count];
    let mut bits = Bits {
        bytes,
        at: start * 8,
    };
    while bits.at / 8 < bytes.len() {
        let frame_start = bits.at / 8;
        let frame = frame_header(&mut bits, &info)?;
        let mut decoded: Vec<Vec<i64>> = Vec::with_capacity(count);
        for channel in 0..count {
            // A side channel has one bit more (9.2.3).
            let side = matches!((frame.channels_code, channel), (8, 1) | (9, 0) | (10, 1));
            decoded.push(subframe(&mut bits, frame.block, depth + u32::from(side))?);
        }
        // Stereo decorrelation is undone after any wasted bits are restored (4.2, 9.2.2).
        if frame.channels_code >= 8 {
            let (first, second) = decoded.split_at_mut(1);
            for (a, b) in first[0].iter_mut().zip(second[0].iter_mut()) {
                match frame.channels_code {
                    // Left and side: right is left less side.
                    8 => *b = *a - *b,
                    // Side and right: left is side plus right.
                    9 => *a += *b,
                    // Mid and side.
                    _ => {
                        let mid = (*a << 1) | (*b & 1);
                        let side = *b;
                        *a = (mid + side) >> 1;
                        *b = (mid - side) >> 1;
                    }
                }
            }
        }
        // Zero bits to the next byte, then the frame's check sum (9.3).
        let end = bits.byte_at();
        bits.at = end * 8;
        let stated = bits.read(16)? as u16;
        if crc16(&bytes[frame_start..end]) != stated {
            return Err(fault(format!(
                "the frame at byte {frame_start} fails its check sum: the file is damaged"
            )));
        }
        let least = -(1i64 << (depth - 1));
        let most = (1i64 << (depth - 1)) - 1;
        for (channel, samples) in channels.iter_mut().zip(decoded) {
            for sample in samples {
                if sample < least || sample > most {
                    return Err(fault("a decoded sample is outside the file's bit depth"));
                }
                channel.push(sample as i32);
            }
        }
    }
    let frames = channels.first().map_or(0, Vec::len) as u64;
    if info.frames != 0 && info.frames != frames {
        return Err(fault(format!(
            "it says it holds {} samples a channel and {frames} were decoded",
            info.frames
        )));
    }
    info.frames = frames;
    // The file's own MD5 of its samples: interleaved, little-endian, each in whole bytes (8.2
    // and the RFC's Appendix D).
    if sum != [0u8; 16] {
        let width = usize::from(info.bits).div_ceil(8);
        let mut plain = Vec::with_capacity(frames as usize * count * width);
        for n in 0..frames as usize {
            for channel in &channels {
                plain.extend(&channel[n].to_le_bytes()[..width]);
            }
        }
        if md5(&plain) != sum {
            return Err(fault(
                "its samples don't match the MD5 it records for them: the file is damaged, or this reader is wrong",
            ));
        }
    }
    Ok((info, channels))
}

impl Sound {
    /// The sound in a FLAC file, scaled so that the most negative value of its bit depth is -1.
    pub fn from_flac(bytes: &[u8]) -> Result<Sound, String> {
        let (info, channels) = decode(bytes)?;
        let scale = (1u64 << (info.bits - 1)) as f64;
        let channels = channels
            .into_iter()
            .map(|channel| channel.into_iter().map(|s| f64::from(s) / scale).collect())
            .collect();
        Sound::new(info.rate, channels)
    }
}

#[cfg(test)]
mod tests {
    use super::md5;

    fn hex(sum: [u8; 16]) -> String {
        sum.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn md5_matches_known_digests() {
        // The digests the `md5sum` tool gives for these inputs on the dev box (2026-11-11).
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        // Longer than one block, to cross the padding edge.
        let long = [b'a'; 100];
        assert_eq!(hex(md5(&long)), LONG);
    }

    const LONG: &str = "36a92cc94a9e0fa21f625f8bfb007adf";
}
