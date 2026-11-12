//! Syllables cut from a sung strip on its beat grid, as a cut list over the master (3d step 9;
//! `DECISIONS.md`, 2026-11-12, "3d step 9, making the syllables" and "3d step 9, how cut
//! syllables are stored").
//!
//! A generated strip sings one syllable a beat at a tempo its recipe sets. [`find`] lays that
//! beat grid from the strip's first sound and, in each beat, keeps the voiced part: from its
//! first loud window to its last, at most `longest` long, and dropped if shorter than `shortest`.
//! The cuts are written as a small text file beside the art ([`write`]) and read back at load
//! ([`parse`]); only the master ships, and [`slice`] makes each syllable's samples from it with
//! short fades, so no cut clicks.
//!
//! A cut list:
//!
//! ```text
//! # cuts 1
//! # master masters/voice/sign-voice-1.flac
//! # sha256 2c6b...
//! # rate 48000
//! 0 1200 14400
//! 1 25200 13800
//! ```
//!
//! Lines starting with `#` are comments (the header is informative); every other line is `beat
//! start frames`, in the master's frames.

/// How [`find`] cuts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutSettings {
    /// The strip's tempo, from its recipe.
    pub bpm: f64,
    /// How many beats to cut: the lyrics' syllables.
    pub beats: u32,
    /// What counts as voiced, as a fraction of the strip's peak (0.0316 is 30 dB below it;
    /// a fraction, so this crate needs no maths library).
    pub threshold: f64,
    /// The shortest syllable kept, and the longest cut, in seconds.
    pub shortest: f64,
    pub longest: f64,
}

impl Default for CutSettings {
    /// 120 bpm, 16 beats, voiced within 30 dB of the peak (0.0316), 80 to 300 ms.
    fn default() -> CutSettings {
        CutSettings {
            bpm: 120.0,
            beats: 16,
            threshold: 0.0316,
            shortest: 0.08,
            longest: 0.3,
        }
    }
}

/// One syllable: beat `beat` of the grid, `frames` frames of the master from `start`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub beat: u32,
    pub start: u64,
    pub frames: u64,
}

/// The windows the strip is read in: 5 ms.
const WINDOW_SECONDS: f64 = 0.005;

/// Cuts `mono` (one channel of the strip, at `rate`) on its beat grid (see the module's notes).
/// Empty for a silent strip.
pub fn find(mono: &[f64], rate: u32, settings: &CutSettings) -> Vec<Cut> {
    let peak = mono.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    let tempo_ok = settings.bpm.is_finite() && settings.bpm > 0.0;
    if peak <= 0.0 || !tempo_ok || rate == 0 {
        return Vec::new();
    }
    let threshold = peak * settings.threshold;
    let window = ((WINDOW_SECONDS * rate as f64).round() as usize).max(1);
    // Each window's loudest sample.
    let loud: Vec<bool> = mono
        .chunks(window)
        .map(|w| w.iter().fold(0.0f64, |m, s| m.max(s.abs())) >= threshold)
        .collect();
    let Some(first) = loud.iter().position(|&l| l) else {
        return Vec::new();
    };
    let onset = (first * window) as f64;
    let beat = 60.0 / settings.bpm * rate as f64;
    let longest = (settings.longest * rate as f64).round() as u64;
    let shortest = (settings.shortest * rate as f64).round() as u64;
    let mut cuts = Vec::new();
    for k in 0..settings.beats {
        let from = (onset + k as f64 * beat).round() as usize;
        let to = ((onset + (k + 1) as f64 * beat).round() as usize).min(mono.len());
        if from >= to {
            break;
        }
        // The beat's windows, whole ones only.
        let (w0, w1) = (from.div_ceil(window), to / window);
        let voiced: Vec<usize> = (w0..w1.min(loud.len())).filter(|&w| loud[w]).collect();
        let (Some(&a), Some(&b)) = (voiced.first(), voiced.last()) else {
            continue;
        };
        let start = (a * window) as u64;
        let end = (((b + 1) * window).min(to) as u64).min(start + longest);
        if end - start >= shortest {
            cuts.push(Cut {
                beat: k,
                start,
                frames: end - start,
            });
        }
    }
    cuts
}

/// The cut list's text for the master at `master` (its path in the art folder) with SHA-256
/// `sha256`, at `rate`.
pub fn write(master: &str, sha256: &str, rate: u32, cuts: &[Cut]) -> String {
    let mut out = format!("# cuts 1\n# master {master}\n# sha256 {sha256}\n# rate {rate}\n");
    for c in cuts {
        out.push_str(&format!("{} {} {}\n", c.beat, c.start, c.frames));
    }
    out
}

/// Reads a cut list; the error names the line (from 1).
pub fn parse(text: &str) -> Result<Vec<Cut>, String> {
    let mut cuts = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let bad = || {
            format!(
                "line {}: expected `beat start frames`, found `{line}`",
                n + 1
            )
        };
        let [beat, start, frames] = fields[..] else {
            return Err(bad());
        };
        let cut = Cut {
            beat: beat.parse().map_err(|_| bad())?,
            start: start.parse().map_err(|_| bad())?,
            frames: frames.parse().map_err(|_| bad())?,
        };
        if cut.frames == 0 {
            return Err(bad());
        }
        cuts.push(cut);
    }
    Ok(cuts)
}

/// Each cut's samples from `mono`, with a linear fade in over `fade_in` frames and out over
/// `fade_out` (each at most half the cut). A cut running past the end is shortened; one
/// starting past it is empty.
pub fn slice(mono: &[f64], cuts: &[Cut], fade_in: usize, fade_out: usize) -> Vec<Vec<f32>> {
    cuts.iter()
        .map(|c| {
            let start = (c.start as usize).min(mono.len());
            let end = (c.start.saturating_add(c.frames) as usize).min(mono.len());
            let piece = &mono[start..end];
            let n = piece.len();
            let fin = fade_in.min(n / 2);
            let fout = fade_out.min(n / 2);
            piece
                .iter()
                .enumerate()
                .map(|(i, &s)| {
                    let mut g = 1.0;
                    if i < fin {
                        g = (i + 1) as f64 / (fin + 1) as f64;
                    }
                    if i >= n - fout {
                        g *= (n - i) as f64 / (fout + 1) as f64;
                    }
                    (s * g) as f32
                })
                .collect()
        })
        .collect()
}
