//! Asset loading's state machine (track G, M16; `DECISIONS.md`, "Track G, M1 UI, M14 save
//! slots, M16 loading ..."), with no I/O of its own, so it runs headless:
//!
//! - **Groups:** named sets of packs the game declares ([`GroupSpec`]) and asks for in order
//!   ([`Loader::request`]); harvest-1621 asks for its title first and the rest in the
//!   background. Packs are fetched one at a time, in the order asked (my choice, so the first
//!   group isn't slowed by the rest).
//! - **Fetching:** [`Loader::poll`] says what to fetch ([`Command`]); the host's fetcher (files
//!   natively, `fetch` on the web) reports back with [`Loader::fetch_progress`],
//!   [`Loader::fetch_done`] and [`Loader::fetch_failed`].
//! - **Failures:** retried with doubling delays ([`RetryPolicy`]); after the last attempt the
//!   group fails, and the player can retry it ([`Loader::retry`]). A pack that isn't one, is cut
//!   short, or has a file that doesn't match its hash counts as a failed download.
//! - **Decoding:** time-sliced on the main thread ([`Loader::decode`]): each call checks files'
//!   hashes, then hands files to the game's [`Decoder`] (into the renderer, preferring
//!   GPU-compressed pages), until the frame's budget is spent, at least one file a call. A file
//!   that won't decode fails its group without retrying (fetching it again won't help).
//! - **Progress:** bytes received against the packs' sizes, then files decoded
//!   ([`Progress`]). Optional groups failing don't block the game ([`Loader::blocking_failure`]).
//! - **Sizes:** a pack's size is given when the game is built, or, when the game is compiled
//!   before its packs are made, learned from the pack's own index (track G, packaging a game
//!   outside the engine, Q6 (a)): from its first bytes ([`Loader::fetch_head`]), or at the latest
//!   when it arrives whole. Until then its bytes count toward nothing.

use crate::pack::{Pack, read_index};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_platform::timing::Clock;
use std::collections::VecDeque;

/// A pack file in a group, and its size in bytes for progress: known when it is built, or 0 to
/// learn it from the pack's index ([`PackSpec::size_from_index`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackSpec {
    pub file: String,
    pub size: u64,
}

impl PackSpec {
    /// A pack whose size the loader learns from its index as its first bytes arrive.
    pub fn size_from_index(file: &str) -> PackSpec {
        PackSpec {
            file: file.to_owned(),
            size: 0,
        }
    }
}

/// A named group of packs. An optional group that fails doesn't block the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSpec {
    pub name: String,
    pub packs: Vec<PackSpec>,
    pub optional: bool,
}

/// How many times a pack is tried, and the delay after the first failure, doubling after each
/// one up to `max_delay_ns`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub first_delay_ns: u64,
    pub max_delay_ns: u64,
}

/// What the host should do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Fetch { file: String },
}

/// Turns a pack's files into loaded assets (textures, fonts, sounds), one file a call.
pub trait Decoder {
    fn decode(&mut self, group: &str, pack: &str, name: &str, bytes: &[u8]) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupState {
    /// No such group.
    Unknown,
    /// Not asked for.
    Idle,
    Loading,
    Ready,
    /// Out of attempts, or a file wouldn't decode: the game shows a Retry button.
    Failed {
        error: String,
    },
}

/// A group's progress: bytes received of its packs' total, and files decoded of those its
/// fetched packs hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
    pub decoded: u64,
    pub to_decode: u64,
}

impl Progress {
    /// From 0 to 1 for a bar: receiving is the first half, decoding the second (my weighting).
    pub fn fraction(&self) -> f64 {
        let part = |done: u64, of: u64| {
            if of == 0 {
                0.0
            } else {
                (done as f64 / of as f64).min(1.0)
            }
        };
        0.5 * part(self.received, self.total) + 0.5 * part(self.decoded, self.to_decode)
    }
}

#[derive(Clone, Debug)]
enum PackState {
    Waiting,
    Fetching {
        received: u64,
    },
    Retrying {
        at_ns: u64,
    },
    /// Fetched: `verified` files checked against their hashes, then `decoded` decoded.
    Decoding {
        pack: Box<Pack>,
        verified: usize,
        decoded: usize,
    },
    Ready {
        pack: Box<Pack>,
    },
    Failed {
        error: String,
    },
}

