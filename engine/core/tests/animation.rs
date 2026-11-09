//! Flipbook clips, the player and frame events (M6 steps 1a and 1b, `docs/design/g-depth-animation.md`;
//! `DECISIONS.md`, 2026-11-09, "Track G, ... M6 animation"): state in the simulation, scaled
//! seconds through `Playhead`, per-frame durations plus a speed scale, once, loop and ping-pong,
//! and events on frames plus looped and finished.

use engine_core::animation::{Clip, ClipEvent, ClipFrame, ClipId, Fired, Mode, Player};
use engine_core::scaled_clock::ScaledClock;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A frame showing image `image` for `duration` seconds, firing `events` when entered.
fn frame(image: u32, duration: f64, events: &[u32]) -> ClipFrame<u32, u32> {
    ClipFrame {
        image,
        duration,
        events: events.to_vec(),
    }
}

/// Images 10, 11 and 12 for 0.25, 0.5 and 0.25 seconds: 1 second a pass.
fn walk(mode: Mode) -> Clip<u32, u32> {
    Clip::new(
        vec![
            frame(10, 0.25, &[1]),
            frame(11, 0.5, &[2]),
            frame(12, 0.25, &[3]),
        ],
        mode,
    )
}

/// The fired events, written short: a frame event's value, 100 for looped, 200 for finished.
fn short(fired: &[Fired<u32>]) -> Vec<u32> {
    fired
        .iter()
        .map(|f| match f.event {
            ClipEvent::Frame(e) => e,
            ClipEvent::Looped => 100,
            ClipEvent::Finished => 200,
        })
        .collect()
}

const WALK: ClipId = ClipId(0);

#[test]
fn a_frame_starts_at_its_time_and_a_once_clip_holds_its_last() {
    let clip = walk(Mode::Once);
    assert_eq!(clip.length(), 1.0);
    let at = |t| clip.frame_at(t);
    assert_eq!(
        [at(0.0), at(0.2499), at(0.25), at(0.7499), at(0.75)],
        [0, 0, 1, 1, 2]
    );
    assert_eq!([at(1.0), at(5.0)], [2, 2], "held");
}

#[test]
fn a_loop_wraps_into_its_length() {
    let clip = walk(Mode::Loop);
    assert_eq!(clip.length(), 1.0);
    let at = |t| clip.frame_at(t);
    assert_eq!(
        [at(1.0), at(1.25), at(1.8), at(7.5), at(8.0)],
        [0, 1, 2, 1, 0]
    );
}

#[test]
fn ping_pong_turns_at_each_end_without_doubling_them() {
    // Forward 10, 11, 12, then back through 11 alone: 0.25 + 0.5 + 0.25 + 0.5 = 1.5 a pass.
    let clip = walk(Mode::PingPong);
    assert_eq!(clip.length(), 1.5);
    let at = |t| clip.frame_at(t);
    assert_eq!(
        [
            at(0.0),
            at(0.25),
            at(0.75),
            at(1.0),
            at(1.49),
            at(1.5),
            at(2.0)
        ],
        [0, 1, 2, 1, 1, 0, 1]
    );
    // One frame: it only loops.
    let still = Clip::new(vec![frame(7, 0.5, &[])], Mode::PingPong);
    assert_eq!(still.length(), 0.5);
    assert_eq!(still.frame_at(0.75), 0);
    // Two frames: there and back with no middle.
    let two = Clip::new(
        vec![frame(1, 0.25, &[]), frame(2, 0.5, &[])],
        Mode::PingPong,
    );
    assert_eq!(two.length(), 0.75);
    assert_eq!([two.frame_at(0.5), two.frame_at(0.75)], [1, 0]);
}

