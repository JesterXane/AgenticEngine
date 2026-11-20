//! The routines demo's stills script (`DECISIONS.md`, Nov 18, "the routines demo document
//! (builds 1 to 5): A demo script of its own"): the player's walks, the keys it presses and the
//! steps that reach each still of the document that shows routines builds 1 to 5, on seed 1's
//! village on its maps at 120 times speed (two game seconds a step). The native stills and the
//! web page (`?routines_stage=<n>`) both play it, so they show the same moments; the map's own
//! script is unchanged. `tests/routines_script.rs` checks each still is what its caption says.

use engine_platform::input::ActionMap;

use crate::map_script::{MapAct, MapStage, Part, play_stage};
use crate::show::{Action, Control, Showcase};

/// Before John's house on the green (house 7).
pub const BY_JOHNS_HOUSE: (u32, u32) = (168, 30);

/// Beside where Walter, who has no home, sleeps out, by the mill.
pub const BY_WALTER: (u32, u32) = (119, 105);

/// On the grocer's doorstep (since Nov 19 the breakfast still is at the grocer: "Restate it on
/// the new timeline").
pub const AT_THE_GROCER: (u32, u32) = (185, 99);

/// The stages, in order.
pub const ROUTINES_STAGES: [MapStage; 7] = [
    MapStage {
        name: "01-the-plan-by-day",
        caption: "The plan by day, twenty game minutes in at 120 times speed: all fifty villagers awake, at the farm, the mill, the market, the green and the chapel, and in the insides (the kitchen, the taproom, the hall and the workshop).",
        parts: &[Part {
            acts: &[
                MapAct::Press(Control::Speed),
                MapAct::Press(Control::Speed),
                MapAct::Plan,
            ],
            steps: 600,
        }],
    },
    MapStage {
        name: "02-the-plan-at-night",
        caption: "Thirty game minutes later, at night: the dots of the 34 villagers asleep are greyed. Most sleep at the farm and the green, where most of the houses are, and the insides have all but emptied.",
        parts: &[Part {
            acts: &[],
            steps: 900,
        }],
    },
    MapStage {
        name: "03-a-sleepers-mind",
        caption: "On the map before John's house on the green (house 7), where John's household sleeps: Judith's mind opened, the panel saying Judith is sleeping in house_7, since 2,576 game seconds. Asleep in the house, Judith is not drawn.",
        parts: &[
            Part {
                acts: &[MapAct::Plan, MapAct::WalkTo(BY_JOHNS_HOUSE)],
                steps: 90,
            },
            Part {
                acts: &[MapAct::Open("judith")],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "04-sleeping-out",
        caption: "By the mill: Walter, who has no home, sleeps out at the middle of the place he is usually found in, drawn lying on his side on the boards by the river.",
        parts: &[Part {
            acts: &[MapAct::Press(Control::Close), MapAct::WalkTo(BY_WALTER)],
            steps: 90,
        }],
    },
    MapStage {
        name: "05-the-mill-asleep",
        caption: "Tab shows the plan again: at the mill Tabitha and Walter are asleep, greyed, and Edmund, Ellen, John and Thomas awake.",
        parts: &[Part {
            acts: &[MapAct::Plan],
            steps: 1,
        }],
    },
    MapStage {
        name: "06-the-wolf-wakes-the-mill",
        caption: "The wolf at the mill: everyone there takes fright, Tabitha and Walter in their sleep, and the event wakes them; sixteen game seconds on, the four still at the mill are awake and red with fear, and 8 of 50 fear the mill.",
        parts: &[Part {
            acts: &[MapAct::Press(Control::Wolf)],
            steps: 8,
        }],
    },
    MapStage {
        name: "07-breakfast",
        caption: "The next morning, just after dawn at the hour: on the grocer's doorstep, the bakery a few steps west; Isaac's mind opened, the panel saying Isaac is eating at the bakery.",
        parts: &[
            Part {
                acts: &[MapAct::Plan, MapAct::WalkTo(AT_THE_GROCER)],
                steps: 180,
            },
            Part {
                acts: &[MapAct::Open("isaac")],
                steps: 2,
            },
        ],
    },
];

/// Plays the showcase from the stage before to stage `index`. Called for each stage in turn,
/// starting from a new showcase on the maps and [`crate::map_script::keys`].
pub fn play_to(showcase: &mut Showcase, keys: &mut ActionMap<Action>, index: usize) {
    play_stage(showcase, keys, &ROUTINES_STAGES[index]);
}
