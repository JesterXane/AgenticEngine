//! Sounds by name (track P step 3; `DECISIONS.md`, 2026-11-18, "Track P step 3, names at
//! runtime"). [`NamedSounds`] collects decoded sounds by name, rejecting a duplicate as it is
//! added; `finish` adds each to the graph in sorted name order and gives a [`SoundBank`] that turns a
//! name, or its handle, into the PCM buffer the graph handed back. The graph numbers its own
//! buffers, so the registry here is numbered from 0 and maps to them.

use std::collections::BTreeMap;

use engine_assets::{Handle, Missing, Registry, RegistryBuilder, RegistryError, Sound};

use crate::graph::Graph;
use crate::source::PcmId;

/// Decoded sounds by name, before they go to the graph.
#[derive(Clone, Debug, Default)]
pub struct NamedSounds {
    names: RegistryBuilder<Sound>,
    sounds: BTreeMap<String, (Vec<f32>, bool)>,
}

impl NamedSounds {
    pub fn new() -> NamedSounds {
        NamedSounds::default()
    }

    /// Adds mono `samples` as `name`, from `origin` (its file).
    pub fn add(
        &mut self,
        name: &str,
        origin: &str,
        samples: Vec<f32>,
    ) -> Result<(), RegistryError> {
        self.names.add(name, origin)?;
        self.sounds.insert(name.to_string(), (samples, false));
        Ok(())
    }

    /// Adds stereo `samples` (interleaved left then right) as `name`.
    pub fn add_stereo(
        &mut self,
        name: &str,
        origin: &str,
        samples: Vec<f32>,
    ) -> Result<(), RegistryError> {
        self.names.add(name, origin)?;
        self.sounds.insert(name.to_string(), (samples, true));
        Ok(())
    }

    /// Adds every sound to `graph` in sorted name order (before the graph moves to the audio
    /// thread, as `Graph::add_pcm` asks), and gives the bank.
    pub fn finish(self, graph: &mut Graph) -> SoundBank {
        let registry = self.names.finish();
        let mut sounds = self.sounds;
        let pcm = registry
            .iter()
            .map(|(_, name)| {
                let (samples, stereo) = sounds.remove(name.as_str()).expect("added with its name");
                if stereo {
                    graph.add_pcm_stereo(samples)
                } else {
                    graph.add_pcm(samples)
                }
            })
            .collect();
        SoundBank { registry, pcm }
    }
}

/// Sounds by name, each with its PCM buffer in the graph.
#[derive(Clone, Debug)]
pub struct SoundBank {
    registry: Registry<Sound>,
    pcm: Vec<PcmId>,
}

impl SoundBank {
    /// The buffer of the sound named `name`, or the near names.
    pub fn get(&self, name: &str) -> Result<PcmId, Missing> {
        self.registry.get(name).map(|h| self.pcm(h))
    }

    /// The buffer of `handle`'s sound.
    pub fn pcm(&self, handle: Handle<Sound>) -> PcmId {
        self.pcm[handle.id() as usize]
    }

    pub fn registry(&self) -> &Registry<Sound> {
        &self.registry
    }
}
