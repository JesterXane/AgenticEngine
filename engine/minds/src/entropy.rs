//! Entropy: where Living Minds' randomness comes from.
//!
//! Decided Nov 10 (`DECISIONS.md`, "Living Minds joins track G" and "Living Minds entropy, step
//! 2"):
//! - **Passed in:** [`Entropy`] takes its [`EntropySource`] as an argument. Shipped builds pass
//!   [`OsEntropy`]; tests and the harness pass [`FixedEntropy`].
//! - **One key, a stream per NPC:** the world holds one ChaCha20 key. Each NPC has an
//!   [`NpcStream`], its own stream number and its position in that stream, so what one NPC draws
//!   never depends on which NPCs were visited before it.
//! - **Reseeding:** a new key at startup and then every [`EntropySettings::reseed_seconds`] of
//!   game time, counted in steps.
//! - **Timing:** input and frame timing the game notes is mixed into each new key.
//! - **Capture:** with the `capture` feature, the entropy behind every key is recorded and can be
//!   played back. The feature is for developers and is never on in a shipped build.
//!
//! Details: `docs/spec/minds.md`.

use std::fmt;

use engine_core::hash::{hash1, pack, to_unit_f64};
use engine_core::rng::Pcg32;
use engine_core::xxh3::xxh3_64_with_seed;
use engine_ecs::component::Component;
use engine_ecs::schedule::ResMut;
use rand_chacha::ChaCha20Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

/// A ChaCha20 key's length in bytes.
const KEY_BYTES: usize = 32;

/// Where fresh entropy comes from. A game passes one in; the module never picks its own.
pub trait EntropySource: Send + Sync + 'static {
    /// Fills `out` with fresh bytes.
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError>;
}

/// Why entropy couldn't be set up or refreshed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntropyError {
    /// The source gave no bytes. The text says why.
    Source(String),
    /// A setting can't be used. The text names it.
    BadSettings(String),
}

impl fmt::Display for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EntropyError::Source(why) => write!(f, "the entropy source gave no bytes: {why}"),
            EntropyError::BadSettings(why) => write!(f, "bad entropy settings: {why}"),
        }
    }
}

impl std::error::Error for EntropyError {}

/// The operating system's entropy, through `getrandom`; in a browser, the page's crypto API.
/// This is what a shipped build passes, so no run has a seed (the spec's R2).
pub struct OsEntropy;

impl EntropySource for OsEntropy {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        getrandom::fill(out).map_err(|error| EntropyError::Source(error.to_string()))
    }
}

/// A repeatable stream of bytes from a seed, for tests and the headless harness.
pub struct FixedEntropy(Pcg32);

impl FixedEntropy {
    /// The same seed gives the same bytes on every platform.
    pub fn new(seed: u64) -> Self {
        FixedEntropy(Pcg32::new(seed, 0))
    }
}

impl EntropySource for FixedEntropy {
    fn fill(&mut self, out: &mut [u8]) -> Result<(), EntropyError> {
        for chunk in out.chunks_mut(4) {
            let bytes = self.0.next_u32().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

/// How entropy is refreshed. The game passes these in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntropySettings {
    /// Game time between new keys, in seconds. Zero means the startup key is the only one.
    pub reseed_seconds: f64,
    /// The world's steps per second, which turns seconds into steps.
    pub step_hz: u32,
}

impl Default for EntropySettings {
    /// A new key every 60 seconds, at 60 steps a second.
    fn default() -> Self {
        EntropySettings {
            reseed_seconds: 60.0,
            step_hz: 60,
        }
    }
}

impl EntropySettings {
    /// The interval in whole steps, rounded up; zero for "startup only". A value within a
    /// billionth of a whole step counts as that step, as the ECS's `signal_after` has it.
    fn interval_steps(&self) -> Result<u64, EntropyError> {
        if !self.reseed_seconds.is_finite() || self.reseed_seconds < 0.0 {
            return Err(EntropyError::BadSettings(format!(
                "reseed_seconds is {}, and has to be zero or a positive number",
                self.reseed_seconds
            )));
        }
        if self.step_hz == 0 {
            return Err(EntropyError::BadSettings(
                "step_hz is 0, and has to be the world's steps per second".into(),
            ));
        }
        let steps = self.reseed_seconds * f64::from(self.step_hz);
        let nearest = steps.round();
        let whole = if (steps - nearest).abs() < 1e-9 {
            nearest
        } else {
            steps.ceil()
        };
        Ok(whole as u64)
    }
}

/// One NPC's stream: its number, and how far along it the NPC has drawn. 16 bytes.
///
/// A component. Get one from [`Entropy::new_stream`] when the NPC is spawned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NpcStream {
    number: u64,
    position: u64,
}

impl Component for NpcStream {}

impl NpcStream {
    /// The stream's number, which no other stream from the same [`Entropy`] has.
    pub fn number(&self) -> u64 {
        self.number
    }

