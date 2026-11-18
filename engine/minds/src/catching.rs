//! Moods catch (decided Nov 14, `DECISIONS.md`, "organic events, build 6"): a mood the feelings
//! document gives a `catches` entry drifts, in each awake mind, toward what those awake in the
//! same region feel.
//!
//! - **Toward the others' average, up or down.** A frightened crowd frightens a newcomer, and
//!   calm company steadies someone frightened.
//! - **Someone liked counts for more:** each other mind counts 1 + the mood's `liking` × this
//!   mind's affection for it.
//! - **At the mood's own speed:** the gap to that average closes by half every `half_seconds`,
//!   faster or slower by the mind's [`Rate::MoodSwing`].
//! - **Sleepers neither catch nor pass a mood on,** and nor does anything without [`Moods`].
//!
//! A game opts in by adding [`catch_moods`] to its schedule and a [`MoodsCaught`] to its world.
//! Where no mood has a `catches` entry the system does nothing at all.

use engine_core::math::exp;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};

use crate::data::{FeelingsSchema, MAX_MOODS};
use crate::feelings::{Drives, GameTime, Moods, SettledAt, settle_to};
use crate::geography::RegionId;
use crate::pace::Pace;
use crate::places::Whereabouts;
use crate::relationships::Relationships;
use crate::senses::Percepts;
use crate::standing::Standing;
use crate::temperament::{self, Rate, Temperament};

/// The game time moods were last caught up to. A resource [`catch_moods`] keeps; a world starts
/// with the default, and the first run only notes the time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoodsCaught {
    at: Option<f64>,
}

/// An awake mind as moods catch. Not naming `Asleep` leaves sleepers out.
type Catcher<'a> = (
    Entity,
    &'a Whereabouts,
    &'a mut Moods,
    // What settling its feelings up to now needs.
    (
        Option<&'a mut SettledAt>,
        Option<&'a Pace>,
        Option<&'a mut Drives>,
    ),
    Option<&'a Relationships>,
    Option<&'a Temperament>,
    // On a map: that it stands somewhere, and whom it perceives; and its sleep (routines build
    // 4).
    (
        Option<&'a Standing>,
        Option<&'a Percepts>,
        Option<&'a crate::sleep::Sleep>,
    ),
);

/// Draws each awake mind's catching moods toward those of the minds awake in its region; on a
/// map, toward those of the awake minds it perceives (decided Nov 15, `DECISIONS.md`, "map
/// builds 3 and 4": moods catch from those a mind can see). A mind on a map that perceives no
/// awake mind catches nothing.
///
/// For each mood with a `catches` entry, a mind's target is the average of the others' levels,
/// each counted 1 + `liking` × the mind's affection for that other. Over `dt` seconds of game
/// time the mind closes `1 - e^(-rate × swing × dt)` of the gap, where `rate` is the mood's and
/// `swing` the mind's [`Rate::MoodSwing`]. Every mind reads the others as they were when the
/// system began, so the order minds are visited in changes nothing.
///
/// A game adds it to a step phase, in the feelings set, after `settle_feelings` and before
/// whatever reads moods, and **without tick rates**: everyone in a place catches together. It
/// needs the [`GameTime`], [`FeelingsSchema`] and [`MoodsCaught`] resources. A mind's feelings
/// are brought up to the present first, so a mood fades before it catches. Time that stands
/// still, runs back or isn't a number catches nothing.
pub fn catch_moods(
    time: Res<GameTime>,
    schema: Res<FeelingsSchema>,
    mut caught: ResMut<MoodsCaught>,
    mut minds: Query<Catcher<'_>>,
) {
    if !schema.moods_catch() {
        return;
    }
    let now = time.seconds;
    if !now.is_finite() {
        return;
    }
    let dt = caught.at.map_or(0.0, |at| now - at);
    caught.at = Some(now);
    if dt <= 0.0 {
        return;
    }
    // Everyone awake, faded up to now: who, where, and what they feel. And each region's sum
    // of every mood, with how many it is the sum of.
    let mut present: Vec<(Entity, RegionId, [f32; MAX_MOODS])> = Vec::new();
    let mut regions: Vec<([f32; MAX_MOODS], u32)> = Vec::new();
    minds.for_each(
        |(entity, whereabouts, moods, (settled, pace, mut drives), _, _, (_, _, sleep))| {
            if let Some(settled) = settled {
                settle_to(
                    now,
                    &schema,
                    pace.copied().unwrap_or_default(),
                    settled,
                    drives.as_deref_mut(),
                    Some(&mut *moods),
                );
            }
            // A sleeper catches nothing and passes nothing on (routines build 4).
            if sleep.is_some_and(crate::sleep::Sleep::asleep) {
                return;
            }
            let region = usize::from(whereabouts.0.0);
            if regions.len() <= region {
                regions.resize(region + 1, ([0.0; MAX_MOODS], 0));
            }
            let (sums, count) = &mut regions[region];
            for (sum, level) in sums.iter_mut().zip(moods.values()) {
                *sum += level;
            }
            *count += 1;
            present.push((entity, whereabouts.0, *moods.values()));
        },
    );
    present.sort_unstable_by_key(|&(entity, _, _)| entity);
    // Each mood's share of the gap closed in this much time, before a mind's own swing.
    let catches: Vec<(usize, f64, f32)> = (0..schema.moods().len().min(MAX_MOODS))
        .map(|mood| (mood, schema.mood_catch(mood)))
        .filter(|(_, catching)| catching.rate_per_second > 0.0)
        .map(|(mood, catching)| (mood, catching.rate_per_second, catching.liking))
        .collect();
    // Those a mind likes who are awake in its region: its affection for each, and their moods.
    let mut liked: Vec<(f32, [f32; MAX_MOODS])> = Vec::new();
    minds.for_each(
        |(
            entity,
            whereabouts,
            moods,
            _,
            relationships,
            temperament,
            (standing, percepts, sleep),
        )| {
            if sleep.is_some_and(crate::sleep::Sleep::asleep) {
                return;
            }
            let swing = f64::from(temperament::of(temperament, Rate::MoodSwing));
            if swing <= 0.0 {
                return;
            }
            // Whom it catches from: on a map, the awake minds it perceives; otherwise everyone
            // awake in its region. As a sum of each mood, how many, and whether one counts.
            let mut seen: Vec<Entity> = Vec::new();
            let (sums, count) = match (standing, percepts) {
                (Some(_), Some(percepts)) => {
                    let mut sums = [0.0; MAX_MOODS];
                    for percept in percepts.iter() {
                        if percept.entity == entity {
                            continue;
                        }
                        if let Ok(found) =
                            present.binary_search_by_key(&percept.entity, |&(who, _, _)| who)
                        {
                            for (sum, level) in sums.iter_mut().zip(present[found].2) {
                                *sum += level;
                            }
                            seen.push(percept.entity);
                        }
                    }
                    // Counted as if the mind were among them, as the region's sum has it.
                    for (sum, level) in sums.iter_mut().zip(moods.values()) {
                        *sum += level;
                    }
                    (sums, seen.len() as u32 + 1)
                }
                (Some(_), None) => return,
                _ => regions[usize::from(whereabouts.0.0)],
            };
            if count < 2 {
                return;
            }
            let on_map = standing.is_some();
            liked.clear();
            if let Some(relationships) = relationships {
                for (other, regard) in relationships.iter() {
                    if other == entity || regard.affection <= 0.0 {
                        continue;
                    }
                    let with_it = |found: usize| {
                        if on_map {
                            seen.contains(&other)
                        } else {
                            present[found].1 == whereabouts.0
                        }
                    };
                    if let Ok(found) = present.binary_search_by_key(&other, |&(who, _, _)| who)
                        && with_it(found)
                    {
                        liked.push((regard.affection, present[found].2));
                    }
                }
            }
            let own = *moods.values();
            for &(mood, rate, liking) in &catches {
                // Everyone else here once, and those liked again by how much.
                let mut levels = sums[mood] - own[mood];
                let mut counted = (count - 1) as f32;
                if liking > 0.0 {
                    for (affection, theirs) in &liked {
                        levels += liking * affection * theirs[mood];
                        counted += liking * affection;
                    }
                }
                let target = levels / counted;
                let share = 1.0 - exp(-rate * swing * dt);
                moods.set(mood, own[mood] + (target - own[mood]) * share as f32);
            }
        },
    );
}

