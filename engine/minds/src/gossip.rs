//! The gossip part: feelings and knowledge passing between NPCs that meet.
//!
//! Decided Nov 10 and 11 (`DECISIONS.md`, "Living Minds gossip, step 8"), and changed Nov 12
//! ("Living Minds gossip, alarm outruns calm and witnesses hold on"). Each tick, for each awake
//! NPC:
//! 1. **A chat clock.** The game time since its last gossip tick decides whether it starts a chat:
//!    chance = 1 − e^(−rate × time), one chat at most. The amount of gossip so doesn't depend on
//!    how often an NPC is ticked.
//! 2. **A partner by affection.** The partner is drawn from the other NPCs in its region, each
//!    weighted by the NPC's affection for them, or by `stranger_affection` if that is higher.
//! 3. **An exchange both ways,** from what each felt beforehand ([`hear`], once each way).
//!
//! One direction, a speaker to a listener:
//! - **Knowledge:** each entity the speaker knows and the listener doesn't is passed on with
//!   chance `share_chance`.
//! - **Weight:** `strength` × the listener's trust in the speaker, or `stranger_trust` if higher.
//! - **Places:** for each region both now know, the listener's feeling moves toward the speaker's
//!   ([`blend`]). **Alarm outruns calm:** if the speaker feels worse about the place, it moves by
//!   the weight; if the speaker feels better, by the weight × `calming` × (1 − memory), where
//!   memory is how strong the listener's own fright of the place still is
//!   ([`Episodes::strongest_fright_at`]). So a witness is hardly talked down while its memory is
//!   strong, and nobody ends more afraid than the one who told them.
//! - **Regard for others:** for each third NPC both already hold a relationship with, the
//!   listener's trust, affection and fear move toward the speaker's the same way. Gossip never
//!   opens a relationship slot, so it never evicts one, unless the document has a `rumour`
//!   section (Nov 14): then word is bent by what the listener already thinks ([`leaning`]),
//!   and a gullible listener takes a first opinion of someone it has none of.
//!
//! Every draw comes from the NPC it happens to: the starter's stream for the clock and the
//! partner, the listener's for what it hears.
//!
//! The part's set is [`Part::Gossip`](crate::Part::Gossip). Details: `docs/spec/minds.md`.

use engine_core::json::Json;
use engine_core::math;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::message::MessageWriter;
use engine_ecs::query::{Has, Query};
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::signal::Asleep;

use crate::data::{DataError, Report, join, member, number};
use crate::entropy::{Entropy, NpcRng, NpcStream};
use crate::episodes::{Episode, Episodes, Lived};
use crate::events::{EventKindId, EventKinds};
use crate::feelings::GameTime;
use crate::geography::{Geography, MAX_REGIONS, RegionId};
use crate::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use crate::places::{PlaceFeelings, PlaceTime, Whereabouts};
use crate::relationships::{Regard, Relationships};
use crate::senses::Census;
use crate::temperament::{self, Rate, Temperament};

