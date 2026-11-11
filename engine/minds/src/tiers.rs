//! Tiers: how often a mind runs, by how far it is from a player.
//!
//! Decided Nov 10 and 11 (`DECISIONS.md`, "Living Minds joins track G" and "Living Minds tiers,
//! step 11"):
//! - **Near** minds are the ECS's High band, ticked 10 times a second; **Mid** minds its Medium
//!   band, once a second. A **Far** mind has no band and sleeps, woken for one step a minute by
//!   its own signal, and by an event marked to wake.
//! - **Distance** is the cost of the cheapest route, by plain link costs, from a mind's region to
//!   the nearest region holding a player. A mind's [`Importance`] divides it.
//! - **The tiers document** says how far Near and Mid reach, the most each may hold, and the tier
//!   every mind takes when the world has no player.
//!
//! Tiers aren't one of the parts a game picks: they pace the parts. The [`tier`] system goes in
//! [`SENSES_SET`](crate::senses::SENSES_SET), after the census, and is never given tick rates.

use engine_core::json::Json;
use engine_ecs::bundle::ConstShared;
use engine_ecs::commands::Commands;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::lod::{Band, Rates};
use engine_ecs::observer::{ObserverId, Trigger};
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::signal::{Asleep, Signal};
use engine_ecs::world::World;

use crate::data::{DataError, Report, read_number};
use crate::geography::{Geography, RegionId};
use crate::places::{PlaceTime, Whereabouts};
use crate::routes::route;
use crate::senses::Census;

/// How long a Far mind sleeps between its waking steps, in seconds of world steps.
const FAR_SECONDS: f64 = 60.0;

/// The tick rates the systems that run minds are given: Near minds, the High band, 10 times a
/// second, and Mid minds, the Medium band, once. Far minds have no band: they are asleep, and
/// when one is awake for its step every rated system runs for it.
pub fn mind_rates() -> Rates {
    Rates::hz(10, 1, 0)
}

/// How closely a mind is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Close to a player: ticked 10 times a second.
    Near,
    /// Further off: ticked once a second.
    Mid,
    /// Far away: asleep, and awake for one step a minute.
    Far,
}

/// The tiers document. A resource.
///
/// ```json
/// {
///   "near_within": 0,
///   "mid_within": 3,
///   "near_max": 50,
///   "mid_max": 200,
///   "without_a_player": "far"
/// }
/// ```
///
/// Every value is required: there are no engine defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TierSettings {
    /// A mind whose score is at most this is Near. The score is its route cost from the nearest
    /// player, divided by its importance.
    pub near_within: f32,
    /// A mind whose score is at most this is Mid, and beyond it Far. At least `near_within`.
    pub mid_within: f32,
    /// The most minds that may be Near. Past it, the furthest are Mid.
    pub near_max: u32,
    /// The most minds that may be Mid. Past it, the furthest are Far.
    pub mid_max: u32,
    /// The tier every mind takes when the world has no player, as in the headless harness.
    pub without_a_player: Tier,
}

impl TierSettings {
    /// Reads the `tiers` document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<TierSettings, Vec<DataError>> {
        let mut report = Report::new("tiers");
        let mut settings = TierSettings {
            near_within: 0.0,
            mid_within: 0.0,
            near_max: 0,
            mid_max: 0,
            without_a_player: Tier::Far,
        };
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys(
                "",
                &members,
                &[
                    "near_within",
                    "mid_within",
                    "near_max",
                    "mid_max",
                    "without_a_player",
                ],
            );
            let reach = |report: &mut Report, key: &str| {
                read_number(report, &members, key, |n| n >= 0.0, "a number, 0 or more")
            };
            let near = reach(&mut report, "near_within");
            let mid = reach(&mut report, "mid_within");
            if let (Some(near), Some(mid)) = (near, mid) {
                if mid < near {
                    report.error(
                        "mid_within",
                        format!("is {mid}, and has to be at least near_within, {near}"),
                    );
                }
                settings.near_within = near as f32;
                settings.mid_within = mid as f32;
            }
            let most = |report: &mut Report, key: &str| {
                read_number(
                    report,
                    &members,
                    key,
                    |n| n >= 0.0 && n <= f64::from(u32::MAX) && n == n.trunc(),
                    "a whole number, 0 or more",
                )
                .map(|n| n as u32)
            };
            if let Some(most) = most(&mut report, "near_max") {
                settings.near_max = most;
            }
            if let Some(most) = most(&mut report, "mid_max") {
                settings.mid_max = most;
            }
            if let Some(value) = report.required("", &members, "without_a_player") {
                match value.as_str() {
                    Some("near") => settings.without_a_player = Tier::Near,
                    Some("mid") => settings.without_a_player = Tier::Mid,
                    Some("far") => settings.without_a_player = Tier::Far,
                    _ => report.error(
                        "without_a_player",
                        format!("has to be near, mid or far, and is {}", value.to_text()),
                    ),
                }
            }
        }
        report.finish(settings)
    }
}

