//! The scene stack and the director that runs each scene's schedule.

use engine_core::scene::{Director, DirectorError, Scene, SceneEvent, SceneStack};
use engine_core::schedule::{Schedule, System};
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use SceneEvent::{Covered, Entered, Uncovered};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sc {
    Title,
    Play,
    /// Stops the game underneath but lets it show.
    Pause,
    /// Lets the game underneath keep running and showing.
    Dialog,
}

impl Scene for Sc {
    const NAMES: &'static [&'static str] = &["title", "play", "pause", "dialog"];

    fn name(&self) -> &'static str {
        match self {
            Sc::Title => "title",
            Sc::Play => "play",
            Sc::Pause => "pause",
            Sc::Dialog => "dialog",
        }
    }

    fn updates_below(&self) -> bool {
        matches!(self, Sc::Dialog)
    }

    fn draws_below(&self) -> bool {
        matches!(self, Sc::Pause | Sc::Dialog)
    }
}

impl StateHash for Sc {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

fn stack(scenes: &[Sc]) -> SceneStack<Sc> {
    let mut stack = SceneStack::new();
    for &scene in scenes {
        stack.push(scene);
    }
    stack
}

#[test]
fn push_pop_and_replace_change_the_stack_at_once() {
    let mut s = SceneStack::new();
    assert_eq!(s.top(), None);
    assert!(s.is_empty());
    s.push(Sc::Title);
    s.replace(Sc::Play);
    s.push(Sc::Pause);
    assert_eq!(s.top(), Some(&Sc::Pause));
    assert_eq!(
        s.scenes().copied().collect::<Vec<_>>(),
        [Sc::Play, Sc::Pause]
    );
    assert_eq!(s.pop(), Some(Sc::Pause));
    assert_eq!(s.len(), 1);
    assert_eq!(
        s.drain_exited(),
        [Sc::Title, Sc::Pause],
        "Exited goes to the outbox"
    );
    assert_eq!(s.drain_exited(), []);
    assert_eq!(SceneStack::<Sc>::new().pop(), None);
    let mut empty = SceneStack::<Sc>::new();
    empty.replace(Sc::Title);
    assert_eq!(
        empty.top(),
        Some(&Sc::Title),
        "replacing on an empty stack pushes"
    );
}

#[test]
fn lifecycle_events_wait_in_each_scenes_inbox() {
    let mut s = stack(&[Sc::Play]);
    s.push(Sc::Pause);
    assert_eq!(s.inbox(0), [Entered, Covered]);
    assert_eq!(s.inbox(1), [Entered]);
    s.pop();
    assert_eq!(s.inbox(0), [Entered, Covered, Uncovered]);
    s.replace(Sc::Title);
    assert_eq!(s.inbox(0), [Entered], "a replacement is entered fresh");
    assert_eq!(s.drain_exited(), [Sc::Pause, Sc::Play]);
}

#[test]
fn replacing_the_top_does_not_uncover_the_scene_below() {
    let mut s = stack(&[Sc::Play, Sc::Pause]);
    s.replace(Sc::Dialog);
    assert_eq!(s.inbox(0), [Entered, Covered], "still covered, once");
    assert_eq!(s.inbox(1), [Entered]);
}

#[test]
fn flags_decide_which_scenes_update_and_draw() {
    assert_eq!(stack(&[Sc::Play]).active(), [Sc::Play]);
    assert_eq!(stack(&[Sc::Play, Sc::Pause]).active(), [Sc::Pause]);
    assert_eq!(
        stack(&[Sc::Play, Sc::Pause]).visible(),
        [Sc::Play, Sc::Pause]
    );
    assert_eq!(
        stack(&[Sc::Play, Sc::Dialog]).active(),
        [Sc::Play, Sc::Dialog]
    );
    assert_eq!(
        stack(&[Sc::Title, Sc::Play, Sc::Pause, Sc::Dialog]).active(),
        [Sc::Pause, Sc::Dialog],
        "updating stops at the first scene that doesn't let the one below update"
    );
    assert_eq!(
        stack(&[Sc::Title, Sc::Play, Sc::Pause, Sc::Dialog]).visible(),
        [Sc::Play, Sc::Pause, Sc::Dialog],
        "bottom to top, for drawing"
    );
    assert_eq!(SceneStack::<Sc>::new().active(), []);
}

#[derive(Default)]
struct State {
    scenes: SceneStack<Sc>,
    log: Vec<String>,
    /// A scene the play system pushes on its next run.
    push_from_play: Option<Sc>,
    pop_from_pause: bool,
    /// The dialog pushes another dialog every run (a runaway loop).
    runaway: bool,
}

fn record(s: &mut State, who: &str) {
    let current = s.scenes.current().map(|sc| sc.name());
    let events = s.scenes.current_events().to_vec();
    s.log.push(format!("{who} in {current:?} {events:?}"));
}

fn play(s: &mut State, _: &()) {
    record(s, "play");
    if let Some(scene) = s.push_from_play.take() {
        s.scenes.push(scene);
    }
}

fn pause(s: &mut State, _: &()) {
    record(s, "pause");
    if s.pop_from_pause {
        s.pop_from_pause = false;
        s.scenes.pop();
    }
}

fn dialog(s: &mut State, _: &()) {
    record(s, "dialog");
    if s.runaway {
        s.scenes.push(Sc::Dialog);
    }
}

fn title(s: &mut State, _: &()) {
    record(s, "title");
}

fn one(name: &'static str, f: fn(&mut State, &())) -> Schedule<State, ()> {
    Schedule::build(vec![System::new(name, f)]).unwrap()
}

fn director() -> Director<State, (), Sc> {
    Director::builder(|s: &mut State| &mut s.scenes)
        .scene("title", one("title", title))
        .scene("play", one("play", play))
        .scene("pause", one("pause", pause))
        .scene("dialog", one("dialog", dialog))
        .build()
        .unwrap()
}

fn step(d: &Director<State, (), Sc>, s: &mut State) -> Vec<String> {
    s.log.clear();
    d.run(s, &());
    s.log.clone()
}

#[test]
fn each_step_runs_the_active_scenes_bottom_to_top_with_their_inboxes() {
    let d = director();
    let mut s = State {
        scenes: stack(&[Sc::Play, Sc::Dialog]),
        ..State::default()
    };
    assert_eq!(
        step(&d, &mut s),
        [
            "play in Some(\"play\") [Entered, Covered]",
            "dialog in Some(\"dialog\") [Entered]",
        ]
    );
    assert_eq!(
        step(&d, &mut s),
        ["play in Some(\"play\") []", "dialog in Some(\"dialog\") []"],
        "each event is delivered once"
    );
    assert_eq!(
        s.scenes.current(),
        None,
        "no scene is current between steps"
    );
}

#[test]
fn a_scene_pushed_mid_step_runs_in_the_same_step() {
    let d = director();
    let mut s = State {
        scenes: stack(&[Sc::Play]),
        push_from_play: Some(Sc::Pause),
        ..State::default()
    };
    assert_eq!(
        step(&d, &mut s),
        [
            "play in Some(\"play\") [Entered]",
            "pause in Some(\"pause\") [Entered]",
        ]
    );
    assert_eq!(
        step(&d, &mut s),
        ["pause in Some(\"pause\") []"],
        "play is paused now; its Covered waits in its inbox"
    );
    assert_eq!(s.scenes.inbox(0), [Covered]);
}

#[test]
fn a_scene_uncovered_mid_step_runs_in_the_same_step_and_sees_both_events() {
    let d = director();
    let mut s = State {
        scenes: stack(&[Sc::Play]),
        push_from_play: Some(Sc::Pause),
        ..State::default()
    };
    step(&d, &mut s);
    step(&d, &mut s);
    s.pop_from_pause = true;
    assert_eq!(
        step(&d, &mut s),
        [
            "pause in Some(\"pause\") []",
            "play in Some(\"play\") [Covered, Uncovered]",
        ]
    );
    assert_eq!(s.scenes.drain_exited(), [Sc::Pause]);
}

#[test]
fn a_scene_runs_at_most_once_per_step() {
    let d = director();
    let mut s = State {
        scenes: stack(&[Sc::Play, Sc::Dialog]),
        ..State::default()
    };
    step(&d, &mut s);
    s.push_from_play = Some(Sc::Title);
    // Play pushes Title (which stops updates below): Title runs; Dialog, no longer active,
    // doesn't; Play already ran.
    assert_eq!(
        step(&d, &mut s),
        [
            "play in Some(\"play\") []",
            "title in Some(\"title\") [Entered]",
        ]
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[should_panic(expected = "scene runs")]
fn a_runaway_chain_of_pushes_is_stopped() {
    let d = director();
    let mut s = State {
        scenes: stack(&[Sc::Dialog]),
        runaway: true,
        ..State::default()
    };
    d.run(&mut s, &());
}

#[test]
fn the_director_checks_every_scene_has_one_schedule() {
    let errors = Director::builder(|s: &mut State| &mut s.scenes)
        .scene("title", one("title", title))
        .scene("play", one("play", play))
        .scene("play", one("play", play))
        .scene("credits", one("title", title))
        .build()
        .unwrap_err();
    assert_eq!(
        errors,
        [
            DirectorError::DuplicateScene {
                name: "play".into()
            },
            DirectorError::UnknownScene {
                name: "credits".into()
            },
            DirectorError::MissingScene {
                name: "pause".into()
            },
            DirectorError::MissingScene {
                name: "dialog".into()
            },
        ]
    );
    assert!(errors[3].to_string().contains("\"dialog\""));
}

#[test]
fn the_stack_hashes_scenes_inboxes_and_order() {
    let a = stack(&[Sc::Play, Sc::Pause]);
    let b = stack(&[Sc::Pause, Sc::Play]);
    assert_eq!(state_hash(&a), state_hash(&stack(&[Sc::Play, Sc::Pause])));
    assert_ne!(state_hash(&a), state_hash(&b));
    let mut c = stack(&[Sc::Play, Sc::Pause]);
    c.pop();
    c.push(Sc::Pause);
    assert_ne!(state_hash(&a), state_hash(&c), "inboxes differ");
    let mut drained = stack(&[Sc::Play]);
    drained.pop();
    let mut undrained = drained.clone();
    drained.drain_exited();
    assert_eq!(
        state_hash(&drained),
        state_hash(&undrained),
        "the exited outbox is outside the simulation"
    );
    undrained.drain_exited();
}

#[test]
fn the_directors_plan_lists_each_scenes_schedule() {
    assert_eq!(
        director().plan(),
        "title:\n1. title\nplay:\n1. play\npause:\n1. pause\ndialog:\n1. dialog\n"
    );
}
