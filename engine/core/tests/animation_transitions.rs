//! The code-driven transition player (M6 step 5a, `docs/design/g-depth-animation.md`;
//! `DECISIONS.md`, 2026-11-09, "Track G, ... M6 animation"): `play` and `queue` with a transition
//! (duration, switch point, offset), weights computed and used discretely for flipbooks, only the
//! destination clip firing events, interruptions restarting from the current pose, one track.

use engine_core::animation::{
    Clip, ClipEvent, ClipFrame, ClipId, Fired, Mode, Player, Switch, Transition,
};
use engine_core::scaled_clock::ScaledClock;
use engine_core::state_hash::{StateHash, StateHasher};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn frame(image: u32, duration: f64, events: &[u32]) -> ClipFrame<u32, u32> {
    ClipFrame {
        image,
        duration,
        events: events.to_vec(),
    }
}

const IDLE: ClipId = ClipId(0);
const WALK: ClipId = ClipId(1);
const ATTACK: ClipId = ClipId(2);
const RUN: ClipId = ClipId(3);

/// Idle: a 1-second loop of images 1 and 2 (events 11, 12). Walk: a 2-second loop of images 3 to
/// 6 (events 21 to 24). Attack: a once clip of images 7 and 8, 0.25 s each (events 31, 32). Run:
/// a 0.5-second once clip of image 9 (event 41).
fn clips() -> Vec<Clip<u32, u32>> {
    vec![
        Clip::new(vec![frame(1, 0.5, &[11]), frame(2, 0.5, &[12])], Mode::Loop),
        Clip::new(
            vec![
                frame(3, 0.5, &[21]),
                frame(4, 0.5, &[22]),
                frame(5, 0.5, &[23]),
                frame(6, 0.5, &[24]),
            ],
            Mode::Loop,
        ),
        Clip::new(
            vec![frame(7, 0.25, &[31]), frame(8, 0.25, &[32])],
            Mode::Once,
        ),
        Clip::new(vec![frame(9, 0.5, &[41])], Mode::Once),
    ]
}

/// Each fired event as (clip, value): a frame event's value, 100 for looped, 200 for finished.
fn short(fired: &[Fired<u32>]) -> Vec<(u32, u32)> {
    fired
        .iter()
        .map(|f| {
            let v = match f.event {
                ClipEvent::Frame(e) => e,
                ClipEvent::Looped => 100,
                ClipEvent::Finished => 200,
            };
            (f.clip.0, v)
        })
        .collect()
}

fn blend(duration: f64, switch: Switch) -> Transition {
    Transition {
        duration,
        switch,
        offset: 0.0,
    }
}

#[test]
fn a_cut_switches_at_once_with_full_weight() {
    let clips = clips();
    let mut player = Player::new(IDLE);
    player.advance(&clips, 0.75);
    player.play(&clips, WALK, Transition::CUT);
    assert_eq!(
        (player.clip(), player.time(), *player.image(&clips)),
        (WALK, 0.0, 3)
    );
    assert_eq!(player.weight(), 1.0);
    // The walk's first frame fires on the next advance, as a playhead's first advance does.
    assert_eq!(short(&player.advance(&clips, 0.0)), [(1, 21)]);
}

#[test]
fn the_weight_rises_from_0_to_1_over_the_duration() {
    let clips = clips();
    let mut player = Player::new(IDLE);
    player.advance(&clips, 0.25);
    player.play(&clips, WALK, blend(0.5, Switch::Immediate));
    // Used discretely: the walk shows from the switch, weighted 0 against the pose it left.
    assert_eq!(
        (player.clip(), *player.image(&clips), player.weight()),
        (WALK, 3, 0.0)
    );
    player.advance(&clips, 0.125);
    assert_eq!(player.weight(), 0.25);
    player.advance(&clips, 0.25);
    assert_eq!(player.weight(), 0.75);
    player.advance(&clips, 0.25);
    assert_eq!(player.weight(), 1.0, "held at 1");
}

#[test]
fn the_weight_is_timed_in_the_players_scaled_seconds() {
    let clips = clips();
    let mut clock = ScaledClock::new();
    let mut player = Player::new(IDLE);
    player.play(&clips, WALK, blend(0.5, Switch::Immediate));
    clock.set_scale(0.0);
    player.advance(&clips, clock.advance(1.0));
    assert_eq!(player.weight(), 0.0, "paused");
    clock.set_scale(0.5);
    player.set_speed(2.0);
    player.advance(&clips, clock.advance(0.25));
    assert_eq!(
        player.weight(),
        0.5,
        "0.25 real at half scale, double speed"
    );
}

