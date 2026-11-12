//! Living Minds Phase 0 step 17: the showcase's script. The demo document's stills are the same
//! button presses at fixed steps, natively and on the web, so both show the same moments.

use minds_village::script::{STAGES, play_to};
use minds_village::show::{Control, Showcase};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// How many villagers the status line says fear the mill.
fn afraid(showcase: &Showcase) -> u32 {
    let status = showcase.status();
    status
        .split(" of 50 fear")
        .next()
        .and_then(|before| before.rsplit(' ').next())
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| panic!("no count in {status:?}"))
}

#[test]
fn the_stages_are_numbered_in_order_and_each_says_what_it_shows() {
    assert_eq!(STAGES.len(), 6);
    for (index, stage) in STAGES.iter().enumerate() {
        assert!(
            stage.name.starts_with(&format!("{}-", index + 1)),
            "{} is stage {}",
            stage.name,
            index + 1
        );
        assert!(stage.caption.len() > 30, "{} needs a caption", stage.name);
        assert!(stage.steps > 0);
    }
}

/// The script tells the showcase's story: an ordinary day, the wolf, the news spreading, a mind
/// opened, the long way round, and the fear gone.
#[test]
fn the_script_plays_the_showcases_story() {
    let mut showcase = Showcase::new(1);
    let (mill, ford) = (
        showcase.village().region("mill"),
        showcase.village().region("ford"),
    );

    play_to(&mut showcase, 0);
    assert_eq!(showcase.village().attacks(), 0);
    assert_eq!(afraid(&showcase), 0);
    assert!(showcase.village().arrivals(mill) > 30, "a busy mill");
    assert_eq!(
        showcase.village().arrivals(ford),
        0,
        "and nobody by the ford"
    );

    play_to(&mut showcase, 1);
    assert_eq!(showcase.village().attacks(), 1);
    let saw_it = afraid(&showcase);
    assert!(saw_it >= 5, "{saw_it} saw it");

    play_to(&mut showcase, 2);
    let heard = afraid(&showcase);
    assert!(heard >= saw_it + 15, "{heard} now fear it, {saw_it} saw it");

    play_to(&mut showcase, 3);
    assert_eq!(showcase.opened(), Some("alice"));

    // The fifth still is six game minutes after the attack. Traffic through the mill takes a
    // few minutes to stop, so what the still claims is measured over its last two: the stage's
    // own press, then its steps in two halves.
    assert_eq!(STAGES[4].presses, [Control::Close]);
    assert_eq!(STAGES[4].steps, 1_800);
    showcase.act(Control::Close);
    for _ in 0..900 {
        showcase.step_alone();
    }
    let (mill_then, ford_then) = (
        showcase.village().arrivals(mill),
        showcase.village().arrivals(ford),
    );
    for _ in 0..900 {
        showcase.step_alone();
    }
    assert_eq!(showcase.opened(), None);
    let by_mill = showcase.village().arrivals(mill) - mill_then;
    let by_ford = showcase.village().arrivals(ford) - ford_then;
    // Before the attack about fifteen a minute arrived at the mill and nobody at the ford.
    assert!(
        by_mill * 3 <= 30 && by_ford >= 3,
        "{by_ford} by the ford, {by_mill} by the mill, in two game minutes"
    );
    assert_eq!(afraid(&showcase), 50);

    play_to(&mut showcase, 5);
    assert_eq!(showcase.village().speed(), 120);
    assert_eq!(afraid(&showcase), 0);
}

#[test]
fn the_script_plays_the_same_every_time() {
    let play = || {
        let mut showcase = Showcase::new(1);
        (0..STAGES.len())
            .map(|stage| {
                play_to(&mut showcase, stage);
                (showcase.village().steps(), showcase.status())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(play(), play());
}