/// The gossip document: a game's own values for how gossip runs. A resource.
///
/// ```json
/// {
///   "chats_per_hour": 2,
///   "stranger_affection": 0.05,
///   "stranger_trust": 0.1,
///   "strength": 0.5,
///   "noise": 0.3,
///   "share_chance": 0.25,
///   "calming": 0.2
/// }
/// ```
///
/// Every value is required: there are no engine defaults.
///
/// One section is optional (decided Nov 14, `DECISIONS.md`, "organic events, build 8"): how
/// rumour goes.
///
/// ```json
/// "rumour": { "bend": 1, "slant": 1, "retold": 0.7 }
/// ```
///
/// With it, what a listener takes of a speaker's regard for a third is scaled by how the word
/// fits what the listener already thinks of them ([`leaning`], at strength `bend`), and a
/// gullible listener takes a first opinion of someone it has none of. `slant` and `retold` are
/// for news of what someone did. Each of the three is required in the section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GossipSettings {
    /// Chats an NPC starts per game hour, 0 or more.
    pub chats_per_hour: f64,
    /// The weight of an NPC the starter has no affection for, when drawing a partner. 0 to 1.
    pub stranger_affection: f32,
    /// The least a speaker is believed, whatever the listener's trust in it. 0 to 1; at 0 nothing
    /// is taken from the untrusted.
    pub stranger_trust: f32,
    /// The share of the gap a fully trusted speaker closes. 0 to 1.
    pub strength: f32,
    /// How far that share may be off, each way, as a fraction of it. 0 to 1.
    pub noise: f32,
    /// The chance each entity a speaker knows and a listener doesn't is passed on. 0 to 1.
    pub share_chance: f32,
    /// How much of the weight a speaker who feels better about a place moves a listener by. 0 to
    /// 1: at 1 reassurance passes as fast as alarm, at 0 nobody is talked down.
    pub calming: f32,
    /// How rumour goes, if the document says.
    pub rumour: Option<Rumour>,
}

/// The gossip document's `rumour` section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rumour {
    /// How strongly word of someone is taken by how it fits what the hearer already thinks of
    /// them. 0 or more; at 0 nothing is bent.
    pub bend: f32,
    /// How strongly news of what someone did is told by what the teller thinks of them. 0 or
    /// more.
    pub slant: f32,
    /// How strong a tale is when retold, as a share of the teller's own memory of it. 0 to 1.
    pub retold: f32,
}

/// How much of a word about someone is taken, by how it fits the regard already held for them:
/// good word by 1 + `strength` × (affection − fear), bad word by 1 + `strength` × (fear −
/// affection), and never below 0. So bad word of a friend is taken less and of someone feared
/// more, and good word the other way round; of someone nothing is thought of, as it is said.
pub fn leaning(regard: Regard, good: bool, strength: f32) -> f32 {
    let fits = if good {
        regard.affection - regard.fear
    } else {
        regard.fear - regard.affection
    };
    (1.0 + strength * fits).max(0.0)
}

/// How well a regard speaks of someone, for telling good word from bad: trust and affection,
/// less fear.
fn standing(regard: Regard) -> f32 {
    regard.trust + regard.affection - regard.fear
}

/// Reads the `rumour` section, reporting every problem in it.
fn read_rumour(report: &mut Report, value: &Json) -> Option<Rumour> {
    let written = report.object("rumour", value)?;
    report.keys("rumour", written, &["bend", "slant", "retold"]);
    let mut part = |key: &str, most: f64, wanted: &str| {
        let value = report.required("rumour", written, key)?;
        let read = number(value).filter(|read| (0.0..=most).contains(read));
        if read.is_none() {
            report.error(
                join("rumour", key),
                format!("has to be {wanted}, and is {}", value.to_text()),
            );
        }
        read.map(|read| read as f32)
    };
    let bend = part("bend", f64::MAX, "a number, 0 or more");
    let slant = part("slant", f64::MAX, "a number, 0 or more");
    let retold = part("retold", 1.0, "a number from 0 to 1");
    Some(Rumour {
        bend: bend?,
        slant: slant?,
        retold: retold?,
    })
}

