//! PCM buffers: the ones added before the graph starts, and the arena that takes PCM while it
//! runs (`DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3C-Q5 (a) and
//! M3C-Q7 (a)).
//!
//! The arena is one block of i16 samples reserved in [`Graph::new`](crate::Graph::new), sized
//! by the game. A load reserves a run of it (`PcmReserve`), fills it in order with chunked
//! writes (`PcmWrite`), and is playable after `PcmReady`; `PcmFree` returns the run. Nothing
//! here allocates after the store is made.
//!
//! The free-space allocator is first-fit over a list of free runs kept sorted by position;
//! a returned run joins the free runs beside it (my design). The list can never hold more
//! than one run more than there are live buffers, so its capacity is fixed too.
//!
//! Samples are converted to f32 as they are read: an i16 divided by 32768.

use crate::command::COMMAND_BYTES;
use crate::source::PcmId;

/// Samples in one payload record of the command queue.
pub(crate) const RECORD_SAMPLES: usize = COMMAND_BYTES / 2;
/// The most samples one `PcmWrite` command carries: 31 payload records, so a command and its
/// samples take at most 32 records of the queue (my detail).
pub const PCM_CHUNK_SAMPLES: usize = 31 * RECORD_SAMPLES;

/// An arena sample as the graph plays it: the i16 over 32768, so [-1, 1).
pub fn sample_from_i16(sample: i16) -> f32 {
    sample as f32 / 32_768.0
}

/// A sample for the arena: times 32768, rounded to nearest (halves away from zero) and
/// clamped to the i16 range, so +1.0 becomes 32767. NaN becomes 0.
pub fn sample_to_i16(sample: f32) -> i16 {
    if sample.is_nan() {
        return 0;
    }
    libm::round(sample as f64 * 32_768.0).clamp(i16::MIN as f64, i16::MAX as f64) as i16
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Reserved, taking writes.
    Loading,
    /// Every sample written and `PcmReady` received: playable.
    Ready,
    /// `PcmFree` received while voices still play it: its run returns when the last ends.
    Freeing,
}

#[derive(Debug)]
enum Slot {
    Empty,
    /// Added before the graph started.
    Owned {
        channels: usize,
        samples: Vec<f32>,
    },
    /// A run of the arena: `len` samples from `start`.
    Arena {
        start: usize,
        len: usize,
        channels: usize,
        written: usize,
        state: State,
        /// Voices playing it.
        users: u32,
    },
}

/// What a reserve came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reserved {
    Done,
    /// A bad id, size or channel count, or an id in use.
    Invalid,
    /// No free run is long enough.
    Refused,
}

/// What a free came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Freed {
    /// The run is back in the free list.
    Done,
    /// Voices still play it: stop them, and the run returns when the last has ended.
    Waiting,
    Invalid,
}

/// Every PCM buffer the graph can play.
pub(crate) struct PcmStore {
    slots: Vec<Slot>,
    arena: Box<[i16]>,
    /// Free runs as (start, length) in samples, sorted by start, no two touching.
    free: Vec<(usize, usize)>,
    /// Arena buffers reserved and not yet returned.
    live: usize,
    most_live: usize,
}

impl PcmStore {
    /// A store with an arena of `arena_samples` samples and `buffers` buffer ids.
    pub(crate) fn new(arena_samples: usize, buffers: usize) -> PcmStore {
        let mut free = Vec::with_capacity(buffers + 1);
        if arena_samples > 0 {
            free.push((0, arena_samples));
        }
        PcmStore {
            slots: (0..buffers).map(|_| Slot::Empty).collect(),
            arena: vec![0i16; arena_samples].into_boxed_slice(),
            free,
            live: 0,
            most_live: buffers,
        }
    }

    /// Adds a buffer of its own (not in the arena) at the lowest unused id. This allocates.
    pub(crate) fn add_owned(&mut self, channels: usize, samples: Vec<f32>) -> PcmId {
        let slot = Slot::Owned { channels, samples };
        match self.slots.iter().position(|s| matches!(s, Slot::Empty)) {
            Some(i) => {
                self.slots[i] = slot;
                PcmId(i as u32)
            }
            None => {
                self.slots.push(slot);
                PcmId(self.slots.len() as u32 - 1)
            }
        }
    }

