//! The game's side of the command queue: it encodes commands and numbers voices.

use crate::command::{COMMAND_BYTES, Command, encode};
use crate::config::BusId;
use crate::gain::Gain;
use crate::graph::PENDING_CAPACITY;
use crate::music::MusicId;
use crate::pcm::{PCM_CHUNK_SAMPLES, RECORD_SAMPLES};
use crate::queue::Producer;
use crate::source::{PcmId, Source, VoiceId};

/// Sends commands to a graph on another thread. Nothing here allocates.
pub struct Sender {
    producer: Producer,
    next_voice: u32,
}

impl Sender {
    pub fn new(producer: Producer) -> Sender {
        Sender {
            producer,
            next_voice: 1,
        }
    }

    /// Queues a command, at a sample frame or (`None`) as soon as possible. False if the queue
    /// was full and the command was dropped.
    pub fn send(&mut self, command: Command, at: Option<u64>) -> bool {
        self.producer.push(&encode(&command, at))
    }

    /// Plays a source in the centre and returns its new voice. The id is valid even if the
    /// queue dropped it.
    pub fn play(&mut self, source: Source, bus: BusId, gain: Gain, at: Option<u64>) -> VoiceId {
        self.play_panned(source, bus, gain, 0.0, at)
    }

    /// Plays a source at a pan in [-1 (left), 1 (right)].
    pub fn play_panned(
        &mut self,
        source: Source,
        bus: BusId,
        gain: Gain,
        pan: f32,
        at: Option<u64>,
    ) -> VoiceId {
        let voice = self.next_voice();
        self.send(
            Command::Play {
                voice,
                source,
                bus,
                gain,
                pan,
            },
            at,
        );
        voice
    }

    /// A fresh voice id, counting up from 1 (wrapping past `u32::MAX`).
    pub fn next_voice(&mut self) -> VoiceId {
        let voice = VoiceId(self.next_voice);
        self.next_voice = self.next_voice.wrapping_add(1);
        voice
    }

    /// Commands dropped because the queue was full.
    pub fn dropped(&self) -> u64 {
        self.producer.dropped()
    }
}

/// Loading PCM into the running graph's arena (`crate::pcm`). The graph applies these when it
/// drains them, in the order sent, whatever time other commands carry.
impl Sender {
    /// Reserves arena space for a buffer of `frames` frames of `channels` (1 or 2) channels
    /// under an unused id. False if the queue was full.
    pub fn pcm_reserve(&mut self, buffer: PcmId, frames: u32, channels: u8) -> bool {
        self.send(
            Command::PcmReserve {
                buffer,
                frames,
                channels,
            },
            None,
        )
    }

    /// Queues as many of `samples` as there is room for, to be written at `offset` (in samples
    /// from the buffer's start; interleaved for a stereo buffer), and returns how many it
    /// took. Writes must come in order: call again with the rest, at the next offset, once
    /// the graph has drained the queue. A write that waits is not counted as dropped.
    pub fn pcm_write(&mut self, buffer: PcmId, offset: u32, samples: &[i16]) -> usize {
        self.write_samples(samples, 0, |taken, count| Command::PcmWrite {
            buffer,
            offset: offset.wrapping_add(taken as u32),
            count,
        })
    }

    /// [`Sender::pcm_write`], but leaving [`Sender::command_room`] records of the queue free,
    /// so the commands sent after it in the same frame always fit; what doesn't fit waits for
    /// the next call (what the host's sound loader uses; `DECISIONS.md`, 2026-11-12, "Track G,
    /// choices revisited in the M9, M3 and M13 demos", M3 loader headroom).
    pub fn pcm_write_leaving_room(&mut self, buffer: PcmId, offset: u32, samples: &[i16]) -> usize {
        let keep = self.command_room();
        self.write_samples(samples, keep, |taken, count| Command::PcmWrite {
            buffer,
            offset: offset.wrapping_add(taken as u32),
            count,
        })
    }

    /// Queues as many of `samples` as there is room for, for a music player's ring (frames of
    /// a left and right sample for each stem), and returns how many it took. A write that
    /// waits is not counted as dropped.
    pub fn music_write(&mut self, player: MusicId, samples: &[i16]) -> usize {
        self.write_samples(samples, 0, |_, count| Command::MusicWrite { player, count })
    }

    /// [`Sender::music_write`], but leaving [`Sender::command_room`] records of the queue
    /// free, so the commands sent after it always fit (what a [`MusicFeeder`] uses).
    ///
    /// [`MusicFeeder`]: crate::MusicFeeder
    pub(crate) fn music_write_leaving_room(&mut self, player: MusicId, samples: &[i16]) -> usize {
        let keep = self.command_room();
        self.write_samples(samples, keep, |_, count| Command::MusicWrite {
            player,
            count,
        })
    }

    /// Records of the queue that a [`MusicFeeder`] and [`Sender::pcm_write_leaving_room`] leave
    /// free for commands: as many as the graph can hold waiting ([`PENDING_CAPACITY`], 1024),
    /// since a drain that brings more commands than that drops the rest anyway; or half of a
    /// queue smaller than twice that, so music and loads still move through it. In the host's
    /// queue of 16,384 records that leaves 15,360 for music or a load (`DECISIONS.md`,
    /// 2026-11-12, "Track G, M3's demo: music prefill and rate on filters").
    ///
    /// [`MusicFeeder`]: crate::MusicFeeder
    pub fn command_room(&self) -> usize {
        PENDING_CAPACITY.min(self.producer.capacity() / 2)
    }

    /// Queues samples in chunks, each a command from `header` (given the samples taken so far
    /// and the chunk's count) followed by its records of samples, all or none, leaving `keep`
    /// records of the queue free.
    fn write_samples(
        &mut self,
        samples: &[i16],
        keep: usize,
        header: impl Fn(usize, u16) -> Command,
    ) -> usize {
        let mut taken = 0;
        while taken < samples.len() {
            let room = self.producer.free().saturating_sub(1 + keep) * RECORD_SAMPLES;
            let count = (samples.len() - taken).min(PCM_CHUNK_SAMPLES).min(room);
            if count == 0 {
                break;
            }
            let mut records = [[0u8; COMMAND_BYTES]; 1 + PCM_CHUNK_SAMPLES / RECORD_SAMPLES];
            records[0] = encode(&header(taken, count as u16), None);
            let chunk = &samples[taken..taken + count];
            for (record, part) in records[1..].iter_mut().zip(chunk.chunks(RECORD_SAMPLES)) {
                for (bytes, sample) in record.as_chunks_mut::<2>().0.iter_mut().zip(part) {
                    *bytes = sample.to_le_bytes();
                }
            }
            if !self
                .producer
                .push_all(&records[..1 + count.div_ceil(RECORD_SAMPLES)])
            {
                break;
            }
            taken += count;
        }
        taken
    }

    /// Marks a fully written buffer playable. False if the queue was full.
    pub fn pcm_ready(&mut self, buffer: PcmId) -> bool {
        self.send(Command::PcmReady { buffer }, None)
    }

    /// Gives a buffer's space back. Voices still playing it ramp out first. False if the queue
    /// was full.
    pub fn pcm_free(&mut self, buffer: PcmId) -> bool {
        self.send(Command::PcmFree { buffer }, None)
    }
}
