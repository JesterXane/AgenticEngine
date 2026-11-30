//! Build 8's demo stills script (`DECISIONS.md`, Nov 19, "build 8's demo document": "One per
//! kind, plus word", "Seed 1 as it plays"; Nov 30, "Contest set by hand", "The green, then the
//! chapel", "All in the plan view"): the keys it presses and the steps that reach each still of
//! the document that shows the gatherings, on seed 1's village on its maps at 120 times speed
//! (two game seconds a step), in the plan view, the player standing still. Everything happens
//! of itself but the contest, which the script sets by hand. The native stills and the web page
//! (`?gatherings_stage=<n>`) both play it. `tests/gatherings_script.rs` checks each still is
//! what its caption says.

use engine_platform::input::ActionMap;

use crate::map_script::{MapAct, MapStage, Part, play_stage};
use crate::show::{Action, Control, Showcase};

/// The stages, in order.
pub const GATHERINGS_STAGES: [MapStage; 8] = [
    MapStage {
        name: "01-planning",
        caption: "Thirty-eight game seconds in, at 120 times speed, the plan: Ralph's mind opened, the panel saying Ralph is planning a market (plan_market). Luke is planning a parade at the same time, but Ralph finishes first, and with one planned nobody may plan another for now, so Luke's comes to nothing.",
        parts: &[
            Part {
                acts: &[
                    MapAct::Press(Control::Speed),
                    MapAct::Press(Control::Speed),
                    MapAct::Plan,
                ],
                steps: 17,
            },
            Part {
                acts: &[MapAct::Open("ralph")],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "02-word",
        caption: "Forty-six game seconds later: Mabel's mind opened, the panel saying a meal at the bakery was just reported failed and listing Ralph's market, at the market from 10,783 to 11,700 game seconds, three game-days on. Word of it passes in chats: four villagers know of it now, and all fifty by 838 game seconds.",
        parts: &[
            Part {
                acts: &[MapAct::Press(Control::Close)],
                steps: 21,
            },
            Part {
                acts: &[MapAct::Open("mabel")],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "03-market",
        caption: "Day 3's morning, Ralph's market under way: 26 villagers at the market, Joan, Kit, Martha, Nan and Ralph keeping stalls and Peter and Rose buying. Peter's mind opened, buying from Nan.",
        parts: &[
            Part {
                acts: &[MapAct::Press(Control::Close)],
                steps: 5437,
            },
            Part {
                acts: &[MapAct::Open("peter")],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "04-the-plan",
        caption: "Four game seconds later, with nobody open: the plan drawn to the market, where 27 of the 50 are.",
        parts: &[Part {
            acts: &[MapAct::Press(Control::Close)],
            steps: 2,
        }],
    },
    MapStage {
        name: "05-celebration",
        caption: "Day 10's evening: the celebration on the village's calendar, every 30 game-days from day 10, on the green, with 34 villagers there.",
        parts: &[Part {
            acts: &[],
            steps: 13717,
        }],
    },
    MapStage {
        name: "06-parade-on-the-green",
        caption: "Day 13's afternoon: Ned's parade, planned three game-days before, at the first stop of its route, the green, then the ford, the wood, the chapel and the green again. Eleven are on the green, and Ned, Cicely and Winifred march. Ned's mind opened, marching and hosting it.",
        parts: &[
            Part {
                acts: &[],
                steps: 4719,
            },
            Part {
                acts: &[MapAct::Open("ned")],
                steps: 2,
            },
        ],
    },
    MapStage {
        name: "07-parade-at-the-chapel",
        caption: "The parade at its fourth stop, the chapel, with 16 there: Ned has marched it the whole way, and Winifred, who marched from the green, is here too. Its stops at the ford and the wood were thin, at most two and four there.",
        parts: &[Part {
            acts: &[],
            steps: 309,
        }],
    },
    MapStage {
        name: "08-contest",
        caption: "A contest on the green set by hand for this still, hosted by Ned (the village held none of itself in its first 40 game-days): Patience, Barnaby and Wat entered, and as it ended Barnaby, the best suited by rest, food and boldness, won, with 19 on the green. Barnaby's mind opened, with the memory of winning.",
        parts: &[
            Part {
                acts: &[
                    MapAct::Press(Control::Close),
                    MapAct::SetGathering {
                        kind: "contest",
                        at: "green",
                        host: "ned",
                        starts_in: 600,
                        lasts: 900,
                    },
                ],
                steps: 750,
            },
            Part {
                acts: &[MapAct::Open("barnaby")],
                steps: 2,
            },
        ],
    },
];

/// Plays the showcase from the stage before to stage `index`. Called for each stage in turn,
/// starting from a new showcase on the maps and [`crate::map_script::keys`].
pub fn play_to(showcase: &mut Showcase, keys: &mut ActionMap<Action>, index: usize) {
    play_stage(showcase, keys, &GATHERINGS_STAGES[index]);
}
