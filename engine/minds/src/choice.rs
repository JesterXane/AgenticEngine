//! The reference mind's arithmetic: the score of a candidate, the candidates among what an NPC
//! perceives, and the spec's two layers of sampling, an intent and then a target.
//!
//! Plain functions, so tests and the harness call them without a world. The rule is the one the
//! owner approved (`DECISIONS.md`, "Living Minds decisions, step 10"). Everything here is
//! re-exported from [`crate::decisions`].

use engine_core::math;
use engine_ecs::entity::Entity;

use crate::affordances::{Affordance, AffordanceId, Affordances};
use crate::decisions::DecisionSettings;
use crate::entropy::NpcRng;
use crate::events::EventKindId;
use crate::feelings::{Drives, Moods, Traits};
use crate::geography::RegionId;
use crate::relationships::Relationships;
use crate::senses::{Percept, Percepts, Shown};

/// The most candidates from what an NPC perceives that are kept: the spec's policy scores up to
/// this many affordance-target pairs.
pub const MAX_CANDIDATES: usize = 32;

/// The NPC a choice is being made for: the parts of it the score reads. A part it lacks is
/// `None` and adds nothing.
#[derive(Clone, Copy)]
pub struct Doer<'a> {
    /// How satisfied its drives are.
    pub drives: Option<&'a Drives>,
    /// How strongly it feels each mood.
    pub moods: Option<&'a Moods>,
    /// How much of each trait it has.
    pub traits: Option<&'a Traits>,
    /// How it regards others.
    pub relationships: Option<&'a Relationships>,
}

/// The reference mind's score for doing `affordance` with `target`:
///
/// - the affordance's base appeal;
/// - `need` × each drive's change × how unmet the drive is, so food matters to the hungry and
///   losing food matters to them too;
/// - each mood's and each trait's appeal × its level;
/// - the appeal of trust, affection and fear × the doer's regard for the target.
pub fn score(
    affordance: &Affordance,
    doer: &Doer<'_>,
    target: Option<Entity>,
    settings: &DecisionSettings,
) -> f32 {
    score_seeing(affordance, doer, target, None, settings)
}

/// [`score`], with what the doer sees of the target added:
///
/// - the appeal of each of the target's moods × how strongly the target feels it;
/// - the appeal of each of the target's needs × how unmet it is.
///
/// A target that isn't seen, or shows nothing, adds nothing.
pub fn score_seeing(
    affordance: &Affordance,
    doer: &Doer<'_>,
    target: Option<Entity>,
    shown: Option<&Shown>,
    settings: &DecisionSettings,
) -> f32 {
    let appeal = &affordance.appeal;
    let mut score = appeal.base;
    if let Some(drives) = doer.drives {
        let need: f32 = affordance
            .drives
            .iter()
            .zip(drives.values())
            .map(|(change, level)| change * (1.0 - level))
            .sum();
        score += settings.need * need;
        // Being out of sorts: each unmet need pulls by the appeal's own weight for it.
        score += appeal
            .needs
            .iter()
            .zip(drives.values())
            .map(|(pull, level)| pull * (1.0 - level))
            .sum::<f32>();
    }
    if let Some(moods) = doer.moods {
        score += weighted(&appeal.moods, moods.values());
    }
    if let Some(traits) = doer.traits {
        score += weighted(&appeal.traits, traits.values());
    }
    let regard = target
        .zip(doer.relationships)
        .and_then(|(target, relationships)| relationships.toward(target));
    if let Some(regard) = regard {
        score += appeal.trust * regard.trust
            + appeal.affection * regard.affection
            + appeal.fear * regard.fear;
    }
    if let Some(shown) = shown {
        score += weighted(&appeal.their_moods, &shown.moods);
        score += appeal
            .their_needs
            .iter()
            .zip(&shown.drives)
            .map(|(pull, level)| pull * (1.0 - level))
            .sum::<f32>();
        // Envy: how far the other's level is above the doer's own, and never below.
        if let Some(drives) = doer.drives {
            score += exceeding(&appeal.they_exceed_drives, &shown.drives, drives.values());
        }
        if let Some(moods) = doer.moods {
            score += exceeding(&appeal.they_exceed_moods, &shown.moods, moods.values());
        }
    }
    score
}