    /// Reserves a run for `frames` frames of `channels` channels under an unused id.
    pub(crate) fn reserve(&mut self, id: PcmId, frames: u32, channels: u8) -> Reserved {
        let i = id.0 as usize;
        if !matches!(self.slots.get(i), Some(Slot::Empty))
            || frames == 0
            || !(channels == 1 || channels == 2)
        {
            return Reserved::Invalid;
        }
        let Some(len) = (frames as usize).checked_mul(channels as usize) else {
            return Reserved::Refused;
        };
        if self.live >= self.most_live {
            return Reserved::Refused;
        }
        let Some(at) = self.free.iter().position(|&(_, free)| free >= len) else {
            return Reserved::Refused;
        };
        let (start, free) = self.free[at];
        if free == len {
            self.free.remove(at);
        } else {
            self.free[at] = (start + len, free - len);
        }
        self.slots[i] = Slot::Arena {
            start,
            len,
            channels: channels as usize,
            written: 0,
            state: State::Loading,
            users: 0,
        };
        self.live += 1;
        Reserved::Done
    }

    /// The next `count` samples of a loading buffer, which must start at `offset`: writes come
    /// in order, so a ready buffer has no sample that was never written.
    fn next_run(&mut self, id: PcmId, offset: usize, count: usize) -> Option<&mut [i16]> {
        let Some(Slot::Arena {
            start,
            len,
            written,
            state: State::Loading,
            ..
        }) = self.slots.get_mut(id.0 as usize)
        else {
            return None;
        };
        if offset != *written || count > *len - *written {
            return None;
        }
        *written += count;
        let from = *start + offset;
        Some(&mut self.arena[from..from + count])
    }

    /// Writes samples at `offset` (in samples from the buffer's start). False if the buffer
    /// isn't loading, the offset isn't where the last write ended, or they don't fit.
    pub(crate) fn write(&mut self, id: PcmId, offset: usize, samples: &[i16]) -> bool {
        match self.next_run(id, offset, samples.len()) {
            Some(run) => {
                run.copy_from_slice(samples);
                true
            }
            None => false,
        }
    }

    /// As [`PcmStore::write`], from little-endian bytes (a queue record's payload). A trailing
    /// odd byte is ignored.
    pub(crate) fn write_le(&mut self, id: PcmId, offset: usize, bytes: &[u8]) -> bool {
        match self.next_run(id, offset, bytes.len() / 2) {
            Some(run) => {
                for (sample, pair) in run.iter_mut().zip(bytes.as_chunks::<2>().0) {
                    *sample = i16::from_le_bytes(*pair);
                }
                true
            }
            None => false,
        }
    }

