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
}

impl AlarmSettings {
    /// A tuning default for `spread_steps`: one second at a 60-a-second step.
    pub const DEFAULT_SPREAD_STEPS: u32 = 60;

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
