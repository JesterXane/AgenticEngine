//! "Fear at the mill", the village itself, with no drawing (`DECISIONS.md`, "Living Minds
//! showcase, step 17"; the spec's Phase 0 showcase).
//!
//! Fifty named villagers in nine regions, all of it authored as data in `data/`: the world, the
//! geography, feelings, personalities, affordances, events, gossip, decisions, tiers, episodes
//! and the start document, which says where each villager lives, what it knows and whom it is
//! close to. The people document is the showcase's own: which figure each villager is, and the
//! pace the elders and the children start with. This file only loads the documents, spawns what they name, and schedules Living
//! Minds' systems.
//!
//! - **The day:** farm folk eat at the market's stalls and market folk work the farm's fields,
//!   and the short way between them is through the mill. The long way is round by the ford.
//! - **The wolf attack** is one event at the mill ([`Village::wolf_attack`]). Those there fear the
//!   mill at once; the rest hear of it as villagers talk; a route's cost rises with fear of the
//!   regions it enters, so the frightened go round by the ford.
//! - **Fast-forward** ([`Village::set_speed`]) makes each step more game time. Feelings fade with
//!   game time, so the fear is gone in a few game hours.
//!
//! The data is the showcase's own, written to make these things happen within a few minutes.

use engine_core::json::Json;
use engine_ecs::entity::Entity;
use engine_ecs::message::MessageReader;
use engine_ecs::schedule::Schedule;
use engine_ecs::schedule::{IntoSystem, Res, ResMut};
use engine_ecs::world::{Threads, World};
use engine_map::Map;
use engine_minds::affordances::Affordances;
use engine_minds::catalogue::Catalogue;
use engine_minds::decisions::{Doing, Intent};
use engine_minds::entropy::FixedEntropy;
use engine_minds::episodes::Episodes;
use engine_minds::events::{EventKindId, EventKinds, Happened, Loud};
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::gossip::GossipTally;
use engine_minds::homes::Home;
use engine_minds::inspect::VillageFeelings;
use engine_minds::known::EntityNumber;
use engine_minds::pace::{Pace, set_pace};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::player::PlayerControl;
use engine_minds::senses::Census;
use engine_minds::senses::Player;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
use engine_minds::sleep::Sleep;
use engine_minds::standing::{Eyes, Standing};
use engine_minds::temperament::Temperament;
use engine_minds::tiers::{MindTier, Tier};

/// Steps a second: the engine's fixed step.
pub const STEP_HZ: u32 = 60;

/// A document parsed, or a panic listing what is wrong with it: the data is the showcase's own.
fn parsed<T, E: std::fmt::Debug>(what: &str, result: Result<T, E>) -> T {
    result.unwrap_or_else(|errors| panic!("the village's {what} document is wrong: {errors:#?}"))
}

/// How the village's minds see (decided Nov 15: 120 degrees ahead to 12 tiles, 2 all round).
pub const EYES: Eyes = Eyes {
    degrees: 120.0,
    reach: 12.0,
    near: 2.0,
};

/// How fast the village's minds and its player walk, in tiles a game second (decided Nov 15).
pub const PACE: f32 = 2.0;

/// The village's map and its four insides, by the names its buildings give them (map build 5).
/// Every villager the people document names, with its figure, in the document's order: the order
/// of their sheets in the map's villagers texture (map build 7, "A build per villager").
pub fn people() -> Vec<(String, Figure)> {
    People::parse(include_str!("../data/people.json")).figures
}

pub fn maps() -> Vec<(&'static str, Map)> {
    [
        ("village", include_str!("../map/village.map.json")),
        ("inn", include_str!("../map/insides/inn.map.json")),
        (
            "farmhouse",
            include_str!("../map/insides/farmhouse.map.json"),
        ),
        (
            "almshouse",
            include_str!("../map/insides/almshouse.map.json"),
        ),
        ("forge", include_str!("../map/insides/forge.map.json")),
    ]
    .into_iter()
    .map(|(name, text)| {
        let map = Map::parse(text)
            .unwrap_or_else(|problems| panic!("the {name} map is wrong: {problems:?}"));
        (name, map)
    })
    .collect()
}