#[derive(Clone, Debug)]
struct PackData {
    spec: PackSpec,
    state: PackState,
    failures: u32,
    /// The size from the pack's index, for a pack built without one.
    learned: Option<u64>,
}

impl PackData {
    /// Its size for progress, once known.
    fn size(&self) -> Option<u64> {
        match self.spec.size {
            0 => self.learned,
            given => Some(given),
        }
    }
}

#[derive(Clone, Debug)]
struct Group {
    spec: GroupSpec,
    requested: bool,
    packs: Vec<PackData>,
}

pub struct Loader {
    groups: Vec<Group>,
    policy: RetryPolicy,
    /// Groups asked for, in order.
    order: VecDeque<usize>,
}

impl Loader {
    pub fn new(groups: Vec<GroupSpec>, policy: RetryPolicy) -> Loader {
        assert!(policy.attempts >= 1, "a pack is tried at least once");
        let groups = groups
            .into_iter()
            .map(|spec| Group {
                packs: spec
                    .packs
                    .iter()
                    .map(|p| PackData {
                        spec: p.clone(),
                        state: PackState::Waiting,
                        failures: 0,
                        learned: None,
                    })
                    .collect(),
                spec,
                requested: false,
            })
            .collect();
        Loader {
            groups,
            policy,
            order: VecDeque::new(),
        }
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.groups.iter().position(|g| g.spec.name == name)
    }

    /// Asks for a group: it loads after those asked for before it. Asking again, or for a group
    /// that doesn't exist, does nothing.
    pub fn request(&mut self, group: &str) {
        if let Some(i) = self.find(group)
            && !self.groups[i].requested
        {
            self.groups[i].requested = true;
            self.order.push_back(i);
        }
    }

    fn packs_in_order(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.order
            .iter()
            .flat_map(|&g| (0..self.groups[g].packs.len()).map(move |p| (g, p)))
    }

    fn pack_mut(&mut self, file: &str) -> Option<&mut PackData> {
        let order: Vec<(usize, usize)> = self.packs_in_order().collect();
        let (g, p) = order
            .into_iter()
            .find(|&(g, p)| self.groups[g].packs[p].spec.file == file)?;
        Some(&mut self.groups[g].packs[p])
    }

    /// What to fetch now: the next pack waiting (or due for its retry) in the order asked,
    /// while nothing else is being fetched.
    pub fn poll(&mut self, now_ns: u64) -> Vec<Command> {
        let fetching = self
            .groups
            .iter()
            .flat_map(|g| &g.packs)
            .any(|p| matches!(p.state, PackState::Fetching { .. }));
        if fetching {
            return Vec::new();
        }
        let next = self
            .packs_in_order()
            .find(|&(g, p)| match self.groups[g].packs[p].state {
                PackState::Waiting => true,
                PackState::Retrying { at_ns } => at_ns <= now_ns,
                _ => false,
            });
        let Some((g, p)) = next else {
            return Vec::new();
        };
        let pack = &mut self.groups[g].packs[p];
        pack.state = PackState::Fetching { received: 0 };
        vec![Command::Fetch {
            file: pack.spec.file.clone(),
        }]
    }

    /// When a pack waiting to retry is next due, if it is.
    pub fn retry_at(&self, file: &str) -> Option<u64> {
        self.groups
            .iter()
            .flat_map(|g| &g.packs)
            .find(|p| p.spec.file == file)
            .and_then(|p| match p.state {
                PackState::Retrying { at_ns } => Some(at_ns),
                _ => None,
            })
    }

    /// Bytes received so far of a pack being fetched.
    pub fn fetch_progress(&mut self, file: &str, received: u64) {
        if let Some(pack) = self.pack_mut(file)
            && let PackState::Fetching { received: r } = &mut pack.state
        {
            *r = received;
        }
    }

    /// The first bytes of a pack being fetched (all of them so far). Once they hold the pack's
    /// index, a pack built without a size takes its size from it. Returns whether the pack's
    /// size is known, so the fetcher can stop reporting heads. Bytes that aren't a pack teach
    /// nothing; the whole download fails when it arrives.
    pub fn fetch_head(&mut self, file: &str, head: &[u8]) -> bool {
        let Some(pack) = self.pack_mut(file) else {
            return false;
        };
        if pack.size().is_none()
            && matches!(pack.state, PackState::Fetching { .. })
            && let Ok(index) = read_index(head)
        {
            pack.learned = Some(index.total);
        }
        pack.size().is_some()
    }