/// The game time crowds last raised moods up to. A resource [`crowd`] keeps; a world starts
/// with the default, and the first run only notes the time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crowding {
    at: Option<f64>,
}

/// A mind as crowds raise its moods: who, what it sees, its moods, and what its feelings are
/// settled with.
type Crowded<'a> = (
    Entity,
    Option<&'a Percepts>,
    &'a mut Moods,
    Option<&'a mut SettledAt>,
    Option<&'a Pace>,
    Option<&'a mut Drives>,
);

/// Raises the moods a crowd raises (the walkable village, map build 8; decided Nov 16, "Five or
/// more"): while a mind sees at least a mood's `from` others, minds or the player and not things,
/// the mood rises by its `per_second` times (how many − `from` + 1) for each second since the
/// last run. A mind's feelings are brought up to the present first, so it fades before it
/// rises. It needs the [`GameTime`], [`FeelingsSchema`] and [`Crowding`] resources; time that
/// stands still, runs back or isn't a number raises nothing.
pub fn crowd(
    time: Res<GameTime>,
    schema: Res<FeelingsSchema>,
    mut crowding: ResMut<Crowding>,
    mut minds: Query<Crowded<'_>>,
) {
    let now = time.seconds;
    if !now.is_finite() {
        return;
    }
    let dt = crowding.at.map_or(0.0, |at| now - at);
    crowding.at = Some(now);
    if dt <= 0.0 || !schema.moods_crowd() {
        return;
    }
    // Everyone with moods is someone to be crowded by.
    let mut people: Vec<Entity> = Vec::new();
    minds.for_each(|(entity, ..)| people.push(entity));
    people.sort_unstable();
    minds.for_each(|(_, percepts, moods, mut settled, pace, mut drives)| {
        let Some(percepts) = percepts else {
            return;
        };
        let others = percepts
            .iter()
            .filter(|seen| seen.player || people.binary_search(&seen.entity).is_ok())
            .count() as u32;
        let mut settled_now = false;
        for mood in 0..schema.moods().len() {
            let Some(crowded) = schema.mood_crowd(mood) else {
                continue;
            };
            if others < crowded.from {
                continue;
            }
            if !settled_now {
                if let Some(settled) = settled.as_deref_mut() {
                    settle_to(
                        now,
                        &schema,
                        pace.copied().unwrap_or_default(),
                        settled,
                        drives.as_deref_mut(),
                        Some(&mut *moods),
                    );
                }
                settled_now = true;
            }
            let past = (others - crowded.from + 1) as f32;
            moods.add(mood, crowded.per_second * past * dt as f32);
        }
    });
}