impl GossipSettings {
    /// Reads the `gossip` document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<GossipSettings, Vec<DataError>> {
        const KEYS: [&str; 8] = [
            "chats_per_hour",
            "stranger_affection",
            "stranger_trust",
            "strength",
            "noise",
            "share_chance",
            "calming",
            "rumour",
        ];
        let mut report = Report::new("gossip");
        let mut settings = GossipSettings {
            chats_per_hour: 0.0,
            stranger_affection: 0.0,
            stranger_trust: 0.0,
            strength: 0.0,
            noise: 0.0,
            share_chance: 0.0,
            calming: 0.0,
            rumour: None,
        };
        if let Some(Json::Object(members)) = report.document(text) {
            report.keys("", &members, &KEYS);
            if let Some(value) = report.required("", &members, "chats_per_hour") {
                match number(value).filter(|&rate| rate >= 0.0) {
                    Some(rate) => settings.chats_per_hour = rate,
                    None => report.error(
                        "chats_per_hour",
                        format!("has to be a number, 0 or more, and is {}", value.to_text()),
                    ),
                }
            }
            let mut unit = |key: &str, into: &mut f32| {
                if let Some(value) = report.required("", &members, key) {
                    match number(value).filter(|unit| (0.0..=1.0).contains(unit)) {
                        Some(unit) => *into = unit as f32,
                        None => report.error(
                            key,
                            format!("has to be a number from 0 to 1, and is {}", value.to_text()),
                        ),
                    }
                }
            };
            unit("stranger_affection", &mut settings.stranger_affection);
            unit("stranger_trust", &mut settings.stranger_trust);
            unit("strength", &mut settings.strength);
            unit("noise", &mut settings.noise);
            unit("share_chance", &mut settings.share_chance);
            unit("calming", &mut settings.calming);
            if let Some(value) = member(&members, "rumour") {
                settings.rumour = read_rumour(&mut report, value);
            }
        }
        report.finish(settings)
    }
}

/// A listener's value after hearing a speaker's: it closes `weight × (1 + u × noise)` of the gap.
///
/// `u` is a draw from −1 to 1, so the noise overstates or understates what is taken, and two who
/// agree stay where they are. With `weight` and `noise` from 0 to 1, the result lies between the
/// listener's value and the speaker's, passing the speaker's by at most `noise` of the gap.
pub fn blend(listener: f32, speaker: f32, weight: f32, noise: f32, u: f32) -> f32 {
    listener + (speaker - listener) * weight * (1.0 + u * noise)
}

/// The game time an NPC's chat clock last ran. A component; an NPC without it doesn't gossip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChattedAt(pub f64);

impl Component for ChattedAt {}

/// How many chats have happened, and who chatted in the step just run. A resource, for the
/// harness, for tests, and for [`tell_news`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GossipTally {
    /// Chats since the resource was made, each counted once.
    pub chats: u64,
    /// The chats of the last step [`socialize`] ran, each as who started it and with whom.
    met: Vec<(Entity, Entity)>,
}

impl GossipTally {
    /// Counts a chat and notes who it was between. [`socialize`] calls it; a game that runs
    /// chats of its own can too.
    pub fn record(&mut self, starter: Entity, partner: Entity) {
        self.chats += 1;
        self.met.push((starter, partner));
    }

    /// The chats noted since the note was last cleared: by [`socialize`] at the start of each
    /// step, and by [`tell_news`] as it takes them.
    pub fn met(&self) -> &[(Entity, Entity)] {
        &self.met
    }
}

/// What a speaker brings to a chat: its state as it was beforehand.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// The speaker.
    pub entity: Entity,
    /// How it feels about places.
    pub places: PlaceFeelings,
    /// What it has heard of.
    pub known: KnownEntities,
    /// How it regards others, if it has the relationships part.
    pub relationships: Option<Relationships>,
}

/// A listener in a chat: the parts of it that hearing can change.
pub struct Mind<'a> {
    /// The listener.
    pub entity: Entity,
    /// How it feels about places.
    pub places: &'a mut PlaceFeelings,
    /// What it has heard of.
    pub known: &'a mut KnownEntities,
    /// How it regards others, if it has the relationships part.
    pub relationships: Option<&'a mut Relationships>,
    /// What it remembers, if it has the episodes part: a fright of a place resists being talked
    /// down.
    pub episodes: Option<&'a Episodes>,
    /// Its temperament, if it has one: its trait's multipliers on how it takes what it hears.
    pub temperament: Option<&'a Temperament>,
}