#[test]
fn bad_clips_are_refused() {
    let refused = |frames: Vec<ClipFrame<u32, u32>>| {
        std::panic::catch_unwind(|| Clip::new(frames, Mode::Loop)).is_err()
    };
    assert!(refused(vec![]), "no frames");
    assert!(refused(vec![frame(1, 0.0, &[])]), "a zero duration");
    assert!(
        refused(vec![frame(1, 0.5, &[]), frame(2, -0.25, &[])]),
        "a negative one"
    );
    assert!(refused(vec![frame(1, f64::NAN, &[])]));
    assert!(refused(vec![frame(1, f64::INFINITY, &[])]));
}

#[test]
fn the_player_shows_the_frame_at_its_time() {
    let clips = [walk(Mode::Once)];
    let mut player = Player::new(WALK);
    assert_eq!(
        (player.clip(), player.time(), player.frame(&clips)),
        (WALK, 0.0, 0)
    );
    assert_eq!(*player.image(&clips), 10);
    player.advance(&clips, 0.25);
    assert_eq!(
        (player.time(), player.frame(&clips), *player.image(&clips)),
        (0.25, 1, 11)
    );
    player.advance(&clips, 0.5);
    assert_eq!(*player.image(&clips), 12);
    player.advance(&clips, 10.0);
    assert_eq!(
        *player.image(&clips),
        12,
        "a once clip holds its last frame"
    );
    assert_eq!(player.weight(), 1.0, "no transition: all the current clip");
}

#[test]
fn one_long_step_lands_where_many_small_ones_do() {
    let clips = [walk(Mode::Loop), walk(Mode::PingPong)];
    for clip in [ClipId(0), ClipId(1)] {
        let (mut long, mut short_steps) = (Player::new(clip), Player::new(clip));
        let fired_long = long.advance(&clips, 2.75);
        let mut fired_short = Vec::new();
        for _ in 0..22 {
            fired_short.extend(short_steps.advance(&clips, 0.125));
        }
        assert_eq!(long.time(), short_steps.time());
        assert_eq!(long.frame(&clips), short_steps.frame(&clips));
        assert_eq!(short(&fired_long), short(&fired_short), "{clip:?}");
    }
}

#[test]
fn the_speed_scale_multiplies_time_and_0_pauses() {
    let clips = [walk(Mode::Loop)];
    let mut player = Player::new(WALK);
    assert_eq!(player.speed(), 1.0);
    player.set_speed(2.0);
    player.advance(&clips, 0.125);
    assert_eq!((player.time(), player.frame(&clips)), (0.25, 1));
    player.set_speed(0.0);
    assert!(
        player.advance(&clips, 1.0).is_empty(),
        "paused: nothing fires"
    );
    assert_eq!(player.time(), 0.25);
    for bad in [-1.0, f64::NAN, f64::INFINITY] {
        let mut p = Player::new(WALK);
        assert!(std::panic::catch_unwind(move || p.set_speed(bad)).is_err());
    }
    let mut p = Player::new(WALK);
    assert!(std::panic::catch_unwind(move || p.advance(&[walk(Mode::Loop)], -0.1)).is_err());
}

#[test]
fn hit_stops_and_pauses_come_through_the_scaled_clock() {
    let clips = [walk(Mode::Loop)];
    let mut clock = ScaledClock::new();
    let mut player = Player::new(WALK);
    player.advance(&clips, clock.advance(0.125));
    assert_eq!(player.time(), 0.125);
    // A quarter-second stop at scale 0: the player holds.
    clock.hit_stop(0.25, 0.0);
    assert!(player.advance(&clips, clock.advance(0.25)).is_empty());
    assert_eq!(player.time(), 0.125);
    // Half speed after it.
    clock.set_scale(0.5);
    player.advance(&clips, clock.advance(0.25));
    assert_eq!((player.time(), player.frame(&clips)), (0.25, 1));
    clock.set_scale(0.0);
    assert!(player.advance(&clips, clock.advance(1.0)).is_empty());
    assert_eq!(player.time(), 0.25);
}