#[test]
fn an_offset_starts_the_destination_partway_through_in_normalized_time() {
    let clips = clips();
    let mut player = Player::new(IDLE);
    let offset = Transition {
        offset: 0.5,
        ..Transition::CUT
    };
    player.play(&clips, WALK, offset);
    assert_eq!((player.time(), *player.image(&clips)), (1.0, 5));
    // The frame it starts on fires only if the start is that frame's own time.
    assert_eq!(short(&player.advance(&clips, 0.0)), [(1, 23)]);
    let quarter = Transition {
        offset: 0.125,
        ..Transition::CUT
    };
    player.play(&clips, WALK, quarter);
    assert_eq!((player.time(), *player.image(&clips)), (0.25, 3));
    assert!(
        player.advance(&clips, 0.0).is_empty(),
        "0.25 is inside frame 3"
    );
    // A once clip's offset can reach its end: it starts finished.
    let end = Transition {
        offset: 1.0,
        ..Transition::CUT
    };
    player.play(&clips, ATTACK, end);
    assert_eq!(short(&player.advance(&clips, 0.0)), [(2, 200)]);
}

#[test]
fn sync_seeks_to_the_old_clips_position_in_normalized_time() {
    let clips = clips();
    let mut player = Player::new(IDLE);
    // A quarter of the way through the idle's second pass.
    player.advance(&clips, 1.25);
    player.play(&clips, WALK, blend(0.25, Switch::Sync));
    assert_eq!(
        (player.clip(), player.time(), *player.image(&clips)),
        (WALK, 0.5, 4)
    );
    assert_eq!(short(&player.advance(&clips, 0.0)), [(1, 22)]);
    // Synced back: 0.75 of the walk's 2 s is 0.75 of the idle's 1 s.
    player.advance(&clips, 1.0);
    player.play(&clips, IDLE, blend(0.25, Switch::Sync));
    assert_eq!((player.time(), *player.image(&clips)), (0.75, 2));
}

#[test]
fn at_end_waits_for_the_pass_to_end_then_fires_only_the_destinations_events() {
    let clips = clips();
    let mut player = Player::new(IDLE);
    assert_eq!(short(&player.advance(&clips, 0.25)), [(0, 11)]);
    player.play(&clips, WALK, blend(0.5, Switch::AtEnd));
    assert_eq!(player.clip(), IDLE, "it waits");
    assert_eq!(player.weight(), 1.0);
    assert_eq!(short(&player.advance(&clips, 0.5)), [(0, 12)]);
    assert_eq!(player.clip(), IDLE);
    // The idle's pass ends at 1.0: it fires looped, but not its next pass's first frame.
    let fired = player.advance(&clips, 0.5);
    assert_eq!(short(&fired), [(0, 100), (1, 21)]);
    assert_eq!(
        (player.clip(), player.time(), player.weight()),
        (WALK, 0.25, 0.5)
    );
}

#[test]
fn at_end_from_a_once_clip_switches_as_it_finishes_or_at_once_if_it_has() {
    let clips = clips();
    let mut player = Player::new(ATTACK);
    player.advance(&clips, 0.125);
    player.play(&clips, IDLE, Transition::CUT);
    player.play(&clips, ATTACK, Transition::CUT);
    player.play(&clips, IDLE, blend(0.0, Switch::AtEnd));
    assert_eq!(
        short(&player.advance(&clips, 1.0)),
        [(2, 31), (2, 32), (2, 200), (0, 11), (0, 12)]
    );
    assert_eq!((player.clip(), player.time()), (IDLE, 0.5));
    // From an attack already finished and held, the next advance switches straight away.
    let mut held = Player::new(ATTACK);
    held.advance(&clips, 5.0);
    held.play(&clips, RUN, blend(0.0, Switch::AtEnd));
    assert_eq!(held.clip(), ATTACK);
    assert_eq!(short(&held.advance(&clips, 0.125)), [(3, 41)]);
    assert_eq!((held.clip(), held.time()), (RUN, 0.125));
}

#[test]
fn queued_clips_play_one_after_another() {
    let clips = clips();
    let mut player = Player::new(ATTACK);
    player.queue(RUN, Transition::CUT);
    player.queue(IDLE, Transition::CUT);
    // Attack 0 to 0.5, run 0.5 to 1.0, idle from 1.0.
    assert_eq!(
        short(&player.advance(&clips, 1.75)),
        [
            (2, 31),
            (2, 32),
            (2, 200),
            (3, 41),
            (3, 200),
            (0, 11),
            (0, 12)
        ]
    );
    assert_eq!((player.clip(), player.time()), (IDLE, 0.75));
    // A looping clip in the queue plays one pass before the next.
    let mut looped = Player::new(IDLE);
    looped.queue(ATTACK, Transition::CUT);
    looped.advance(&clips, 1.0);
    assert_eq!((looped.clip(), looped.time()), (ATTACK, 0.0));
}

#[test]
fn play_replaces_the_queue() {
    let clips = clips();
    let mut player = Player::new(ATTACK);
    player.queue(RUN, Transition::CUT);
    player.queue(IDLE, Transition::CUT);
    player.play(&clips, WALK, Transition::CUT);
    player.advance(&clips, 10.0);
    assert_eq!(player.clip(), WALK, "the walk loops on with nothing queued");
    // An at-end play replaces it too, and waits.
    let mut waits = Player::new(ATTACK);
    waits.queue(RUN, Transition::CUT);
    waits.play(&clips, IDLE, blend(0.0, Switch::AtEnd));
    waits.advance(&clips, 0.75);
    assert_eq!((waits.clip(), waits.time()), (IDLE, 0.25));
}

