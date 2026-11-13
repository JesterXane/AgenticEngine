//! The debug overlay's settings squares (M10 step 9), read from the scene's drawing. Found in
//! M10's demo review: the preset's three squares lit `i < level`, so Off lit none, Gentle one,
//! Strong two, and the third never lit. Each square now stands for one preset (Off, Gentle,
//! Strong, left to right) and only the chosen one is lit; the next two squares are mouse assist
//! and lock-on.

use aim_tuning::draw::Drawing;
use aim_tuning::hunt::{Hunt, Preset};
use engine_render::color::Color;
use engine_render::scene::Visual;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEW: (f64, f64) = (960.0, 540.0);

/// Whether each of the five squares at the top left (three for the preset, then the mouse and
/// lock-on) is lit, read from the drawn sprites.
fn squares(h: &Hunt) -> [bool; 5] {
    let mut d = Drawing::default();
    d.draw(h, VIEW, true);
    let frame = d.scene.frame(1.0, VIEW);
    let lit = Color::srgb8(255, 255, 255, 230);
    let dark = Color::srgb8(40, 40, 40, 160);
    let mut out = [false; 5];
    for (i, x) in [12.0, 30.0, 48.0, 80.0, 98.0].into_iter().enumerate() {
        let item = frame
            .screen
            .items
            .iter()
            .find(|item| {
                (item.transform.m[4] - x).abs() < 1e-9
                    && (item.transform.m[5] - 12.0).abs() < 1e-9
                    && matches!(item.visual, Visual::Sprite(s) if s.size == (14.0, 14.0))
            })
            .unwrap_or_else(|| panic!("no square at x = {x}"));
        let Visual::Sprite(sprite) = item.visual else {
            unreachable!()
        };
        assert!(
            sprite.tint == lit || sprite.tint == dark,
            "{:?}",
            sprite.tint
        );
        out[i] = sprite.tint == lit;
    }
    out
}

#[test]
fn the_lit_square_is_the_chosen_preset() {
    let mut h = Hunt::new();
    h.set_preset(Preset::Off);
    assert_eq!(squares(&h)[..3], [true, false, false]);
    h.set_preset(Preset::Gentle);
    assert_eq!(squares(&h)[..3], [false, true, false]);
    h.set_preset(Preset::Strong);
    assert_eq!(squares(&h)[..3], [false, false, true]);
}

#[test]
fn the_mouse_square_shows_mouse_assist_on_even_at_off() {
    let mut h = Hunt::new();
    assert_eq!(squares(&h)[3..], [false, false]);
    h.set_mouse_assist(true);
    h.set_preset(Preset::Off);
    assert_eq!(squares(&h)[3..], [true, false], "on, at strength 0");
    h.set_lock_on(true);
    assert_eq!(squares(&h)[3..], [true, true]);
}