/// How much a mind matters to the story. A component the game sets, and a mind without one has an
/// importance of one. It divides the mind's distance, so an important mind counts as nearer. Zero
/// or less, or a value that isn't a number, makes the mind Far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Importance(pub f32);

impl Component for Importance {}

/// Where a Far mind is in its minute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Minute {
    /// Asleep, or awake for some other reason than its own signal.
    Resting,
    /// Its own signal has just woken it.
    Woken,
    /// It is having its waking step, and sleeps at the next.
    Awake,
}

/// A mind's tier. A component: a mind without it has no tier and always runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MindTier {
    tier: Option<Tier>,
    minute: Minute,
    /// Counts the wake signals sent, so one from before a change of tier can be told apart.
    signals: u32,
}

impl Component for MindTier {}

impl Default for MindTier {
    /// No tier yet: the [`tier`] system gives it one the first time it runs.
    fn default() -> Self {
        MindTier {
            tier: None,
            minute: Minute::Resting,
            signals: 0,
        }
    }
}

impl MindTier {
    /// The mind's tier, once the [`tier`] system has run.
    pub fn tier(&self) -> Option<Tier> {
        self.tier
    }
}

/// A Far mind's own wake signal, with the count it was sent at.
struct MinuteUp(u32);

/// A wake that isn't a Far mind's own: it was made Near or Mid, or an event woke it.
pub(crate) struct Roused;

/// Each region's route cost to the nearest player, kept until the players' regions change. A
/// resource the [`tier`] system fills.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TierTable {
    /// The regions holding a player when the costs were worked out, sorted.
    players: Vec<RegionId>,
    /// Each region's cost, by region id. Nothing for a region no links lead from to a player.
    costs: Vec<Option<f32>>,
}

impl TierTable {
    fn refresh(&mut self, geography: &Geography, mut players: Vec<RegionId>) {
        players.sort();
        players.dedup();
        let regions = geography.regions().len();
        if players == self.players && self.costs.len() == regions {
            return;
        }
        // Routes take a time only to read place feelings, and none are read here.
        let no_time = PlaceTime {
            now: 0.0,
            rate_per_second: 0.0,
        };
        self.costs = (0..regions)
            .map(|index| {
                let from = RegionId(index as u8);
                players
                    .iter()
                    .filter_map(|&player| {
                        if player == from {
                            Some(0.0)
                        } else {
                            route(geography, None, no_time, 0.0, from, player).map(|way| way.cost)
                        }
                    })
                    .min_by(f32::total_cmp)
            })
            .collect();
        self.players = players;
    }

    fn cost(&self, region: RegionId) -> Option<f32> {
        self.costs.get(usize::from(region.0)).copied().flatten()
    }
}

/// Registers what the tiers need on a world: the observer that marks a Far mind when its own
/// signal wakes it. Call it once, before the first step.
pub fn install_tiers(world: &mut World) -> ObserverId {
    world.observe(minute_is_up)
}

fn minute_is_up(trigger: Trigger<Signal<MinuteUp>>, mut minds: Query<&mut MindTier>) {
    let Some(entity) = trigger.entity() else {
        return;
    };
    let sent_at = trigger.event().payload.0;
    if let Some(mind) = minds.get_mut(entity)
        && mind.tier == Some(Tier::Far)
        && mind.signals == sent_at
    {
        mind.minute = Minute::Woken;
    }
}

/// A mind as the [`tier`] system reaches it. Naming `Asleep` is what reaches sleepers.
type Tiered<'a> = (
    Entity,
    &'a Whereabouts,
    &'a mut MindTier,
    Option<&'a Importance>,
    Has<Asleep>,
);