    /// Marks a fully written buffer playable. False if it isn't loading or isn't full.
    pub(crate) fn ready(&mut self, id: PcmId) -> bool {
        match self.slots.get_mut(id.0 as usize) {
            Some(Slot::Arena {
                len,
                written,
                state: state @ State::Loading,
                ..
            }) if written == len => {
                *state = State::Ready;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn is_ready(&self, id: PcmId) -> bool {
        matches!(
            self.slots.get(id.0 as usize),
            Some(Slot::Arena {
                state: State::Ready,
                ..
            })
        )
    }

    /// Gives a loading or ready arena buffer up.
    pub(crate) fn free(&mut self, id: PcmId) -> Freed {
        let i = id.0 as usize;
        match self.slots.get_mut(i) {
            Some(Slot::Arena {
                state: state @ (State::Loading | State::Ready),
                users,
                ..
            }) => {
                if *users == 0 {
                    self.give_back(i);
                    Freed::Done
                } else {
                    *state = State::Freeing;
                    Freed::Waiting
                }
            }
            _ => Freed::Invalid,
        }
    }

    /// Returns a slot's run to the free list, joining the free runs on either side.
    fn give_back(&mut self, i: usize) {
        let Slot::Arena { start, len, .. } = self.slots[i] else {
            return;
        };
        self.slots[i] = Slot::Empty;
        self.live -= 1;
        let at = self.free.partition_point(|&(s, _)| s < start);
        let joins_before = at > 0 && self.free[at - 1].0 + self.free[at - 1].1 == start;
        let joins_after = at < self.free.len() && start + len == self.free[at].0;
        match (joins_before, joins_after) {
            (true, true) => {
                self.free[at - 1].1 += len + self.free[at].1;
                self.free.remove(at);
            }
            (true, false) => self.free[at - 1].1 += len,
            (false, true) => self.free[at] = (start, len + self.free[at].1),
            // Within the capacity made in `new`: free runs never outnumber live buffers by
            // more than one.
            (false, false) => self.free.insert(at, (start, len)),
        }
    }

    /// A playable buffer's channel count: one added before the start, or a ready arena buffer.
    pub(crate) fn channels(&self, id: PcmId) -> Option<usize> {
        match self.slots.get(id.0 as usize)? {
            Slot::Owned { channels, .. }
            | Slot::Arena {
                channels,
                state: State::Ready,
                ..
            } => Some(*channels),
            _ => None,
        }
    }

    /// A voice starts playing a buffer: its channel count, or `None` if it isn't playable.
    pub(crate) fn start_voice(&mut self, id: PcmId) -> Option<usize> {
        match self.slots.get_mut(id.0 as usize)? {
            Slot::Owned { channels, .. } => Some(*channels),
            Slot::Arena {
                channels,
                state: State::Ready,
                users,
                ..
            } => {
                *users += 1;
                Some(*channels)
            }
            _ => None,
        }
    }

    /// A voice playing a buffer has ended. The last voice of a buffer being freed returns its
    /// run.
    pub(crate) fn end_voice(&mut self, id: PcmId) {
        let i = id.0 as usize;
        if let Some(Slot::Arena { state, users, .. }) = self.slots.get_mut(i) {
            *users = users.saturating_sub(1);
            if *users == 0 && *state == State::Freeing {
                self.give_back(i);
            }
        }
    }

    /// Samples of the arena not reserved.
    pub(crate) fn arena_free(&self) -> usize {
        self.free.iter().map(|&(_, len)| len).sum()
    }

    /// A buffer's samples, for a voice that started on it.
    pub(crate) fn view(&self, id: u32) -> Option<PcmView<'_>> {
        match self.slots.get(id as usize)? {
            Slot::Empty => None,
            Slot::Owned { channels, samples } => Some(PcmView {
                channels: *channels,
                samples: Samples::F32(samples),
            }),
            Slot::Arena {
                start,
                len,
                channels,
                ..
            } => Some(PcmView {
                channels: *channels,
                samples: Samples::I16(&self.arena[*start..*start + *len]),
            }),
        }
    }
}

enum Samples<'a> {
    F32(&'a [f32]),
    I16(&'a [i16]),
}

/// One buffer: `channels` (1 or 2) interleaved samples per frame.
pub(crate) struct PcmView<'a> {
    channels: usize,
    samples: Samples<'a>,
}

impl PcmView<'_> {
    pub(crate) fn frames(&self) -> usize {
        let samples = match self.samples {
            Samples::F32(s) => s.len(),
            Samples::I16(s) => s.len(),
        };
        samples / self.channels
    }

    /// The sample at an index, or `None` past the end.
    fn sample(&self, index: usize) -> Option<f32> {
        match self.samples {
            Samples::F32(s) => s.get(index).copied(),
            Samples::I16(s) => s.get(index).map(|&v| sample_from_i16(v)),
        }
    }

    /// One channel's sample at a frame. Outside the buffer it is 0, or for a loop the frame
    /// that many round the seam.
    fn at(&self, frame: i64, channel: usize, looped: bool) -> f64 {
        let frames = self.frames() as i64;
        let frame = if looped && frames > 0 {
            frame.rem_euclid(frames)
        } else if frame < 0 || frame >= frames {
            return 0.0;
        } else {
            frame
        };
        self.sample(frame as usize * self.channels + channel)
            .unwrap_or(0.0) as f64
    }

    /// One channel at frame `i` plus `t` in (0, 1]: the Catmull-Rom cubic through the samples
    /// at `i - 1`, `i`, `i + 1` and `i + 2`.
    fn cubic(&self, i: usize, t: f64, channel: usize, looped: bool) -> f32 {
        let i = i as i64;
        let (p0, p1, p2, p3) = (
            self.at(i - 1, channel, looped),
            self.at(i, channel, looped),
            self.at(i + 1, channel, looped),
            self.at(i + 2, channel, looped),
        );
        let a = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3;
        let b = 3.0 * (p1 - p2) + p3 - p0;
        (p1 + 0.5 * t * (p2 - p0 + t * (a + t * b))) as f32
    }

    /// The left and right samples at frame `i` (which must be inside the buffer) plus `t` in
    /// [0, 1): exact on a whole frame, the cubic between. A mono buffer gives its sample twice.
    /// `looped`: the cubic's neighbours past either end are the frames round the seam, not
    /// silence.
    pub(crate) fn frame(&self, i: usize, t: f64, looped: bool) -> [f32; 2] {
        let last = self.channels - 1;
        if t == 0.0 {
            let base = i * self.channels;
            [
                self.sample(base).unwrap_or(0.0),
                self.sample(base + last).unwrap_or(0.0),
            ]
        } else {
            [self.cubic(i, t, 0, looped), self.cubic(i, t, last, looped)]
        }
    }
}
