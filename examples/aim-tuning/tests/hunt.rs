//! The tuning scene's simulation, headless (M10 step 9, `docs/design/g-aim-assist.md`). The
//! scene itself is for the owner to play on a pad and a phone; these check that it is wired as
//! decided: assist starts gentle with the mouse and lock-on off, a still player's view stays
//! still, with assist off the look is `Look::apply` on the summed input, and it replays.
//!
//! Written before the code; not run yet.

use aim_tuning::hunt::{DT, Hunt, HuntInput, Preset};
use engine_core::math::{cos, sin};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn pose_bits(h: &Hunt) -> [u64; 5] {
    let p = h.pose;
    [
        p.position.x.to_bits(),
        p.position.y.to_bits(),
        p.position.z.to_bits(),
        p.yaw.to_bits(),
        p.pitch.to_bits(),
    ]
}

#[test]
fn it_starts_gentle_with_the_mouse_and_lock_on_off() {
    let h = Hunt::new();
    assert_eq!(h.preset, Preset::Gentle);
    assert_eq!(h.settings.strength.mouse, 0.0);
    assert!(!h.settings.strength.lock_on);
    assert_eq!(h.settings.touch.slowdown, 0.0, "touch gets no slowdown");
    assert!(h.settings.check().is_ok());
    assert!(h.window.check().is_ok());
}

#[test]
fn presets_cycle_and_set_the_pad_and_touch_strengths() {
    assert_eq!(Preset::Off.next(), Preset::Gentle);
    assert_eq!(Preset::Gentle.next(), Preset::Strong);
    assert_eq!(Preset::Strong.next(), Preset::Off);
    let mut h = Hunt::new();
    for preset in [Preset::Off, Preset::Gentle, Preset::Strong] {
        h.set_preset(preset);
        let (pad, touch) = preset.strengths();
        assert_eq!(
            (h.settings.strength.pad, h.settings.strength.touch),
            (pad, touch)
        );
        assert_eq!(
            h.settings.strength.mouse, 0.0,
            "the preset leaves the mouse alone"
        );
    }
    assert_eq!(Preset::Off.strengths(), (0.0, 0.0));
    h.set_mouse_assist(true);
    assert_eq!(h.settings.strength.mouse, Preset::Strong.strengths().0);
    h.set_mouse_assist(false);
    assert_eq!(h.settings.strength.mouse, 0.0);
}

#[test]
fn a_still_player_never_sees_the_view_move() {
    let mut h = Hunt::new();
    let start = pose_bits(&h);
    for _ in 0..600 {
        h.advance(&HuntInput::default());
        assert_eq!(pose_bits(&h), start);
        assert_eq!(h.added.x, 0.0);
    }
}

#[test]
fn with_assist_off_the_look_is_the_plain_look() {
    // Mouse, touch and pad all looking at once, assist off (and the mouse off as it starts).
    let mut h = Hunt::new();
    h.set_preset(Preset::Off);
    let mut plain = h.pose;
    for step in 0..300 {
        let t = f64::from(step) * DT;
        let input = HuntInput {
            mouse_look: (3.0 * sin(t), cos(2.0 * t)),
            touch_look: (2.0 * cos(t), 0.5 * sin(t)),
            pad_look: (0.4 * sin(0.7 * t), -0.2 * cos(t)),
            ..HuntInput::default()
        };
        h.advance(&input);
        let delta = (
            input.mouse_look.0 + input.touch_look.0 + 0.0 + 0.0,
            input.mouse_look.1 + input.touch_look.1 + 0.0 + 0.0,
        );
        let stick = (
            0.0 + 0.0 + input.pad_look.0 + input.key_look.0,
            0.0 + 0.0 + input.pad_look.1 + input.key_look.1,
        );
        h.look.apply(&mut plain, delta, stick, DT);
        assert_eq!(h.pose.yaw.to_bits(), plain.yaw.to_bits(), "step {step}");
        assert_eq!(h.pose.pitch.to_bits(), plain.pitch.to_bits(), "step {step}");
    }
}

#[test]
fn an_arrow_is_loosed_and_flies() {
    let mut h = Hunt::new();
    h.advance(&HuntInput {
        fire: true,
        ..HuntInput::default()
    });
    assert_eq!(h.fired, 1);
    assert_eq!(h.arrows.len(), 1);
    for _ in 0..10 {
        h.advance(&HuntInput::default());
    }
    assert!(h.arrows[0].flight.time > 0.0);
    // Four seconds on it is gone.
    for _ in 0..240 {
        h.advance(&HuntInput::default());
    }
    assert!(h.arrows.is_empty());
}

/// Two minutes of a scripted pad player sweeping after the deer and loosing an arrow every
/// second and a half.
fn scripted() -> (u64, u32, u32) {
    let mut h = Hunt::new();
    for step in 0..1200u32 {
        let t = f64::from(step) * DT;
        h.advance(&HuntInput {
            pad_look: (0.5 * sin(0.6 * t), 0.1 * cos(t)),
            pad_move: if step % 300 < 60 {
                (0.0, -0.5)
            } else {
                (0.0, 0.0)
            },
            fire: step % 90 == 89,
            ..HuntInput::default()
        });
    }
    (h.hash(), h.fired, h.bent)
}

#[test]
fn a_scripted_hunt_is_the_same_every_time() {
    let a = scripted();
    assert_eq!(a, scripted());
    assert_eq!(a.1, 13);
}

/// Mouse assist is its own on/off setting (found in M10's demo review: with it on, Off set the
/// mouse's strength to 0 and a later Gentle or Strong left it off). A preset changes its
/// strength and never turns it off or on.
#[test]
fn mouse_assist_stays_on_through_the_presets() {
    let mut h = Hunt::new();
    assert!(!h.mouse_assist);
    h.set_mouse_assist(true);
    assert!(h.mouse_assist);
    assert_eq!(h.settings.strength.mouse, Preset::Gentle.strengths().0);
    h.set_preset(Preset::Off);
    assert!(h.mouse_assist, "Off doesn't turn mouse assist off");
    assert_eq!(h.settings.strength.mouse, 0.0);
    for preset in [Preset::Gentle, Preset::Strong, Preset::Gentle] {
        h.set_preset(preset);
        assert!(h.mouse_assist);
        assert_eq!(
            h.settings.strength.mouse,
            preset.strengths().0,
            "{preset:?}"
        );
    }
    // Turned off, presets leave it off.
    h.set_mouse_assist(false);
    for preset in [Preset::Off, Preset::Strong] {
        h.set_preset(preset);
        assert!(!h.mouse_assist);
        assert_eq!(h.settings.strength.mouse, 0.0);
    }
}
