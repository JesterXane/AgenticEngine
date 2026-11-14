//! What a mind believes of the others (decided Nov 14, `DECISIONS.md`, "organic events, build
//! 9"): for up to sixteen people, how each was when last seen or heard of.
//!
//! - **A belief** is someone's moods and unmet needs, each remembered to the nearest 255th, and
//!   when the sighting it rests on was.
//! - **First impressions linger.** A belief of someone in sight moves toward what is seen, half
//!   the gap every `linger_half_seconds` of the feelings document. Someone seen for the first
//!   time is believed as seen.
//! - **Apart, a believed mood fades** at the rate the mood itself does, from the last time the
//!   two were in sight of each other. A believed need stays as it was.
//! - **A newer sighting told replaces an older belief,** and keeps the time of the sighting, so
//!   a tale is as stale as what it was told from. Nobody is told how someone in front of them
//!   is.
//! - **Sixteen.** A seventeenth pushes out the belief longest unrefreshed among those not in
//!   sight.
//!
//! A game opts in with a `beliefs` section in its feelings document. Details:
//! `docs/spec/minds.md`.

use engine_core::math::exp;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::signal::Asleep;

use crate::data::{FeelingsSchema, MAX_DRIVES, MAX_MOODS};
use crate::feelings::GameTime;
use crate::gossip::GossipTally;
use crate::known::{EntityNumber, KnownEntities, WorldNumber};
use crate::senses::{Census, Percepts, Shown};

/// How many people a mind holds a belief of.
pub const BELIEFS: usize = 16;

/// A sighting is timed to a sixteenth of a game second, which a `u32` holds for over eight
/// years of them.
const TICKS_A_SECOND: f64 = 16.0;

/// The number no entity has: an empty slot.
const NOBODY: u32 = u32::MAX;

/// The least share of its gap a stored belief of someone in sight is moved by at a time: a
/// twelfth. A mood is stored to a 255th, so moving it by less each look would round away or,
/// worse, round up to a whole step and put the belief right too fast. What is believed between
/// two such moves is worked out exactly from what is seen ([`Beliefs::of_seen`]).
const STEP: f32 = 1.0 / 12.0;

/// How beliefs change with time, from the feelings document: a resource-free copy of what the
/// part needs, so it can say what is believed now on its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeliefRates {
    /// The rate each believed mood fades at while the two are apart: the mood's own.
    pub moods: [f32; MAX_MOODS],
    /// The rate a belief of someone in sight closes on what is seen.
    pub linger: f32,
}

impl BeliefRates {
    /// Nothing fades and nothing is put right: what a belief is read with before a game's
    /// rates are known.
    pub const STILL: BeliefRates = BeliefRates {
        moods: [0.0; MAX_MOODS],
        linger: 0.0,
    };
}

impl Default for BeliefRates {
    /// [`BeliefRates::STILL`].
    fn default() -> Self {
        BeliefRates::STILL
    }
}

/// One belief: who it is of, the sighting it rests on, and how they were then. 24 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Belief {
    who: u32,
    /// When the sighting was, in sixteenths of a game second.
    seen: u32,
    moods: [u8; MAX_MOODS],
    drives: [u8; MAX_DRIVES],
}

const NO_BELIEF: Belief = Belief {
    who: NOBODY,
    seen: 0,
    moods: [0; MAX_MOODS],
    drives: [0; MAX_DRIVES],
};

fn ticks(seconds: f64) -> u32 {
    if seconds.is_nan() {
        return 0;
    }
    (seconds * TICKS_A_SECOND)
        .round()
        .clamp(0.0, f64::from(u32::MAX - 1)) as u32
}

fn seconds(ticks: u32) -> f64 {
    f64::from(ticks) / TICKS_A_SECOND
}

