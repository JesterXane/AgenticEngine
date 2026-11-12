//! The mixer as data the game declares: a bus tree with sends, compressors with a sidechain
//! key, and snapshots (`DECISIONS.md`, 2026-11-09, M3-Q8 (b), M3-Q9 (a), M3-Q10 (a)).
//!
//! [`AudioConfig::layout`] checks a config and works out the process order: every bus after
//! its children, the buses it receives sends from, and the buses that key its compressors.
//! Ties keep declaration order.

use crate::gain::Gain;
use crate::music::{MOST_STEMS, MusicDesc, MusicId};
use crate::patch::{Patch, PatchId};
use std::fmt;

/// A bus, by its index in [`AudioConfig::buses`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BusId(pub u16);

/// A send, by its index among every bus's sends in declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SendId(pub u16);

/// A snapshot, by its index in [`AudioConfig::snapshots`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SnapshotId(pub u16);

/// The whole mixer, as the game declares it. Settings are passed in (`SPEC.md`, principle 3).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioConfig {
    /// The bus tree: exactly one bus has no parent, and it feeds the output.
    pub buses: Vec<BusDesc>,
    pub snapshots: Vec<SnapshotDesc>,
    /// The most voices playing at once (64 by default, M3-Q12 (a)).
    pub voice_cap: u32,
    /// How long every gain change ramps for (5 ms by default, M3-Q11).
    pub ramp_seconds: f32,
    /// The size in bytes of the arena that takes PCM while the graph runs (`crate::pcm`): two
    /// bytes a sample, reserved once when the graph is built. 0 by default, which refuses
    /// every load: the game sizes it (M3C-Q7 (a)).
    pub pcm_arena_bytes: usize,
    /// How many PCM buffer ids there are, counting buffers added before the graph starts
    /// (256 by default, my detail).
    pub pcm_buffers: u32,
    /// The synth patches a `Play` can name (`crate::patch`).
    pub patches: Vec<Patch>,
    /// The music players (`crate::music`).
    pub music: Vec<MusicDesc>,
}

impl AudioConfig {
    pub fn new(buses: Vec<BusDesc>) -> AudioConfig {
        AudioConfig {
            buses,
            snapshots: Vec::new(),
            voice_cap: 64,
            ramp_seconds: 0.005,
            pcm_arena_bytes: 0,
            pcm_buffers: 256,
            patches: Vec::new(),
            music: Vec::new(),
        }
    }

    /// Checks the config and orders its buses.
    pub fn layout(&self) -> Result<Layout, ConfigError> {
        Layout::build(self)
    }
}

/// One bus: a gain, mute, balance, an ordered effect chain and its sends.
#[derive(Clone, Debug, PartialEq)]
pub struct BusDesc {
    pub name: String,
    /// The bus this one mixes into; `None` for the root.
    pub parent: Option<String>,
    pub gain: Gain,
    pub muted: bool,
    /// The stereo balance in [-1 (left), 1 (right)], 0 the centre (`crate::pan`); applied
    /// after the gain and mute.
    pub balance: f32,
    pub effects: Vec<Effect>,
    pub sends: Vec<SendDesc>,
}

impl BusDesc {
    /// The root bus, which feeds the output.
    pub fn root(name: &str) -> BusDesc {
        BusDesc {
            name: name.to_string(),
            parent: None,
            gain: Gain::UNITY,
            muted: false,
            balance: 0.0,
            effects: Vec::new(),
            sends: Vec::new(),
        }
    }

    /// A bus that mixes into `parent`.
    pub fn child(name: &str, parent: &str) -> BusDesc {
        BusDesc {
            parent: Some(parent.to_string()),
            ..BusDesc::root(name)
        }
    }

    pub fn gain(mut self, gain: Gain) -> BusDesc {
        self.gain = gain;
        self
    }

    pub fn muted(mut self) -> BusDesc {
        self.muted = true;
        self
    }

    pub fn balance(mut self, balance: f32) -> BusDesc {
        self.balance = balance;
        self
    }

    /// Adds a compressor at the end of the effect chain.
    pub fn compressor(mut self, compressor: CompressorDesc) -> BusDesc {
        self.effects.push(Effect::Compressor(compressor));
        self
    }

