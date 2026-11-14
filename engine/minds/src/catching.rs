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
);

/// Draws each awake mind's catching moods toward those of the minds awake in its region.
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
        |(entity, whereabouts, moods, (settled, pace, mut drives), _, _)| {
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
        |(entity, whereabouts, moods, _, relationships, temperament)| {
            let (sums, count) = regions[usize::from(whereabouts.0.0)];
            let swing = f64::from(temperament::of(temperament, Rate::MoodSwing));
            if count < 2 || swing <= 0.0 {
                return;
            }
            liked.clear();
            if let Some(relationships) = relationships {
                for (other, regard) in relationships.iter() {
                    if other == entity || regard.affection <= 0.0 {
                        continue;
                    }
                    if let Ok(found) = present.binary_search_by_key(&other, |&(who, _, _)| who)
                        && present[found].1 == whereabouts.0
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