/// The village's documents, as a game supplies them to `engine_minds::setup`. The people
/// document is the showcase's own and is not among them.
pub fn documents() -> Documents<'static> {
    Documents {
        world: include_str!("../data/world.json"),
        geography: include_str!("../data/geography.json"),
        feelings: include_str!("../data/feelings.json"),
        personalities: include_str!("../data/personalities.json"),
        affordances: include_str!("../data/affordances.json"),
        events: include_str!("../data/events.json"),
        gossip: include_str!("../data/gossip.json"),
        decisions: include_str!("../data/decisions.json"),
        tiers: include_str!("../data/tiers.json"),
        episodes: include_str!("../data/episodes.json"),
        start: include_str!("../data/start.json"),
    }
}

/// The map village's documents (the walkable village, map build 8): the plan village's, but for
/// six of its own under `data/map/` with warmth, privacy, the doors and the insides' hearths added (`DECISIONS.md`,
/// Nov 16, "warmth and privacy"). The plan village keeps the plan's until the map's new script
/// replaces the plan's.
pub fn map_documents() -> Documents<'static> {
    Documents {
        world: include_str!("../data/map/world.json"),
        start: include_str!("../data/map/start.json"),
        feelings: include_str!("../data/map/feelings.json"),
        personalities: include_str!("../data/map/personalities.json"),
        affordances: include_str!("../data/map/affordances.json"),
        events: include_str!("../data/map/events.json"),
        decisions: include_str!("../data/map/decisions.json"),
        ..documents()
    }
}

/// Which figure a villager is drawn as, from the people document. It is also what gives the
/// elders and the children a pace of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Figure {
    Man,
    Woman,
    Child,
    Elder,
}

impl Figure {
    pub const ALL: [Figure; 4] = [Figure::Man, Figure::Woman, Figure::Child, Figure::Elder];

    /// Its name in the people document.
    pub fn name(self) -> &'static str {
        match self {
            Figure::Man => "man",
            Figure::Woman => "woman",
            Figure::Child => "child",
            Figure::Elder => "elder",
        }
    }
}

/// The people document, the showcase's own: which figure each villager is, the pace each kind
/// of figure starts with (`DECISIONS.md`, "Living Minds showcase, its art and its pace"), and
/// what falling ill multiplies a pace by.
struct People {
    /// Each named villager's figure.
    figures: Vec<(String, Figure)>,
    /// The pace a figure starts with, for the figures that have one.
    paces: Vec<(Figure, Pace)>,
    /// How far a figure's sleep leans, in hours of a day, for the figures that lean (routines
    /// build 5, "Elders early, children early"): before 0 toward morning.
    leans: Vec<(Figure, f64)>,
    ill: f32,
}

impl People {
    /// Reads the document, or panics saying what is wrong with it: the data is the showcase's own.
    fn parse(text: &str) -> People {
        let document = engine_core::json::parse(text)
            .unwrap_or_else(|error| panic!("the village's people document is wrong: {error:?}"));
        let number = |value: Option<&Json>, what: &str| -> f32 {
            match value {
                Some(Json::Number(text)) => text
                    .parse()
                    .unwrap_or_else(|_| panic!("the people document's {what} isn't a number")),
                _ => panic!("the people document has no number for {what}"),
            }
        };
        let mut people = People {
            figures: Vec::new(),
            paces: Vec::new(),
            leans: Vec::new(),
            ill: number(document.get("ill"), "ill"),
        };
        for figure in Figure::ALL {
            let names = document
                .get("figures")
                .and_then(|figures| figures.get(figure.name()))
                .and_then(Json::as_array)
                .unwrap_or_else(|| panic!("the people document lists no {}", figure.name()));
            for name in names {
                let name = name.as_str().expect("a villager's name");
                people.figures.push((name.to_owned(), figure));
            }
            if let Some(pace) = document
                .get("pace")
                .and_then(|paces| paces.get(figure.name()))
            {
                let of = |key: &str| number(pace.get(key), key);
                people.paces.push((
                    figure,
                    Pace::new(of("drives"), of("moods"), of("places"), of("memories")),
                ));
            }
            if let Some(lean) = document
                .get("sleep_lean_hours")
                .and_then(|leans| leans.get(figure.name()))
            {
                people
                    .leans
                    .push((figure, f64::from(number(Some(lean), "sleep_lean_hours"))));
            }
        }
        people
    }