/// What a chat happens under: the game's gossip values, its entity numbers, and the time.
pub struct Chat<'a> {
    /// The gossip document.
    pub settings: &'a GossipSettings,
    /// The game's entity numbers, which say which numbers are regions.
    pub numbers: &'a EntityNumbers,
    /// The game time, with the rate place feelings fade at.
    pub time: PlaceTime,
}

/// A draw from −1 to 1.
fn signed(rng: &mut NpcRng<'_>) -> f32 {
    rng.unit_f32() * 2.0 - 1.0
}

/// One direction of a chat: `listener` hears `speaker`. Every draw is from `rng`, the listener's.
///
/// Knowledge passes whatever the trust; feelings and regard pass only at a weight above zero.
pub fn hear(listener: &mut Mind<'_>, speaker: &Heard, chat: &Chat<'_>, rng: &mut NpcRng<'_>) {
    let settings = chat.settings;
    // The listener's trait multiplies the document's values for it. A chance, a weight and a
    // noise stay within 1.
    let of = |rate: Rate| temperament::of(listener.temperament, rate);
    let share_chance = (settings.share_chance * of(Rate::News)).min(1.0);
    let stranger_trust = (settings.stranger_trust * of(Rate::StrangerTrust)).min(1.0);
    let noise = (settings.noise * of(Rate::Mishearing)).min(1.0);
    let (alarm, reassurance, holding_on, swayed) = (
        of(Rate::Alarm),
        of(Rate::Reassurance),
        of(Rate::HoldingOn),
        of(Rate::Swayed),
    );
    // How much of a first opinion it takes from words alone: nothing at ordinary or below,
    // all of it at twice as gullible.
    let gullible = (of(Rate::Gullible) - 1.0).clamp(0.0, 1.0);

    // Knowledge: each entity the speaker knows and the listener doesn't, at the share chance.
    if share_chance > 0.0 {
        for number in speaker.known.iter() {
            if !listener.known.knows(number)
                && (share_chance >= 1.0 || rng.unit_f32() < share_chance)
            {
                listener.known.learn(number);
            }
        }
    }

    let trust = listener
        .relationships
        .as_deref()
        .and_then(|relationships| relationships.toward(speaker.entity))
        .map_or(0.0, |regard| regard.trust);
    let weight = settings.strength * trust.max(stranger_trust);
    if weight <= 0.0 {
        return;
    }

    // Places: each region both now know.
    for index in 0..MAX_REGIONS {
        let region = RegionId(index as u8);
        let Some(number) = chat.numbers.of_region(region) else {
            break;
        };
        if !speaker.known.knows(number) || !listener.known.knows(number) {
            continue;
        }
        let said = speaker.places.feeling(region, chat.time);
        let felt = listener.places.feeling(region, chat.time);
        if said != felt {
            // Alarm at the full weight. Reassurance and good news at the calming rate, and less
            // the stronger the listener's own fright of the place still is.
            let pull = if said < felt {
                weight * alarm
            } else {
                let memory = listener.episodes.map_or(0.0, |episodes| {
                    episodes.strongest_fright_at(region, chat.time.now)
                });
                let held = (memory * holding_on).clamp(0.0, 1.0);
                weight * settings.calming * reassurance * (1.0 - held)
            };
            // However strong its trait makes the pull, a listener doesn't pass the speaker.
            let pull = pull.min(1.0);
            // The draw is made either way, so what else an NPC draws doesn't depend on it.
            let u = signed(rng);
            if pull > 0.0 {
                let heard = blend(felt, said, pull, noise, u);
                listener.places.set(region, heard, chat.time);
            }
        }
    }

    // Regard for others: each third NPC both already hold a relationship with.
    let (Some(mine), Some(theirs)) = (
        listener.relationships.as_deref_mut(),
        &speaker.relationships,
    ) else {
        return;
    };
    let shared: Vec<(Entity, Regard, Regard)> = mine
        .iter()
        .filter(|&(other, _)| other != speaker.entity && other != listener.entity)
        .filter_map(|(other, felt)| theirs.toward(other).map(|said| (other, felt, said)))
        .collect();
    for (other, felt, said) in shared {
        if felt == said {
            continue;
        }
        let u = signed(rng);
        let mut sway = weight * swayed;
        // Where rumour bends, word is taken by how it fits what is already thought.
        if let Some(rumour) = settings.rumour {
            let good = standing(said) > standing(felt);
            sway *= leaning(felt, good, rumour.bend);
        }
        // However well the word fits, a listener doesn't pass the speaker.
        let sway = sway.min(1.0);
        let toward = |felt: f32, said: f32| blend(felt, said, sway, noise, u);
        mine.set(
            other,
            Regard {
                trust: toward(felt.trust, said.trust),
                affection: toward(felt.affection, said.affection),
                fear: toward(felt.fear, said.fear),
            },
        );
    }

    // A first opinion: where rumour goes, a gullible listener takes one of each third NPC the
    // speaker has a regard for and it has none of, by how gullible it is. Nobody else draws.
    if settings.rumour.is_none() || gullible <= 0.0 {
        return;
    }
    let strangers: Vec<(Entity, Regard)> = theirs
        .iter()
        .filter(|&(other, said)| {
            other != speaker.entity
                && other != listener.entity
                && said != Regard::default()
                && mine.toward(other).is_none()
        })
        .collect();
    let sway = (weight * swayed * gullible).min(1.0);
    for (other, said) in strangers {
        let u = signed(rng);
        let toward = |said: f32| blend(0.0, said, sway, noise, u);
        mine.set(
            other,
            Regard {
                trust: toward(said.trust),
                affection: toward(said.affection),
                fear: toward(said.fear),
            },
        );
    }
}

