//! The game's side of the command queue: it encodes commands and numbers voices.

use crate::command::{Command, encode};
use crate::config::BusId;
use crate::gain::Gain;
use crate::queue::Producer;
use crate::source::{Source, VoiceId};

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

    /// Plays a source and returns its new voice. The id is valid even if the queue dropped it.
    pub fn play(&mut self, source: Source, bus: BusId, gain: Gain, at: Option<u64>) -> VoiceId {
        let voice = self.next_voice();
        self.send(
            Command::Play {
                voice,
                source,
                bus,
                gain,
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
