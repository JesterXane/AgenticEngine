//! Alarm through a flock or herd (M13-Q10 D): an animal that becomes alarmed gives a call,
//! which is a noise like any other, and animals that see an alarmed one grow alarmed
//! themselves, for a short while after that one became alarmed. Both go through the senses
//! already here, so walls, range and thresholds apply.
//!
//! The visual half follows Rosenthal et al., "Revealing the hidden networks of interaction in
//! mobile animal groups allows prediction of complex behavioral contagion", PNAS 2015,
//! <https://pmc.ncbi.nlm.nih.gov/articles/PMC4403201> (\[P18\] in the design document). In fish
//! schools they found a startle spreads by sight ("fish being unlikely to respond if the
//! initiator is occluded from view, regardless of their proximity"), and that the best
//! predictors of a response were "the logarithm of the metric distance to visible neighbors"
//! and the initiator's rank by "the angular area subtended on the retina". The formula here is
//! a simpler one of our own on the same two quantities, not the paper's fitted model.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

use super::awareness::{Alert, Awareness};
use super::hearing::Noise;
use super::sight::{Eye, SightSettings, Target};

/// An animal kind's alarm settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlarmSettings {
    /// The loudness of the call an animal gives on becoming alarmed. Not above 0 means the
    /// kind is silent.
    pub call_loudness: f64,
    /// The awareness gained per second from the sight of an alarmed animal that fills the
    /// view (an apparent size of 1 or more). 0 turns sight contagion off.
    pub contagion: f64,
    /// For how many steps, from the one it became alarmed on, an animal spreads alarm by
    /// sight ([`AlarmSettings::spreads`]). Past them it stays alarmed but passes nothing on, so
    /// a herd that startled together can settle once the cause is gone (`DECISIONS.md`,
    /// 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos"). 0 never spreads.
    pub spread_steps: u32,
    /// For how many steps, from the step of a group's call, no other member of the group calls
    /// ([`GroupCalls`]; `DECISIONS.md`, 2026-11-13, "Track G, M13's choices revisited in its
    /// demo, and three choices built Nov 12", item 3). 0 still lets a group call only once a
    /// step.
    pub call_gap_steps: u32,
}

impl AlarmSettings {
    /// A tuning default for `spread_steps`: one second at a 60-a-second step.
    pub const DEFAULT_SPREAD_STEPS: u32 = 60;

    /// A tuning default for `call_gap_steps`: three seconds at a 60-a-second step.
    pub const DEFAULT_CALL_GAP_STEPS: u32 = 180;

    /// Whether an animal with this `meter` spreads alarm by sight on `step`: it became alarmed
    /// ([`Awareness::alarmed_since`]) fewer than `spread_steps` steps before. The game shows
    /// this to the others, who [`AlarmSettings::catch`] it.
    pub fn spreads<K: Copy + Ord>(&self, meter: &Awareness<K>, step: u32) -> bool {
        meter
            .alarmed_since()
            .is_some_and(|since| step.saturating_sub(since) < self.spread_steps)
    }

    /// The alarm call, if `source` gives one this step: only on the step its state becomes
    /// alarmed (`before` is what it was at the start of the step, `after` what it is now).
    /// The game sends the noise on its queue, where it is heard on the next step.
    pub fn call<K>(&self, before: Alert, after: Alert, pos: Vec2, source: K) -> Option<Noise<K>> {
        let calls = after == Alert::Alarmed && before != Alert::Alarmed && self.call_loudness > 0.0;
        calls.then_some(Noise {
            pos,
            loudness: self.call_loudness,
            source,
        })
    }

    /// The awareness per second an animal gains from an alarmed animal at `mate`, `size` world
    /// units wide, of which the fraction `visible` shows: `contagion` times its apparent size
    /// (`size / distance`, at most 1) times `visible`. 0 unless the eye sees the place, by the
    /// zones of `sight`; the zones' own rates are for threats and don't scale this.
    pub fn catch(
        &self,
        sight: &SightSettings,
        eye: &Eye,
        mate: Vec2,
        size: f64,
        visible: f64,
    ) -> f64 {
        let target = Target {
            pos: mate,
            movement: 1.0,
            posture: 1.0,
            visible,
        };
        let Some(seen) = sight.see(eye, &target) else {
            return 0.0;
        };
        if size.is_nan() || size <= 0.0 {
            return 0.0;
        }
        let apparent = if seen.distance > 0.0 {
            (size / seen.distance).min(1.0)
        } else {
            1.0
        };
        self.contagion * apparent * visible.min(1.0)
    }
}