/// Σ pull × how far `theirs` is above `mine`, where it is.
fn exceeding(pulls: &[f32], theirs: &[f32], mine: &[f32]) -> f32 {
    pulls
        .iter()
        .zip(theirs.iter().zip(mine))
        .map(|(pull, (theirs, mine))| pull * (theirs - mine).max(0.0))
        .sum()
}

/// What a doer knows of a target beyond its regard for it: what it sees of it, and what it
/// remembers of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knowledge {
    /// What the target shows, if the doer can see it.
    pub shown: Option<Shown>,
    /// The doer's memories about the target: each one's kind and how strong it now is.
    pub memories: Vec<(EventKindId, f32)>,
    /// All the doer's memories, whoever each is about: each one's kind and strength now.
    pub anyone: Vec<(EventKindId, f32)>,
    /// The share of the others awake in the doer's region who are doing each act being done
    /// there, by the affordance the act is counted as.
    pub shares: Vec<(AffordanceId, f32)>,
    /// For a door, whether it is open (map build 5); nothing for anything else.
    pub door_open: Option<bool>,
    /// What the target is doing, as the act it is counted as, if it is a mind doing one
    /// (routines build 8b): for an act done only while they are doing another.
    pub target_doing: Option<AffordanceId>,
    /// What the target holds of its stock, if it holds one (Nov 30, "A stock that regrows").
    pub target_stock: Option<f32>,
}

/// [`score_seeing`], with what the doer remembers of the target added: for each kind of memory
/// the affordance's appeal names, its pull × the strength now of every memory of that kind
/// about the target.
pub fn score_knowing(
    affordance: &Affordance,
    doer: &Doer<'_>,
    target: Option<Entity>,
    known: &Knowledge,
    settings: &DecisionSettings,
) -> f32 {
    let mut score = score_seeing(affordance, doer, target, known.shown.as_ref(), settings);
    for (named, pull) in &affordance.appeal_memories {
        let Some(kind) = named.kind else {
            continue;
        };
        let strength: f32 = known
            .memories
            .iter()
            .filter(|(what, _)| *what == kind)
            .map(|(_, strength)| strength)
            .sum();
        score += pull * strength;
    }
    // And the same for memories of anyone at all.
    for (named, pull) in &affordance.appeal_any_memories {
        let Some(kind) = named.kind else {
            continue;
        };
        let strength: f32 = known
            .anyone
            .iter()
            .filter(|(what, _)| *what == kind)
            .map(|(_, strength)| strength)
            .sum();
        score += pull * strength;
    }
    // And the pull of others doing the same act, past the doer's own point.
    if let Some(joining) = &affordance.joining {
        let share = known
            .shares
            .iter()
            .find(|(act, _)| *act == affordance.counted_as)
            .map_or(0.0, |(_, share)| *share);
        score += joining.pull_at(share, doer.traits);
    }
    score
}

fn weighted(weights: &[f32], levels: &[f32]) -> f32 {
    weights
        .iter()
        .zip(levels)
        .map(|(weight, level)| weight * level)
        .sum()
}

/// What an NPC may choose to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    /// Nothing, for a while.
    Idle,
    /// An affordance, with the entity that offers it.
    Do {
        affordance: AffordanceId,
        target: Entity,
    },
    /// Travel toward a region: `to` is the destination and `next` the next region on the route.
    Go { to: RegionId, next: RegionId },
}

/// One thing an NPC may choose, with the reference mind's score for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub choice: Choice,
    pub score: f32,
}

