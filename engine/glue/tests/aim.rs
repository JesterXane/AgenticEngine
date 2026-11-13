//! Glue step 9, M10: `Assist`, `AimMark`, `AimSettings`, `LookInput`, `AimNow`, `aim`, `look`,
//! the helper that fills marks from bodies, and the bend at fire time
//! (`docs/design/g-ecs-glue.md`, section 5, "M10 aim assist"; `DECISIONS.md`, 2026-11-13, "Track
//! G, ECS glue step 9: where aim candidates come from").

use engine_core::aim_assist::{
    AimCandidate, AimWindow, AssistClass, AssistSettings, AssistState, AssistStrength, ClassTuning,
    LookSource, assist_look, choose_target,
};
use engine_core::first_person::{EyePose, Look};
use engine_core::rng::Pcg32;
use engine_core::state_hash::state_hash;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    AimHeight, AimMark, AimNow, AimSettings, Assist, Body, Eye, FixedDt, Key, Keys, LookInput,
    Scenery, Velocity, Viewer, aim, aim_from_bodies, bend_at_fire, look,
};
use engine_physics::{
    Aabb, Actor, BendTarget, ProjectileKind, SolidBox, Solids, bend_shot, mark_hidden,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const COVER: u32 = 1 << 1;

fn settings() -> AimSettings {
    let pad = ClassTuning {
        slowdown: 0.35,
        away: 0.3,
        magnetism: 0.4,
        pull: 1.5,
        bending: 1.0,
    };
    AimSettings {
        window: AimWindow {
            margin: 1.0,
            min_angle: 0.03,
            range: 50.0,
            fade: 15.0,
            sticky: 0.01,
            tie: 0.0,
        },
        tuning: AssistSettings {
            pad,
            touch: pad,
            mouse: pad,
            strength: AssistStrength::new(0.6, 0.8),
            ramp_in: 12,
            lock_rate: 0.0,
        },
        look: Look::new(0.003, 1.8),
        cover_mask: COVER,
    }
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(settings());
    world.insert_resource(LookInput::default());
    world.insert_resource(AimNow::default());
    let post = SolidBox {
        aabb: Aabb::new(IVec2::new(-1, 15), IVec2::new(2, 2)),
        layer: COVER,
        height: None,
    };
    world.insert_resource(Scenery(Solids::new(vec![post], None, 8)));
    world
}

fn phases(world: &mut World) -> Phases {
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, aim);
    phases.add(Phase::PrePhysics, look.after("aim"));
    phases.build(world).expect("build");
    phases
}

#[test]
fn assist_hashes_as_its_state() {
    let state = AssistState {
        target: Some(Key(4)),
        held: 3,
        last_class: AssistClass::Pad,
    };
    let plain = AssistState {
        target: Some(4u32),
        held: 3,
        last_class: AssistClass::Pad,
    };
    assert_eq!(state_hash(&Assist(state)), state_hash(&plain));
}

#[test]
fn aim_and_look_equal_choose_target_and_assist_look_with_marks_in_key_order() {
    let mut rng = Pcg32::new(3, 3);
    let mut world = world();
    let mut phases = phases(&mut world);
    let pose = EyePose::new(Vec3::new(0.0, 0.0, 1.6));
    world.spawn((Key(50), Eye(pose), Viewer, Assist::default()));
    let mut marks = Vec::new();
    // Keys spawned high to low, so storage order is the reverse of key order.
    for i in (0..12u32).rev() {
        let mark = AimMark {
            radius: 0.5 + rng.next_f64(),
            priority: (i % 3) as i32,
            point: Vec3::new(rng.range_f64(-8.0, 8.0), rng.range_f64(5.0, 40.0), 1.0),
            velocity: Vec3::new(rng.range_f64(-2.0, 2.0), 0.0, 0.0),
        };
        world.spawn((Key(i), mark));
        marks.push((Key(i), mark));
    }
    marks.sort_by_key(|m| m.0);
    let mut plain_pose = pose;
    let mut plain_state = AssistState::<Key>::new();
    let s = settings();
    let mut chosen = 0;
    for step in 0..200 {
        let source = LookSource::stick(
            AssistClass::Pad,
            (0.4 * engine_core::math::sin(step as f64 * 0.05), 0.0),
        );
        world.resource_mut::<LookInput>().unwrap().0 = vec![source];
        phases.run_step(&mut world);
        let mut candidates: Vec<AimCandidate<Key>> = marks
            .iter()
            .map(|(key, m)| AimCandidate {
                velocity: m.velocity,
                priority: m.priority,
                ..AimCandidate::new(*key, m.point, m.radius)
            })
            .collect();
        let solids = &world.resource::<Scenery>().unwrap().0;
        mark_hidden(solids, plain_pose.position, &mut candidates, COVER);
        let target = choose_target(&plain_pose, &candidates, &s.window, &mut plain_state);
        assist_look(
            &s.look,
            &mut plain_pose,
            &[source],
            DT,
            target.as_ref(),
            &s.tuning,
            &mut plain_state,
        );
        chosen += usize::from(target.is_some());
        assert_eq!(world.resource::<AimNow>().unwrap().0, target, "step {step}");
        let e = world.resource::<Keys>().unwrap().entity(Key(50)).unwrap();
        assert_eq!(world.get::<Eye>(e), Some(&Eye(plain_pose)), "step {step}");
        assert_eq!(
            world.get::<Assist>(e),
            Some(&Assist(plain_state)),
            "step {step}"
        );
    }
    assert!(chosen > 20, "a target should be chosen often: {chosen}");
}