    /// How many 32-bit words the NPC has drawn from the stream.
    pub fn position(&self) -> u64 {
        self.position
    }
}

/// The entropy behind one key, as the `capture` feature records it.
#[cfg(feature = "capture")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedKey {
    /// The block the source handed out.
    pub block: [u8; KEY_BYTES],
    /// The timing mixed into it, if any had been noted.
    pub timing: Option<u64>,
}

/// A world's entropy: its source, the key in use, and the count of streams handed out.
///
/// A resource. Systems that draw take it as `Res<Entropy>`, so they can run side by side.
pub struct Entropy {
    source: Box<dyn EntropySource>,
    key: [u8; KEY_BYTES],
    interval_steps: u64,
    steps_since: u64,
    timing: Option<u64>,
    next_stream: u64,
    reseeds: u64,
    failed_reseeds: u64,
    #[cfg(feature = "capture")]
    recorded: Vec<CapturedKey>,
    #[cfg(feature = "capture")]
    replay: Option<std::collections::VecDeque<CapturedKey>>,
}

impl Entropy {
    /// Draws the startup key from `source`. An error means the settings are bad or the source
    /// gave nothing, and the game decides what to do without entropy.
    pub fn new(
        source: impl EntropySource,
        settings: EntropySettings,
    ) -> Result<Entropy, EntropyError> {
        let mut entropy = Entropy::without_a_key(Box::new(source), settings)?;
        entropy.key = entropy.next_key()?;
        Ok(entropy)
    }

    fn without_a_key(
        source: Box<dyn EntropySource>,
        settings: EntropySettings,
    ) -> Result<Entropy, EntropyError> {
        Ok(Entropy {
            source,
            key: [0; KEY_BYTES],
            interval_steps: settings.interval_steps()?,
            steps_since: 0,
            timing: None,
            next_stream: 0,
            reseeds: 0,
            failed_reseeds: 0,
            #[cfg(feature = "capture")]
            recorded: Vec::new(),
            #[cfg(feature = "capture")]
            replay: None,
        })
    }

    /// A stream for a newly spawned NPC, with a number no earlier stream has.
    pub fn new_stream(&mut self) -> NpcStream {
        let number = self.next_stream;
        self.next_stream += 1;
        NpcStream {
            number,
            position: 0,
        }
    }

    /// A generator for one NPC, carrying on from where its stream left off. The stream's position
    /// is written back when the generator is dropped.
    pub fn rng<'a>(&self, stream: &'a mut NpcStream) -> NpcRng<'a> {
        let mut rng = ChaCha20Rng::from_seed(self.key);
        rng.set_stream(stream.number);
        rng.set_word_pos(u128::from(stream.position));
        NpcRng { rng, stream }
    }

    /// Notes one input or frame time, in nanoseconds. It changes no draw until the next new key,
    /// which it and every timing before it are mixed into.
    pub fn note_timing(&mut self, nanos: u64) {
        let pool = self.timing.unwrap_or(0);
        self.timing = Some(xxh3_64_with_seed(&nanos.to_le_bytes(), pool));
    }

    /// Counts one world step, and draws a new key when the interval has passed. If the source
    /// fails, the key in use stays, the failure is counted, and the next try is an interval on.
    pub fn step(&mut self) {
        if self.interval_steps == 0 {
            return;
        }
        self.steps_since += 1;
        if self.steps_since >= self.interval_steps {
            self.steps_since = 0;
            // Counted in `failed_reseeds`; the game carries on with the key it has.
            let _ = self.reseed();
        }
    }

    /// Draws a new key now. On an error the key in use stays.
    pub fn reseed(&mut self) -> Result<(), EntropyError> {
        match self.next_key() {
            Ok(key) => {
                self.key = key;
                self.reseeds += 1;
                Ok(())
            }
            Err(error) => {
                self.failed_reseeds += 1;
                Err(error)
            }
        }
    }

    /// New keys drawn since the startup key.
    pub fn reseeds(&self) -> u64 {
        self.reseeds
    }

    /// Reseeds that failed and left the key as it was.
    pub fn failed_reseeds(&self) -> u64 {
        self.failed_reseeds
    }

    /// A block from the source with the timing noted so far mixed in. With no timing noted, the
    /// key is the block as it came.
    fn next_key(&mut self) -> Result<[u8; KEY_BYTES], EntropyError> {
        #[cfg(feature = "capture")]
        if let Some(recording) = &mut self.replay {
            let captured = recording
                .pop_front()
                .ok_or_else(|| EntropyError::Source("the recording has ended".into()))?;
            let key = mix_timing(captured.block, captured.timing);
            self.recorded.push(captured);
            return Ok(key);
        }

        let mut block = [0; KEY_BYTES];
        self.source.fill(&mut block)?;
        #[cfg(feature = "capture")]
        self.recorded.push(CapturedKey {
            block,
            timing: self.timing,
        });
        Ok(mix_timing(block, self.timing))
    }
}