/// An NPC's whole gossip state, as the system's query reaches it. Naming `Asleep` lets a direct
/// lookup reach a sleeping partner.
type Gossiper<'a> = (
    Entity,
    &'a Whereabouts,
    &'a mut ChattedAt,
    &'a mut NpcStream,
    &'a mut PlaceFeelings,
    &'a mut KnownEntities,
    // The parts a gossiper may lack: whom it regards, what it remembers, and its temperament.
    (
        Option<&'a mut Relationships>,
        Option<&'a Episodes>,
        Option<&'a Temperament>,
    ),
    Has<Asleep>,
);

/// Runs every awake NPC's chat clock and the chats that start.
///
/// A game adds it to a step phase, in the gossip set, after the census:
/// `socialize.in_set(Part::Gossip.set_name()).after("take_census")`. It may be given tick rates:
/// it finds an NPC's possible partners in the [`Census`], not by visiting them. It needs the
/// [`GameTime`], [`GossipSettings`], [`Geography`], [`EntityNumbers`], [`Entropy`], [`GossipTally`]
/// and [`Census`] resources. An NPC gossips if it has [`Whereabouts`], [`ChattedAt`],
/// [`NpcStream`], [`PlaceFeelings`] and [`KnownEntities`]; [`Relationships`] and [`Episodes`] are
/// optional. It reads episodes, so a schedule that also holds the episodes part's `remember`
/// needs an order between the two.
///
/// A sleeping NPC starts no chat, and its own chat clock waits for it to wake. It can be drawn as
/// a partner: the exchange is applied to it as it sleeps, and it stays asleep. That is the tiers'
/// `Asleep`; a mind that is itself sleeping (routines build 4, the census's
/// [`sleeping`](Census::sleeping)) neither starts a chat nor is drawn into one.
#[expect(
    clippy::too_many_arguments,
    reason = "a system's parameters say what it touches, and the ECS allows eight"
)]
pub fn socialize(
    time: Res<GameTime>,
    settings: Res<GossipSettings>,
    geography: Res<Geography>,
    numbers: Res<EntityNumbers>,
    entropy: Res<Entropy>,
    census: Res<Census>,
    mut tally: ResMut<GossipTally>,
    mut npcs: Query<Gossiper<'_>>,
) {
    // The note of who chatted is of this step alone.
    tally.met.clear();
    let now = time.seconds;
    if now.is_nan() {
        return;
    }
    let rate_per_second = settings.chats_per_hour / 3600.0;

    // Those whose clock starts a chat this tick: awake, and visited this step.
    let mut starters: Vec<(Entity, RegionId)> = Vec::new();
    npcs.for_each(
        |(entity, whereabouts, chatted, stream, _, _, (_, _, temperament), asleep)| {
            if asleep {
                return;
            }
            let seconds = now - chatted.0;
            chatted.0 = now;
            // Sleeping, it starts no chat, and wakes with its clock where it was (routines
            // build 4).
            if census.sleeping(entity) {
                return;
            }
            // How often this NPC starts a chat, by its trait.
            let talkativeness = f64::from(temperament::of(temperament, Rate::Talkativeness));
            let rate_per_second = rate_per_second * talkativeness;
            if rate_per_second > 0.0 && seconds > 0.0 {
                let chance = 1.0 - math::exp(-rate_per_second * seconds);
                if entropy.rng(stream).unit_f64() < chance {
                    starters.push((entity, whereabouts.0));
                }
            }
        },
    );

    let chat = Chat {
        settings: &settings,
        numbers: &numbers,
        time: geography.at(now),
    };
    for (starter, region) in starters {
        let Some(partner) = draw_partner(&mut npcs, &census, starter, region, &settings, &entropy)
        else {
            continue;
        };
        let (Some(started), Some(joined)) =
            (state_of(&mut npcs, starter), state_of(&mut npcs, partner))
        else {
            continue;
        };
        listen(&mut npcs, starter, &joined, &chat, &entropy);
        listen(&mut npcs, partner, &started, &chat, &entropy);
        tally.record(starter, partner);
    }
}

