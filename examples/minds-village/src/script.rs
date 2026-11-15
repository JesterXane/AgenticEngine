//! The showcase's script: the button presses and the steps that reach each of the demo
//! document's stills. The native stills and the web page both play it, so they show the same
//! moments.
//!
//! It is two passes over the same village (decided Nov 14, `DECISIONS.md`, "organic events,
//! build 10: the showcase's two numbers, its stills"). The first ten stages are the wolf's
//! story. The last seven start the village again from the beginning ([`SECOND_PASS`]) and stop
//! at other moments of the same run, for what the villagers do to each other: a quarrel, who
//! saw it, a word of peace, a tale, a making up, kindness after the wolf, and a belief.
//!
//! The villagers it opens are seed 1's: who sees what and what trait each drew are fixed by the
//! seed, and `tests/script.rs` checks each is what its caption says.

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

/// The stage the second pass starts at: it is played from a new showcase, as the first is.
pub const SECOND_PASS: usize = 10;

/// The first stage of the pass a stage is in: the stage a new showcase is played from to reach
/// it.
pub fn pass_start(index: usize) -> usize {
    if index >= SECOND_PASS { SECOND_PASS } else { 0 }
}

/// The stages, in order. The village runs at eight times speed, so a game minute is 450 steps,
/// except in the first pass's last three stages: at 120 times a game hour is 1,800.
pub const STAGES: [Stage; 17] = [
    Stage {
        name: "01-an-ordinary-day",
        caption: "Four game minutes in. Villagers go about their day between the farm, the market and the other places, and the short way between the farm and the market is through the mill. The note under the map counts arrivals: none yet at the ford, the long way round. A line joins two villagers for as long as one does something to the other: red for a quarrel, green for a kindness, blue for making peace. Three are drawn here: at the green Martha is making up with Thomas, at the mill Margery is having a word of peace with Giles, and Isabel has just set on Tabitha there. Nobody fears the mill, which the status line counts from a feeling of -0.25; twenty already like it a little less for the quarrels they have seen there.",
        acts: &[Act::Press(Control::Speed)],
        steps: 1_800,
    },
    Stage {
        name: "02-the-wolf",
        caption: "Six game seconds after a wolf attack at the mill. The nine villagers who saw it are reddened, the more the more they fear the mill; three of them were leaving as it came: Patience and Peter are in the market, and Tabitha is just walking into it (she counts as at the mill until she reaches her place), with Isabel at the mill still in the middle of a quarrel with her, the red line. The mill's wash is lighter here than in the fifth and seventh stills: it is the whole village's mean feeling, and nine of fifty fear the mill so far. The green lines in the market are villagers comforting Peter, who came in frightened.",
        acts: &[Act::Press(Control::Wolf)],
        steps: 45,
    },
    Stage {
        name: "03-a-steadier-witness",
        caption: "Winifred saw the wolf. The trait she drew is unreserved, which takes about three tenths off what a frightening event does to her feeling about its place: her memory records the attack at -0.64 (the panel's \"felt\"), where the event itself carries -0.9; the 0.90 beside it is how strongly she remembers it, not how it felt. Her mood when it came counts as well: cheer dulls a fright, and she was 0.8 cheerful. Six seconds on she fears the mill at -0.54, the least of the nine.",
        acts: &[Act::Open("winifred")],
        steps: 2,
    },
    Stage {
        name: "04-a-fearful-witness",
        caption: "Patience saw the same wolf. Her trait, needy, doubles the fright: she fears the mill as much as a villager can, and her figure is fully red. She was on her way out as it came, and stands in the market.",
        acts: &[Act::Open("patience")],
        steps: 2,
    },
    Stage {
        name: "05-the-news-spreads",
        caption: "Two game minutes after the attack. Thirty-three of the fifty now fear the mill, as the status line counts; the less red a figure, the less it does. The mill's wash is deeper than in the second still, now that the fear is in most heads. Those who saw it are hardly talked down. Two quarrels are under way, the red lines: Giles, who saw the wolf, with Walter at the farm, and Margery at the mill with Hugh, who has walked on and is the figure the line ends on, inside the market's picture.",
        acts: &[
            Act::Open("isabel"),
            Act::Press(Control::Ill),
            Act::Press(Control::Close),
        ],
        steps: 900,
    },
    Stage {
        name: "06-an-elders-mind",
        caption: "Giles, an elder who saw the wolf, in the inspector: the pace the showcase's data gives elders (moods, fears of places and memories fade at half pace), his trait, his feelings, the three villagers he is fondest of and the three he believes most stirred (with a count of the rest), every memory he holds, how much he knows and how many he perceives, and his latest choice with its chance. That choice is the quarrel with Walter of the fifth still: it had under one chance in a hundred among the 33 things open to him, and it is what he did. With a villager open the wash shows his own feeling about each place.",
        acts: &[Act::Open("giles")],
        steps: 2,
    },
    Stage {
        name: "07-the-long-way-round",
        caption: "Six game minutes after the attack. All fifty now fear the mill. The note under the map counts arrivals before the wolf and since: nobody went by the ford, the long way round, before the wolf, and nineteen have since, against forty at the mill. In the last two of these minutes as many go by the ford as come to the mill, seven and seven, where thirty-four came to the mill every two minutes before. The picture at this instant shows little of it: the mill stands empty, and one villager, Isaac, has set off from the farm for the ford and is still crossing the farm's picture to the road. The green line in the market is Luke comforting Hester.",
        acts: &[Act::Press(Control::Close)],
        steps: 1_800,
    },
    Stage {
        name: "08-an-ill-witness-an-hour-on",
        caption: "A game hour of fast-forward later. Isabel saw the wolf and was made ill with the button six game seconds after, so everything of hers fades at half pace: she still remembers the wolf, at an intensity of 0.19. Nobody fears the mill any more, as the status line counts. The faint red wash on the mill is her own feeling about it, -0.16: with a villager open the wash is that villager's. Her ring is at the market's top edge, where the road to the green leaves it: she has set off for the green, and a villager who has set off is counted in the place it left until it arrives.",
        acts: &[Act::Press(Control::Speed), Act::Open("isabel")],
        steps: 1_800,
    },
    Stage {
        name: "09-a-well-witness-an-hour-on",
        caption: "Four game seconds later: Peter, who saw the same attack and stayed well. His trait keeps and fades memories as Isabel's does, and he no longer remembers the wolf at all. A mind holds eight memories, and now that villagers do things to each other there are always newer ones: his has been pushed out, where hers, fading at half pace, is still strong enough to be kept.",
        acts: &[Act::Open("peter")],
        steps: 2,
    },
    Stage {
        name: "10-the-fear-fades",
        caption: "Three game hours after the attack. Nobody fears the mill, and villagers come to it again: the note counts 2122 arrivals there since the wolf against 180 at the ford. At this instant two stand at the mill, three are walking out of it and three are on their way to it; of those six, three are drawn on the roads beside the mill and three inside the picture of the place they are leaving or reaching, since a walk begins and ends inside a picture.",
        acts: &[Act::Press(Control::Close)],
        steps: 3_600,
    },
    // --- the second pass: the same village from the beginning again ---
    Stage {
        name: "11-a-quarrel",
        caption: "The same village from the beginning again, fifty-three game seconds in. At the mill Thomas has set on Martha: the red line. Nobody rolled for a quarrel: each villager scores quarrelling with each other in sight as it scores eating or resting, from its needs, its moods and what it thinks and remembers of them, and Thomas's choice fell on this. Five others are counted at the mill: Clement and Matthew stand there, and Alice, Kit and Oliver are walking out of it (a villager who has set off counts as in the place it left until it arrives; Kit is still inside the mill's picture, Alice and Oliver already inside the farm's and the market's). An act is seen by whoever is there when it is done, eight game seconds after it begins.",
        acts: &[Act::Press(Control::Speed)],
        steps: 400,
    },
    Stage {
        name: "12-an-onlooker",
        caption: "Six game seconds later, the quarrel done. Matthew was at the mill and saw it: his panel's episodes hold \"saw_quarrel\" about Thomas and \"saw_set_on\" about Martha, and Martha is the villager he is fondest of (trust 0.70, affection 0.72). He had no regard for Thomas to lose: Thomas was a stranger to him, and a regard runs from nothing upward. Clement, Judith and Kit saw it too. Martha remembers being wronged, and Thomas having quarrelled.",
        acts: &[Act::Open("matthew")],
        steps: 45,
    },
    Stage {
        name: "13-a-word-of-peace",
        caption: "Twenty-one game seconds on. Two blue lines. The short one, at the mill, is Matthew having a word with Martha. The long one is Francis, at the farm, who saw Ellen set on Giles there some forty seconds ago in front of sixteen others and has begun a word with her; but she has already left for the mill and is most of the way there (drawn inside the mill's picture, as a walker on the last stretch of a road is), and an act lands only if the two are still counted in one place when it is done, so his will come to nothing. A word of peace is only possible for someone who saw the quarrel. The red at the orchard is Anne and Hugh, alone there and each quarrelling with the other.",
        acts: &[Act::Press(Control::Close)],
        steps: 155,
    },
    Stage {
        name: "14-a-tale",
        caption: "A second later, Dorothy at the smithy. She was not at the mill, and her episodes hold \"heard_quarrel\" about Thomas: someone who was told her, and she could tell it on, fainter each time. She also holds \"heard_kindness\" about Matthew, who comforted Martha in the market in the first ten seconds; within the first minute that tale had reached more than twenty villagers. A tale does not say why: whatever excused Thomas to those who saw him is lost in the telling. (The \"nan\" in her beliefs is a villager, Nan, a child.)",
        acts: &[Act::Open("dorothy")],
        steps: 10,
    },
    Stage {
        name: "15-making-up",
        caption: "Four game minutes in, the moment of the first still, with Martha open. The blue line at the green is Martha making up with Thomas, three minutes after he set on her and after two words from Matthew. Her panel says what she brings to it: she remembers being wronged by Thomas (\"was_wronged\", at 0.61) and being urged by Matthew (\"was_urged\", at 0.46), who has also comforted her and is the villager she is fondest of. Making up is only possible for two who remember a quarrel between them, and it clears that memory from both. Nothing brought them together and nothing made her: the panel's last row gives this choice a chance of 3% among the 39 things open to her.",
        acts: &[Act::Open("martha")],
        steps: 1_190,
    },
    Stage {
        name: "16-kindness-after-the-wolf",
        caption: "Ten game seconds after the wolf. Peter saw it on his way out of the mill and was in the market within a second, as afraid as a villager can be; eight villagers are comforting him at once, the green lines. Comfort is drawn by the other's fear, and each comfort takes 0.3 off it. Moods also catch between those together, slowly: the others in the market who saw no wolf are no more than 0.06 afraid so far.",
        acts: &[Act::Press(Control::Close), Act::Press(Control::Wolf)],
        steps: 75,
    },
    Stage {
        name: "17-a-belief",
        caption: "Three game seconds later, Bess, one of the eight. Her panel's beliefs say she takes Peter to be 0.96 afraid, about what he was when she first saw him, three seconds after the wolf; by now he is not afraid at all. A villager acts on what it believes of another, and a belief of someone in sight closes on what is seen only over a while (half the gap every thirty game seconds), so first impressions linger: Peter went on being comforted after he had no need of it. His figure stays red all the same: the tint is his fear of the mill, the place (0.96 too, by chance), which comfort does not touch. The status line now counts ten who fear the mill: one more has been told. Bess is a child, and the showcase's data gives children's moods, fears of places and memories double pace, as her panel's pace row says.",
        acts: &[Act::Open("bess")],
        steps: 25,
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

/// Plays the showcase from the stage before to stage `index`: its acts, then its steps. Called
/// for each stage of a pass in turn, starting from a new showcase at the pass's first stage
/// ([`pass_start`]).
pub fn play_to(showcase: &mut Showcase, index: usize) {
    let stage = &STAGES[index];
    for &act in stage.acts {
        perform(showcase, act);
    }
    for _ in 0..stage.steps {
        showcase.step_alone();
    }
}
