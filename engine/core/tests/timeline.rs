//! Keyframe tracks, event tracks and the playhead.

use engine_core::ease::Ease;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::timeline::{EventTrack, Key, Lerp, Playhead, Track};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn key<T>(time: f64, value: T, ease: Ease) -> Key<T> {
    Key { time, value, ease }
}

#[test]
fn lerp_hits_both_ends_exactly() {
    for (a, b) in [(0.1, 0.7), (-3.3, 1e-9), (5.0, 5.0)] {
        assert_eq!(f64::lerp(&a, &b, 0.0).to_bits(), a.to_bits());
        assert_eq!(f64::lerp(&a, &b, 1.0).to_bits(), b.to_bits());
    }
    assert_eq!(f64::lerp(&2.0, &4.0, 0.25), 2.5);
    assert_eq!(
        <(f64, f64)>::lerp(&(0.0, 10.0), &(4.0, 20.0), 0.5),
        (2.0, 15.0)
    );
    assert_eq!(
        <[f64; 3]>::lerp(&[0.0, 1.0, 2.0], &[1.0, 1.0, 0.0], 0.5),
        [0.5, 1.0, 1.0]
    );
    assert_eq!(f32::lerp(&0.0, &1.0, 0.5), 0.5);
}

#[test]
fn a_track_holds_its_ends_and_hits_each_key_exactly() {
    let track = Track::new(vec![
        key(1.0, 10.0, Ease::Linear),
        key(3.0, 20.0, Ease::Linear),
    ]);
    assert_eq!(track.sample(0.0), 10.0, "before the first key: held");
    assert_eq!(track.sample(1.0), 10.0);
    assert_eq!(track.sample(2.0), 15.0);
    assert_eq!(track.sample(3.0), 20.0);
    assert_eq!(track.sample(99.0), 20.0, "after the last key: held");
    assert_eq!(track.duration(), 3.0);
}

#[test]
fn the_earlier_keys_ease_shapes_the_segment() {
    let track = Track::new(vec![
        key(0.0, 0.0, Ease::OutQuad),
        key(1.0, 1.0, Ease::InQuad),
        key(2.0, 0.0, Ease::Linear),
    ]);
    assert_eq!(track.sample(0.5), 0.75, "out_quad(0.5)");
    assert_eq!(
        track.sample(1.5),
        0.75,
        "in_quad(0.5) = 0.25 of the way from 1 to 0"
    );
}

#[test]
fn keys_at_the_same_time_make_a_jump() {
    let track = Track::new(vec![
        key(0.0, 0.0, Ease::Linear),
        key(1.0, 1.0, Ease::Linear),
        key(1.0, 5.0, Ease::Linear),
        key(2.0, 6.0, Ease::Linear),
    ]);
    assert_eq!(track.sample(0.999), 0.999);
    assert_eq!(track.sample(1.0), 5.0, "at the jump: the later key");
    assert_eq!(track.sample(1.5), 5.5);
}

#[test]
fn one_key_is_a_constant() {
    let track = Track::new(vec![key(2.0, (1.0, 2.0), Ease::OutBack)]);
    assert_eq!(track.sample(-5.0), (1.0, 2.0));
    assert_eq!(track.sample(5.0), (1.0, 2.0));
}

#[test]
fn a_tween_is_a_two_key_track() {
    let tween = Track::tween(0.0, 8.0, 1.0, 2.0, Ease::InQuad);
    assert_eq!(tween.sample(1.0), 0.0);
    assert_eq!(tween.sample(2.0), 2.0, "in_quad(0.5) * 8");
    assert_eq!(tween.sample(3.0), 8.0);
}

/// A game's own type, tweened through its own Lerp.
#[derive(Clone, Debug, PartialEq)]
struct Color {
    r: u8,
    g: u8,
}

impl Lerp for Color {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        let mix = |x: u8, y: u8| f64::lerp(&(x as f64), &(y as f64), t).round() as u8;
        Color {
            r: mix(a.r, b.r),
            g: mix(a.g, b.g),
        }
    }
}

impl StateHash for Color {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.r.hash_state(hasher);
        self.g.hash_state(hasher);
    }
}

#[test]
fn games_tween_their_own_types() {
    let track = Track::new(vec![
        key(0.0, Color { r: 0, g: 200 }, Ease::Linear),
        key(1.0, Color { r: 100, g: 0 }, Ease::Linear),
    ]);
    assert_eq!(track.sample(0.5), Color { r: 50, g: 100 });
    assert_ne!(
        state_hash(&track),
        state_hash(&Track::tween(
            Color { r: 0, g: 200 },
            Color { r: 100, g: 1 },
            0.0,
            1.0,
            Ease::Linear,
        ))
    );
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn bad_tracks_are_rejected() {
    let panics = |keys: Vec<Key<f64>>| std::panic::catch_unwind(|| Track::new(keys)).is_err();
    assert!(panics(vec![]), "no keys");
    assert!(
        panics(vec![
            key(1.0, 0.0, Ease::Linear),
            key(0.5, 0.0, Ease::Linear)
        ]),
        "out of order"
    );
    assert!(panics(vec![key(f64::NAN, 0.0, Ease::Linear)]), "NaN time");
    assert!(
        panics(vec![key(f64::INFINITY, 0.0, Ease::Linear)]),
        "infinite time"
    );
}

fn beats() -> EventTrack<&'static str> {
    EventTrack::new(vec![
        (0.0, "start"),
        (0.5, "squelch"),
        (0.5, "splash"),
        (1.0, "whimper"),
    ])
}