    fn figure(&self, name: &str) -> Figure {
        let mut found = self.figures.iter().filter(|(named, _)| named == name);
        match (found.next(), found.next()) {
            (Some(&(_, figure)), None) => figure,
            (None, _) => panic!("the people document doesn't say which figure {name} is"),
            (Some(_), Some(_)) => panic!("the people document lists {name} twice"),
        }
    }

    /// How far a figure's sleep leans, in hours of a day: none unless the document says.
    fn lean_hours(&self, figure: Figure) -> f64 {
        self.leans
            .iter()
            .find(|(of, _)| *of == figure)
            .map_or(0.0, |&(_, hours)| hours)
    }

    /// The pace a figure starts with: steady unless the document gives it one.
    fn pace(&self, figure: Figure) -> Pace {
        self.paces
            .iter()
            .find(|(of, _)| *of == figure)
            .map_or(Pace::STEADY, |&(_, pace)| pace)
    }
}

/// One villager.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Villager {
    pub name: String,
    pub entity: Entity,
    pub figure: Figure,
}

/// How a villager is sleeping (routines build 4, "Hidden in its house"): in its house, where it
/// isn't drawn, or in the open, where it is drawn lying down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleeping {
    InItsHouse,
    InTheOpen,
}

/// Where a villager is, for drawing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// The region it is in.
    pub region: RegionId,
    /// If it is walking: the region it is walking to next, and how far along it is, from 0 to 1.
    pub toward: Option<(RegionId, f32)>,
}

/// What the village is doing, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub near: usize,
    pub mid: usize,
    pub far: usize,
    pub asleep: usize,
    pub undecided: usize,
    pub idle: usize,
    pub acting: usize,
    pub going: usize,
    /// Chats since the village began.
    pub chats: u64,
    /// Episodes held, over every villager.
    pub episodes: usize,
}

/// The village and the schedule that runs it.
pub struct Village {
    world: World,
    schedule: Schedule,
    villagers: Vec<Villager>,
    regions: Vec<String>,
    /// The region each villager was in after the last step, to count arrivals.
    last_regions: Vec<RegionId>,
    arrivals: Vec<u64>,
    wolf_attack: EventKindId,
    wolf: EntityNumber,
    mill: RegionId,
    attacks: u32,
    /// Game time, in sixtieths of a second, so it is exact however long the village runs.
    sixtieths: u64,
    /// How many sixtieths of a game second each step is: 1 is real time.
    speed: u32,
    steps: u64,
    /// Each villager's own pace when well, from the people document.
    own_pace: Vec<Pace>,
    /// Which villagers are ill.
    ill: Vec<bool>,
    /// What falling ill multiplies each of a pace's multipliers by.
    ill_pace: f32,
    /// The maps it stands on, by name, the village's first; none for the plan village.
    maps: Vec<(&'static str, Map)>,
    /// The player.
    player: Entity,
    /// The loud acts the player heard in the last [`SOUND_SECONDS`].
    sounds: Vec<Sound>,
}

/// How long a sound the player heard is kept, in game seconds (decided Nov 17, "A sound mark at
/// the door": "for a couple of seconds"; 2 is mine).
pub const SOUND_SECONDS: f64 = 2.0;

/// A loud act the player heard (the walkable village, map build 8; decided Nov 17, "A sound
/// mark at the door").
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// The map it is heard on: the one the player stood on.
    pub map: u8,
    /// Where on that map it is heard from, in tiles: the spot in the open, the doorway of the
    /// building it was in when walls are between, or the door between the maps.
    pub at: (f32, f32),
    /// The act, by its action in the affordances document.
    pub action: String,
    /// The game time it was heard, in seconds.
    pub seconds: f64,
}

/// The loud acts sent since the last step: where each was, how far it carries, and its action.
/// A resource [`listen`] fills and the village empties each step.
#[derive(Default)]
struct LoudActs(Vec<(u8, (f32, f32), Loud, String)>);

