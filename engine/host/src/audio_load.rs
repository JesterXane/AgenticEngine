//! The sound loader: a FLAC or WAV file's bytes into the graph's PCM arena, a slice a frame
//! (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped
//! format": effects ship as their FLAC masters, read by the engine's own reader).
//!
//! It joins three things that each stay ignorant of the others: `engine-audio-decode` reads
//! the file, `engine-audio`'s resampler brings it to the graph's rate, and the `Sender`'s PCM
//! commands carry it to the arena. It lives in the host (my proposal) so that `engine-audio`
//! reads no files and `engine-audio-decode` knows nothing of the graph. It is plain code on
//! the game thread, the same natively and on the web.
//!
//! The game gives it a file's bytes and a buffer id ([`SoundLoader::load`]) and calls
//! [`SoundLoader::pump`] once a frame with a budget. Loads run one at a time, in order:
//!
//! 1. **Read the file.** One call, whole: `engine-audio-decode` reads a file in one go, so
//!    this slice is as long as the file takes and the budget can't shorten it. The call does
//!    nothing else.
//! 2. **Reserve** the buffer's room in the arena, at the length it will have at the graph's
//!    rate.
//! 3. **Convert and send,** at most `budget` frames of the file a call: to f32, through the
//!    resampler (which gives the same samples however the file is cut), to i16, and into the
//!    queue as far as it has room, leaving the queue's last `Sender::command_room()` records
//!    free so the game's commands in the same frame fit (`DECISIONS.md`, 2026-11-12, "Track G,
//!    choices revisited in the M9, M3 and M13 demos"). What the queue can't take waits for the
//!    next call.
//! 4. **Ready.**
//!
//! A file that can't be read, or has no frames or more than two channels, fails before
//! anything is sent. [`LoadDone::Loaded`] means everything was sent: the graph tells of an
//! arena with no room only through the report's counters (`Report::stats.pcm_refused`).

use engine_audio::{PcmId, Resampler, Sender, resampled_frames, sample_to_i16};
use engine_audio_decode::wav::Sound;
use std::collections::VecDeque;

/// The most frames converted in one step inside a call, so the scratch buffers stay small.
const STEP_FRAMES: usize = 4096;

/// How a load ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadDone {
    /// Every sample and the ready command were sent. `frames` is the buffer's length at the
    /// graph's rate.
    Loaded {
        buffer: PcmId,
        frames: u32,
        channels: u8,
    },
    /// The file could not be used; nothing was sent for it.
    Failed { buffer: PcmId, why: String },
}

enum Stage {
    /// The file's bytes, not yet read.
    File(Vec<u8>),
    /// Read; its room is not yet reserved.
    Reserve(Convert),
    Convert(Convert),
}

/// A sound on its way to the arena.
struct Convert {
    sound: Sound,
    channels: usize,
    /// The buffer's length at the graph's rate.
    frames: u32,
    /// `None` once it has been finished (or when the rates are equal and none is needed).
    resampler: Option<Resampler>,
    /// Frames of the sound converted so far.
    at: usize,
    /// Samples converted and not yet taken by the queue.
    pending: Vec<i16>,
    pending_at: usize,
    /// Samples the queue has taken.
    sent: u32,
}

struct Job {
    buffer: PcmId,
    stage: Stage,
}

/// Loads sound files into the PCM arena without stalling a frame.
pub struct SoundLoader {
    rate: u32,
    jobs: VecDeque<Job>,
    scratch: Vec<f32>,
    converted: Vec<f32>,
}

impl SoundLoader {
    /// A loader for a graph at `device_rate` (the rate in `AudioInfo`).
    pub fn new(device_rate: u32) -> SoundLoader {
        SoundLoader {
            rate: device_rate,
            jobs: VecDeque::new(),
            scratch: Vec::new(),
            converted: Vec::new(),
        }
    }

    /// Queues a file for the arena buffer `buffer` (an id no buffer is using). The format is
    /// told from the bytes: a FLAC file starts `fLaC`, anything else is read as a WAV.
    pub fn load(&mut self, buffer: PcmId, bytes: Vec<u8>) {
        self.jobs.push_back(Job {
            buffer,
            stage: Stage::File(bytes),
        });
    }

    /// Loads not yet finished.
    pub fn pending(&self) -> usize {
        self.jobs.len()
    }