fn stored(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn level(stored: u8) -> f32 {
    f32::from(stored) / 255.0
}

fn stored_all<const N: usize>(levels: &[f32; N]) -> [u8; N] {
    levels.map(stored)
}

impl Belief {
    /// Who it is of.
    pub fn who(&self) -> EntityNumber {
        EntityNumber(self.who)
    }

    /// When the sighting it rests on was, in game seconds.
    pub fn seen(&self) -> f64 {
        seconds(self.seen)
    }

    /// The seconds from the sighting to `now`: none for a clock that reads earlier or isn't a
    /// number.
    fn since(&self, now: f64) -> f64 {
        let since = now - seconds(self.seen);
        if since > 0.0 { since } else { 0.0 }
    }

    /// How they were at the sighting.
    fn then(&self) -> Shown {
        Shown {
            moods: self.moods.map(level),
            drives: self.drives.map(level),
        }
    }

    /// How they are believed to be at `now`, apart since the sighting: each mood faded, each
    /// need as it was.
    fn faded(&self, now: f64, rates: &BeliefRates) -> Shown {
        let since = self.since(now);
        let mut believed = self.then();
        for (mood, rate) in believed.moods.iter_mut().zip(&rates.moods) {
            *mood *= exp(-f64::from(*rate) * since) as f32;
        }
        believed
    }
}

/// What a mind believes of up to sixteen others. A component, 388 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beliefs {
    slots: [Belief; BELIEFS],
    /// Which slots are of someone who was in sight at the last look.
    in_sight: u16,
}

impl Component for Beliefs {}

impl Default for Beliefs {
    /// No beliefs.
    fn default() -> Self {
        Beliefs {
            slots: [NO_BELIEF; BELIEFS],
            in_sight: 0,
        }
    }
}