/// Notes each loud act sent: an event between two that its act is seen as, of a loud kind, with
/// a spot. Run after the minds hear, it changes nothing of theirs.
fn listen(
    kinds: Res<EventKinds>,
    affordances: Res<Affordances>,
    mut happened: MessageReader<Happened>,
    mut loud: ResMut<LoudActs>,
) {
    for event in happened.read() {
        let (Some(kind), Some(spot), Some(_)) = (event.kind, event.spot, event.apart[0]) else {
            continue;
        };
        let Some(carries) = kinds.get(kind).and_then(|listed| listed.loud) else {
            continue;
        };
        let action = affordances.all().iter().find(|affordance| {
            affordance
                .seen
                .as_ref()
                .and_then(|sight| sight.kind.as_ref())
                .and_then(|named| named.kind)
                == Some(kind)
        });
        if let Some(affordance) = action {
            loud.0
                .push((event.spot_map, spot, carries, affordance.action.clone()));
        }
    }
}

impl Village {
    /// The village at the start of its day. `seed` is its entropy's, so the same seed and the
    /// same actions give the same village.
    pub fn new(seed: u64) -> Village {
        Village::built(seed, false)
    }

    /// The village at the start of its day on its map and its four insides, with the player
    /// walking it (the walkable village, map build 8): its minds walk, see and hear on the map.
    pub fn on_maps(seed: u64) -> Village {
        Village::built(seed, true)
    }

    fn built(seed: u64, on_maps: bool) -> Village {
        let documents = if on_maps {
            map_documents()
        } else {
            documents()
        };
        let mut loaded = parsed("data", Loaded::parse(&documents));
        let maps = if on_maps { maps() } else { Vec::new() };
        if on_maps {
            let named: Vec<(&str, &Map)> = maps.iter().map(|(name, map)| (*name, map)).collect();
            if let Err(why) = loaded.on_maps(&named, EYES, PACE) {
                panic!("the village's maps don't fit its documents: {why}");
            }
        }
        let wolf_attack = loaded
            .events
            .kind("wolf_attack")
            .expect("the wolf attack's kind");
        let regions: Vec<String> = loaded
            .geography
            .regions()
            .iter()
            .map(|region| region.name.clone())
            .collect();
        let region = |name: &str| {
            loaded
                .geography
                .region(name)
                .expect("a region of the village")
        };
        let (mill, market) = (region("mill"), region("market"));
        let wolf = loaded.numbers.named("wolf").expect("the wolf");

        // The world, everything the start document names and the fifty minds, as any game's
        // documents are built (`engine_minds::setup`). One thread: fifty minds are far too few
        // to share out, and the stills must repeat.
        let settings = WorldSettings {
            step_hz: STEP_HZ,
            threads: Threads::Exactly(1),
            ..WorldSettings::default()
        };
        let Built { mut world, minds } = loaded
            .build(FixedEntropy::new(seed), &settings)
            .expect("a fixed source never fails");
        // The player the tiers are worked out from stands in the market; on the maps it walks the
        // village (map build 6), from the middle of the market's open ground.
        let player = world.spawn((Whereabouts(market), Player));
        if let Some(start) = world
            .resource::<Census>()
            .and_then(|census| census.ground())
            .and_then(|ground| ground.middle_of(market))
        {
            world.insert(player, Standing::new(start, (0.0, 1.0)));
            world.insert(player, PlayerControl::default());
        }

        let people = People::parse(include_str!("../data/people.json"));
        let villagers: Vec<Villager> = minds
            .into_iter()
            .map(|mind| Villager {
                figure: people.figure(&mind.name),
                name: mind.name,
                entity: mind.entity,
            })
            .collect();
        let last_regions = villagers
            .iter()
            .map(|villager| {
                loaded
                    .start
                    .home(&villager.name)
                    .expect("every mind has a home")
            })
            .collect();
        let arrivals = vec![0; regions.len()];

        // The elders and the children start with a pace of their own, given through `set_pace`.
        let own_pace: Vec<Pace> = villagers
            .iter()
            .map(|villager| people.pace(villager.figure))
            .collect();
        for (villager, &pace) in villagers.iter().zip(&own_pace) {
            if pace != Pace::STEADY {
                assert!(
                    set_pace(&mut world, villager.entity, pace),
                    "{} could not be given a pace",
                    villager.name
                );
            }
        }
        // The elders and the children lean toward morning (routines build 5), an hour of a day.
        let day_seconds = world
            .resource::<engine_minds::day::Day>()
            .map_or(3600.0, |day| day.seconds);
        for villager in &villagers {
            let hours = people.lean_hours(villager.figure);
            if let Some(sleep) = world.get_mut::<engine_minds::sleep::Sleep>(villager.entity)
                && hours != 0.0
            {
                *sleep = sleep.leaning_by(hours / 24.0 * day_seconds);
            }
        }
        let ill = vec![false; villagers.len()];
        // Each villager drew a personality trait from the engine's catalogue as it was built.
        for villager in &villagers {
            assert!(
                world.get::<Temperament>(villager.entity).is_some(),
                "{} was given no trait",
                villager.name
            );
        }

        // Living Minds' systems, one after another in the order each part's spec asks for.
        let mut schedule = Schedule::new();
        add_systems(&mut schedule);
        // On the maps, what the player hears (map build 8).
        if on_maps {
            world.insert_resource(LoudActs::default());
            schedule.add(listen.after("hear"));
        }
        if let Err(problems) = schedule.build(&mut world) {
            panic!("the village's schedule doesn't build: {problems:?}");
        }

        Village {
            world,
            schedule,
            villagers,
            regions,
            last_regions,
            arrivals,
            wolf_attack,
            wolf,
            mill,
            attacks: 0,
            sixtieths: 0,
            speed: 1,
            steps: 0,
            own_pace,
            ill,
            ill_pace: people.ill,
            maps,
            player,
            sounds: Vec::new(),
        }
    }

