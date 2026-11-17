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

/// In the open between the market and the green, away from the inn.
pub const AWAY: (u32, u32) = (122, 72);

/// Three tiles out from the inn's door.
pub const BY_THE_INN: (u32, u32) = (155, 35);

/// North of the market, below the way to the chapel.
pub const NORTH_OF_THE_MARKET: (u32, u32) = (192, 52);

/// The stages, in order. The village runs at eight times speed: a game second is 7.5 steps.
pub const MAP_STAGES: [MapStage; 8] = [
    MapStage {
        name: "01-walking",
        caption: "A minute and sixteen game seconds in, at eight times speed. The traveller, the player's figure, walks north beside the river on its way to the inn, having come by the mill; its walk is four frames for each way it can face. The arrow keys or WASD walk it, and so does a click on the ground. The ground and the buildings are in plain colours until the art.",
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
        caption: "Into the inn, at 2:17. John had been idling on the cell in front of its door, and the player waited until he moved on; then the up key walked it into the door and through, onto the inn's own map, the taproom. The view shows only the map the player stands on.",
        parts: &[
            // On to the inn's door, once John, idling in front of it, has moved on; in through it
            // with the up key.
            Part {
                acts: &[],
                steps: 448,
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
        name: "03-seen-through-a-doorway",
        caption: "Eighteen game seconds later, Simon comes in from the green through the inn's door behind the player and stands on the taproom's doorway. He has come to warm up at the hearth.",
        parts: &[Part {
            acts: &[],
            steps: 138,
        }],
    },
    MapStage {
        name: "04-a-mind-opened",
        caption: "Two seconds on, Simon's mind, opened as a click on him opens it, with the ring round him. His panel says he is warming up at the taproom's hearth, which he chose with a chance of 28% among the 12 things open to him, and that his warmth is 0.67 of full: warmth falls only out of doors.",
        parts: &[
            Part {
                acts: &[],
                steps: 10,
            },
            Part {
                acts: &[MapAct::Open("simon")],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "05-a-door-shut",
        caption: "Five game seconds later, outside. The player walked back out through the door and pressed E on the cell in front of it: the inn's door is shut, drawn across the doorway behind the traveller.",
        parts: &[
            // Out of the inn by its door, back to the cell in front of it, and E.
            Part {
                acts: &[MapAct::Press(Control::Close), MapAct::Hold(Key::ArrowDown)],
                steps: 12,
            },
            Part {
                acts: &[MapAct::Let(Key::ArrowDown), MapAct::WalkTo(INN_STEP)],
                steps: 20,
            },
            Part {
                acts: &[MapAct::Door],
                steps: 8,
            },
        ],
    },
    MapStage {
        name: "06-a-quarrel-heard-out-of-sight",
        caption: "An hour on, at 1:07:07. Inside the inn, by the hearth, Winifred has quarrelled with Hester. The player stands three tiles out from the inn's door and cannot see in, but hears it: the red ring on the inn's doorstep is where the sound reaches the player from, in a quarrel's colour, for two game seconds. A villager had opened the door again since. Clement walks by below.",
        parts: &[
            // Away from the inn for most of an hour, then back to stand by its door.
            Part {
                acts: &[MapAct::WalkTo(AWAY)],
                steps: 28_330,
            },
            Part {
                acts: &[MapAct::WalkTo(BY_THE_INN)],
                steps: 654,
            },
        ],
    },
    MapStage {
        name: "07-the-village",
        caption: "Nearly three game minutes later, north of the market. Hester, Kit, Lettice and Thomas are talking with one another and with Faith (a talk draws no line), and Clement and Rose are on their way to the green.",
        parts: &[
            // A while by the inn, then up the way north of the market, where several are about.
            Part {
                acts: &[],
                steps: 900,
            },
            Part {
                acts: &[MapAct::WalkTo(NORTH_OF_THE_MARKET)],
                steps: 352,
            },
        ],
    },
    MapStage {
        name: "08-the-plan",
        caption: "Tab shows the plan: every place in the village and the roads between, each villager drawn in the place it is in, the four insides among the places. Tab again shows the map.",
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
    }
}

/// Plays the showcase from the stage before to stage `index`: each part's acts, then its steps.
/// Called for each stage in turn, starting from a new showcase on the maps and [`keys`].
pub fn play_to(showcase: &mut Showcase, keys: &mut ActionMap<Action>, index: usize) {
    for part in MAP_STAGES[index].parts {
        for &act in part.acts {
            perform(showcase, keys, act);
        }
        for _ in 0..part.steps {
            showcase.step(&keys.take_step());
        }
    }
}