/// Doing nothing, at the score the game's data gives it. It is always a candidate.
pub fn idle(settings: &DecisionSettings) -> Candidate {
    Candidate {
        choice: Choice::Idle,
        score: settings.idle_score,
    }
}

/// The candidates among what an NPC perceives: each perceived thing with each affordance its kind
/// offers. The [`MAX_CANDIDATES`] highest-scoring are kept, highest first; among equals, the
/// earlier percept and then the earlier affordance come first.
pub fn nearby(
    percepts: &Percepts,
    affordances: &Affordances,
    doer: &Doer<'_>,
    settings: &DecisionSettings,
) -> Vec<Candidate> {
    nearby_seeing(percepts, affordances, doer, settings, &|_| None)
}

/// [`nearby`], scoring each candidate with what `know` says the doer sees and remembers of its
/// target.
pub fn nearby_knowing(
    percepts: &Percepts,
    affordances: &Affordances,
    doer: &Doer<'_>,
    settings: &DecisionSettings,
    know: &dyn Fn(&Percept) -> Knowledge,
) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    for percept in percepts.iter() {
        let Some(kind) = percept.kind else {
            continue;
        };
        let mut known = None;
        for (id, affordance) in affordances.offered_by(kind) {
            let known = known.get_or_insert_with(|| know(&percept));
            // An act that requires a memory of them is no choice without one.
            if !affordance.possible(known) {
                continue;
            }
            candidates.push(Candidate {
                choice: Choice::Do {
                    affordance: id,
                    target: percept.entity,
                },
                score: score_knowing(affordance, doer, Some(percept.entity), known, settings),
            });
        }
    }
    // A stable sort keeps the order they were found in among equal scores.
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    candidates.truncate(MAX_CANDIDATES);
    candidates
}

/// [`nearby`], scoring each candidate with what `sight` says its target shows.
pub fn nearby_seeing(
    percepts: &Percepts,
    affordances: &Affordances,
    doer: &Doer<'_>,
    settings: &DecisionSettings,
    sight: &dyn Fn(Entity) -> Option<Shown>,
) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    for percept in percepts.iter() {
        let Some(kind) = percept.kind else {
            continue;
        };
        for (id, affordance) in affordances.offered_by(kind) {
            // Nothing is remembered here, so an act that requires a memory is no choice; nor is
            // sleep, which `decide` alone offers (routines build 4).
            if !affordance.requires.is_empty() || affordance.sleep.is_some() {
                continue;
            }
            candidates.push(Candidate {
                choice: Choice::Do {
                    affordance: id,
                    target: percept.entity,
                },
                score: score_seeing(
                    affordance,
                    doer,
                    Some(percept.entity),
                    sight(percept.entity).as_ref(),
                    settings,
                ),
            });
        }
    }
    // A stable sort keeps the order they were found in among equal scores.
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    candidates.truncate(MAX_CANDIDATES);
    candidates
}

/// An intent: what an NPC does, before which target it does it with. The spec's first layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Doing nothing.
    Idle,
    /// Travelling to another region.
    Go,
    /// An affordance's action, by name. Two kinds offering an action of one name are one intent.
    Named(String),
}

fn action_of(choice: &Choice, affordances: &Affordances) -> Action {
    match choice {
        Choice::Idle => Action::Idle,
        Choice::Go { .. } => Action::Go,
        Choice::Do { affordance, .. } => Action::Named(
            affordances
                .get(*affordance)
                .map_or_else(String::new, |affordance| affordance.action.clone()),
        ),
    }
}

/// Chances in proportion to e^(score / temperature), adding up to 1.
fn soften(scores: &[f32], temperature: f32) -> Vec<f32> {
    let best = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let weights: Vec<f64> = scores
        .iter()
        .map(|score| math::exp(f64::from((score - best) / temperature)))
        .collect();
    let total: f64 = weights.iter().sum();
    weights
        .into_iter()
        .map(|weight| (weight / total) as f32)
        .collect()
}