    /// The maps the village stands on, by name, the village's own first and then its four
    /// insides; none for the plan village.
    pub fn maps(&self) -> &[(&'static str, Map)] {
        &self.maps
    }

    /// The player: on the maps, the one who walks the village.
    pub fn player(&self) -> Entity {
        self.player
    }

    /// A villager's pace now, as the game has set it: its own, halved if it is ill. Steady for
    /// one with none. Its personality trait's multipliers are apart from this.
    pub fn pace(&self, villager: Entity) -> Pace {
        self.world
            .get::<Pace>(villager)
            .map_or(Pace::STEADY, |pace| {
                Pace::new(pace.drives(), pace.moods(), pace.places(), pace.memories())
            })
    }

    /// The name of a villager's personality trait, from the engine's catalogue.
    pub fn trait_of(&self, villager: Entity) -> Option<&str> {
        let which = self.world.get::<Temperament>(villager)?.which();
        Some(self.world.resource::<Catalogue>()?.get(which)?.name())
    }

    /// Whether a villager is ill.
    pub fn is_ill(&self, villager: Entity) -> bool {
        self.index_of(villager).is_some_and(|at| self.ill[at])
    }

    /// Makes a villager ill, or well again. An ill villager's drives, moods, fears of places and
    /// memories all fade at its own pace times the people document's `ill`. What had faded
    /// already stays as it is (`engine_minds::pace::set_pace`).
    pub fn set_ill(&mut self, villager: Entity, ill: bool) {
        let Some(at) = self.index_of(villager) else {
            return;
        };
        let own = self.own_pace[at];
        let by = if ill { self.ill_pace } else { 1.0 };
        let pace = Pace::new(
            own.drives() * by,
            own.moods() * by,
            own.places() * by,
            own.memories() * by,
        );
        if set_pace(&mut self.world, villager, pace) {
            self.ill[at] = ill;
        }
    }

    fn index_of(&self, villager: Entity) -> Option<usize> {
        self.villagers
            .iter()
            .position(|held| held.entity == villager)
    }

    /// One fixed step: game time moves on by the speed, every system runs, and arrivals are
    /// counted.
    pub fn step(&mut self) {
        self.steps += 1;
        self.sixtieths += u64::from(self.speed);
        let seconds = self.seconds();
        self.world
            .resource_mut::<GameTime>()
            .expect("the village's game time")
            .seconds = seconds;
        self.schedule.run(&mut self.world);
        self.hear_as_the_player(seconds);
        for (villager, last) in self.villagers.iter().zip(&mut self.last_regions) {
            let Some(now) = self.world.get::<Whereabouts>(villager.entity) else {
                continue;
            };
            if now.0 != *last {
                *last = now.0;
                self.arrivals[usize::from(now.0.0)] += 1;
            }
        }
    }

    /// The loud acts the player heard in the last [`SOUND_SECONDS`], oldest first. None for the
    /// plan village.
    pub fn sounds(&self) -> &[Sound] {
        &self.sounds
    }

    /// Hears the step's loud acts from where the player stands, and lets go of those heard
    /// [`SOUND_SECONDS`] ago or more.
    fn hear_as_the_player(&mut self, now: f64) {
        self.sounds
            .retain(|sound| now - sound.seconds < SOUND_SECONDS);
        let Some(loud) = self.world.resource_mut::<LoudActs>() else {
            return;
        };
        let sent = std::mem::take(&mut loud.0);
        for (map, spot, carries, action) in sent {
            if let Some((on, at)) = self.heard_from(map, spot, carries) {
                self.sounds.push(Sound {
                    map: on,
                    at,
                    action,
                    seconds: now,
                });
            }
        }
    }

    /// Where on the player's map a loud thing at `spot` on `map` is heard from, if the player
    /// hears it: by the minds' rule (`engine_minds::events::hear`), within its reach in the open
    /// and its reach through walls when something is between, or through the door between two
    /// maps. Heard behind a building's walls, it is heard from the building's doorway.
    fn heard_from(&self, map: u8, spot: (f32, f32), carries: Loud) -> Option<(u8, (f32, f32))> {
        let standing = self.world.get::<Standing>(self.player)?;
        let census = self.world.resource::<Census>()?;
        let here = standing.map();
        if map != here {
            let (far, clear) = census.heard_through(standing, (map, spot))?;
            let reach = if clear {
                carries.tiles
            } else {
                carries.through_walls
            };
            return (far <= reach)
                .then(|| census.doorway(here, map))
                .flatten()
                .map(|door| (here, door));
        }
        let ground = census.ground_of(here)?;
        let at = standing.at();
        let (across, down) = (spot.0 - at.0, spot.1 - at.1);
        let far = (across * across + down * down).sqrt();
        let clear = ground.clear_between(at, spot);
        let reach = if clear {
            carries.tiles
        } else {
            carries.through_walls
        };
        if far > reach {
            return None;
        }
        if clear {
            return Some((here, spot));
        }
        let cell = (spot.0.floor() as i64, spot.1.floor() as i64);
        let doorway = self.maps.get(usize::from(here)).and_then(|(_, map)| {
            map.things()
                .iter()
                .filter(|thing| thing.inside.is_some() && thing.inside_map.is_none())
                .find(|thing| {
                    cell.0 >= i64::from(thing.at.0)
                        && cell.1 >= i64::from(thing.at.1)
                        && cell.0 < i64::from(thing.at.0 + thing.size.0)
                        && cell.1 < i64::from(thing.at.1 + thing.size.1)
                })
                .and_then(doorway_of)
        });
        Some((here, doorway.unwrap_or(spot)))
    }

    /// A wolf attack at the mill, witnessed on the next step.
    pub fn wolf_attack(&mut self) {
        self.attacks += 1;
        self.world
            .send_message(Happened::of_kind(self.wolf_attack, self.mill).about(self.wolf));
    }

    /// How many wolf attacks there have been.
    pub fn attacks(&self) -> u32 {
        self.attacks
    }

    /// Game time, in seconds.
    pub fn seconds(&self) -> f64 {
        self.sixtieths as f64 / f64::from(STEP_HZ)
    }

    /// How many steps the village has taken.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// How many times faster than real time game time runs.
    pub fn speed(&self) -> u32 {
        self.speed
    }

    /// Sets how fast game time runs: 1 is real time, 0 holds it still.
    pub fn set_speed(&mut self, speed: u32) {
        self.speed = speed;
    }

    /// The villagers, in the start document's order.
    pub fn villagers(&self) -> &[Villager] {
        &self.villagers
    }

    /// The regions' names, in the geography's order.
    pub fn regions(&self) -> &[String] {
        &self.regions
    }

    /// A region by name. Panics on a name the village doesn't have.
    pub fn region(&self, name: &str) -> RegionId {
        let index = self
            .regions
            .iter()
            .position(|region| region == name)
            .unwrap_or_else(|| panic!("the village has no region called {name}"));
        RegionId(index as u8)
    }

    /// The village's roads: each link of its geography once, as the two regions it joins.
    pub fn roads(&self) -> Vec<(RegionId, RegionId)> {
        let Some(geography) = self.world.resource::<Geography>() else {
            return Vec::new();
        };
        let mut roads = Vec::new();
        for index in 0..self.regions.len() {
            let from = RegionId(index as u8);
            for link in geography.links(from) {
                // A link is listed from both its ends; keep the one from the lower region.
                if from.0 < link.to.0 {
                    roads.push((from, link.to));
                }
            }
        }
        roads
    }

    /// The world, for the inspector to read.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The world, for the showcase to give it what its drawing needs, such as where each region
    /// is on the map.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Where a villager is, and how far along a walk.
    pub fn place(&self, villager: Entity) -> Place {
        let region = self
            .world
            .get::<Whereabouts>(villager)
            .map_or(RegionId(0), |whereabouts| whereabouts.0);
        let toward = match self.world.get::<Intent>(villager).map(Intent::doing) {
            Some(Doing::Going {
                next,
                since,
                seconds,
                ..
            }) => {
                let along = if seconds > 0.0 {
                    ((self.seconds() - since) / seconds).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                Some((next, along as f32))
            }
            _ => None,
        };
        Place { region, toward }
    }

    /// How a villager is sleeping, if it is asleep (routines build 4): in its house, or in the
    /// open, sleeping out with no home or fallen asleep where it stood.
    pub fn sleeping(&self, villager: Entity) -> Option<Sleeping> {
        let sleep = self.world.get::<Sleep>(villager)?;
        if !sleep.asleep() {
            return None;
        }
        let in_its_house =
            !sleep.dropped() && matches!(self.world.get::<Home>(villager), Some(Home(Some(_))));
        Some(if in_its_house {
            Sleeping::InItsHouse
        } else {
            Sleeping::InTheOpen
        })
    }

    /// How a villager feels about a region now, from −1, frightened, to 1.
    pub fn feeling(&self, villager: Entity, region: RegionId) -> f32 {
        let Some(geography) = self.world.resource::<Geography>() else {
            return 0.0;
        };
        self.world
            .get::<PlaceFeelings>(villager)
            .map_or(0.0, |places| {
                places.feeling(region, geography.at(self.seconds()))
            })
    }

    /// The village's mean feeling about a region as of the last step, over every villager, one
    /// with no feeling about it counting as 0. Nothing if none has one.
    pub fn village_feeling(&self, region: RegionId) -> Option<f32> {
        self.world.resource::<VillageFeelings>()?.mean(region)
    }

    /// How many times a villager has arrived in a region since the village began.
    pub fn arrivals(&self, region: RegionId) -> u64 {
        self.arrivals[usize::from(region.0)]
    }

    pub fn summary(&self) -> Summary {
        let mut summary = Summary {
            chats: self
                .world
                .resource::<GossipTally>()
                .map_or(0, |tally| tally.chats),
            ..Summary::default()
        };
        for villager in &self.villagers {
            let entity = villager.entity;
            match self.world.get::<MindTier>(entity).and_then(MindTier::tier) {
                Some(Tier::Near) => summary.near += 1,
                Some(Tier::Mid) => summary.mid += 1,
                Some(Tier::Far) => summary.far += 1,
                None => {}
            }
            if self.world.is_asleep(entity) {
                summary.asleep += 1;
            }
            match self.world.get::<Intent>(entity).map(Intent::doing) {
                Some(Doing::Undecided) | None => summary.undecided += 1,
                Some(Doing::Idle { .. }) => summary.idle += 1,
                Some(Doing::Acting { .. }) => summary.acting += 1,
                Some(Doing::Going { .. }) => summary.going += 1,
            }
            summary.episodes += self.world.get::<Episodes>(entity).map_or(0, Episodes::len);
        }
        summary
    }
}

/// The middle of a building's doorway, in tiles: its door cell's middle, half a tile out through
/// the door.
fn doorway_of(building: &engine_map::Thing) -> Option<(f32, f32)> {
    let (x, y) = building.door_cell()?;
    let out = match building.inside?.side {
        engine_map::Side::North => (0.0, -0.5),
        engine_map::Side::South => (0.0, 0.5),
        engine_map::Side::West => (-0.5, 0.0),
        engine_map::Side::East => (0.5, 0.0),
    };
    Some((x as f32 + 0.5 + out.0, y as f32 + 0.5 + out.1))
}