    /// A pack arrived whole. One that isn't a pack, or is cut short, counts as a failure.
    pub fn fetch_done(&mut self, file: &str, bytes: Vec<u8>, now_ns: u64) {
        match Pack::parse(bytes) {
            Ok(pack) => {
                if let Some(data) = self.pack_mut(file)
                    && matches!(data.state, PackState::Fetching { .. })
                {
                    if data.size().is_none() {
                        data.learned = Some(pack.index().total);
                    }
                    data.state = PackState::Decoding {
                        pack: Box::new(pack),
                        verified: 0,
                        decoded: 0,
                    };
                }
            }
            Err(error) => self.fetch_failed(file, &error.to_string(), now_ns),
        }
    }

    /// A fetch failed: it is tried again after the policy's delay, or, out of attempts, its
    /// group fails.
    pub fn fetch_failed(&mut self, file: &str, error: &str, now_ns: u64) {
        let policy = self.policy;
        let Some(pack) = self.pack_mut(file) else {
            return;
        };
        pack.failures += 1;
        if pack.failures >= policy.attempts {
            pack.state = PackState::Failed {
                error: format!("{file}: {error}"),
            };
        } else {
            let doublings = (pack.failures - 1).min(63);
            let delay = policy
                .first_delay_ns
                .saturating_mul(1u64 << doublings)
                .min(policy.max_delay_ns);
            pack.state = PackState::Retrying {
                at_ns: now_ns.saturating_add(delay),
            };
        }
    }

    /// Tries a failed group's packs again from the first attempt, at once.
    pub fn retry(&mut self, group: &str) {
        let Some(g) = self.find(group) else {
            return;
        };
        for pack in &mut self.groups[g].packs {
            if matches!(
                pack.state,
                PackState::Failed { .. } | PackState::Retrying { .. }
            ) {
                pack.state = PackState::Waiting;
                pack.failures = 0;
            }
        }
    }

    /// Checks and decodes fetched files, groups in the order asked, until `budget_ns` of
    /// `clock` has passed (at least one file a call). Every file of a pack is checked against
    /// its hash before any is decoded, so a damaged download is fetched again before the game
    /// sees part of it. Returns how many files were decoded.
    pub fn decode(
        &mut self,
        clock: &dyn Clock,
        budget_ns: u64,
        decoder: &mut dyn Decoder,
    ) -> usize {
        enum Step {
            Checked,
            Damaged(String),
            Decoded,
            Unusable(String),
            Finished,
            Idle,
        }
        let start = clock.now_ns();
        let mut done = 0;
        let mut worked = false;
        let order: Vec<(usize, usize)> = self.packs_in_order().collect();
        for (g, p) in order {
            loop {
                if worked && clock.now_ns().saturating_sub(start) >= budget_ns {
                    return done;
                }
                let group = self.groups[g].spec.name.clone();
                let data = &mut self.groups[g].packs[p];
                let file = data.spec.file.clone();
                let step = match &mut data.state {
                    PackState::Decoding {
                        pack,
                        verified,
                        decoded,
                    } => {
                        let count = pack.index().entries.len();
                        if *verified < count {
                            match pack.file(*verified) {
                                Ok(_) => {
                                    *verified += 1;
                                    Step::Checked
                                }
                                Err(error) => Step::Damaged(error.to_string()),
                            }
                        } else if *decoded < count {
                            let name = pack.index().entries[*decoded].name.clone();
                            let bytes = pack.file(*decoded).expect("checked above");
                            match decoder.decode(&group, &file, &name, bytes) {
                                Ok(()) => {
                                    *decoded += 1;
                                    if *decoded == count {
                                        Step::Finished
                                    } else {
                                        Step::Decoded
                                    }
                                }
                                Err(error) => Step::Unusable(error),
                            }
                        } else {
                            Step::Finished
                        }
                    }
                    _ => Step::Idle,
                };
                match step {
                    Step::Checked => worked = true,
                    Step::Decoded => {
                        worked = true;
                        done += 1;
                    }
                    Step::Damaged(error) => {
                        worked = true;
                        let now = clock.now_ns();
                        self.groups[g].packs[p].state = PackState::Fetching { received: 0 };
                        self.fetch_failed(&file, &error, now);
                    }
                    Step::Unusable(error) => {
                        worked = true;
                        self.groups[g].packs[p].state = PackState::Failed {
                            error: format!("{file}: {error}"),
                        };
                    }
                    Step::Finished => {
                        let data = &mut self.groups[g].packs[p];
                        if let PackState::Decoding { pack, decoded, .. } =
                            std::mem::replace(&mut data.state, PackState::Waiting)
                        {
                            if decoded > 0 {
                                worked = true;
                                done += 1;
                            }
                            data.state = PackState::Ready { pack };
                        }
                    }
                    Step::Idle => break,
                }
            }
        }
        done
    }

