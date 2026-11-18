//! Track H step 1, hit and hurt shapes (`DECISIONS.md`, 2026-11-18, "Track H step 1, hit and hurt
//! shapes" and "Track H step 1: the shape file, layer names and overlap"): a game's layer list, a
//! figure's shape file read through engine-agent's TOML reader, and its shapes posed on bones or
//! listed per clip frame, as trigger shapes in whole world units.

use std::f64::consts::FRAC_PI_2;

use engine_combat::{CombatShapes, HitEffect, Layers, Posed, Responses, Role, TargetSpec, meets};
use engine_core::transform::{Affine, Transform};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn layers() -> Layers {
    Layers::new(&["wanderer", "creature", "breakable"]).unwrap()
}

/// The sketch the owner approved, with a bone named `jaw` and one named `body`.
const BEETLE: &str = r#"
[[hurt]]
name = "shell"
bone = "body"
layer = "creature"
box = [-22, -12, 44, 12]

[[hit]]
name = "bite"
bone = "jaw"
mask = ["wanderer"]
circle = [10, 0, 8]
clip = "bite"
frames = [3, 5]

[[hurt]]
name = "whole"
layer = "creature"
box = [0, 0, 4, 4]

[[frame]]
clip = "lunge"
index = 2
hit = [{ name = "tip", mask = ["wanderer", "breakable"], polygon = [[0, 0], [20, -4], [20, 4]] }]
"#;

fn bx(x: i32, y: i32, w: i32, h: i32) -> TriggerShape {
    TriggerShape::Box(Aabb::new(IVec2::new(x, y), IVec2::new(w, h)))
}