impl Beliefs {
    /// How many people it holds a belief of.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.who != NOBODY).count()
    }

    /// Whether it holds none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn slot_of(&self, who: EntityNumber) -> Option<usize> {
        // No entity has the number that marks an empty slot.
        (who.0 != NOBODY)
            .then(|| self.slots.iter().position(|slot| slot.who == who.0))
            .flatten()
    }

    fn sees(&self, slot: usize) -> bool {
        self.in_sight & (1 << slot) != 0
    }

    /// How someone in sight, who shows `shown`, is believed to be at game time `now`: the
    /// stored belief, closed on what is seen by `1 - e^(-linger × t)` for the time `t` since
    /// it was stored. For someone who was not in sight at the last look, what [`of`](Self::of)
    /// gives: the look that starts their time in sight has yet to happen. Nothing for someone
    /// it holds no belief of.
    pub fn of_seen(
        &self,
        who: EntityNumber,
        shown: &Shown,
        now: f64,
        rates: &BeliefRates,
    ) -> Option<Shown> {
        let slot = self.slot_of(who)?;
        let belief = &self.slots[slot];
        if !self.sees(slot) {
            return Some(belief.faded(now, rates));
        }
        let share = 1.0 - exp(-f64::from(rates.linger) * belief.since(now)) as f32;
        let mut believed = belief.then();
        for (mood, seen) in believed.moods.iter_mut().zip(&shown.moods) {
            *mood += (seen - *mood) * share;
        }
        for (drive, seen) in believed.drives.iter_mut().zip(&shown.drives) {
            *drive += (seen - *drive) * share;
        }
        Some(believed)
    }

    /// How someone is believed to be at game time `now`, without anything seen of them: as
    /// stored for someone in sight, and with each mood faded since the sighting for someone
    /// who isn't. Nothing for someone it holds no belief of.
    pub fn of(&self, who: EntityNumber, now: f64, rates: &BeliefRates) -> Option<Shown> {
        let slot = self.slot_of(who)?;
        let belief = &self.slots[slot];
        Some(if self.sees(slot) {
            belief.then()
        } else {
            belief.faded(now, rates)
        })
    }

    /// When the sighting a belief rests on was: the last time the two were in sight, or the
    /// sighting of whoever it was heard from.
    pub fn seen(&self, who: EntityNumber) -> Option<f64> {
        self.slot_of(who).map(|slot| self.slots[slot].seen())
    }

    /// The belief of someone, as it is told to another.
    pub fn about(&self, who: EntityNumber) -> Option<Belief> {
        self.slot_of(who).map(|slot| self.slots[slot])
    }

    /// Every belief held, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = Belief> + '_ {
        self.slots.iter().copied().filter(|slot| slot.who != NOBODY)
    }

    /// A slot for someone new: an empty one, or that of the belief longest unrefreshed among
    /// those not marked in `kept`. Nothing if every slot is kept.
    fn room(&self, kept: u16) -> Option<usize> {
        if let Some(empty) = self.slots.iter().position(|slot| slot.who == NOBODY) {
            return Some(empty);
        }
        (0..BELIEFS)
            .filter(|slot| kept & (1 << slot) == 0)
            .min_by_key(|&slot| self.slots[slot].seen)
    }

    /// One look: `sights` is everyone in sight at game time `now`, each with what it shows.
    ///
    /// - Someone it holds no belief of is believed as seen.
    /// - Someone who has just come into sight is believed as they were believed to be, faded
    ///   to now; the look starts their time in sight.
    /// - Someone still in sight: the belief closes on what is seen by `1 - e^(-linger × t)`,
    ///   where `t` is the time since it was stored. It is stored again once that share is a
    ///   twelfth or more, so how often a mind looks changes nothing.
    /// - Someone no longer in sight keeps the belief, which from now fades.
    pub fn see(&mut self, sights: &[(EntityNumber, Shown)], now: f64, rates: &BeliefRates) {
        let at = ticks(now);
        let mut still: u16 = 0;
        for (who, shown) in sights {
            if who.0 == NOBODY {
                continue;
            }
            let truth = Belief {
                who: who.0,
                seen: at,
                moods: stored_all(&shown.moods),
                drives: stored_all(&shown.drives),
            };
            let Some(slot) = self.slot_of(*who) else {
                // A first impression.
                if let Some(slot) = self.room(still | self.in_sight) {
                    self.slots[slot] = truth;
                    still |= 1 << slot;
                }
                continue;
            };
            still |= 1 << slot;
            let held = self.slots[slot];
            if !self.sees(slot) {
                // Come into sight: what was believed, as of now.
                let believed = held.faded(now, rates);
                self.slots[slot] = Belief {
                    moods: stored_all(&believed.moods),
                    seen: at,
                    ..held
                };
                continue;
            }
            // Still in sight: closing on what is seen, a step at a time.
            let share = 1.0 - exp(-f64::from(rates.linger) * held.since(now)) as f32;
            if share < STEP {
                continue;
            }
            let was = held.then();
            let toward = |was: f32, seen: f32| stored(was + (seen - was) * share);
            let mut moved = held;
            for (index, mood) in moved.moods.iter_mut().enumerate() {
                *mood = toward(was.moods[index], shown.moods[index]);
            }
            for (index, drive) in moved.drives.iter_mut().enumerate() {
                *drive = toward(was.drives[index], shown.drives[index]);
            }
            if moved != held {
                moved.seen = at;
                self.slots[slot] = moved;
            } else if held.moods == truth.moods && held.drives == truth.drives {
                // Nothing to put right: the sighting is simply this one.
                self.slots[slot].seen = at;
            }
        }
        // Whoever was in sight and isn't now: the belief rests on this look, and fades from it.
        for slot in 0..BELIEFS {
            if self.sees(slot) && still & (1 << slot) == 0 && self.slots[slot].who != NOBODY {
                self.slots[slot].seen = at;
            }
        }
        self.in_sight = still;
    }

    /// Hears another's belief of someone. It is taken, whole and with the time of its
    /// sighting, if that sighting is newer than the one this mind's belief rests on, or if
    /// this mind has none; not of someone in sight. Returns whether it was taken.
    pub fn hear(&mut self, told: Belief) -> bool {
        if told.who == NOBODY {
            return false;
        }
        match self.slot_of(told.who()) {
            Some(slot) => {
                if self.sees(slot) || told.seen <= self.slots[slot].seen {
                    return false;
                }
                self.slots[slot] = told;
                true
            }
            None => match self.room(self.in_sight) {
                Some(slot) => {
                    self.slots[slot] = told;
                    true
                }
                None => false,
            },
        }
    }
}

