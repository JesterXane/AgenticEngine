//! Glue step 8, M5: `Eye`, `Viewer`, `EyeHeight`, `eye_follows_body`, `Facing`, `ShownView`,
//! `direction_views`, the `view` helper, and cards facing the viewer (`docs/design/g-ecs-glue.md`,
//! section 5, "M5 first person"; section 10, tests 1 and 4).

use engine_core::first_person::{EyePose, direction_view};
use engine_core::state_hash::state_hash;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, CardForward, Eye, EyeHeight, Facing, FixedDt, Key, Keys, Moved, Scenery, ShownView,
    Velocity, Viewer, direction_views, eye_follows_body, move_bodies, view, viewer_forward,
};
use engine_physics::{Actor, Solids};
use engine_render::first_person::view_from_pose;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 64.0;

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(Scenery(Solids::new(Vec::new(), None, 16)));
    world.insert_resource(CardForward(Vec2::new(0.0, 1.0)));
    world
}

fn pose(yaw: f64) -> EyePose {
    EyePose {
        yaw,
        pitch: 0.1,
        ..EyePose::new(Vec3::new(1.0, 2.0, 3.0))
    }
}

#[test]
fn the_wrappers_hash_and_read_back() {
    let p = pose(0.4);
    assert_eq!(state_hash(&Eye(p)), state_hash(&p));
    let mut world = world();
    let e = world.spawn((Key(0), Eye(p), Viewer, EyeHeight(160.0)));
    assert_eq!(world.get::<Eye>(e), Some(&Eye(p)));
    assert!(world.get::<Viewer>(e).is_some());
    assert_eq!(world.get::<EyeHeight>(e), Some(&EyeHeight(160.0)));
}

#[test]
fn the_eye_stands_over_its_bodys_middle_at_its_height_after_the_move() {
    let mut world = world();
    let mut actor = Actor::new(IVec2::new(10, 20), IVec2::new(4, 6), 1, 1);
    actor.remainder = Vec2::new(0.25, 0.5);
    let e = world.spawn((
        Key(0),
        Body(actor),
        Velocity(Vec2::new(64.0, -128.0)),
        Moved::default(),
        Eye(pose(0.7)),
        EyeHeight(150.0),
    ));
    // An eye with no body stays where the game put it.
    let loose = world.spawn((Key(1), Eye(pose(0.2)), EyeHeight(10.0)));
    let mut phases = Phases::new();
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::Physics, eye_follows_body.after("move_bodies"));
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    let body = world.get::<Body>(e).unwrap();
    assert_eq!(body.0.pos, IVec2::new(11, 18));
    let eye = world.get::<Eye>(e).unwrap().0;
    assert_eq!(eye.position, Vec3::from_plane(body.middle(), 150.0));
    assert_eq!((eye.yaw, eye.pitch, eye.fov), (0.7, 0.1, pose(0.7).fov));
    assert_eq!(world.get::<Eye>(loose), Some(&Eye(pose(0.2))));
}

#[test]
fn direction_views_show_each_facing_against_the_viewers_yaw() {
    let mut world = world();
    world.spawn((Key(0), Eye(pose(0.9)), Viewer));
    let facings = [
        Facing {
            heading: 0.0,
            views: 8,
            mirror: false,
        },
        Facing {
            heading: 2.5,
            views: 8,
            mirror: true,
        },
        Facing {
            heading: -1.0,
            views: 1,
            mirror: true,
        },
    ];
    let es: Vec<_> = facings
        .iter()
        .enumerate()
        .map(|(i, f)| world.spawn((Key(1 + i as u32), *f, ShownView::default())))
        .collect();
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, direction_views);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    for (f, e) in facings.iter().zip(es) {
        let expected = direction_view(f.heading, 0.9, f.views, f.mirror);
        assert_eq!(world.get::<ShownView>(e), Some(&ShownView(expected)));
    }
}

#[test]
fn without_a_viewer_direction_views_change_nothing() {
    let mut world = world();
    let e = world.spawn((
        Key(0),
        Facing {
            heading: 2.0,
            views: 8,
            mirror: false,
        },
        ShownView::default(),
    ));
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, direction_views);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    assert_eq!(world.get::<ShownView>(e), Some(&ShownView::default()));
}

#[test]
fn the_view_is_the_viewers_eye_drawn_through_view_from_pose() {
    let mut world = world();
    assert_eq!(view(&mut world, 180.0), None);
    world.spawn((Key(0), Eye(pose(0.3)))); // An eye that isn't the viewer's.
    world.spawn((Key(1), Eye(pose(-0.6)), Viewer));
    assert_eq!(
        view(&mut world, 180.0),
        Some(view_from_pose(&pose(-0.6), 180.0))
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Viewer")]
fn two_viewers_are_refused() {
    let mut world = world();
    world.spawn((Key(0), Eye(pose(0.3)), Viewer));
    world.spawn((Key(1), Eye(pose(0.4)), Viewer));
    view(&mut world, 180.0);
}

#[test]
fn viewer_forward_turns_cards_to_face_the_viewer_and_leaves_them_without_one() {
    let mut world = world();
    let mut phases = Phases::new();
    phases.add(Phase::Physics, viewer_forward);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<CardForward>(),
        Some(&CardForward(Vec2::new(0.0, 1.0)))
    );
    world.spawn((Key(0), Eye(pose(1.1)), Viewer));
    phases.run_step(&mut world);
    assert_eq!(
        world.resource::<CardForward>(),
        Some(&CardForward(pose(1.1).forward()))
    );
}