    /// Sends this bus's output, after its gain and mute, to another bus as well.
    pub fn send(mut self, to: &str, gain: Gain) -> BusDesc {
        self.sends.push(SendDesc {
            to: to.to_string(),
            gain,
        });
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SendDesc {
    pub to: String,
    pub gain: Gain,
}

/// An effect in a bus's chain. Part A has the compressor only.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Compressor(CompressorDesc),
}

/// A feed-forward peak compressor with a soft knee (M3-Q9 (a)).
#[derive(Clone, Debug, PartialEq)]
pub struct CompressorDesc {
    pub threshold_db: f32,
    /// Input dB over the threshold per output dB: at least 1, and finite.
    pub ratio: f32,
    /// The knee's whole width in dB, centred on the threshold; 0 is a hard knee.
    pub knee_db: f32,
    /// The time constants of the gain smoothing: in one, it covers 1 - 1/e of a step.
    pub attack_seconds: f32,
    pub release_seconds: f32,
    pub makeup_db: f32,
    /// The bus whose output drives the detector; `None` uses this bus's own input.
    pub key: Option<String>,
}

impl CompressorDesc {
    pub fn new(
        threshold_db: f32,
        ratio: f32,
        knee_db: f32,
        attack_seconds: f32,
        release_seconds: f32,
        makeup_db: f32,
    ) -> CompressorDesc {
        CompressorDesc {
            threshold_db,
            ratio,
            knee_db,
            attack_seconds,
            release_seconds,
            makeup_db,
            key: None,
        }
    }

    /// Keys the detector by another bus's output (a sidechain).
    pub fn keyed_by(mut self, bus: &str) -> CompressorDesc {
        self.key = Some(bus.to_string());
        self
    }
}

/// A named set of values the mixer can move to (M3-Q10 (a)). Values it doesn't name stay
/// where they are.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotDesc {
    pub name: String,
    pub values: Vec<SnapshotValue>,
}

/// One value a snapshot sets. Effects are named by their index in the bus's chain.
#[derive(Clone, Debug, PartialEq)]
pub enum SnapshotValue {
    BusGain {
        bus: String,
        gain: Gain,
    },
    SendGain {
        bus: String,
        to: String,
        gain: Gain,
    },
    Threshold {
        bus: String,
        effect: usize,
        db: f32,
    },
    Ratio {
        bus: String,
        effect: usize,
        ratio: f32,
    },
    Makeup {
        bus: String,
        effect: usize,
        db: f32,
    },
    Balance {
        bus: String,
        balance: f32,
    },
}

impl SnapshotDesc {
    pub fn new(name: &str) -> SnapshotDesc {
        SnapshotDesc {
            name: name.to_string(),
            values: Vec::new(),
        }
    }

    pub fn bus_gain(mut self, bus: &str, gain: Gain) -> SnapshotDesc {
        self.values.push(SnapshotValue::BusGain {
            bus: bus.to_string(),
            gain,
        });
        self
    }

    pub fn send_gain(mut self, bus: &str, to: &str, gain: Gain) -> SnapshotDesc {
        self.values.push(SnapshotValue::SendGain {
            bus: bus.to_string(),
            to: to.to_string(),
            gain,
        });
        self
    }

    pub fn threshold(mut self, bus: &str, effect: usize, db: f32) -> SnapshotDesc {
        self.values.push(SnapshotValue::Threshold {
            bus: bus.to_string(),
            effect,
            db,
        });
        self
    }

    pub fn ratio(mut self, bus: &str, effect: usize, ratio: f32) -> SnapshotDesc {
        self.values.push(SnapshotValue::Ratio {
            bus: bus.to_string(),
            effect,
            ratio,
        });
        self
    }

    pub fn makeup(mut self, bus: &str, effect: usize, db: f32) -> SnapshotDesc {
        self.values.push(SnapshotValue::Makeup {
            bus: bus.to_string(),
            effect,
            db,
        });
        self
    }

    pub fn balance(mut self, bus: &str, balance: f32) -> SnapshotDesc {
        self.values.push(SnapshotValue::Balance {
            bus: bus.to_string(),
            balance,
        });
        self
    }
}