#[test]
fn players_hash_their_state() {
    let clips = [walk(Mode::Loop)];
    let (mut a, mut b) = (Player::new(WALK), Player::new(WALK));
    a.advance(&clips, 0.5);
    b.advance(&clips, 0.5);
    assert_eq!(state_hash(&a), state_hash(&b));
    b.advance(&clips, 0.0);
    assert_ne!(
        state_hash(&a),
        state_hash(&b),
        "the playhead's previous time moved"
    );
    let mut c = Player::new(WALK);
    c.advance(&clips, 0.5);
    c.set_speed(1.5);
    assert_ne!(state_hash(&a), state_hash(&c), "the speed is state");
    assert_ne!(
        state_hash(&Player::new(ClipId(0))),
        state_hash(&Player::new(ClipId(1)))
    );
}

#[test]
fn reverse_once_plays_backward_and_holds_the_first_frame() {
    // `DECISIONS.md`, 2026-11-09, "Track G wave 1, the builders' questions": `ReverseOnce`.
    let clip = walk(Mode::ReverseOnce);
    assert_eq!(clip.length(), 1.0);
    // Backward: 12 for 0.25 s, then 11 for 0.5, then 10 for 0.25.
    let at = |t| clip.frame_at(t);
    assert_eq!(
        [
            at(0.0),
            at(0.2499),
            at(0.25),
            at(0.7499),
            at(0.75),
            at(1.0),
            at(5.0)
        ],
        [2, 2, 1, 1, 0, 0, 0]
    );
    let clips = [clip];
    let mut player = Player::new(WALK);
    assert_eq!(short(&player.advance(&clips, 10.0)), [3, 2, 1, 200]);
    assert_eq!(*player.image(&clips), 10, "it holds the first frame");
    assert!(player.advance(&clips, 1.0).is_empty());
}

#[test]
fn reverse_loop_plays_backward_again_and_again() {
    let clip = walk(Mode::ReverseLoop);
    assert_eq!(clip.length(), 1.0);
    let at = |t| clip.frame_at(t);
    assert_eq!([at(1.0), at(1.25), at(1.8), at(2.0)], [2, 1, 0, 2]);
    let clips = [clip];
    let mut player = Player::new(WALK);
    assert_eq!(
        short(&player.advance(&clips, 2.0)),
        [3, 2, 1, 100, 3, 2, 1, 100, 3]
    );
    // Many small steps land where one long one does.
    let mut steps = Player::new(WALK);
    let mut fired = Vec::new();
    for _ in 0..16 {
        fired.extend(steps.advance(&clips, 0.125));
    }
    assert_eq!(short(&fired), [3, 2, 1, 100, 3, 2, 1, 100, 3]);
    assert_eq!(steps.frame(&clips), player.frame(&clips));
}

// Frame events (step 1b).

#[test]
fn one_long_step_fires_every_event_it_skips_once_in_order() {
    let clips = [walk(Mode::Once)];
    let mut player = Player::new(WALK);
    let fired = player.advance(&clips, 10.0);
    assert_eq!(short(&fired), [1, 2, 3, 200]);
    assert!(fired.iter().all(|f| f.clip == WALK));
    assert!(
        player.advance(&clips, 10.0).is_empty(),
        "finished fires once"
    );
}

#[test]
fn the_first_advance_fires_the_first_frames_events_even_at_0() {
    let clips = [walk(Mode::Once)];
    let mut player = Player::new(WALK);
    assert_eq!(short(&player.advance(&clips, 0.0)), [1]);
    assert!(
        player.advance(&clips, 0.0).is_empty(),
        "a zero step fires nothing after the first"
    );
    // Entering a frame fires it; staying in it doesn't.
    assert!(player.advance(&clips, 0.125).is_empty());
    assert_eq!(
        short(&player.advance(&clips, 0.125)),
        [2],
        "reaching 0.25 enters frame 11"
    );
}