#[test]
fn events_fire_when_the_playhead_crosses_them_in_order() {
    let track = beats();
    let mut head = Playhead::once();
    head.advance(0.25);
    assert_eq!(
        head.crossed(&track),
        [&"start"],
        "the first step includes time 0"
    );
    head.advance(0.25);
    assert_eq!(
        head.crossed(&track),
        [&"squelch", &"splash"],
        "reaching an event's time fires it; same-time events keep their order"
    );
    head.advance(0.75);
    assert_eq!(head.crossed(&track), [&"whimper"]);
    head.advance(1.0);
    assert!(head.crossed(&track).is_empty());
    assert_eq!(head.time(), 2.25);
}

#[test]
fn one_long_step_fires_everything_it_skips() {
    let track = beats();
    let mut head = Playhead::once();
    head.advance(5.0);
    assert_eq!(
        head.crossed(&track),
        [&"start", &"squelch", &"splash", &"whimper"]
    );
}

#[test]
fn a_zero_step_fires_nothing_after_the_first() {
    let track = beats();
    let mut head = Playhead::once();
    head.advance(0.0);
    assert_eq!(head.crossed(&track), [&"start"]);
    head.advance(0.0);
    assert!(head.crossed(&track).is_empty());
}

#[test]
fn a_looping_playhead_wraps_and_fires_events_once_per_pass() {
    let track = EventTrack::new(vec![(0.0, "a"), (0.5, "b"), (1.0, "never")]);
    let mut head = Playhead::looping(1.0);
    head.advance(0.25);
    assert_eq!(head.crossed(&track), [&"a"]);
    head.advance(0.5);
    assert_eq!(head.crossed(&track), [&"b"]);
    head.advance(0.5);
    assert_eq!(head.crossed(&track), [&"a"], "the second pass starts");
    assert_eq!(head.time(), 0.25, "local time wraps");
    assert_eq!(head.total(), 1.25);
    head.advance(2.0);
    assert_eq!(
        head.crossed(&track),
        [&"b", &"a", &"b", &"a"],
        "several passes in one step, in time order; events at the loop length never fire"
    );
}

#[test]
fn value_tracks_follow_a_looping_playhead() {
    let track = Track::new(vec![
        key(0.0, 0.0, Ease::Linear),
        key(1.0, 4.0, Ease::Linear),
    ]);
    let mut head = Playhead::looping(2.0);
    head.advance(2.5);
    assert_eq!(head.sample(&track), 2.0);
    let mut once = Playhead::once();
    once.advance(2.5);
    assert_eq!(once.sample(&track), 4.0);
}

#[test]
fn playheads_hash_their_time_and_loop() {
    let mut a = Playhead::once();
    a.advance(0.5);
    let mut b = Playhead::once();
    b.advance(0.25);
    assert_ne!(state_hash(&a), state_hash(&b));
    assert_ne!(
        state_hash(&Playhead::once()),
        state_hash(&Playhead::looping(1.0))
    );
    let numbered = |second: u32| EventTrack::new(vec![(0.0, 1u32), (0.5, second)]);
    assert_eq!(state_hash(&numbered(2)), state_hash(&numbered(2)));
    assert_ne!(state_hash(&numbered(2)), state_hash(&numbered(3)));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn bad_playheads_and_event_tracks_are_rejected() {
    assert!(std::panic::catch_unwind(|| Playhead::looping(0.0)).is_err());
    assert!(std::panic::catch_unwind(|| Playhead::once().advance(-0.1)).is_err());
    assert!(std::panic::catch_unwind(|| EventTrack::new(vec![(1.0, 1), (0.0, 2)])).is_err());
}

/// 600 steps at 60 Hz of a looping playhead driven by a scaled clock with hit-stops and slow
/// motion, sampling tracks of several eases (one a bezier) and collecting crossed events.
fn scripted_run() -> u64 {
    use engine_core::scaled_clock::ScaledClock;
    use engine_core::state_hash::StateHasher;
    let position = Track::new(vec![
        key(0.0, (0.0, 0.0), Ease::OutBack),
        key(0.4, (10.0, -3.0), Ease::InOutSine),
        key(0.9, (-2.5, 7.25), Ease::OutBounce),
        key(1.3, (0.0, 0.0), Ease::Linear),
    ]);
    let alpha = Track::new(vec![
        key(
            0.1,
            0.0,
            Ease::Bezier {
                x1: 0.42,
                y1: 0.0,
                x2: 0.58,
                y2: 1.0,
            },
        ),
        key(0.7, 1.0, Ease::InElastic),
        key(1.2, 0.3, Ease::Linear),
    ]);
    let beats = EventTrack::new(vec![(0.0, 1u32), (0.33, 2), (0.33, 3), (1.0, 4)]);
    let mut clock = ScaledClock::new();
    let mut head = Playhead::looping(1.3);
    let mut hasher = StateHasher::new();
    for step in 0..600u32 {
        if step % 97 == 13 {
            clock.hit_stop(0.3, 0.15);
        }
        if step == 300 {
            clock.set_scale(0.5);
        }
        head.advance(clock.advance(1.0 / 60.0));
        head.sample(&position).hash_state(&mut hasher);
        head.sample(&alpha).hash_state(&mut hasher);
        for event in head.crossed(&beats) {
            event.hash_state(&mut hasher);
        }
    }
    clock.hash_state(&mut hasher);
    head.hash_state(&mut hasher);
    hasher.finish()
}

/// Recorded natively on Oct 30, 2026; the WebAssembly build must match.
const SCRIPTED_GOLDEN: u64 = 0xf650_26a8_a091_b305;

#[test]
fn a_scripted_run_matches_its_golden_hash() {
    let hash = scripted_run();
    assert_eq!(hash, SCRIPTED_GOLDEN, "got {hash:#018x}");
}
