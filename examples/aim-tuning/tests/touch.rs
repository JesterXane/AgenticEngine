//! The tuning scene draws its on-screen touch controls (found by M10's demo: the stick and the
//! fire button worked on a phone but were not drawn). They are drawn as M2 specifies
//! (`docs/spec/ui.md`, "On-screen touch controls"): an `engine_ui::touch::TouchDraw` synced
//! once a step, as screen-pass sprites on a layer above the scene's own.

use aim_tuning::Tuning;
use aim_tuning::draw::{TOUCH_LAYER, TOUCH_TEXTURES};
use engine_host::Game;
use engine_platform::input::ActionMap;
use engine_platform::input::touch::Drawn;
use engine_platform::viewport::fit;
use engine_render::scene::Visual;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn the_stick_and_the_fire_button_are_drawn_above_the_scene() {
    let mut game = Tuning::new();
    let viewport = fit(game.config().fit, 1280, 720);
    let mut map = ActionMap::new();
    game.bind(&mut map);
    // The host draws before the first step's input, so the controls know the view.
    game.draw(0.0, &viewport);
    game.step(&map.take_step());
    game.draw(1.0, &viewport);

    let drawn = game.touch_controls().unwrap().drawn();
    let fire = drawn
        .iter()
        .find_map(|d| match *d {
            Drawn::Button { area, .. } => Some(area),
            _ => None,
        })
        .expect("the fire button");
    let stick = drawn
        .iter()
        .find_map(|d| match *d {
            Drawn::Stick { base, radius, .. } => Some((base, radius)),
            _ => None,
        })
        .expect("the move stick");

    let frame = game
        .scene()
        .unwrap()
        .frame(1.0, (viewport.width, viewport.height));
    let items: Vec<_> = frame.screen.items.iter().collect();
    let top = items.iter().map(|i| i.layer).max().unwrap();
    let touch: Vec<_> = items.iter().filter(|i| i.layer == TOUCH_LAYER).collect();
    assert_eq!(top, TOUCH_LAYER, "the controls are over everything else");
    // The stick's base and knob, the button's panel and its icon.
    assert_eq!(touch.len(), 4, "{touch:#?}");
    for item in &touch {
        let Visual::Sprite(sprite) = item.visual else {
            panic!("a control drawn as {:?}", item.visual);
        };
        assert!(TOUCH_TEXTURES.contains(&sprite.texture));
        assert!(sprite.tint.a > 0.0, "a control drawn invisible");
    }
    let at = |x: f64, y: f64| {
        touch
            .iter()
            .any(|i| (i.transform.m[4] - x).abs() < 1e-9 && (i.transform.m[5] - y).abs() < 1e-9)
    };
    assert!(at(fire.x, fire.y), "the fire panel at {fire:?}");
    let (base, radius) = stick;
    assert!(
        at(base.0 - radius, base.1 - radius),
        "the stick's base at {base:?}"
    );
    // On the phone's layout: the stick at the bottom left, the button at the bottom right.
    assert!(base.0 < viewport.width / 2.0 && base.1 > viewport.height / 2.0);
    assert!(fire.x > viewport.width / 2.0 && fire.y > viewport.height / 2.0);
}