/// A mind as news is told: where it is, what it remembers, whom it regards, its temperament
/// and its number. Naming `Asleep` lets a direct lookup reach a sleeping partner.
type Teller<'a> = (
    Entity,
    &'a Whereabouts,
    &'a Episodes,
    Option<&'a mut Relationships>,
    Option<&'a Temperament>,
    Option<&'a WorldNumber>,
    Has<Asleep>,
);

/// What a teller brings to a chat: its memories, each at its strength now, and its regard for
/// others, as they were before either told the other anything.
struct Telling {
    entity: Entity,
    number: Option<EntityNumber>,
    memories: Vec<Episode>,
    relationships: Option<Relationships>,
}

/// Has the two in each of the step's chats tell each other news (decided Nov 14,
/// `DECISIONS.md`, "organic events, build 8"). One way, a teller to a hearer:
///
/// - **What is told** is the teller's strongest memory, as it has faded, whose kind says what
///   it is `told_as`, that names someone other than the two, and that the hearer doesn't hold
///   already: neither as the tale nor as anything told as that tale about the same one.
///   One thing a chat, and nothing if there is none. No draw is made.
/// - **The hearer remembers** the tale, about the same one, where it heard it: at the tale's
///   salience, or less if the teller's memory is fainter than that. A tale told on (a kind
///   told as itself) is told at the document's `retold` share of the teller's memory.
/// - **The hearer's regard** for the one it is about changes by the tale's `heard` regard ×
///   its belief in the teller (its trust, or the least anyone is believed) × the teller's
///   slant × its own bend ([`leaning`] for each, good news or bad by the change's trust +
///   affection − fear) × how faint the tale is × how swayed it is. Of someone it holds no
///   regard for, also × how gullible it is, which for most is nothing.
///
/// What the teller saw excused is not excused in the telling: only the tale passes.
///
/// A game adds it to a step phase, in the gossip set, after [`socialize`], **without tick
/// rates**, and before `remember_acts`, which lays the memory down. It needs the [`GameTime`],
/// [`EventKinds`], [`GossipSettings`], [`Census`] and [`GossipTally`] resources. It does
/// nothing unless the gossip document has a `rumour` section. A sleeping partner is told and
/// tells, as in the rest of a chat.
pub fn tell_news(
    time: Res<GameTime>,
    kinds: Res<EventKinds>,
    settings: Res<GossipSettings>,
    census: Res<Census>,
    mut tally: ResMut<GossipTally>,
    mut lived: MessageWriter<Lived>,
    mut npcs: Query<Teller<'_>>,
) {
    let met = std::mem::take(&mut tally.met);
    let now = time.seconds;
    let Some(rumour) = settings.rumour else {
        return;
    };
    if now.is_nan() {
        return;
    }
    for (starter, partner) in met {
        let (Some(started), Some(joined)) = (
            telling_of(&mut npcs, starter, now),
            telling_of(&mut npcs, partner, now),
        ) else {
            continue;
        };
        for (teller, hearer) in [(&started, partner), (&joined, starter)] {
            let Some((_, whereabouts, episodes, relationships, temperament, number, _)) =
                npcs.get_mut(hearer)
            else {
                continue;
            };
            let held = episodes.as_of(now);
            let own_number = number.map(|number| number.0);
            let Some((memory, subject, told)) = most_on_its_mind(teller, &held, own_number, &kinds)
            else {
                continue;
            };
            let Some(tale) = kinds.get(told) else {
                continue;
            };
            let salience = tale.effects.salience;
            if salience <= 0.0 {
                continue;
            }
            // A tale told on is fainter than the teller's own memory of it.
            let strength = if memory.what == Some(told) {
                memory.intensity * rumour.retold
            } else {
                memory.intensity
            };
            let share = (strength / salience).clamp(0.0, 1.0);
            if share <= 0.0 {
                continue;
            }
            lived.send(Lived {
                by: hearer,
                what: told,
                place: whereabouts.0,
                who: Some(subject),
                share,
            });
            // And what the hearer comes to think of the one it is about.
            let (Some(relationships), Some(about)) = (relationships, census.entity_of(subject))
            else {
                continue;
            };
            if tale.heard == Regard::default() {
                continue;
            }
            let of = |rate: Rate| temperament::of(temperament, rate);
            let thought = relationships.toward(about);
            let taken = match thought {
                Some(_) => of(Rate::Swayed),
                None => of(Rate::Swayed) * (of(Rate::Gullible) - 1.0).clamp(0.0, 1.0),
            };
            if taken <= 0.0 {
                continue;
            }
            let trust = relationships
                .toward(teller.entity)
                .map_or(0.0, |regard| regard.trust);
            let least = (settings.stranger_trust * of(Rate::StrangerTrust)).min(1.0);
            let belief = trust.max(least);
            let good = standing(tale.heard) > 0.0;
            let tellers = teller
                .relationships
                .as_ref()
                .and_then(|held| held.toward(about))
                .unwrap_or_default();
            let slant = leaning(tellers, good, rumour.slant);
            let bend = leaning(thought.unwrap_or_default(), good, rumour.bend);
            let scale = belief * slant * bend * share * taken;
            relationships.adjust(
                about,
                Regard {
                    trust: tale.heard.trust * scale,
                    affection: tale.heard.affection * scale,
                    fear: tale.heard.fear * scale,
                },
            );
        }
    }
}

