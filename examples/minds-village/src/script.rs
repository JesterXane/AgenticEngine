//! The showcase's script: the button presses and the steps that reach each of the demo
//! document's stills. The native stills and the web page both play it, so they show the same
//! moments.
//!
//! The villagers it opens are seed 1's: who sees the attack and what trait each drew are fixed
//! by the seed, and `tests/script.rs` checks each is what its caption says.

use crate::show::{Control, Showcase};

/// One thing the script does before a stage's steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Presses a button.
    Press(Control),
    /// Opens a villager by name, as the previous and next buttons would in several presses.
    Open(&'static str),
}

/// One still: what is done once the stage before is reached, and how many steps then pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    /// The still's file name, without its ending.
    pub name: &'static str,
    /// What the still shows.
    pub caption: &'static str,
    pub acts: &'static [Act],
    pub steps: u64,
}

/// The stages, in order. The village runs at eight times speed until the last three, so a game
/// minute is 450 steps; at 120 times a game hour is 1,800.
pub const STAGES: [Stage; 10] = [
    Stage {
        name: "01-an-ordinary-day",
        caption: "Four game minutes in. Farm folk eat at the market and market folk work the farm, and the short way between is through the mill.",
        acts: &[Act::Press(Control::Speed)],
        steps: 1_800,
    },
    Stage {
        name: "02-the-wolf",
        caption: "Six game seconds after a wolf attack at the mill. The villagers who saw it fear the mill, and the map shows it.",
        acts: &[Act::Press(Control::Wolf)],
        steps: 45,
    },
    Stage {
        name: "03-a-fearless-witness",
        caption: "Dorothy saw the wolf. The trait she drew is fearless, which halves the fright an event gives her: her feeling about the mill is about half what the event carries, and her memory records the attack as half as frightening.",
        acts: &[Act::Open("dorothy")],
        steps: 2,
    },
    Stage {
        name: "04-a-fearful-witness",
        caption: "Thomas saw the same wolf. His trait, hapless, doubles the fright: he is as afraid of the mill as a villager can be.",
        acts: &[Act::Open("thomas")],
        steps: 2,
    },
    Stage {
        name: "05-the-news-spreads",
        caption: "Two game minutes after the attack. Most of the village has heard, and fears the mill. Those who saw it are hardly talked down. Joan, a witness, was made ill with the button just after the attack.",
        acts: &[
            Act::Open("joan"),
            Act::Press(Control::Ill),
            Act::Press(Control::Close),
        ],
        steps: 900,
    },
    Stage {
        name: "06-an-elders-mind",
        caption: "Alice, an elder who saw the wolf, in the inspector: the pace the showcase's data gives elders (moods, fears of places and memories at half pace), her trait, her feelings, what she knows, her last choices and their chances. The map now shows her own feelings about each place.",
        acts: &[Act::Open("alice")],
        steps: 2,
    },
    Stage {
        name: "07-the-long-way-round",
        caption: "Six game minutes after the attack. Far fewer walk through the mill, and some now go the long way round by the ford, which nobody did before.",
        acts: &[Act::Press(Control::Close)],
        steps: 1_800,
    },
    Stage {
        name: "08-an-ill-witness-an-hour-on",
        caption: "A game hour of fast-forward later. Joan, ill since the attack, fades at half pace: her memory of the wolf is still strong.",
        acts: &[Act::Press(Control::Speed), Act::Open("joan")],
        steps: 1_800,
    },
    Stage {
        name: "09-a-well-witness-an-hour-on",
        caption: "The same moment for Tabitha, who saw the same attack and stayed well. Her trait treats memories much as Joan's does, and her memory of the wolf has faded to a fraction of Joan's.",
        acts: &[Act::Open("tabitha")],
        steps: 2,
    },
    Stage {
        name: "10-the-fear-fades",
        caption: "Three game hours after the attack. The fear has faded and the mill is busy again.",
        acts: &[Act::Press(Control::Close)],
        steps: 3_600,
    },
];

/// Does one of the script's acts.
pub fn perform(showcase: &mut Showcase, act: Act) {
    match act {
        Act::Press(control) => showcase.act(control),
        Act::Open(name) => {
            assert!(
                showcase.open_named(name),
                "the script opens {name}, who isn't in the village"
            );
        }
    }
}

/// Plays the showcase from the stage before to stage `index`: its acts, then its steps.
/// Called for each stage in turn, starting from a new showcase.
pub fn play_to(showcase: &mut Showcase, index: usize) {
    let stage = &STAGES[index];
    for &act in stage.acts {
        perform(showcase, act);
    }
    for _ in 0..stage.steps {
        showcase.step_alone();
    }
}