/// Gives every mind its tier, and runs a Far mind's minute.
///
/// A game adds it to a step phase as `tier.in_set(SENSES_SET).after("take_census")`, **without
/// tick rates**, and calls [`install_tiers`] on the world first. It needs the [`TierSettings`],
/// [`Geography`], [`Census`] and [`TierTable`] resources. A mind needs [`Whereabouts`] and
/// [`MindTier`].
///
/// - A Near mind gets the High band and a Mid mind the Medium band, and both are awake.
/// - A Far mind has no band. It is put to sleep with a signal to wake it a minute on. When that
///   signal wakes it, it stays awake for that whole step and sleeps again at the next.
/// - A Far mind woken any other way, such as by an event, is put back to sleep at its next step
///   here, and its own minute carries on.
pub fn tier(
    settings: Res<TierSettings>,
    geography: Res<Geography>,
    census: Res<Census>,
    mut table: ResMut<TierTable>,
    mut commands: Commands,
    mut minds: Query<Tiered<'_>>,
) {
    let players: Vec<RegionId> = census
        .all()
        .iter()
        .filter(|present| present.player)
        .map(|present| present.region)
        .collect();
    let no_player = players.is_empty();
    table.refresh(&geography, players);

    // Each mind's score, in visiting order: its cost over its importance.
    let mut scores: Vec<(f32, Entity)> = Vec::new();
    minds.for_each(|(entity, whereabouts, _, importance, _)| {
        let importance = importance.map_or(1.0, |importance| importance.0);
        let score = match table.cost(whereabouts.0) {
            Some(cost) if importance > 0.0 => cost / importance,
            _ => f32::INFINITY,
        };
        scores.push((if score.is_nan() { f32::INFINITY } else { score }, entity));
    });
    let wanted = assign(&scores, &settings, no_player);

    let mut place = 0;
    minds.for_each(|(entity, _, mind, _, asleep)| {
        let wanted = wanted[place];
        place += 1;
        if mind.tier != Some(wanted) {
            let was_far = mind.tier == Some(Tier::Far);
            mind.tier = Some(wanted);
            mind.minute = Minute::Resting;
            match wanted {
                Tier::Near | Tier::Mid => {
                    let band = if wanted == Tier::Near {
                        Band::High
                    } else {
                        Band::Medium
                    };
                    commands.insert(entity, ConstShared::new(band));
                    if was_far || asleep {
                        commands.signal(entity, Roused);
                    }
                }
                Tier::Far => {
                    commands.remove_const_shared::<Band>(entity);
                    sleep_for_a_minute(&mut commands, entity, mind);
                }
            }
            return;
        }
        if wanted != Tier::Far || asleep {
            return;
        }
        // A Far mind that is awake.
        match mind.minute {
            // Its own signal woke it at the start of this step: this is its waking step.
            Minute::Woken => mind.minute = Minute::Awake,
            // It has had its step.
            Minute::Awake => {
                mind.minute = Minute::Resting;
                sleep_for_a_minute(&mut commands, entity, mind);
            }
            // Something else woke it, and its own signal is still on its way.
            Minute::Resting => commands.sleep(entity),
        }
    });
}

fn sleep_for_a_minute(commands: &mut Commands, entity: Entity, mind: &mut MindTier) {
    mind.signals = mind.signals.wrapping_add(1);
    commands.sleep(entity);
    commands.signal_after(entity, MinuteUp(mind.signals), FAR_SECONDS);
}

/// Each mind's tier, from its score: Near within `near_within` and Mid within `mid_within`, with
/// the furthest past a tier's most dropped a tier. Among equal scores the later entity drops.
fn assign(scores: &[(f32, Entity)], settings: &TierSettings, no_player: bool) -> Vec<Tier> {
    if no_player {
        return vec![settings.without_a_player; scores.len()];
    }
    let mut tiers: Vec<Tier> = scores
        .iter()
        .map(|&(score, _)| {
            if score <= settings.near_within {
                Tier::Near
            } else if score <= settings.mid_within {
                Tier::Mid
            } else {
                Tier::Far
            }
        })
        .collect();
    let mut drop_past = |tier: Tier, most: u32, to: Tier| {
        let mut holders: Vec<usize> = (0..scores.len())
            .filter(|&place| tiers[place] == tier)
            .collect();
        if holders.len() <= most as usize {
            return;
        }
        holders.sort_by(|&a, &b| {
            scores[a]
                .0
                .total_cmp(&scores[b].0)
                .then(scores[a].1.cmp(&scores[b].1))
        });
        for &place in &holders[most as usize..] {
            tiers[place] = to;
        }
    };
    drop_past(Tier::Near, settings.near_max, Tier::Mid);
    drop_past(Tier::Mid, settings.mid_max, Tier::Far);
    tiers
}
