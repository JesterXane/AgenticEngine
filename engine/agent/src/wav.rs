//! Reading WAV files (track G, M15 wave 2): an audio master's samples, for the level critic.
//!
//! Decided in `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q22: audio
//! recipes with WAV masters. This reads what such masters are: RIFF WAVE files holding plain
//! PCM (8, 16, 24 or 32 bits) or 32- or 64-bit floats, with any number of channels, including
//! the "extensible" form of the format chunk. Compressed formats inside a WAV are refused.
//! Which forms to read is the builder's choice.

/// What a WAV file says of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WavInfo {
    /// Samples a second.
    pub rate: u32,
    pub channels: u16,
    /// Bits in a sample.
    pub bits: u16,
    /// Whether samples are floats; whole numbers otherwise.
    pub float: bool,
    /// How many samples each channel has.
    pub frames: usize,
}

/// Sound as samples: each channel a run of numbers, full scale from -1 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    rate: u32,
    channels: Vec<Vec<f64>>,
}

const UNREADABLE: &str = "not a WAV the engine can read: ";

/// The format chunk and the data chunk of a WAV file.
struct Parts<'a> {
    info: WavInfo,
    data: &'a [u8],
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn parts(bytes: &[u8]) -> Result<Parts<'_>, String> {
    let fault = |what: &str| format!("{UNREADABLE}{what}");
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(fault("it doesn't start as a RIFF WAVE file does"));
    }
    let mut format: Option<(u16, u16, u32, u16, u16)> = None;
    let mut data: Option<&[u8]> = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let length = le32(bytes, at + 4) as usize;
        let start = at + 8;
        let end = start
            .checked_add(length)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| {
                fault(&format!(
                    "the file is cut short: its `{}` chunk says {length} bytes and fewer are there",
                    String::from_utf8_lossy(id)
                ))
            })?;
        let chunk = &bytes[start..end];
        if id == b"fmt " {
            if chunk.len() < 16 {
                return Err(fault("its `fmt ` chunk is too short"));
            }
            let mut tag = le16(chunk, 0);
            // The extensible form keeps the real format at the start of its sub-format.
            if tag == 0xfffe && chunk.len() >= 26 {
                tag = le16(chunk, 24);
            }
            format = Some((
                tag,
                le16(chunk, 2),
                le32(chunk, 4),
                le16(chunk, 12),
                le16(chunk, 14),
            ));
        } else if id == b"data" && data.is_none() {
            data = Some(chunk);
        }
        // Chunks are padded to an even length.
        at = end + (length & 1);
    }
    let (tag, channels, rate, block, bits) =
        format.ok_or_else(|| fault("it has no `fmt ` chunk"))?;
    let data = data.ok_or_else(|| fault("it has no `data` chunk"))?;
    let float = match tag {
        1 => false,
        3 => true,
        other => {
            return Err(fault(&format!(
                "its samples are in format {other}; only plain PCM (1) and floats (3) are read"
            )));
        }
    };
    if channels == 0 {
        return Err(fault("it has no channels"));
    }
    if rate == 0 {
        return Err(fault("it gives a sampling rate of 0"));
    }
    let known = if float {
        matches!(bits, 32 | 64)
    } else {
        matches!(bits, 8 | 16 | 24 | 32)
    };
    if !known {
        return Err(fault(&format!(
            "it has {bits}-bit {} samples, which aren't read",
            if float { "float" } else { "PCM" }
        )));
    }
    let frame = usize::from(channels) * usize::from(bits / 8);
    if usize::from(block) != frame {
        return Err(fault(&format!(
            "its frames are {block} bytes, where {channels} channel(s) of {bits} bits make {frame}"
        )));
    }
    if data.len() % frame != 0 {
        return Err(fault(&format!(
            "its `data` chunk of {} bytes isn't a whole number of frames of {frame}",
            data.len()
        )));
    }
    Ok(Parts {
        info: WavInfo {
            rate,
            channels,
            bits,
            float,
            frames: data.len() / frame,
        },
        data,
    })
}

/// What a WAV file says of itself, without reading its samples. Errors are in words and start
/// "not a WAV the engine can read".
pub fn wav_info(bytes: &[u8]) -> Result<WavInfo, String> {
    parts(bytes).map(|parts| parts.info)
}

impl Sound {
    /// Sound from its channels, which must be of one length, at `rate` samples a second.
    pub fn new(rate: u32, channels: Vec<Vec<f64>>) -> Result<Sound, String> {
        if rate == 0 {
            return Err("a sound needs a sampling rate above 0".into());
        }
        let Some(first) = channels.first() else {
            return Err("a sound needs at least one channel".into());
        };
        if channels.iter().any(|channel| channel.len() != first.len()) {
            return Err("a sound's channels must all be the same length".into());
        }
        Ok(Sound { rate, channels })
    }

    /// The sound in a WAV file. Whole-number samples are scaled so that the most negative
    /// value is -1; floats are kept as they are.
    pub fn from_wav(bytes: &[u8]) -> Result<Sound, String> {
        let Parts { info, data } = parts(bytes)?;
        let width = usize::from(info.bits / 8);
        let count = usize::from(info.channels);
        let mut channels = vec![Vec::with_capacity(info.frames); count];
        for (n, sample) in data.chunks_exact(width).enumerate() {
            let value = match (info.float, info.bits) {
                (true, 32) => f64::from(f32::from_le_bytes([
                    sample[0], sample[1], sample[2], sample[3],
                ])),
                (true, _) => f64::from_le_bytes([
                    sample[0], sample[1], sample[2], sample[3], sample[4], sample[5], sample[6],
                    sample[7],
                ]),
                // 8-bit PCM is unsigned, with silence at 128.
                (false, 8) => (f64::from(sample[0]) - 128.0) / 128.0,
                (false, 16) => f64::from(i16::from_le_bytes([sample[0], sample[1]])) / 32_768.0,
                (false, 24) => {
                    let whole = i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8;
                    f64::from(whole) / 8_388_608.0
                }
                (false, _) => {
                    f64::from(i32::from_le_bytes([
                        sample[0], sample[1], sample[2], sample[3],
                    ])) / 2_147_483_648.0
                }
            };
            channels[n % count].push(value);
        }
        Sound::new(info.rate, channels)
    }

    /// Samples a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The channels, in the file's order.
    pub fn channels(&self) -> &[Vec<f64>] {
        &self.channels
    }

    /// How many samples each channel has.
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    /// How long the sound lasts.
    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.rate)
    }

    /// The sound cut into `columns` equal stretches of time, each as the lowest and the highest
    /// sample any channel has in it: what a picture of the waveform is drawn from. Where there
    /// are more columns than samples, a column takes the sample it falls on. A sound with no
    /// samples gives zeros.
    pub fn peaks(&self, columns: usize) -> Vec<(f64, f64)> {
        let frames = self.frames();
        if frames == 0 {
            return vec![(0.0, 0.0); columns];
        }
        (0..columns)
            .map(|column| {
                let start = column * frames / columns;
                let end = ((column + 1) * frames / columns).clamp(start + 1, frames);
                let mut low = f64::INFINITY;
                let mut high = f64::NEG_INFINITY;
                for channel in &self.channels {
                    for &sample in &channel[start..end] {
                        low = low.min(sample);
                        high = high.max(sample);
                    }
                }
                (low, high)
            })
            .collect()
    }
}
