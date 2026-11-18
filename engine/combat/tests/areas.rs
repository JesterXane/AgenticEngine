//! Track H step 3, area effects (`DECISIONS.md`, 2026-11-18, "Track H step 3, area effects"): a
//! ring from a point growing to its reach over its time, carrying a hit's mask and effect; a shape
//! is reached once the ring's edge gets to its nearest point.

use engine_combat::{Area, HitEffect, Posed, Role};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const CREATURE: u32 = 2;

fn flare() -> Area {
    Area::new(
        "flare",
        (0.0, 0.0),
        130.0,
        0.2,
        CREATURE,
        HitEffect {
            stun: 1.5,
            push: (720.0, 6.0),
            ..HitEffect::default()
        },
    )
}

fn shell(x: i32, layer: u32) -> Posed {
    Posed {
        name: "shell".into(),
        role: Role::Hurt { layer },
        shape: TriggerShape::Box(Aabb::new(IVec2::new(x, -5), IVec2::new(20, 10))),
        effect: None,
    }
}

#[test]
fn the_ring_grows_to_its_reach_over_its_time_then_is_done() {
    let mut a = flare();
    assert_eq!(a.radius(), 0.0);
    assert!(!a.done());
    a.step(0.1);
    assert!((a.radius() - 65.0).abs() < 1e-9, "halfway");
    a.step(0.1);
    assert!((a.radius() - 130.0).abs() < 1e-9);
    assert!(a.done());
    a.step(1.0);
    assert_eq!(a.radius(), 130.0, "it holds its reach");
}

#[test]
fn an_area_with_no_time_is_full_at_once() {
    let a = Area::new(
        "burst",
        (0.0, 0.0),
        50.0,
        0.0,
        CREATURE,
        HitEffect::default(),
    );
    assert_eq!(a.radius(), 50.0);
    assert!(a.done());
}

#[test]
fn a_shape_is_reached_once_the_edge_gets_to_its_nearest_point_on_a_layer_in_its_mask() {
    let mut a = flare();
    let near = shell(40, CREATURE);
    let far = shell(100, CREATURE);
    a.step(0.05);
    // 32.5 out (33 rounded): short of the near shell's edge at 40.
    assert!(!a.reaches(&near));
    a.step(0.05);
    // 65 out: the near shell (from 40) is reached, the far one (from 100) not yet.
    assert!(a.reaches(&near) && !a.reaches(&far));
    a.step(0.1);
    assert!(a.reaches(&far), "130 out");
    assert!(!a.reaches(&shell(40, 1)), "not a layer in its mask");
    assert!(!a.reaches(&shell(200, CREATURE)), "beyond its reach");
    let bite = Posed {
        role: Role::Hit { mask: CREATURE },
        effect: Some(HitEffect::default()),
        ..shell(40, CREATURE)
    };
    assert!(!a.reaches(&bite), "an area reaches hurt shapes only");
}

#[test]
fn an_area_carries_its_name_point_and_effect() {
    let a = flare();
    assert_eq!(a.name(), "flare");
    assert_eq!(a.centre(), (0.0, 0.0));
    assert_eq!(a.effect().stun, 1.5);
}