/// Alarm calls held to at most one per group within a gap (`DECISIONS.md`, 2026-11-13, "Track
/// G, M13's choices revisited in its demo, and three choices built Nov 12", item 3). `G` names a
/// group: the game decides what one is (a flock or herd it keeps) and passes its key. `K` names
/// the caller, as in [`Noise`].
///
/// During a step each animal whose [`AlarmSettings::call`] gives a call offers it for its group;
/// after every animal has stepped, [`GroupCalls::take`] returns the calls to send, at most one
/// a group, and starts each one's gap. The gaps change only at `take`, and the call kept among a
/// step's offers is the smallest source's, so the order the animals are visited in doesn't
/// change which calls are made.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupCalls<G, K> {
    /// Each group's last call step, sorted by group.
    last: Vec<(G, u32)>,
    /// This step's offers, one a group, sorted by group.
    offers: Vec<(G, Noise<K>)>,
}

impl<G, K> Default for GroupCalls<G, K> {
    fn default() -> Self {
        GroupCalls {
            last: Vec::new(),
            offers: Vec::new(),
        }
    }
}

impl<G: Copy + Ord, K: Copy + Ord> GroupCalls<G, K> {
    /// No group has called.
    pub fn new() -> Self {
        Self::default()
    }

    /// The step of `group`'s last call, if it has called.
    pub fn last_call(&self, group: G) -> Option<u32> {
        self.last
            .binary_search_by(|(g, _)| g.cmp(&group))
            .ok()
            .map(|i| self.last[i].1)
    }

    /// Whether `group` is inside its gap on `step`: it called fewer than `call_gap_steps`
    /// steps before (counting its call's own step). With a gap of 0 it is never quiet.
    pub fn quiet(&self, group: G, step: u32, settings: &AlarmSettings) -> bool {
        self.last_call(group)
            .is_some_and(|last| step.saturating_sub(last) < settings.call_gap_steps)
    }

    /// Offers `call` for `group` on `step`. It is dropped if the group is quiet; otherwise it
    /// is kept if it is the step's first offer for the group or its source is smaller than the
    /// one kept. `settings` are the caller's kind's.
    pub fn offer(&mut self, group: G, call: Noise<K>, step: u32, settings: &AlarmSettings) {
        if self.quiet(group, step, settings) {
            return;
        }
        match self.offers.binary_search_by(|(g, _)| g.cmp(&group)) {
            Ok(i) => {
                if call.source < self.offers[i].1.source {
                    self.offers[i].1 = call;
                }
            }
            Err(i) => self.offers.insert(i, (group, call)),
        }
    }

    /// Ends `step`'s offers: the calls to send, in group order, each starting its group's gap.
    /// The game sends them on its noise queue, where they are heard on the next step.
    pub fn take(&mut self, step: u32) -> Vec<Noise<K>> {
        let offers = core::mem::take(&mut self.offers);
        let mut calls = Vec::with_capacity(offers.len());
        for (group, call) in offers {
            match self.last.binary_search_by(|(g, _)| g.cmp(&group)) {
                Ok(i) => self.last[i].1 = step,
                Err(i) => self.last.insert(i, (group, step)),
            }
            calls.push(call);
        }
        calls
    }
}

impl<G: StateHash, K: StateHash> StateHash for GroupCalls<G, K> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.last.len() as u64).hash_state(hasher);
        for (group, step) in &self.last {
            group.hash_state(hasher);
            step.hash_state(hasher);
        }
        (self.offers.len() as u64).hash_state(hasher);
        for (group, call) in &self.offers {
            group.hash_state(hasher);
            call.hash_state(hasher);
        }
    }
}