/// The chance of each intent, the spec's first layer: each action among `candidates` is weighed
/// by its best candidate's score, chance ~ e^(score / intent temperature). Actions are in the
/// order they first appear.
///
/// This is the policy's intent distribution, which the harness compares across runs and tiers.
pub fn intent_chances(
    candidates: &[Candidate],
    affordances: &Affordances,
    settings: &DecisionSettings,
) -> Vec<(Action, f32)> {
    let mut best: Vec<(Action, f32)> = Vec::new();
    for candidate in candidates {
        let action = action_of(&candidate.choice, affordances);
        match best.iter_mut().find(|(known, _)| *known == action) {
            Some((_, score)) => *score = score.max(candidate.score),
            None => best.push((action, candidate.score)),
        }
    }
    let scores: Vec<f32> = best.iter().map(|&(_, score)| score).collect();
    let chances = soften(&scores, settings.intent_temperature);
    best.into_iter()
        .zip(chances)
        .map(|((action, _), chance)| (action, chance))
        .collect()
}

/// The chance of each target once an intent is chosen, the spec's second layer: among the
/// candidates for `action`, chance ~ e^(score / target temperature).
pub fn target_chances(
    candidates: &[Candidate],
    action: &Action,
    affordances: &Affordances,
    settings: &DecisionSettings,
) -> Vec<(Candidate, f32)> {
    let of_action: Vec<Candidate> = candidates
        .iter()
        .filter(|candidate| action_of(&candidate.choice, affordances) == *action)
        .copied()
        .collect();
    let scores: Vec<f32> = of_action.iter().map(|candidate| candidate.score).collect();
    let chances = soften(&scores, settings.target_temperature);
    of_action.into_iter().zip(chances).collect()
}

/// Each candidate's chance of being drawn by [`choose`], in the order given: its intent's chance
/// times its own among that intent's targets. They add up to 1. This is what the choice trace
/// records for the mind inspector.
pub fn chances(
    candidates: &[Candidate],
    affordances: &Affordances,
    settings: &DecisionSettings,
) -> Vec<f32> {
    let mut found = vec![0.0; candidates.len()];
    for (action, intent_chance) in intent_chances(candidates, affordances, settings) {
        // The targets of an action are its candidates, in the order given.
        let targets = target_chances(candidates, &action, affordances, settings);
        let places = candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| action_of(&candidate.choice, affordances) == action)
            .map(|(place, _)| place);
        for (place, (_, target_chance)) in places.zip(targets) {
            found[place] = intent_chance * target_chance;
        }
    }
    found
}

/// The place in `chances` a draw `u` from 0 to 1 lands on.
fn land(chances: impl Iterator<Item = f32>, u: f32) -> usize {
    let mut left = u;
    let mut last = 0;
    for (index, chance) in chances.enumerate() {
        if left < chance {
            return index;
        }
        left -= chance;
        last = index;
    }
    // Rounding can leave a sliver past the last chance.
    last
}

/// Chooses among `candidates`: an intent, then a target, each with one draw from the NPC's stream.
/// No draw is made where there is only one to choose from. With no candidates at all, the NPC
/// idles.
pub fn choose(
    candidates: &[Candidate],
    affordances: &Affordances,
    settings: &DecisionSettings,
    rng: &mut NpcRng<'_>,
) -> Choice {
    let intents = intent_chances(candidates, affordances, settings);
    let action = match intents.len() {
        0 => return Choice::Idle,
        1 => &intents[0].0,
        _ => {
            let place = land(intents.iter().map(|&(_, chance)| chance), rng.unit_f32());
            &intents[place].0
        }
    };
    let targets = target_chances(candidates, action, affordances, settings);
    match targets.len() {
        0 => Choice::Idle,
        1 => targets[0].0.choice,
        _ => {
            let place = land(targets.iter().map(|&(_, chance)| chance), rng.unit_f32());
            targets[place].0.choice
        }
    }
}