#[test]
fn an_interrupted_transition_restarts_from_the_current_pose() {
    let clips = clips();
    let mut player = Player::new(IDLE);
    player.play(&clips, WALK, blend(1.0, Switch::Immediate));
    player.advance(&clips, 0.5);
    assert_eq!(player.weight(), 0.5);
    // A new transition starts at weight 0 from wherever the blend was; the flipbook's pose is the
    // walk's frame that was showing.
    player.play(&clips, ATTACK, blend(0.5, Switch::Immediate));
    assert_eq!(
        (player.clip(), *player.image(&clips), player.weight()),
        (ATTACK, 7, 0.0)
    );
    player.advance(&clips, 0.25);
    assert_eq!(player.weight(), 0.5);
}

#[test]
fn only_the_destination_fires_events() {
    let clips = clips();
    let mut player = Player::new(WALK);
    assert_eq!(short(&player.advance(&clips, 0.25)), [(1, 21)]);
    player.play(&clips, IDLE, blend(1.0, Switch::Immediate));
    // The walk would have fired 22 at 0.5 and 23 at 1.0; it is being left, so it fires nothing.
    assert_eq!(
        short(&player.advance(&clips, 1.0)),
        [(0, 11), (0, 12), (0, 100), (0, 11)]
    );
}

#[test]
fn a_step_split_at_a_switch_lands_where_small_steps_do() {
    let clips = clips();
    let run = |steps: &[f64]| {
        let mut player = Player::new(ATTACK);
        player.queue(WALK, blend(0.5, Switch::AtEnd));
        let mut fired = Vec::new();
        for &dt in steps {
            fired.extend(player.advance(&clips, dt));
        }
        (player.clip(), player.time(), player.weight(), short(&fired))
    };
    assert_eq!(run(&[1.25]), run(&[0.125; 10]));
    assert_eq!(run(&[1.25]).1, 0.75);
}

#[test]
fn bad_transitions_are_refused() {
    let clips = clips();
    for bad in [
        Transition {
            duration: -0.1,
            ..Transition::CUT
        },
        Transition {
            duration: f64::NAN,
            ..Transition::CUT
        },
        Transition {
            offset: 1.5,
            ..Transition::CUT
        },
        Transition {
            offset: -0.25,
            ..Transition::CUT
        },
    ] {
        let mut player = Player::new(IDLE);
        let clips = clips.clone();
        assert!(std::panic::catch_unwind(move || player.play(&clips, WALK, bad)).is_err());
        let mut player = Player::new(IDLE);
        assert!(std::panic::catch_unwind(move || player.queue(WALK, bad)).is_err());
    }
}

/// 600 steps at 60 Hz of a character switching between idle, walk, attack and run through every
/// switch point and the queue, with an interruption, on a scaled clock with hit-stops.
fn scripted_run() -> u64 {
    let clips = clips();
    let mut clock = ScaledClock::new();
    let mut player = Player::new(IDLE);
    let mut hasher = StateHasher::new();
    for step in 0..600u32 {
        if step % 89 == 7 {
            clock.hit_stop(0.2, 0.1);
        }
        match step % 120 {
            10 => player.play(&clips, WALK, blend(0.3, Switch::Sync)),
            40 => player.play(&clips, ATTACK, blend(0.1, Switch::Immediate)),
            45 => player.play(&clips, RUN, blend(0.2, Switch::Immediate)),
            50 => player.queue(IDLE, blend(0.25, Switch::AtEnd)),
            80 => player.play(
                &clips,
                WALK,
                Transition {
                    duration: 0.4,
                    switch: Switch::AtEnd,
                    offset: 0.25,
                },
            ),
            _ => {}
        }
        for fired in player.advance(&clips, clock.advance(1.0 / 60.0)) {
            fired.clip.0.hash_state(&mut hasher);
            match fired.event {
                ClipEvent::Frame(e) => (0u8, e).hash_state(&mut hasher),
                ClipEvent::Looped => (1u8, 0u32).hash_state(&mut hasher),
                ClipEvent::Finished => (2u8, 0u32).hash_state(&mut hasher),
            }
        }
        player.clip().0.hash_state(&mut hasher);
        player.weight().hash_state(&mut hasher);
        player.image(&clips).hash_state(&mut hasher);
    }
    player.hash_state(&mut hasher);
    hasher.finish()
}

// GOLDEN: record on first run (natively; the WebAssembly build must match until they first
// diverge, `DECISIONS.md`, Nov 4).
const SCRIPTED_GOLDEN: u64 = 0;

#[test]
fn a_scripted_run_matches_its_golden_hash() {
    let hash = scripted_run();
    assert_eq!(hash, SCRIPTED_GOLDEN, "got {hash:#018x}");
}

#[test]
fn a_scripted_run_is_the_same_every_time() {
    assert_eq!(scripted_run(), scripted_run());
}