/// What a mind brings to a chat as a teller, if it is there and remembers anything.
fn telling_of(npcs: &mut Query<Teller<'_>>, npc: Entity, now: f64) -> Option<Telling> {
    let (entity, _, episodes, relationships, _, number, _) = npcs.get_mut(npc)?;
    Some(Telling {
        entity,
        number: number.map(|number| number.0),
        memories: episodes.as_of(now),
        relationships: relationships.as_deref().cloned(),
    })
}

/// The teller's strongest memory that can be told to a hearer who holds `held` and has this
/// number: the memory, whom it is about, and the kind it is told as. Among equals, the first.
fn most_on_its_mind(
    teller: &Telling,
    held: &[Episode],
    hearer: Option<EntityNumber>,
    kinds: &EventKinds,
) -> Option<(Episode, EntityNumber, EventKindId)> {
    let told_as = |what: EventKindId| kinds.get(what).and_then(|kind| kind.told_as);
    let mut best: Option<(Episode, EntityNumber, EventKindId)> = None;
    for memory in &teller.memories {
        let (Some(what), Some(subject)) = (memory.what, memory.who) else {
            continue;
        };
        let Some(told) = told_as(what) else {
            continue;
        };
        if memory.intensity <= 0.0 || Some(subject) == hearer || Some(subject) == teller.number {
            continue;
        }
        // The hearer has it already, as the tale or as what the tale is told from.
        let known = held.iter().any(|own| {
            own.who == Some(subject)
                && own
                    .what
                    .is_some_and(|kind| kind == told || told_as(kind) == Some(told))
        });
        if known {
            continue;
        }
        if best.is_none_or(|(strongest, _, _)| memory.intensity > strongest.intensity) {
            best = Some((*memory, subject, told));
        }
    }
    best
}