#[test]
fn a_loop_fires_each_event_once_a_pass_with_looped_between() {
    let clips = [walk(Mode::Loop)];
    let mut player = Player::new(WALK);
    assert_eq!(
        short(&player.advance(&clips, 2.0)),
        [1, 2, 3, 100, 1, 2, 3, 100, 1]
    );
    // Reaching the end exactly fires looped and the next pass's first frame, once.
    let mut steps = Player::new(WALK);
    let mut fired = Vec::new();
    for _ in 0..8 {
        fired.extend(steps.advance(&clips, 0.25));
    }
    assert_eq!(short(&fired), [1, 2, 3, 100, 1, 2, 3, 100, 1]);
    assert!(fired.iter().all(|f| f.event != ClipEvent::Finished));
}

#[test]
fn ping_pong_fires_frames_on_the_way_back_too() {
    let clips = [walk(Mode::PingPong)];
    let mut player = Player::new(WALK);
    // 1 at 0, 2 at 0.25, 3 at 0.75, 2 at 1.0 (back), looped and 1 at 1.5.
    assert_eq!(short(&player.advance(&clips, 1.5)), [1, 2, 3, 2, 100, 1]);
}

#[test]
fn nothing_fires_while_paused() {
    let clips = [walk(Mode::Loop)];
    let mut player = Player::new(WALK);
    player.advance(&clips, 0.1);
    player.set_speed(0.0);
    for _ in 0..10 {
        assert!(player.advance(&clips, 1.0).is_empty());
    }
}

#[test]
fn a_frame_keeps_its_events_in_order_and_silent_frames_fire_nothing() {
    let clip = Clip::new(
        vec![frame(1, 0.5, &[]), frame(2, 0.5, &[7, 8, 9])],
        Mode::Once,
    );
    let clips = [clip];
    let mut player = Player::new(WALK);
    assert!(player.advance(&clips, 0.25).is_empty());
    assert_eq!(short(&player.advance(&clips, 0.5)), [7, 8, 9]);
    assert_eq!(short(&player.advance(&clips, 0.25)), [200]);
}

/// 600 steps at 60 Hz of a walk loop, a ping-pong idle and a once attack, on a scaled clock
/// with hit-stops and slow motion and a changing speed scale: each step's clip, time, frame and
/// fired events, then every player's state.
fn scripted_run() -> u64 {
    let clips = [
        walk(Mode::Loop),
        Clip::new(
            vec![
                frame(20, 0.3, &[4]),
                frame(21, 0.2, &[]),
                frame(22, 0.45, &[5, 6]),
            ],
            Mode::PingPong,
        ),
        Clip::new(
            vec![
                frame(30, 0.1, &[7]),
                frame(31, 0.35, &[8]),
                frame(32, 0.2, &[]),
            ],
            Mode::Once,
        ),
    ];
    let mut clock = ScaledClock::new();
    let mut players = [
        Player::new(ClipId(0)),
        Player::new(ClipId(1)),
        Player::new(ClipId(2)),
    ];
    let mut hasher = StateHasher::new();
    for step in 0..600u32 {
        if step % 97 == 13 {
            clock.hit_stop(0.3, 0.15);
        }
        if step == 300 {
            clock.set_scale(0.5);
        }
        if step % 150 == 75 {
            players[0].set_speed(1.0 + (step / 150) as f64 * 0.35);
        }
        let dt = clock.advance(1.0 / 60.0);
        for player in &mut players {
            for fired in player.advance(&clips, dt) {
                fired.clip.0.hash_state(&mut hasher);
                match fired.event {
                    ClipEvent::Frame(e) => (0u8, e).hash_state(&mut hasher),
                    ClipEvent::Looped => (1u8, 0u32).hash_state(&mut hasher),
                    ClipEvent::Finished => (2u8, 0u32).hash_state(&mut hasher),
                }
            }
            player.time().hash_state(&mut hasher);
            (player.frame(&clips) as u64).hash_state(&mut hasher);
            player.image(&clips).hash_state(&mut hasher);
        }
    }
    clock.hash_state(&mut hasher);
    for player in &players {
        player.hash_state(&mut hasher);
    }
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
