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
        caption: "Four game minutes in. Villagers go about their day between the farm, the market and the other places, and the short way between the farm and the market is through the mill. The note under the map counts arrivals: none yet at the ford, the long way round.",
        acts: &[Act::Press(Control::Speed)],
        steps: 1_800,
    },
    Stage {
        name: "02-the-wolf",
        caption: "Six game seconds after a wolf attack at the mill. The thirteen villagers who saw it are reddened, the more the more they fear the mill; four of them were leaving as it came, and are drawn on the roads out or in the next place. The mill's wash is lighter here than in the fifth and seventh stills: it is the whole village's mean feeling, and thirteen of fifty fear the mill so far. The figures at the mill that are not reddened were not there when the wolf came.",
        acts: &[Act::Press(Control::Wolf)],
        steps: 45,
    },
    Stage {
        name: "03-a-fearless-witness",
        caption: "Dorothy saw the wolf. The trait she drew is fearless, which halves what a frightening event does to her feeling about its place: her memory records the attack as half as frightening as the event is (the panel's \"felt -0.45\"; the event carries 0.9, which the panel doesn't show). Her mood when it came counts as well: cheer dulls a fright, and she was about half cheerful, which took a quarter off again, to -0.34. In the six seconds since, talk with someone more frightened has raised her fear to the panel's -0.41, still less than half of Thomas's in the next still, and her figure is paler than his. Her mood, afraid, is higher than his all the same, about 0.65 against 0.53: he was the more cheerful of the two when the wolf came, and neither trait changes how far a mood swings. With a villager open, the wash shows that villager's own feeling about each place, not the village's.",
        acts: &[Act::Open("dorothy")],
        steps: 2,
    },
    Stage {
        name: "04-a-fearful-witness",
        caption: "Thomas saw the same wolf. His trait, hapless, doubles the fright: he fears the mill as much as a villager can, and his figure is fully red.",
        acts: &[Act::Open("thomas")],
        steps: 2,
    },
    Stage {
        name: "05-the-news-spreads",
        caption: "Two game minutes after the attack. All fifty now fear the mill at least a little, as the status line counts; the less red a figure, the less it does. The mill's wash is deeper than in the second still, now that the fear is in every head. Those who saw it are hardly talked down.",
        acts: &[
            Act::Open("joan"),
            Act::Press(Control::Ill),
            Act::Press(Control::Close),
        ],
        steps: 900,
    },
    Stage {
        name: "06-an-elders-mind",
        caption: "Alice, an elder who saw the wolf, in the inspector: the pace the showcase's data gives elders (moods, fears of places and memories fade at half pace), her trait, her feelings, what she knows, her last choices and their chances. With a villager open the wash shows her own feeling about each place, which for the mill is close to the village's.",
        acts: &[Act::Open("alice")],
        steps: 2,
    },
    Stage {
        name: "07-the-long-way-round",
        caption: "Six game minutes after the attack. The note under the map counts arrivals before the wolf and since: nobody went by the ford, the long way round, before the wolf, and seventeen have since, against forty-six at the mill. In the last two of these minutes about as many go by the ford as come to the mill, five against seven, where some thirty came to the mill every two minutes before; nobody stands at the mill.",
        acts: &[Act::Press(Control::Close)],
        steps: 1_800,
    },
    Stage {
        name: "08-an-ill-witness-an-hour-on",
        caption: "A game hour of fast-forward later. Joan saw the wolf and was made ill with the button six game seconds after, so everything of hers fades at half pace: her memory of the wolf is about three times as strong as Tabitha's in the next still (the panels' intensity, 0.30 against 0.10). Her fear of the mill has faded with the village's, since talk levels it.",
        acts: &[Act::Press(Control::Speed), Act::Open("joan")],
        steps: 1_800,
    },
    Stage {
        name: "09-a-well-witness-an-hour-on",
        caption: "Four game seconds later: Tabitha, who saw the same attack and stayed well. Her trait keeps and fades memories much as Joan's does, though it made the attack more frightening to her (the panels' felt, -1.00 against -0.90), and her memory of the wolf has faded to about a third of Joan's.",
        acts: &[Act::Open("tabitha")],
        steps: 2,
    },
    Stage {
        name: "10-the-fear-fades",
        caption: "Three game hours after the attack. Nobody fears the mill and it is busy again.",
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