/// Why a config was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    DuplicateBus(String),
    NoRoot,
    /// The first two buses with no parent.
    SeveralRoots(String, String),
    UnknownParent {
        bus: String,
        parent: String,
    },
    UnknownSend {
        bus: String,
        to: String,
    },
    UnknownKey {
        bus: String,
        key: String,
    },
    /// The buses that feed each other, in declaration order. Buses a cycle only feeds (such
    /// as the root below it) are not listed, though they can't be ordered either.
    Cycle(Vec<String>),
    BadValue {
        what: String,
    },
    DuplicateSnapshot(String),
    DuplicatePatch(String),
    DuplicateMusic(String),
    UnknownMusicBus {
        music: String,
        bus: String,
    },
    UnknownSnapshotValue {
        snapshot: String,
        value: String,
    },
    TooMany {
        what: String,
    },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::DuplicateBus(n) => write!(f, "two buses are named {n:?}"),
            ConfigError::NoRoot => write!(f, "no bus is the root (every bus has a parent)"),
            ConfigError::SeveralRoots(a, b) => write!(f, "{a:?} and {b:?} both have no parent"),
            ConfigError::UnknownParent { bus, parent } => {
                write!(f, "bus {bus:?} names an unknown parent {parent:?}")
            }
            ConfigError::UnknownSend { bus, to } => {
                write!(f, "bus {bus:?} sends to an unknown bus {to:?}")
            }
            ConfigError::UnknownKey { bus, key } => {
                write!(f, "bus {bus:?} is keyed by an unknown bus {key:?}")
            }
            ConfigError::Cycle(buses) => write!(f, "these buses feed each other: {buses:?}"),
            ConfigError::BadValue { what } => write!(f, "bad value: {what}"),
            ConfigError::DuplicateSnapshot(n) => write!(f, "two snapshots are named {n:?}"),
            ConfigError::DuplicatePatch(n) => write!(f, "two patches are named {n:?}"),
            ConfigError::DuplicateMusic(n) => write!(f, "two music players are named {n:?}"),
            ConfigError::UnknownMusicBus { music, bus } => {
                write!(
                    f,
                    "music player {music:?} plays into an unknown bus {bus:?}"
                )
            }
            ConfigError::UnknownSnapshotValue { snapshot, value } => {
                write!(f, "snapshot {snapshot:?} sets {value}, which doesn't exist")
            }
            ConfigError::TooMany { what } => write!(f, "too many {what}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// A name that isn't in the layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownName(pub String);

impl fmt::Display for UnknownName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UnknownName {}

/// A compressor's resolved settings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompressorPlan {
    pub threshold_db: f32,
    pub ratio: f32,
    pub knee_db: f32,
    pub attack_seconds: f32,
    pub release_seconds: f32,
    pub makeup_db: f32,
    pub key: Option<BusId>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BusPlan {
    pub parent: Option<BusId>,
    pub gain: f32,
    pub muted: bool,
    pub balance: f32,
    pub compressors: Vec<CompressorPlan>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SendPlan {
    pub from: BusId,
    pub to: BusId,
    pub gain: f32,
}

/// What a snapshot value moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    BusGain(BusId),
    SendGain(SendId),
    Threshold(BusId, u8),
    Ratio(BusId, u8),
    Makeup(BusId, u8),
    Balance(BusId),
}

/// A checked config: names, ids and the process order.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    names: Vec<String>,
    order: Vec<BusId>,
    root: BusId,
    pub(crate) buses: Vec<BusPlan>,
    pub(crate) sends: Vec<SendPlan>,
    snapshot_names: Vec<String>,
    pub(crate) snapshots: Vec<Vec<(Target, f32)>>,
    pub(crate) voice_cap: u32,
    pub(crate) ramp_seconds: f32,
    /// The PCM arena's size in samples.
    pub(crate) pcm_arena_samples: usize,
    pub(crate) pcm_buffers: u32,
    /// The config's patches, checked.
    pub(crate) patches: Vec<Patch>,
    /// The music players, checked, each with its bus.
    pub(crate) music: Vec<(MusicDesc, BusId)>,
}

fn bad(what: String) -> ConfigError {
    ConfigError::BadValue { what }
}

