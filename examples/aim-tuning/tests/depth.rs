//! Arrows are drawn in depth order with the trees and deer (found in M10's demo review: every
//! arrow was drawn after all the trees and deer, so an arrow behind a trunk showed in front of
//! it). The scene draws far things first, each on the next screen-pass layer.

use aim_tuning::draw::Drawing;
use aim_tuning::hunt::{Arrow, EYE_HEIGHT, Hunt, TREES};
use engine_core::vec::{Vec2, Vec3};
use engine_physics::{Projectile, ProjectileKind};
use engine_render::color::Color;
use engine_render::scene::{DrawItem, Visual};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEW: (f64, f64) = (960.0, 540.0);

fn arrow_at(at: Vec3) -> Arrow {
    let kind = ProjectileKind {
        gravity: Vec3::ZERO,
        drag: 0.0,
        half: 0.05,
        pierce: 0,
        solid_mask: 0,
        target_mask: 0,
    };
    Arrow {
        id: 0,
        flight: Projectile::launch(&kind, at, Vec3::new(0.0, 1.0, 0.0), Vec2::ZERO),
        bent: false,
        age: 0,
    }
}

fn tint(item: &DrawItem) -> Option<Color> {
    match item.visual {
        Visual::Sprite(s) => Some(s.tint),
        _ => None,
    }
}

/// The layers of the arrow's square and of the trunk drawn over the arrow's place.
fn layers(h: &Hunt) -> (i32, i32) {
    let mut d = Drawing::default();
    d.draw(h, VIEW, false);
    let frame = d.scene.frame(1.0, VIEW);
    let items = &frame.screen.items;
    let arrow = items
        .iter()
        .find(|i| tint(i) == Some(Color::srgb8(30, 30, 30, 255)))
        .expect("the arrow is drawn");
    let (ax, ay) = (arrow.transform.m[4], arrow.transform.m[5]);
    let trunk = items
        .iter()
        .filter(|i| tint(i) == Some(Color::srgb8(70, 52, 38, 255)))
        .find(|i| {
            // The painter places a sprite by translation; its size is in the visual.
            let (x, y) = (i.transform.m[4], i.transform.m[5]);
            let Visual::Sprite(s) = i.visual else {
                return false;
            };
            ax >= x && ax <= x + s.size.0 && ay >= y && ay <= y + s.size.1
        })
        .expect("a trunk drawn over the arrow's place");
    (arrow.layer, trunk.layer)
}

#[test]
fn an_arrow_behind_a_trunk_is_drawn_before_it_and_one_in_front_after_it() {
    let (x, y) = TREES[2];
    let trunk = Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
    for (scale, behind) in [(1.5, true), (0.6, false)] {
        let mut h = Hunt::new();
        let on_line = trunk * scale;
        h.arrows
            .push(arrow_at(Vec3::new(on_line.x, on_line.y, EYE_HEIGHT)));
        let (arrow, tree) = layers(&h);
        if behind {
            assert!(arrow < tree, "behind: arrow layer {arrow}, trunk {tree}");
        } else {
            assert!(arrow > tree, "in front: arrow layer {arrow}, trunk {tree}");
        }
    }
}
