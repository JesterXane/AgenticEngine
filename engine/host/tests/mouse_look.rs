//! Mouse look in the host (track G, M5 step 5 in `docs/design/g-controls-fpview.md`;
//! `DECISIONS.md`, 2026-11-09, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13": a delta action
//! kind shared with mouse look). A game that wants mouse look has the pointer locked on a click,
//! and raw motion reaches its action map as `InputEvent::MouseMotion` (`DeltaSource::MouseMotion`)
//! while the lock holds.
//!
//! Written before the code; not yet run.

use engine_host::mouse_look::{Grab, MouseLook};
use engine_platform::input::{InputEvent, MouseButton, PointerKind};
use engine_platform::viewport::{Fit, Viewport, fit};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// 1280x800 for a 960x540 game: 4/3 device pixels per logical pixel.
fn viewport() -> Viewport {
    fit(
        Fit::Fixed {
            width: 960.0,
            height: 540.0,
            max_scale: 4.0,
        },
        1280,
        800,
    )
}

fn press(kind: PointerKind) -> InputEvent {
    InputEvent::PointerDown {
        id: 0,
        kind,
        button: MouseButton::Left,
        x: 10.0,
        y: 10.0,
    }
}

/// A mouse look locked natively (no page to ask): click, lock granted, next frame.
fn locked() -> MouseLook {
    let mut look = MouseLook::new();
    assert_eq!(
        look.pressed(&press(PointerKind::Mouse), true),
        Some(Grab::Lock)
    );
    look.lock_result(true);
    assert_eq!(look.frame(true, true, None), None);
    assert!(look.is_locked());
    look
}

#[test]
fn nothing_is_locked_until_a_click() {
    let mut look = MouseLook::new();
    assert!(!look.is_locked());
    assert_eq!(look.frame(true, true, None), None);
    assert!(!look.is_locked());
    // No motion goes through unlocked.
    assert_eq!(look.motion((5.0, 5.0), &viewport()), None);
}

#[test]
fn a_mouse_click_asks_for_the_lock_when_the_game_wants_mouse_look() {
    let mut look = MouseLook::new();
    assert_eq!(
        look.pressed(&press(PointerKind::Mouse), false),
        None,
        "not wanted"
    );
    assert_eq!(
        look.pressed(&press(PointerKind::Touch), true),
        None,
        "a touch"
    );
    assert_eq!(look.pressed(&press(PointerKind::Pen), true), None, "a pen");
    let moved = InputEvent::PointerMoved {
        id: 0,
        kind: PointerKind::Mouse,
        x: 1.0,
        y: 1.0,
    };
    assert_eq!(look.pressed(&moved, true), None, "a move");
    assert_eq!(
        look.pressed(&press(PointerKind::Mouse), true),
        Some(Grab::Lock)
    );
}

#[test]
fn a_refused_lock_waits_for_the_next_click() {
    let mut look = MouseLook::new();
    look.pressed(&press(PointerKind::Mouse), true);
    look.lock_result(false);
    assert_eq!(look.frame(true, true, None), None);
    assert!(!look.is_locked());
    assert_eq!(
        look.pressed(&press(PointerKind::Mouse), true),
        Some(Grab::Lock)
    );
}

#[test]
fn a_locked_pointer_is_not_asked_for_again() {
    let mut look = locked();
    assert_eq!(look.pressed(&press(PointerKind::Mouse), true), None);
}

#[test]
fn raw_motion_while_locked_is_mouse_motion_in_logical_pixels() {
    let look = locked();
    // 4/3 device pixels per logical pixel.
    assert_eq!(
        look.motion((8.0, -4.0), &viewport()),
        Some(InputEvent::MouseMotion { dx: 6.0, dy: -3.0 })
    );
}

#[test]
fn raw_motion_follows_a_clamped_web_surface() {
    let mut look = locked();
    // The surface is half the window's size, as a clamped canvas is.
    look.set_surface_scale(0.5);
    assert_eq!(
        look.motion((8.0, 0.0), &viewport()),
        Some(InputEvent::MouseMotion { dx: 3.0, dy: 0.0 })
    );
}

#[test]
fn motion_that_is_not_finite_is_dropped() {
    let look = locked();
    assert_eq!(look.motion((f64::NAN, 1.0), &viewport()), None);
    assert_eq!(look.motion((1.0, f64::INFINITY), &viewport()), None);
}