fn check_compressor(bus: &str, c: &CompressorDesc) -> Result<(), ConfigError> {
    let finite = [
        c.threshold_db,
        c.ratio,
        c.knee_db,
        c.attack_seconds,
        c.release_seconds,
        c.makeup_db,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finite {
        return Err(bad(format!("bus {bus:?}: a compressor value isn't finite")));
    }
    if c.ratio < 1.0 {
        return Err(bad(format!("bus {bus:?}: ratio {} is below 1", c.ratio)));
    }
    if c.knee_db < 0.0 {
        return Err(bad(format!("bus {bus:?}: knee {} is negative", c.knee_db)));
    }
    if c.attack_seconds < 0.0 || c.release_seconds < 0.0 {
        return Err(bad(format!("bus {bus:?}: a negative attack or release")));
    }
    Ok(())
}

impl Layout {
    fn build(config: &AudioConfig) -> Result<Layout, ConfigError> {
        if config.voice_cap == 0 {
            return Err(bad("the voice cap is 0".into()));
        }
        if !(config.ramp_seconds.is_finite() && config.ramp_seconds >= 0.0) {
            return Err(bad(format!("ramp time {}", config.ramp_seconds)));
        }
        if config.buses.len() > u16::MAX as usize {
            return Err(ConfigError::TooMany {
                what: "buses".into(),
            });
        }
        let names: Vec<String> = config.buses.iter().map(|b| b.name.clone()).collect();
        for (i, name) in names.iter().enumerate() {
            if names[..i].contains(name) {
                return Err(ConfigError::DuplicateBus(name.clone()));
            }
        }
        let find = |name: &str| {
            names
                .iter()
                .position(|n| n == name)
                .map(|i| BusId(i as u16))
        };
        let mut roots = config.buses.iter().filter(|b| b.parent.is_none());
        let root = match (roots.next(), roots.next()) {
            (None, _) => return Err(ConfigError::NoRoot),
            (Some(a), Some(b)) => {
                return Err(ConfigError::SeveralRoots(a.name.clone(), b.name.clone()));
            }
            (Some(r), None) => find(&r.name).expect("the root is a bus"),
        };

        // Resolve names; edges[a] lists the buses that must run after a.
        let mut buses = Vec::with_capacity(names.len());
        let mut sends = Vec::new();
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); names.len()];
        for (i, desc) in config.buses.iter().enumerate() {
            let parent = match &desc.parent {
                None => None,
                Some(p) => {
                    let id = find(p).ok_or_else(|| ConfigError::UnknownParent {
                        bus: desc.name.clone(),
                        parent: p.clone(),
                    })?;
                    edges[i].push(id.0 as usize);
                    Some(id)
                }
            };
            if !desc.balance.is_finite() {
                return Err(bad(format!(
                    "bus {:?}: balance {}",
                    desc.name, desc.balance
                )));
            }
            if desc.effects.len() > u8::MAX as usize {
                return Err(ConfigError::TooMany {
                    what: format!("effects on bus {:?}", desc.name),
                });
            }
            let mut compressors = Vec::new();
            for effect in &desc.effects {
                let Effect::Compressor(c) = effect;
                check_compressor(&desc.name, c)?;
                let key = match &c.key {
                    None => None,
                    Some(k) => {
                        let id = find(k).ok_or_else(|| ConfigError::UnknownKey {
                            bus: desc.name.clone(),
                            key: k.clone(),
                        })?;
                        edges[id.0 as usize].push(i);
                        Some(id)
                    }
                };
                compressors.push(CompressorPlan {
                    threshold_db: c.threshold_db,
                    ratio: c.ratio,
                    knee_db: c.knee_db,
                    attack_seconds: c.attack_seconds,
                    release_seconds: c.release_seconds,
                    makeup_db: c.makeup_db,
                    key,
                });
            }
            for send in &desc.sends {
                let to = find(&send.to).ok_or_else(|| ConfigError::UnknownSend {
                    bus: desc.name.clone(),
                    to: send.to.clone(),
                })?;
                edges[i].push(to.0 as usize);
                sends.push(SendPlan {
                    from: BusId(i as u16),
                    to,
                    gain: send.gain.as_linear(),
                });
            }
            buses.push(BusPlan {
                parent,
                gain: desc.gain.as_linear(),
                muted: desc.muted,
                balance: desc.balance,
                compressors,
            });
        }
        if sends.len() > u16::MAX as usize {
            return Err(ConfigError::TooMany {
                what: "sends".into(),
            });
        }

        // Kahn's algorithm, always taking the earliest-declared ready bus.
        let mut incoming = vec![0usize; names.len()];
        for targets in &edges {
            for &t in targets {
                incoming[t] += 1;
            }
        }
        let mut done = vec![false; names.len()];
        let mut order = Vec::with_capacity(names.len());
        while let Some(next) = (0..names.len()).find(|&i| !done[i] && incoming[i] == 0) {
            done[next] = true;
            order.push(BusId(next as u16));
            for &t in &edges[next] {
                incoming[t] -= 1;
            }
        }
        if order.len() < names.len() {
            // The buses left over are the cycles and everything they feed. Peel off, again
            // and again, any left-over bus that feeds no other left-over bus: what remains
            // feeds each other.
            let mut on_cycle: Vec<bool> = done.iter().map(|d| !d).collect();
            let mut peeled = true;
            while peeled {
                peeled = false;
                for i in 0..names.len() {
                    if on_cycle[i] && !edges[i].iter().any(|&t| on_cycle[t]) {
                        on_cycle[i] = false;
                        peeled = true;
                    }
                }
            }
            let stuck = (0..names.len())
                .filter(|&i| on_cycle[i])
                .map(|i| names[i].clone())
                .collect();
            return Err(ConfigError::Cycle(stuck));
        }

        let mut layout = Layout {
            names,
            order,
            root,
            buses,
            sends,
            snapshot_names: Vec::new(),
            snapshots: Vec::new(),
            voice_cap: config.voice_cap,
            ramp_seconds: config.ramp_seconds,
            pcm_arena_samples: config.pcm_arena_bytes / 2,
            pcm_buffers: config.pcm_buffers,
            patches: Vec::new(),
            music: Vec::new(),
        };
        if config.patches.len() > u16::MAX as usize {
            return Err(ConfigError::TooMany {
                what: "patches".into(),
            });
        }
        for patch in &config.patches {
            if layout.patches.iter().any(|p| p.name == patch.name) {
                return Err(ConfigError::DuplicatePatch(patch.name.clone()));
            }
            if let Some(fault) = patch.fault() {
                return Err(bad(format!("patch {:?}: {fault}", patch.name)));
            }
            layout.patches.push(patch.clone());
        }
        if config.music.len() > u16::MAX as usize {
            return Err(ConfigError::TooMany {
                what: "music players".into(),
            });
        }
        for music in &config.music {
            if layout.music.iter().any(|(m, _)| m.name == music.name) {
                return Err(ConfigError::DuplicateMusic(music.name.clone()));
            }
            let bus = layout
                .bus(&music.bus)
                .map_err(|_| ConfigError::UnknownMusicBus {
                    music: music.name.clone(),
                    bus: music.bus.clone(),
                })?;
            if music.stems == 0 || music.stems > MOST_STEMS {
                return Err(bad(format!(
                    "music player {:?}: {} stems (1 to {MOST_STEMS})",
                    music.name, music.stems
                )));
            }
            if !(music.ring_seconds.is_finite() && music.ring_seconds > 0.0) {
                return Err(bad(format!(
                    "music player {:?}: a ring of {} s",
                    music.name, music.ring_seconds
                )));
            }
            layout.music.push((music.clone(), bus));
        }
        for snapshot in &config.snapshots {
            if layout.snapshot_names.contains(&snapshot.name) {
                return Err(ConfigError::DuplicateSnapshot(snapshot.name.clone()));
            }
            let values = snapshot
                .values
                .iter()
                .map(|v| layout.resolve(&snapshot.name, v))
                .collect::<Result<Vec<_>, _>>()?;
            layout.snapshot_names.push(snapshot.name.clone());
            layout.snapshots.push(values);
        }
        if layout.snapshots.len() > u16::MAX as usize {
            return Err(ConfigError::TooMany {
                what: "snapshots".into(),
            });
        }
        Ok(layout)
    }

    fn resolve(&self, snapshot: &str, value: &SnapshotValue) -> Result<(Target, f32), ConfigError> {
        let unknown = |value: String| ConfigError::UnknownSnapshotValue {
            snapshot: snapshot.to_string(),
            value,
        };
        let bus = |name: &str| self.bus(name).map_err(|_| unknown(format!("bus {name:?}")));
        let effect = |name: &str, effect: usize| {
            let id = bus(name)?;
            if effect < self.buses[id.0 as usize].compressors.len() {
                Ok((id, effect as u8))
            } else {
                Err(unknown(format!("effect {effect} on bus {name:?}")))
            }
        };
        let finite = |v: f32, what: &str| {
            if v.is_finite() {
                Ok(v)
            } else {
                Err(bad(format!("snapshot {snapshot:?}: {what} {v}")))
            }
        };
        Ok(match value {
            SnapshotValue::BusGain { bus: name, gain } => {
                (Target::BusGain(bus(name)?), gain.as_linear())
            }
            SnapshotValue::SendGain {
                bus: name,
                to,
                gain,
            } => {
                let send = self
                    .send(name, to)
                    .map_err(|_| unknown(format!("the send from {name:?} to {to:?}")))?;
                (Target::SendGain(send), gain.as_linear())
            }
            SnapshotValue::Threshold {
                bus: name,
                effect: e,
                db,
            } => {
                let (id, e) = effect(name, *e)?;
                (Target::Threshold(id, e), finite(*db, "threshold")?)
            }
            SnapshotValue::Ratio {
                bus: name,
                effect: e,
                ratio,
            } => {
                let (id, e) = effect(name, *e)?;
                let ratio = finite(*ratio, "ratio")?;
                if ratio < 1.0 {
                    return Err(bad(format!("snapshot {snapshot:?}: ratio {ratio} below 1")));
                }
                (Target::Ratio(id, e), ratio)
            }
            SnapshotValue::Makeup {
                bus: name,
                effect: e,
                db,
            } => {
                let (id, e) = effect(name, *e)?;
                (Target::Makeup(id, e), finite(*db, "makeup")?)
            }
            SnapshotValue::Balance { bus: name, balance } => {
                (Target::Balance(bus(name)?), finite(*balance, "balance")?)
            }
        })
    }

    pub fn bus(&self, name: &str) -> Result<BusId, UnknownName> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(|i| BusId(i as u16))
            .ok_or_else(|| UnknownName(format!("no bus named {name:?}")))
    }

    /// The send from one bus to another.
    pub fn send(&self, from: &str, to: &str) -> Result<SendId, UnknownName> {
        let missing = || UnknownName(format!("no send from {from:?} to {to:?}"));
        let (from, to) = (
            self.bus(from).map_err(|_| missing())?,
            self.bus(to).map_err(|_| missing())?,
        );
        self.sends
            .iter()
            .position(|s| s.from == from && s.to == to)
            .map(|i| SendId(i as u16))
            .ok_or_else(missing)
    }

    pub fn snapshot(&self, name: &str) -> Result<SnapshotId, UnknownName> {
        self.snapshot_names
            .iter()
            .position(|n| n == name)
            .map(|i| SnapshotId(i as u16))
            .ok_or_else(|| UnknownName(format!("no snapshot named {name:?}")))
    }

    /// A bus's name. Panics on an id from another layout that is out of range.
    pub fn name(&self, bus: BusId) -> &str {
        &self.names[bus.0 as usize]
    }

    pub fn root(&self) -> BusId {
        self.root
    }

    pub fn bus_count(&self) -> usize {
        self.names.len()
    }

    pub fn send_count(&self) -> usize {
        self.sends.len()
    }

    /// A patch by its name.
    pub fn patch(&self, name: &str) -> Result<PatchId, UnknownName> {
        self.patches
            .iter()
            .position(|p| p.name == name)
            .map(|i| PatchId(i as u16))
            .ok_or_else(|| UnknownName(format!("no patch named {name:?}")))
    }

    /// A music player by its name.
    pub fn music(&self, name: &str) -> Result<MusicId, UnknownName> {
        self.music
            .iter()
            .position(|(m, _)| m.name == name)
            .map(|i| MusicId(i as u16))
            .ok_or_else(|| UnknownName(format!("no music player named {name:?}")))
    }

    pub fn music_count(&self) -> usize {
        self.music.len()
    }

    /// A music player's stems. Panics on an id that is out of range.
    pub fn music_stems(&self, music: MusicId) -> u32 {
        self.music[music.0 as usize].0.stems
    }

    /// How many frames a music player's ring holds at a sample rate. Panics on an id that is
    /// out of range.
    pub fn music_ring_frames(&self, music: MusicId, sample_rate: u32) -> u64 {
        self.music[music.0 as usize].0.ring_frames(sample_rate)
    }

    pub fn patch_count(&self) -> usize {
        self.patches.len()
    }

    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }

    /// The order buses are processed in.
    pub fn order(&self) -> &[BusId] {
        &self.order
    }
}