#[test]
fn a_games_layers_are_named_bits() {
    let l = layers();
    assert_eq!(l.bit("wanderer"), Some(1));
    assert_eq!(l.bit("breakable"), Some(4));
    assert_eq!(l.bit("ghost"), None);
    assert_eq!(l.mask(&["wanderer", "breakable"]), Ok(5));
    assert!(l.mask(&["ghost"]).unwrap_err().contains("ghost"));
    assert!(Layers::new(&["a", "a"]).is_err(), "a name twice");
    let many: Vec<String> = (0..33).map(|i| format!("l{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(Layers::new(&many).is_err(), "more than 32");
}

/// Each bone's place in the world: `body` at (100, 50); `jaw` 30 to its right, turned a quarter.
fn bone(name: &str) -> Option<Affine> {
    let body = Transform::at(100.0, 50.0).matrix();
    match name {
        "body" => Some(body),
        "jaw" => Some(
            body.then_local(
                Transform {
                    translation: (30.0, 0.0),
                    rotation: FRAC_PI_2,
                    scale: (1.0, 1.0),
                }
                .matrix(),
            ),
        ),
        _ => None,
    }
}

fn names(posed: &[Posed]) -> Vec<&str> {
    posed.iter().map(|p| p.name.as_str()).collect()
}

#[test]
fn a_figures_file_reads_its_shapes_and_poses_them_on_its_bones() {
    let shapes = CombatShapes::read(BEETLE, &layers()).unwrap();
    let root = Transform::at(200.0, 300.0).matrix();
    let idle = shapes.pose(root, bone, None).unwrap();
    assert_eq!(
        names(&idle),
        ["shell", "whole"],
        "the bite only on its frames"
    );
    assert_eq!(idle[0].role, Role::Hurt { layer: 2 });
    assert_eq!(idle[0].shape, bx(78, 38, 44, 12), "on the body bone");
    assert_eq!(
        idle[1].shape,
        bx(200, 300, 4, 4),
        "no bone: on the figure's root"
    );

    let biting = shapes.pose(root, bone, Some(("bite", 4))).unwrap();
    assert_eq!(names(&biting), ["shell", "bite", "whole"]);
    assert_eq!(biting[1].role, Role::Hit { mask: 1 });
    // The jaw at (130, 50), turned a quarter: the circle's (10, 0) lands at (130, 60).
    let TriggerShape::Circle(c) = biting[1].shape.clone() else {
        panic!("a circle")
    };
    assert_eq!((c.centre(), c.radius()), (IVec2::new(130, 60), 8));
    assert_eq!(
        names(&shapes.pose(root, bone, Some(("bite", 6))).unwrap()),
        ["shell", "whole"],
        "past its last frame"
    );

    let lunging = shapes.pose(root, bone, Some(("lunge", 2))).unwrap();
    assert_eq!(
        names(&lunging),
        ["shell", "whole", "tip"],
        "a frame's own list"
    );
    assert_eq!(lunging[2].role, Role::Hit { mask: 5 });
    let TriggerShape::Polygon(p) = lunging[2].shape.clone() else {
        panic!("a polygon")
    };
    let at = |x, y| IVec2::new(x, y);
    assert_eq!(p.corners(), [at(200, 300), at(220, 296), at(220, 304)]);
}

#[test]
fn a_turned_box_becomes_a_polygon_and_a_scaled_circle_grows() {
    let text = r#"
[[hurt]]
name = "plate"
bone = "arm"
layer = "creature"
box = [0, 0, 10, 4]

[[hit]]
name = "fist"
bone = "arm"
mask = ["wanderer"]
circle = [0, 0, 3]
"#;
    let shapes = CombatShapes::read(text, &layers()).unwrap();
    let arm = |_: &str| {
        Some(
            Transform {
                translation: (0.0, 0.0),
                rotation: FRAC_PI_2,
                scale: (2.0, 3.0),
            }
            .matrix(),
        )
    };
    let posed = shapes.pose(Affine::IDENTITY, arm, None).unwrap();
    let TriggerShape::Polygon(p) = posed[0].shape.clone() else {
        panic!("a turned box is a polygon: {:?}", posed[0].shape)
    };
    assert_eq!(p.corners().len(), 4);
    let TriggerShape::Circle(c) = posed[1].shape.clone() else {
        panic!("a circle")
    };
    assert_eq!(c.radius(), 9, "the larger of its axes' scales, 3");
}

#[test]
fn a_hit_meets_a_hurt_only_on_a_layer_in_its_mask_and_where_they_share_area() {
    let shapes = CombatShapes::read(BEETLE, &layers()).unwrap();
    let biting = shapes
        .pose(Affine::IDENTITY, bone, Some(("bite", 3)))
        .unwrap();
    let bite = &biting[1];
    let posed = |layer: &str, shape| Posed {
        name: "target".into(),
        role: Role::Hurt {
            layer: layers().bit(layer).unwrap(),
        },
        shape,
        effect: None,
    };
    let near = bx(125, 55, 10, 10);
    assert!(meets(bite, &posed("wanderer", near.clone())));
    assert!(!meets(bite, &posed("creature", near)), "not in its mask");
    assert!(
        !meets(bite, &posed("wanderer", bx(300, 300, 4, 4))),
        "too far"
    );
    assert!(!meets(&biting[0], bite), "a hurt shape hits nothing");
}

#[test]
fn a_bad_file_is_refused_naming_what_and_where() {
    let refused = |text: &str, word: &str| {
        let e = CombatShapes::read(text, &layers()).unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    refused(
        "[[hurt]]\nlayer = \"creature\"\nbox = [0, 0, 1, 1]\n",
        "name",
    );
    refused(
        "[[hurt]]\nname = \"a\"\nlayer = \"ghost\"\nbox = [0, 0, 1, 1]\n",
        "ghost",
    );
    refused(
        "[[hit]]\nname = \"a\"\nmask = [\"wanderer\"]\nbox = [0, 0, 1, 1]\ncircle = [0, 0, 1]\n",
        "one shape",
    );
    refused(
        "[[hit]]\nname = \"a\"\nmask = [\"wanderer\"]\ncircle = [0, 0, 1]\nreach = 3\n",
        "line 5",
    );
    refused(
        "[[hit]]\nname = \"a\"\nmask = [\"wanderer\"]\ncircle = [0, 0, 1]\nframes = [1, 2]\n",
        "clip",
    );
    refused(
        "[[hurt]]\nname = \"a\"\nlayer = \"creature\"\ncircle = [0, 0, -1]\n",
        "radius",
    );
    refused(
        "[[hurt]]\nname = \"a\"\nlayer = \"creature\"\npolygon = [[0, 0], [1, 1]]\n",
        "polygon",
    );
}

#[test]
fn an_unknown_bone_is_an_error_when_posed() {
    let shapes = CombatShapes::read(BEETLE, &layers()).unwrap();
    let e = shapes.pose(Affine::IDENTITY, |_| None, None).unwrap_err();
    assert!(e.contains("body"), "{e}");
}

#[test]
fn a_hits_effect_is_the_figures_defaults_with_its_own_keys_over_them() {
    // `DECISIONS.md`, 2026-11-18, "Track H step 2: knock-back, hit-stop and the file keys".
    let text = r#"
[defaults]
damage = 2
impulse = [0, 0]
push = [0, 0]
stun = 0.0
hitstop = [0.25, 0.1]

[target]
health = 12
safe = 1.0

[[hit]]
name = "bite"
mask = ["wanderer"]
circle = [0, 0, 4]
damage = 4
impulse = [0, 630]

[[hit]]
name = "brush"
mask = ["wanderer"]
circle = [0, 0, 2]

[[frame]]
clip = "lunge"
index = 0
hit = [{ name = "tip", mask = ["wanderer"], circle = [0, 0, 1], stun = 0.5 }]
"#;
    let shapes = CombatShapes::read(text, &layers()).unwrap();
    assert_eq!(
        shapes.target(),
        Some(TargetSpec {
            health: 12,
            safe: 1.0
        })
    );
    let posed = shapes
        .pose(Affine::IDENTITY, |_| None, Some(("lunge", 0)))
        .unwrap();
    let effect = |i: usize| posed[i].effect.unwrap();
    assert_eq!(
        effect(0),
        HitEffect {
            damage: 4,
            impulse: (0.0, 630.0),
            push: (0.0, 0.0),
            stun: 0.0,
            hitstop: (0.25, 0.1),
        }
    );
    assert_eq!(effect(1).damage, 2, "the default");
    assert_eq!(
        (effect(2).stun, effect(2).damage),
        (0.5, 2),
        "a frame hit too"
    );
    let none = CombatShapes::read(
        "[[hit]]\nname = \"a\"\nmask = [\"wanderer\"]\ncircle = [0, 0, 1]\n",
        &layers(),
    )
    .unwrap();
    assert_eq!(none.target(), None, "no [target]: not a target");
    let p = none.pose(Affine::IDENTITY, |_| None, None).unwrap();
    assert_eq!(
        p[0].effect,
        Some(HitEffect::default()),
        "no defaults: no effect"
    );
    let hurt = CombatShapes::read(
        "[[hurt]]\nname = \"a\"\nlayer = \"creature\"\ncircle = [0, 0, 1]\n",
        &layers(),
    )
    .unwrap();
    assert_eq!(
        hurt.pose(Affine::IDENTITY, |_| None, None).unwrap()[0].effect,
        None
    );
    let bad = CombatShapes::read(
        "[[hurt]]\nname = \"a\"\nlayer = \"creature\"\ncircle = [0, 0, 1]\ndamage = 2\n",
        &layers(),
    );
    assert!(
        bad.unwrap_err().contains("damage"),
        "a hurt shape deals no damage"
    );
    let neg = CombatShapes::read("[defaults]\ndamage = -1\n", &layers());
    assert!(neg.unwrap_err().contains("damage"));
}

#[test]
fn a_figures_responses_are_read_from_its_file() {
    // `DECISIONS.md`, 2026-11-18, "Track H step 4, creature responses".
    let text = "[responses]\nonly_hurt_while_stunned = false\nharmless_while_stunned = true\nstunned_by = [\"flare\"]\nimmune_to = [\"sword\"]\n";
    let shapes = CombatShapes::read(text, &layers()).unwrap();
    assert_eq!(
        shapes.responses(),
        &Responses {
            only_hurt_while_stunned: false,
            harmless_while_stunned: true,
            stunned_by: Some(vec!["flare".into()]),
            immune_to: vec!["sword".into()],
        }
    );
    let plain = CombatShapes::read("", &layers()).unwrap();
    assert_eq!(
        plain.responses(),
        &Responses::default(),
        "none: the defaults"
    );
    assert_eq!(Responses::default().stunned_by, None, "any stun applies");
    let bad = |text: &str, word: &str| {
        let e = CombatShapes::read(text, &layers()).unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad("[responses]\ndrawn_to_light = true\n", "drawn_to_light");
    bad("[responses]\nharmless_while_stunned = 1\n", "true or false");
    bad("[responses]\nimmune_to = \"sword\"\n", "immune_to");
}
