//! The report back from the audio thread (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts
//! C and E as built, and the shipped format": "the host and the browser's worklet gain a small
//! per-frame report (counters and ended voices)").
//!
//! Commands only go one way, so until now the game could not learn what the graph refused, how
//! full a music ring was, or that a voice had ended. A [`Report`] carries exactly that: the
//! graph's [`Stats`], each music player's frames taken, and the voices that have stopped
//! playing since the last report.
//!
//! The channel is mine: the audio thread calls [`Graph::report`](crate::Graph::report) with a
//! [`ReportWriter`] after it renders, and the game thread calls [`ReportReader::read`] once a
//! frame. Both ends only touch atomics: neither blocks, locks or allocates (the reader fills
//! lists the caller keeps). Counters are plain atomics, read one by one, so a read may see one
//! counter a block newer than another. Ended voices go through a ring of [`ENDED_RING`] ids;
//! when the game isn't reading, the graph keeps up to [`ENDED_STAGED`] more and counts the
//! rest in [`Report::ended_lost`], so a game that sees that number move knows to stop
//! trusting its list of live voices. The same contents travel as bytes for the web worklet
//! ([`Report::write_bytes`], [`Report::read_bytes`]).

use crate::graph::Stats;
use crate::music::MusicId;
use crate::source::VoiceId;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// Ended voices the channel holds between two reads.
pub const ENDED_RING: usize = 1024;
/// Ended voices the graph keeps while the channel is full.
pub const ENDED_STAGED: usize = 256;

const COUNTERS: usize = 6;

fn counters(stats: &Stats) -> [u64; COUNTERS] {
    [
        stats.dropped,
        stats.invalid,
        stats.stolen,
        stats.pcm_refused,
        stats.music_underruns,
        stats.music_dropped,
    ]
}

fn stats(counters: [u64; COUNTERS]) -> Stats {
    let [
        dropped,
        invalid,
        stolen,
        pcm_refused,
        music_underruns,
        music_dropped,
    ] = counters;
    Stats {
        dropped,
        invalid,
        stolen,
        pcm_refused,
        music_underruns,
        music_dropped,
    }
}

/// What the graph tells the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Frames the graph has rendered: where an untimed command would take effect.
    pub frame: u64,
    /// What the graph refused or did on its own, counted since it was built.
    pub stats: Stats,
    /// Each music player's frames taken from its ring since the graph was built
    /// (`crate::music`): what a feeder needs.
    pub music_taken: Vec<u64>,
    /// The voices that stopped playing since the last report, in the order they did: played
    /// out, stopped, stolen, cut for room, their buffer freed, or never started because their
    /// `Play` was refused. Each voice is listed once.
    pub ended: Vec<VoiceId>,
    /// Ended voices that could not be reported because nothing was reading, counted since
    /// the graph was built.
    pub ended_lost: u64,
}

impl Report {
    /// A music player's frames taken; 0 for a player that doesn't exist.
    pub fn taken(&self, player: MusicId) -> u64 {
        self.music_taken
            .get(player.0 as usize)
            .copied()
            .unwrap_or(0)
    }

    /// The bytes [`Report::write_bytes`] needs.
    pub fn byte_len(&self) -> usize {
        8 * (2 + COUNTERS) + 8 + 8 * self.music_taken.len() + 4 * self.ended.len()
    }

    /// Writes the report as little-endian bytes: the frame, the six counters and
    /// `ended_lost` as u64; the number of players and of ended voices as u32; each player's
    /// frames taken as u64; each ended voice as u32. Returns the bytes written, or `None` if
    /// `out` is shorter than [`Report::byte_len`].
    pub fn write_bytes(&self, out: &mut [u8]) -> Option<usize> {
        let len = self.byte_len();
        let out = out.get_mut(..len)?;
        let mut at = 0;
        let mut put = |bytes: &[u8]| {
            out[at..at + bytes.len()].copy_from_slice(bytes);
            at += bytes.len();
        };
        put(&self.frame.to_le_bytes());
        for counter in counters(&self.stats) {
            put(&counter.to_le_bytes());
        }
        put(&self.ended_lost.to_le_bytes());
        put(&(self.music_taken.len() as u32).to_le_bytes());
        put(&(self.ended.len() as u32).to_le_bytes());
        for taken in &self.music_taken {
            put(&taken.to_le_bytes());
        }
        for voice in &self.ended {
            put(&voice.0.to_le_bytes());
        }
        Some(len)
    }