/// Draws the starter's partner from the other gossipers in its region, asleep or awake, by
/// affection. Nobody, if it is alone or every weight is zero.
fn draw_partner(
    npcs: &mut Query<Gossiper<'_>>,
    census: &Census,
    starter: Entity,
    region: RegionId,
    settings: &GossipSettings,
    entropy: &Entropy,
) -> Option<Entity> {
    let (_, _, _, stream, _, _, (relationships, _, temperament), _) = npcs.get_mut(starter)?;
    // How readily the starter picks someone it barely knows, by its trait.
    let stranger_affection =
        settings.stranger_affection * temperament::of(temperament, Rate::StrangerWarmth);
    let others: Vec<(Entity, f32)> = census
        .in_region(region)
        // Nobody chats with a sleeper (routines build 4).
        .filter(|present| present.gossips && present.entity != starter && !present.sleeping)
        .map(|present| {
            let affection = relationships
                .as_deref()
                .and_then(|relationships| relationships.toward(present.entity))
                .map_or(0.0, |regard| regard.affection);
            (present.entity, affection.max(stranger_affection))
        })
        .collect();
    let total: f32 = others.iter().map(|&(_, weight)| weight).sum();
    if total <= 0.0 {
        return None;
    }
    let mut left = entropy.rng(stream).unit_f32() * total;
    for &(other, weight) in &others {
        if left < weight {
            return Some(other);
        }
        left -= weight;
    }
    // Rounding can leave a sliver past the last weight.
    others
        .iter()
        .rev()
        .find(|&&(_, weight)| weight > 0.0)
        .map(|&(other, _)| other)
}

/// An NPC's state as a speaker, copied before a chat changes anything.
fn state_of(npcs: &mut Query<Gossiper<'_>>, npc: Entity) -> Option<Heard> {
    let (entity, _, _, _, places, known, (relationships, _, _), _) = npcs.get_mut(npc)?;
    Some(Heard {
        entity,
        places: places.clone(),
        known: known.clone(),
        relationships: relationships.as_deref().cloned(),
    })
}

/// One NPC hears a speaker, drawing from its own stream.
fn listen(
    npcs: &mut Query<Gossiper<'_>>,
    listener: Entity,
    speaker: &Heard,
    chat: &Chat<'_>,
    entropy: &Entropy,
) {
    let Some((entity, _, _, stream, places, known, (relationships, episodes, temperament), _)) =
        npcs.get_mut(listener)
    else {
        return;
    };
    let mut mind = Mind {
        entity,
        places,
        known,
        relationships,
        episodes,
        temperament,
    };
    hear(&mut mind, speaker, chat, &mut entropy.rng(stream));
}