#[cfg(feature = "capture")]
impl Entropy {
    /// The entropy behind every key so far, the startup key first.
    pub fn recording(&self) -> &[CapturedKey] {
        &self.recorded
    }

    /// Plays a recording back: each key comes from the recording, in order, whatever timing is
    /// noted meanwhile. When the recording ends, a reseed fails and the last key stays.
    pub fn replay(
        recording: Vec<CapturedKey>,
        settings: EntropySettings,
    ) -> Result<Entropy, EntropyError> {
        let mut entropy = Entropy::without_a_key(Box::new(Spent), settings)?;
        entropy.replay = Some(recording.into());
        entropy.key = entropy.next_key()?;
        Ok(entropy)
    }
}

/// The source behind a replay, which is never asked: every key comes from the recording.
#[cfg(feature = "capture")]
struct Spent;

#[cfg(feature = "capture")]
impl EntropySource for Spent {
    fn fill(&mut self, _out: &mut [u8]) -> Result<(), EntropyError> {
        Err(EntropyError::Source("a replay has no source".into()))
    }
}

/// XORs four hashes of the timing pool over the block. A XOR with anything independent of the
/// block leaves the block's own entropy whole.
fn mix_timing(mut block: [u8; KEY_BYTES], timing: Option<u64>) -> [u8; KEY_BYTES] {
    if let Some(pool) = timing {
        for (index, chunk) in block.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let word = hash1(index as u64, pool).to_le_bytes();
            for (byte, mixed) in chunk.iter_mut().zip(word) {
                *byte ^= mixed;
            }
        }
    }
    block
}

/// One NPC's generator, from [`Entropy::rng`]. Dropping it writes the stream's new position back.
pub struct NpcRng<'a> {
    rng: ChaCha20Rng,
    stream: &'a mut NpcStream,
}

impl NpcRng<'_> {
    /// The next 32-bit word of the stream.
    pub fn next_u32(&mut self) -> u32 {
        self.rng.next_u32()
    }

    /// Two words as one 64-bit value, the first in the low half.
    pub fn next_u64(&mut self) -> u64 {
        let low = self.next_u32();
        let high = self.next_u32();
        pack(low, high)
    }

    /// A uniform value in `[0, 1)` from one word: its top 24 bits times 2^-24. Exact.
    pub fn unit_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / (1u32 << 24) as f32)
    }

    /// A uniform value in `[0, 1)` from two words: 53 bits times 2^-53. Exact.
    pub fn unit_f64(&mut self) -> f64 {
        to_unit_f64(self.next_u64())
    }

    /// A uniform value in `0..bound`, without modulo bias. `bound` must be at least 1.
    pub fn below(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "below(0) has no value to give");
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let word = self.next_u32();
            if word >= threshold {
                return word % bound;
            }
        }
    }
}

impl Drop for NpcRng<'_> {
    fn drop(&mut self) {
        // The position is 68 bits wide in rand_chacha. A stream would need 2^64 draws to reach
        // the bits this drops.
        self.stream.position = self.rng.get_word_pos() as u64;
    }
}

/// Counts a world step toward the next new key. A game adds it to a step phase, once.
pub fn advance_entropy(mut entropy: ResMut<Entropy>) {
    entropy.step();
}