/// Has every awake mind that holds beliefs look at those in sight: everyone it perceives that
/// has a number and shows something ([`Beliefs::see`]). It also leaves the rates a belief is
/// read with in the [`Census`], where [`decide`](crate::decisions::decide) finds them.
///
/// A game adds it to a step phase as `believe.in_set(SENSES_SET).after("perceive")`, after
/// `show_minds`. It may be given tick rates: a belief counts time in sight by the clock, not by
/// looks. It needs the [`GameTime`], [`FeelingsSchema`] and [`Census`] resources, and does
/// nothing where the feelings document has no `beliefs` section.
pub fn believe(
    time: Res<GameTime>,
    schema: Res<FeelingsSchema>,
    mut census: ResMut<Census>,
    mut minds: Query<(&Percepts, &mut Beliefs)>,
) {
    let Some(rates) = schema.belief_rates() else {
        census.set_belief_rates(BeliefRates::STILL);
        return;
    };
    census.set_belief_rates(rates);
    let now = time.seconds;
    if now.is_nan() {
        return;
    }
    // What each mind shows, by entity.
    let mut showing: Vec<(Entity, Shown)> = census.showing().to_vec();
    showing.sort_unstable_by_key(|(entity, _)| *entity);
    let mut sights: Vec<(EntityNumber, Shown)> = Vec::new();
    minds.for_each(|(percepts, beliefs)| {
        sights.clear();
        for percept in percepts.iter() {
            let Some(number) = percept.number else {
                continue;
            };
            if let Ok(at) = showing.binary_search_by_key(&percept.entity, |(shower, _)| *shower) {
                sights.push((number, showing[at].1));
            }
        }
        beliefs.see(&sights, now, &rates);
    });
}

/// A mind as beliefs are told: what it believes, what it knows of, and its number. Naming
/// `Asleep` lets a direct lookup reach a sleeping partner.
type Believer<'a> = (
    &'a mut Beliefs,
    Option<&'a KnownEntities>,
    Option<&'a WorldNumber>,
    Has<Asleep>,
);

/// Has the two in each of the step's chats tell each other how others were when last seen or
/// heard of (decided Nov 14, `DECISIONS.md`, "organic events, build 9"). One way, a teller to
/// a hearer, from what each believed before either spoke: every belief the teller holds of
/// someone the hearer knows of, or already holds a belief of, and who isn't the hearer, is
/// heard ([`Beliefs::hear`]), so the newer sighting wins and a tale stays as old as the
/// sighting it came from. Nothing is drawn, and trust plays no part.
///
/// A game adds it to a step phase, in the gossip set, after `socialize` and before
/// `tell_news`, which takes the note of who chatted, and **without tick rates**. It needs the
/// [`GossipTally`] resource. A mind without the [`Beliefs`] part neither tells nor is told. A
/// sleeping partner tells and is told, as in the rest of a chat.
pub fn share_beliefs(tally: Res<GossipTally>, mut minds: Query<Believer<'_>>) {
    for &(starter, partner) in tally.met() {
        let held = |minds: &mut Query<Believer<'_>>, who: Entity| {
            minds.get_mut(who).map(|(beliefs, ..)| beliefs.clone())
        };
        let (Some(started), Some(joined)) = (held(&mut minds, starter), held(&mut minds, partner))
        else {
            continue;
        };
        for (told, hearer) in [(&started, partner), (&joined, starter)] {
            let Some((beliefs, known, number, _)) = minds.get_mut(hearer) else {
                continue;
            };
            let own = number.map(|number| number.0);
            for belief in told.iter() {
                let who = belief.who();
                if Some(who) == own {
                    continue;
                }
                let knows_of =
                    beliefs.about(who).is_some() || known.is_some_and(|known| known.knows(who));
                if knows_of {
                    beliefs.hear(belief);
                }
            }
        }
    }
}
