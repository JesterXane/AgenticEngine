//! The showcase's script: the button presses and the steps that reach each of the demo
//! document's stills. The native stills and the web page both play it, so they show the same
//! moments.

use crate::show::{Control, Showcase};

/// One still: what is pressed once the stage before is reached, and how many steps then pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    /// The still's file name, without its ending.
    pub name: &'static str,
    /// What the still shows.
    pub caption: &'static str,
    pub presses: &'static [Control],
    pub steps: u64,
}

/// The stages, in order. The village runs at eight times speed until the last, so a game minute
/// is 450 steps.
pub const STAGES: [Stage; 6] = [
    Stage {
        name: "1-an-ordinary-day",
        caption: "Four game minutes in. Farm folk eat at the market and market folk work the farm, and the short way between is through the mill.",
        presses: &[Control::Speed],
        steps: 1_800,
    },
    Stage {
        name: "2-the-wolf",
        caption: "Six game seconds after a wolf attack at the mill. The villagers who saw it fear the mill, and the map shows it.",
        presses: &[Control::Wolf],
        steps: 45,
    },
    Stage {
        name: "3-the-news-spreads",
        caption: "Two game minutes after the attack. Most of the village has heard, and fears the mill. Those who saw it are hardly talked down.",
        presses: &[],
        steps: 900,
    },
    Stage {
        name: "4-a-mind-open",
        caption: "One villager's mind in the inspector: her feelings, what she knows, her last choices and their chances. The map now shows her own feelings about each place.",
        presses: &[Control::Next],
        steps: 2,
    },
    Stage {
        name: "5-the-long-way-round",
        caption: "Six game minutes after the attack. Far fewer walk through the mill, and some now go the long way round by the ford, which nobody did before.",
        presses: &[Control::Close],
        steps: 1_800,
    },
    Stage {
        name: "6-the-fear-fades",
        caption: "Three game hours of fast-forward later. The fear has faded and the mill is busy again.",
        presses: &[Control::Speed],
        steps: 5_400,
    },
];

/// Plays the showcase from the stage before to stage `index`: its presses, then its steps.
/// Called for each stage in turn, starting from a new showcase.
pub fn play_to(showcase: &mut Showcase, index: usize) {
    let stage = &STAGES[index];
    for &press in stage.presses {
        showcase.act(press);
    }
    for _ in 0..stage.steps {
        showcase.step_alone();
    }
}