    /// Reads a report from [`Report::write_bytes`]'s bytes into this one, keeping its lists'
    /// memory. False, with the report unchanged, if the bytes are cut short.
    pub fn read_bytes(&mut self, bytes: &[u8]) -> bool {
        let u64_at = |at: usize| {
            bytes
                .get(at..at + 8)
                .map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes")))
        };
        let u32_at = |at: usize| {
            bytes
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")))
        };
        let head = 8 * (2 + COUNTERS);
        let (Some(players), Some(ended)) = (u32_at(head), u32_at(head + 4)) else {
            return false;
        };
        let (players, ended) = (players as usize, ended as usize);
        let lists = head + 8;
        if bytes.len() < lists + 8 * players + 4 * ended {
            return false;
        }
        // Every read below is inside the length just checked.
        let word = |at: usize| u64_at(at).unwrap_or(0);
        self.frame = word(0);
        let mut read = [0u64; COUNTERS];
        for (i, counter) in read.iter_mut().enumerate() {
            *counter = word(8 * (1 + i));
        }
        self.stats = stats(read);
        self.ended_lost = word(8 * (1 + COUNTERS));
        self.music_taken.clear();
        self.music_taken
            .extend((0..players).map(|i| word(lists + 8 * i)));
        let voices = lists + 8 * players;
        self.ended.clear();
        self.ended
            .extend((0..ended).map(|i| VoiceId(u32_at(voices + 4 * i).unwrap_or(0))));
        true
    }
}

struct Shared {
    frame: AtomicU64,
    counters: [AtomicU64; COUNTERS],
    ended_lost: AtomicU64,
    music_taken: Box<[AtomicU64]>,
    /// The ring of ended voices: the writer owns `written`, the reader `read`.
    ended: Box<[AtomicU32]>,
    written: AtomicUsize,
    read: AtomicUsize,
}

/// The audio thread's end of the report channel.
pub struct ReportWriter {
    shared: Arc<Shared>,
}

/// The game thread's end of the report channel.
pub struct ReportReader {
    shared: Arc<Shared>,
}

/// Makes a report channel for a graph with `music_players` music players. The only
/// allocation is here.
pub fn report_channel(music_players: usize) -> (ReportWriter, ReportReader) {
    let shared = Arc::new(Shared {
        frame: AtomicU64::new(0),
        counters: std::array::from_fn(|_| AtomicU64::new(0)),
        ended_lost: AtomicU64::new(0),
        music_taken: (0..music_players).map(|_| AtomicU64::new(0)).collect(),
        ended: (0..ENDED_RING).map(|_| AtomicU32::new(0)).collect(),
        written: AtomicUsize::new(0),
        read: AtomicUsize::new(0),
    });
    (
        ReportWriter {
            shared: shared.clone(),
        },
        ReportReader { shared },
    )
}

impl ReportWriter {
    /// Stores the counters and queues as many of `ended` as the ring has room for. Returns
    /// how many it took, from the front.
    pub(crate) fn write(
        &mut self,
        frame: u64,
        stats: &Stats,
        ended_lost: u64,
        music_taken: impl Iterator<Item = u64>,
        ended: &[VoiceId],
    ) -> usize {
        let shared = &*self.shared;
        shared.frame.store(frame, Ordering::Relaxed);
        for (slot, value) in shared.counters.iter().zip(counters(stats)) {
            slot.store(value, Ordering::Relaxed);
        }
        shared.ended_lost.store(ended_lost, Ordering::Relaxed);
        for (slot, value) in shared.music_taken.iter().zip(music_taken) {
            slot.store(value, Ordering::Relaxed);
        }
        let written = shared.written.load(Ordering::Relaxed);
        let read = shared.read.load(Ordering::Acquire);
        let room = ENDED_RING - written.wrapping_sub(read);
        let taken = ended.len().min(room);
        for (i, voice) in ended[..taken].iter().enumerate() {
            shared.ended[written.wrapping_add(i) % ENDED_RING].store(voice.0, Ordering::Relaxed);
        }
        // The reader sees the new ids only after this store, which follows their writes.
        shared
            .written
            .store(written.wrapping_add(taken), Ordering::Release);
        taken
    }
}

impl ReportReader {
    /// Reads the newest counters and takes every ended voice queued since the last read.
    /// `report`'s lists are cleared and filled again, so a report kept between frames stops
    /// allocating once its lists have grown.
    pub fn read(&mut self, report: &mut Report) {
        let shared = &*self.shared;
        report.frame = shared.frame.load(Ordering::Relaxed);
        let mut read = [0u64; COUNTERS];
        for (value, slot) in read.iter_mut().zip(&shared.counters) {
            *value = slot.load(Ordering::Relaxed);
        }
        report.stats = stats(read);
        report.ended_lost = shared.ended_lost.load(Ordering::Relaxed);
        report.music_taken.clear();
        report
            .music_taken
            .extend(shared.music_taken.iter().map(|t| t.load(Ordering::Relaxed)));
        report.ended.clear();
        let from = shared.read.load(Ordering::Relaxed);
        let to = shared.written.load(Ordering::Acquire);
        let mut at = from;
        while at != to {
            report.ended.push(VoiceId(
                shared.ended[at % ENDED_RING].load(Ordering::Relaxed),
            ));
            at = at.wrapping_add(1);
        }
        shared.read.store(to, Ordering::Release);
    }
}