#[test]
fn the_lock_is_let_go_when_the_game_stops_wanting_it() {
    let mut look = locked();
    assert_eq!(look.frame(false, true, None), Some(Grab::Release));
    assert!(!look.is_locked());
    assert_eq!(look.motion((5.0, 5.0), &viewport()), None);
    // Already let go: nothing more to do.
    assert_eq!(look.frame(false, true, None), None);
}

#[test]
fn losing_focus_lets_go_and_a_click_on_return_locks_again() {
    let mut look = locked();
    assert_eq!(look.frame(true, false, None), Some(Grab::Release));
    assert!(!look.is_locked());
    assert_eq!(
        look.pressed(&press(PointerKind::Mouse), true),
        Some(Grab::Lock)
    );
}

#[test]
fn on_the_web_the_lock_holds_once_the_page_has_it() {
    let mut look = MouseLook::new();
    look.pressed(&press(PointerKind::Mouse), true);
    look.lock_result(true);
    // The page grants it a little later: until then, no motion and no second request.
    assert_eq!(look.frame(true, true, Some(false)), None);
    assert!(!look.is_locked());
    assert_eq!(look.motion((5.0, 5.0), &viewport()), None);
    assert_eq!(look.frame(true, true, Some(true)), None);
    assert!(look.is_locked());
    assert!(look.motion((3.0, 3.0), &viewport()).is_some());
}

#[test]
fn on_the_web_escape_ending_the_lock_stops_the_motion() {
    let mut look = MouseLook::new();
    look.pressed(&press(PointerKind::Mouse), true);
    look.lock_result(true);
    look.frame(true, true, Some(true));
    // The browser lets go on Escape without telling winit; the page no longer has it. The host
    // lets go too (showing the cursor it hid), which the page has already done.
    assert_eq!(look.frame(true, true, Some(false)), Some(Grab::Release));
    assert!(!look.is_locked());
    assert_eq!(look.motion((5.0, 5.0), &viewport()), None);
    // The next click asks again.
    assert_eq!(
        look.pressed(&press(PointerKind::Mouse), true),
        Some(Grab::Lock)
    );
}

// The click that locks is swallowed (`DECISIONS.md`, 2026-11-12, "Track G, M5 steps 1 to 5 and
// 8 as built", answer 1): only later clicks reach the game.

fn release(kind: PointerKind) -> InputEvent {
    InputEvent::PointerUp {
        id: 0,
        kind,
        button: MouseButton::Left,
        x: 10.0,
        y: 10.0,
    }
}

#[test]
fn the_locking_click_and_its_release_are_swallowed() {
    let mut look = MouseLook::new();
    let down = press(PointerKind::Mouse);
    let up = release(PointerKind::Mouse);
    // The press that asks for the lock doesn't reach the game, nor does its release.
    assert_eq!(look.pressed(&down, true), Some(Grab::Lock));
    assert!(look.swallows(&down));
    look.lock_result(true);
    look.frame(true, true, None);
    assert!(look.swallows(&up));
    // Once locked, clicks reach the game, press and release.
    assert_eq!(look.pressed(&down, true), None);
    assert!(!look.swallows(&down));
    assert!(!look.swallows(&up));
}

#[test]
fn clicks_reach_the_game_when_it_does_not_want_mouse_look() {
    let mut look = MouseLook::new();
    let down = press(PointerKind::Mouse);
    assert_eq!(look.pressed(&down, false), None);
    assert!(!look.swallows(&down));
    assert!(!look.swallows(&release(PointerKind::Mouse)));
}

#[test]
fn a_refused_lock_still_swallows_its_click_and_the_next_click_asks_again() {
    let mut look = MouseLook::new();
    let down = press(PointerKind::Mouse);
    look.pressed(&down, true);
    assert!(look.swallows(&down));
    look.lock_result(false);
    assert!(look.swallows(&release(PointerKind::Mouse)));
    assert_eq!(look.pressed(&down, true), Some(Grab::Lock));
    assert!(look.swallows(&down));
}

#[test]
fn other_events_are_never_swallowed() {
    let mut look = MouseLook::new();
    look.pressed(&press(PointerKind::Mouse), true);
    let moved = InputEvent::PointerMoved {
        id: 0,
        kind: PointerKind::Mouse,
        x: 1.0,
        y: 1.0,
    };
    assert!(!look.swallows(&moved));
    assert!(!look.swallows(&release(PointerKind::Touch)));
    assert!(!look.swallows(&InputEvent::MouseMotion { dx: 1.0, dy: 0.0 }));
}