    pub fn state(&self, group: &str) -> GroupState {
        let Some(g) = self.find(group) else {
            return GroupState::Unknown;
        };
        let group = &self.groups[g];
        if !group.requested {
            return GroupState::Idle;
        }
        if let Some(error) = group.packs.iter().find_map(|p| match &p.state {
            PackState::Failed { error } => Some(error.clone()),
            _ => None,
        }) {
            return GroupState::Failed { error };
        }
        if group
            .packs
            .iter()
            .all(|p| matches!(p.state, PackState::Ready { .. }))
        {
            GroupState::Ready
        } else {
            GroupState::Loading
        }
    }

    pub fn progress(&self, group: &str) -> Progress {
        let Some(g) = self.find(group) else {
            return Progress::default();
        };
        let mut progress = Progress::default();
        for pack in &self.groups[g].packs {
            // A pack whose size isn't known yet counts toward nothing.
            let Some(size) = pack.size() else {
                continue;
            };
            progress.total += size;
            match &pack.state {
                PackState::Fetching { received } => progress.received += received,
                PackState::Decoding {
                    pack: p, decoded, ..
                } => {
                    progress.received += size;
                    progress.decoded += *decoded as u64;
                    progress.to_decode += p.index().entries.len() as u64;
                }
                PackState::Ready { pack: p } => {
                    progress.received += size;
                    let n = p.index().entries.len() as u64;
                    progress.decoded += n;
                    progress.to_decode += n;
                }
                _ => {}
            }
        }
        progress
    }

    /// The first group asked for that failed and isn't optional, if one did.
    pub fn blocking_failure(&self) -> Option<String> {
        self.order.iter().find_map(|&g| {
            let group = &self.groups[g];
            let failed = matches!(self.state(&group.spec.name), GroupState::Failed { .. });
            (failed && !group.spec.optional).then(|| group.spec.name.clone())
        })
    }

    /// A decoded pack, for files the game reads later (for example a packed atlas's pages).
    pub fn pack(&self, file: &str) -> Option<&Pack> {
        self.groups
            .iter()
            .flat_map(|g| &g.packs)
            .find(|p| p.spec.file == file)
            .and_then(|p| match &p.state {
                PackState::Ready { pack } | PackState::Decoding { pack, .. } => Some(&**pack),
                _ => None,
            })
    }
}

/// The loader's state for replay goldens: each pack's state, failures and progress, and the
/// order asked. Pack bytes are fingerprinted by their index's total length.
impl StateHash for Loader {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let order: Vec<u32> = self.order.iter().map(|&g| g as u32).collect();
        order.hash_state(hasher);
        for group in &self.groups {
            group.requested.hash_state(hasher);
            for pack in &group.packs {
                pack.failures.hash_state(hasher);
                match &pack.state {
                    PackState::Waiting => 0u8.hash_state(hasher),
                    PackState::Fetching { received } => {
                        1u8.hash_state(hasher);
                        received.hash_state(hasher);
                    }
                    PackState::Retrying { at_ns } => {
                        2u8.hash_state(hasher);
                        at_ns.hash_state(hasher);
                    }
                    PackState::Decoding {
                        pack,
                        verified,
                        decoded,
                    } => {
                        3u8.hash_state(hasher);
                        pack.index().total.hash_state(hasher);
                        (*verified as u64).hash_state(hasher);
                        (*decoded as u64).hash_state(hasher);
                    }
                    PackState::Ready { pack } => {
                        4u8.hash_state(hasher);
                        pack.index().total.hash_state(hasher);
                    }
                    PackState::Failed { error } => {
                        5u8.hash_state(hasher);
                        error.as_bytes().to_vec().hash_state(hasher);
                    }
                }
                // A size learned from the pack's index, written only once there is one, so a
                // load whose sizes were all given hashes as it did before sizes could be learned.
                if let Some(learned) = pack.learned {
                    6u8.hash_state(hasher);
                    learned.hash_state(hasher);
                }
            }
        }
    }
}
