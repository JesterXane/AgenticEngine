//! Build 8's demo stills script (`DECISIONS.md`, Nov 19, "build 8's demo document": "One per
//! kind, plus word", "Seed 1 as it plays"; Nov 30, "Contest set by hand" and "The green, then the
//! chapel"): the player's walks, the keys it presses and the steps that reach each still of
//! the document that shows the gatherings, on seed 1's village on its maps at 120 times speed
//! (two game seconds a step). Everything happens of itself but the contest, which the script
//! sets by hand. The native stills and the web page (`?gatherings_stage=<n>`) both play it.
//! `tests/gatherings_script.rs` checks each still is what its caption says.

use engine_platform::input::ActionMap;

use crate::map_script::{MapAct, MapStage, Part, play_stage};
use crate::show::{Action, Control, Showcase};

/// The middle of the green.
pub const ON_THE_GREEN: (u32, u32) = (163, 37);

/// The middle of the chapel's ground.
pub const AT_THE_CHAPEL: (u32, u32) = (225, 35);

/// The stages, in order.
pub const GATHERINGS_STAGES: [MapStage; 8] = [
    MapStage {
        name: "01-planning",
        caption: "Fourteen game seconds in, at 120 times speed, on the market: Ralph's mind opened, the panel saying Ralph is planning a market (plan_market), the first gathering a villager plans in seed 1's village. It is set for three game-days on, in the morning, at the market.",
        parts: &[
            Part {
                acts: &[MapAct::Press(Control::Speed), MapAct::Press(Control::Speed)],
                steps: 6,
            },
            Part {
                acts: &[MapAct::Open("ralph")],
                steps: 1,
            },
        ],
    },
    MapStage {
        name: "02-word",
        caption: "Seventy game seconds later: Mabel's mind opened, eating at the bakery, the panel listing Ralph's market, at the market from 10,783 to 11,700 game seconds. Word of it passes in chats: four villagers know of it now, and all fifty by 838 game seconds.",
        parts: &[
            Part {
                acts: &[MapAct::Press(Control::Close)],
                steps: 33,
            },
            Part {
                acts: &[MapAct::Open("mabel")],
                steps: 1,
            },
        ],
    },
    MapStage {
        name: "03-market",
        caption: "Day 3's morning at the market, Ralph's market under way: 27 villagers there, Joan, Kit, Martha, Nan and Ralph keeping stalls and Peter and Rose buying. Peter's mind opened, buying from Nan.",
        parts: &[
            Part {
                acts: &[MapAct::Press(Control::Close)],
                steps: 5440,
            },
            Part {
                acts: &[MapAct::Open("peter")],
                steps: 1,
            },
        ],
    },
    MapStage {
        name: "04-the-plan",
        caption: "Tab shows the plan during the market: the villagers' dots drawn to the market, where 27 of the 50 are.",
        parts: &[Part {
            acts: &[MapAct::Plan],
            steps: 1,
        }],
    },
    MapStage {
        name: "05-celebration",
        caption: "Day 10's evening on the green: the celebration on the village's calendar, every 30 game-days from day 10, with 35 villagers on the green.",
        parts: &[
            Part {
                acts: &[MapAct::Plan, MapAct::Press(Control::Close)],
                steps: 13016,
            },
            Part {
                acts: &[MapAct::WalkTo(ON_THE_GREEN)],
                steps: 650,
            },
        ],
    },
    MapStage {
        name: "06-parade-on-the-green",
        caption: "Day 13's afternoon on the green: Ned's parade, planned three game-days before, starting its route of the green, the ford, the wood, the chapel and the green again. Twelve are there and Judith, Luke and Margery march; Margery's mind opened, marching, with memories of watching and marching.",
        parts: &[
            Part {
                acts: &[],
                steps: 4769,
            },
            Part {
                acts: &[MapAct::Open("margery")],
                steps: 1,
            },
        ],
    },
    MapStage {
        name: "07-parade-at-the-chapel",
        caption: "The parade at its fourth stop, the chapel: Judith, Luke and Margery have marched with it from the green, and Ralph has fallen in, his mind opened, marching; eight are there. Its stops at the ford and the wood were thin, at most four and seven there.",
        parts: &[
            Part {
                acts: &[MapAct::Press(Control::Close), MapAct::WalkTo(AT_THE_CHAPEL)],
                steps: 301,
            },
            Part {
                acts: &[MapAct::Open("ralph")],
                steps: 1,
            },
        ],
    },
    MapStage {
        name: "08-contest",
        caption: "A contest on the green set by hand for this still, hosted by Ned (the village held none of itself in its first 40 game-days): Ned, Patience and Martha entered, and as it ended, with 19 on the green, Martha, the best suited by rest, food and boldness, won. Martha's mind opened, with the memory of winning.",
        parts: &[
            Part {
                acts: &[
                    MapAct::Press(Control::Close),
                    MapAct::WalkTo(ON_THE_GREEN),
                    MapAct::SetGathering {
                        kind: "contest",
                        at: "green",
                        host: "ned",
                        starts_in: 600,
                        lasts: 900,
                    },
                ],
                steps: 759,
            },
            Part {
                acts: &[MapAct::Open("martha")],
                steps: 1,
            },
        ],
    },
];

/// Plays the showcase from the stage before to stage `index`. Called for each stage in turn,
/// starting from a new showcase on the maps and [`crate::map_script::keys`].
pub fn play_to(showcase: &mut Showcase, keys: &mut ActionMap<Action>, index: usize) {
    play_stage(showcase, keys, &GATHERINGS_STAGES[index]);
}
