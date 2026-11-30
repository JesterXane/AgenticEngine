//! The map's stills script (the walkable village, map build 8; `DECISIONS.md`, Nov 16, "the
//! village on the map": "A new script on the map"): the player's walks, the keys it presses
//! and the steps that reach each of the map demo's stills, from the village from the player's
//! view to the plan by Tab. The native stills and the web page both play it, so they show the
//! same moments.
//!
//! One pass over seed 1's village on its maps. Each still is reached by a few parts, each some
//! acts and then some steps. The villagers it opens and the moments it stops at are seed 1's,
//! and `tests/map_script.rs` checks each is what its caption says.

use engine_platform::input::{ActionMap, InputEvent, Key};

use crate::show::{Action, Control, Showcase, bind_map_keys};

/// One thing the script does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapAct {
    /// Presses a button.
    Press(Control),
    /// Opens a villager by name.
    Open(&'static str),
    /// Walks the player to a cell of the map it is on, as a click there does.
    WalkTo((u32, u32)),
    /// Presses E: a door beside the player opens or shuts.
    Door,
    /// Presses Tab: the plan shows, or the map again.
    Plan,
    /// Holds a key down, as a person does, until it is let go: the arrows walk the player.
    Hold(Key),
    /// Lets a held key go.
    Let(Key),
    /// Sets a gathering by hand (build 8's demo, Nov 30, "Contest set by hand"): of `kind`, at
    /// the place `at`, hosted by the villager `host`, starting `starts_in` game seconds on and
    /// lasting `lasts`. It is public, and its host knows of it; word passes as for any other.
    SetGathering {
        kind: &'static str,
        at: &'static str,
        host: &'static str,
        starts_in: u32,
        lasts: u32,
    },
}

/// Some acts, and then some steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub acts: &'static [MapAct],
    pub steps: u64,
}

/// One still: the parts that reach it from the stage before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapStage {
    /// The still's file name, without its ending.
    pub name: &'static str,
    /// What the still shows.
    pub caption: &'static str,
    pub parts: &'static [Part],
}

/// In the open by the mill.
pub const BY_THE_MILL: (u32, u32) = (96, 95);

/// Outside the inn's door: the cell in front of it.
pub const INN_STEP: (u32, u32) = (155, 32);

/// North of the market, below the way to the chapel.
pub const NORTH_OF_THE_MARKET: (u32, u32) = (192, 52);

/// The stages, in order. The village runs at eight times speed: a game second is 7.5 steps. Since Nov 18
/// only the walk, entering the inn and the plan: stills 3 to 6 are dropped until build 13 redoes
/// the stills ("Keep 1, 2 and 7 only"), and the kept ones keep their names.
pub const MAP_STAGES: [MapStage; 3] = [
    MapStage {
        name: "01-walking",
        caption: "A minute and sixteen game seconds in, at eight times speed: the traveller, the player's figure, seen from behind as it walks north beside the river (the teal) on its way from the mill to the inn. The grass, the river and the figure are pixel art from the owner's keeps (map build 7). The notes along the bottom, on their dark band, give the keys.",
        parts: &[
            // By the mill, and on toward the inn.
            Part {
                acts: &[MapAct::Press(Control::Speed), MapAct::WalkTo(BY_THE_MILL)],
                steps: 420,
            },
            Part {
                acts: &[MapAct::WalkTo(INN_STEP)],
                steps: 150,
            },
        ],
    },
    MapStage {
        name: "02-into-the-inn",
        caption: "Into the inn, at 2:20: the player walked to the inn's door and in through it, onto the inn's own map, the taproom, with a plank floor and its tables and stools drawn from the owner's keeps. The gap in the pale wall along the bottom, below the traveller, is the entrance. The view shows only the map the player stands on.",
        parts: &[
            // On to the step in front of the inn's door, then in through it with the up key and a
            // little way into the room.
            Part {
                acts: &[MapAct::WalkTo(INN_STEP)],
                steps: 472,
            },
            Part {
                acts: &[MapAct::Hold(Key::ArrowUp)],
                steps: 10,
            },
            Part {
                acts: &[MapAct::Let(Key::ArrowUp)],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "07-the-plan",
        caption: "Tab shows the plan: every place in the village, the inn's taproom and the three other insides among them, with the roads between, and the villagers in their places or on the roads between. Tab again shows the map.",
        parts: &[Part {
            acts: &[MapAct::Plan],
            steps: 2,
        }],
    },
];

/// The keys as the script holds them, bound as the window binds them.
pub fn keys() -> ActionMap<Action> {
    let mut keys = ActionMap::new();
    bind_map_keys(&mut keys);
    keys
}

/// Does one of the script's acts, with the keys it holds.
pub fn perform(showcase: &mut Showcase, keys: &mut ActionMap<Action>, act: MapAct) {
    match act {
        MapAct::Press(control) => showcase.act(control),
        MapAct::Open(name) => {
            assert!(
                showcase.open_named(name),
                "the script opens {name}, who isn't in the village"
            );
        }
        MapAct::WalkTo(cell) => showcase.walk_to(cell),
        MapAct::Door => showcase.press_door(),
        MapAct::Plan => showcase.press_plan(),
        MapAct::Hold(key) => keys.handle(InputEvent::KeyDown { key, repeat: false }),
        MapAct::Let(key) => keys.handle(InputEvent::KeyUp { key }),
        MapAct::SetGathering {
            kind,
            at,
            host,
            starts_in,
            lasts,
        } => set_gathering(showcase, kind, at, host, starts_in, lasts),
    }
}

/// Sets a gathering by hand, as [`MapAct::SetGathering`] says.
fn set_gathering(
    showcase: &mut Showcase,
    kind: &str,
    at: &str,
    host: &str,
    starts_in: u32,
    lasts: u32,
) {
    use engine_minds::gatherings::{Gatherings, KnownGatherings};
    let village = showcase.village_mut();
    let now = village.seconds();
    let region = village.region(at);
    let host = village
        .villagers()
        .iter()
        .find(|villager| villager.name == host)
        .unwrap_or_else(|| {
            panic!("the script sets a gathering hosted by {host}, who isn't in the village")
        })
        .entity;
    let world = village.world_mut();
    let gatherings = world
        .resource_mut::<Gatherings>()
        .expect("the village has gatherings");
    let kind = gatherings
        .kinds()
        .iter()
        .position(|known| known.name == kind)
        .unwrap_or_else(|| panic!("the script sets a {kind}, which isn't a kind of gathering"));
    let starts = now + f64::from(starts_in);
    let id = gatherings.schedule(
        kind,
        region,
        host,
        true,
        (starts, starts + f64::from(lasts)),
        Vec::new(),
    );
    if let Some(known) = world.get_mut::<KnownGatherings>(host) {
        known.learn(id, starts, false);
    }
}

/// Plays the showcase from the stage before to stage `index`: each part's acts, then its steps.
/// Called for each stage in turn, starting from a new showcase on the maps and [`keys`].
pub fn play_to(showcase: &mut Showcase, keys: &mut ActionMap<Action>, index: usize) {
    play_stage(showcase, keys, &MAP_STAGES[index]);
}

/// Plays one stage of a script on the maps, this one's or another's: each part's acts, then its
/// steps.
pub fn play_stage(showcase: &mut Showcase, keys: &mut ActionMap<Action>, stage: &MapStage) {
    for part in stage.parts {
        for &act in part.acts {
            perform(showcase, keys, act);
        }
        for _ in 0..part.steps {
            showcase.step(&keys.take_step());
        }
    }
}