#[test]
fn a_viewer_without_assist_looks_by_the_summed_input() {
    let mut world = world();
    let mut phases = phases(&mut world);
    let pose = EyePose::new(Vec3::new(0.0, 0.0, 1.6));
    let e = world.spawn((Key(0), Eye(pose), Viewer));
    world.spawn((
        Key(1),
        AimMark {
            radius: 1.0,
            priority: 0,
            point: Vec3::new(0.0, 10.0, 1.0),
            velocity: Vec3::ZERO,
        },
    ));
    world.resource_mut::<LookInput>().unwrap().0 = vec![
        LookSource::delta(AssistClass::Mouse, (3.0, -2.0)),
        LookSource::stick(AssistClass::Pad, (0.5, 0.25)),
        LookSource::delta(AssistClass::Mouse, (1.0, 1.0)),
    ];
    phases.run_step(&mut world);
    let mut expected = pose;
    settings()
        .look
        .apply(&mut expected, (4.0, -1.0), (0.5, 0.25), DT);
    assert_eq!(world.get::<Eye>(e), Some(&Eye(expected)));
    assert_eq!(world.resource::<AimNow>().unwrap().0, None, "nobody aims");
}

#[test]
fn aim_from_bodies_fills_marks_from_the_bodys_middle_and_velocity() {
    let mut world = world();
    let mut actor = Actor::new(IVec2::new(4, 9), IVec2::new(2, 2), 1, 1);
    actor.remainder = Vec2::new(0.5, 0.25);
    let mark = AimMark {
        radius: 0.7,
        priority: 1,
        point: Vec3::ZERO,
        velocity: Vec3::ZERO,
    };
    let e = world.spawn((
        Key(0),
        Body(actor),
        Velocity(Vec2::new(3.0, -1.0)),
        AimHeight(1.25),
        mark,
    ));
    let still = world.spawn((Key(1), Body(actor), AimHeight(0.5), mark));
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, aim_from_bodies);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    let middle = Body(actor).middle();
    let got = world.get::<AimMark>(e).unwrap();
    assert_eq!(got.point, Vec3::from_plane(middle, 1.25));
    assert_eq!(got.velocity, Vec3::new(3.0, -1.0, 0.0));
    assert_eq!((got.radius, got.priority), (0.7, 1));
    let got = world.get::<AimMark>(still).unwrap();
    assert_eq!(got.point, Vec3::from_plane(middle, 0.5));
    assert_eq!(got.velocity, Vec3::ZERO);
}

#[test]
fn bend_at_fire_bends_toward_the_target_by_the_assists_cone_and_not_without_one() {
    let kind = ProjectileKind {
        gravity: Vec3::new(0.0, 0.0, -9.8),
        drag: 0.25,
        half: 0.05,
        pierce: 0,
        solid_mask: COVER,
        target_mask: 1,
    };
    let s = settings();
    let mut state = AssistState::new();
    let pose = EyePose::new(Vec3::new(0.0, 0.0, 1.6));
    let candidates = [AimCandidate::new(Key(2), Vec3::new(0.4, 20.0, 1.2), 0.7)];
    // Held long enough for the ramp-in to give the full cone.
    let mut target = None;
    for _ in 0..30 {
        target = choose_target(&pose, &candidates, &s.window, &mut state);
    }
    let target = target.expect("in the window");
    state.last_class = AssistClass::Pad;
    let aimed = pose.aim().normalized_or_zero() * 55.0;
    let wind = Vec2::new(1.0, 0.5);
    let got = bend_at_fire(
        &s,
        &state,
        Some(&target),
        &kind,
        pose.position,
        aimed,
        wind,
        0.08,
    );
    let cone = s.tuning.bend_cone(state.last_class, 0.08, &target);
    let goal = BendTarget {
        point: target.point,
        velocity: target.velocity,
    };
    let expected = bend_shot(&kind, pose.position, aimed, wind, &goal, cone).velocity;
    assert_eq!(got, expected);
    assert_ne!(got, aimed, "the shot should bend");
    let none = bend_at_fire(&s, &state, None, &kind, pose.position, aimed, wind, 0.08);
    assert_eq!(none, aimed);
}