    /// Does one frame's share of loading: reads one file, or converts and sends up to
    /// `budget` frames of the files already read. Returns the loads that ended in this call.
    pub fn pump(&mut self, sender: &mut Sender, budget: usize) -> Vec<LoadDone> {
        let mut done = Vec::new();
        let mut left = budget;
        while let Some(job) = self.jobs.front_mut() {
            let buffer = job.buffer;
            match &mut job.stage {
                Stage::File(bytes) => {
                    match read(bytes, self.rate) {
                        Ok(convert) => job.stage = Stage::Reserve(convert),
                        Err(why) => {
                            done.push(LoadDone::Failed { buffer, why });
                            self.jobs.pop_front();
                        }
                    }
                    // Reading a file is a call's whole share.
                    return done;
                }
                Stage::Reserve(convert) => {
                    if !sender.pcm_reserve(buffer, convert.frames, convert.channels as u8) {
                        return done;
                    }
                    let Some(Job {
                        stage: Stage::Reserve(convert),
                        ..
                    }) = self.jobs.pop_front()
                    else {
                        return done;
                    };
                    self.jobs.push_front(Job {
                        buffer,
                        stage: Stage::Convert(convert),
                    });
                }
                Stage::Convert(convert) => {
                    let finished = convert.advance(
                        buffer,
                        sender,
                        &mut left,
                        &mut self.scratch,
                        &mut self.converted,
                    );
                    if !finished {
                        return done;
                    }
                    done.push(LoadDone::Loaded {
                        buffer,
                        frames: convert.frames,
                        channels: convert.channels as u8,
                    });
                    self.jobs.pop_front();
                }
            }
        }
        done
    }
}

/// Reads a file and sets up its conversion to `rate`.
fn read(bytes: &[u8], rate: u32) -> Result<Convert, String> {
    let sound = if bytes.starts_with(b"fLaC") {
        Sound::from_flac(bytes)?
    } else {
        Sound::from_wav(bytes)?
    };
    let channels = sound.channels().len();
    if !(channels == 1 || channels == 2) {
        return Err(format!(
            "the sound has {channels} channels: the arena takes 1 or 2"
        ));
    }
    if sound.frames() == 0 {
        return Err("the sound has no frames".into());
    }
    let frames = resampled_frames(sound.frames() as u64, sound.rate(), rate);
    let Ok(frames) = u32::try_from(frames) else {
        return Err(format!("the sound is too long: {frames} frames"));
    };
    if frames == 0 {
        return Err("the sound has no frames at the output's rate".into());
    }
    let resampler = if sound.rate() == rate {
        None
    } else {
        match Resampler::new(channels, sound.rate(), rate) {
            Some(resampler) => Some(resampler),
            None => {
                return Err(format!(
                    "no conversion from {} Hz to {rate} Hz",
                    sound.rate()
                ));
            }
        }
    };
    Ok(Convert {
        channels,
        frames,
        resampler,
        at: 0,
        pending: Vec::new(),
        pending_at: 0,
        sent: 0,
        sound,
    })
}

impl Convert {
    /// Converts and sends as far as the budget and the queue allow. True once every sample
    /// and the ready command have been sent.
    fn advance(
        &mut self,
        buffer: PcmId,
        sender: &mut Sender,
        left: &mut usize,
        scratch: &mut Vec<f32>,
        converted: &mut Vec<f32>,
    ) -> bool {
        loop {
            // What is converted goes first: the arena takes its samples in order.
            if self.pending_at < self.pending.len() {
                let taken = sender.pcm_write_leaving_room(
                    buffer,
                    self.sent,
                    &self.pending[self.pending_at..],
                );
                self.pending_at += taken;
                self.sent += taken as u32;
                if self.pending_at < self.pending.len() {
                    return false;
                }
            }
            let total = self.sound.frames();
            if self.at >= total && self.resampler.is_none() {
                return sender.pcm_ready(buffer);
            }
            if *left == 0 {
                return false;
            }
            let step = (*left).min(STEP_FRAMES).min(total - self.at);
            *left -= step;
            scratch.clear();
            for frame in self.at..self.at + step {
                for channel in self.sound.channels() {
                    scratch.push(channel[frame] as f32);
                }
            }
            self.at += step;
            converted.clear();
            match &mut self.resampler {
                Some(resampler) => resampler.process(scratch, converted),
                None => converted.extend_from_slice(scratch),
            }
            // After the last frames, the resampler gives up what it was holding back.
            if self.at >= total
                && let Some(resampler) = self.resampler.take()
            {
                resampler.finish(converted);
            }
            self.pending.clear();
            self.pending
                .extend(converted.iter().map(|&s| sample_to_i16(s)));
            self.pending_at = 0;
        }
    }
}
