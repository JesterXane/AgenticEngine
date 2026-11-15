//! The glue's side of the animals' jitter fixes (`DECISIONS.md`, 2026-11-15, "Track G, the
//! animals' jitter"): harvest-1621's motion log traced its animals' jitter to causes in the
//! engine, each fixed as a setting a game turns on. These tests drive the glue's `steer` with
//! each one on, beside the same world with it off.

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, AwarenessSettings, HearingSettings, ScentSettings, SightRays, SightSettings,
    Stature,
};
use engine_behavior::steer::{
    Containment, FlockSettings, HeadingSettings, LeaderSettings, Obstacle as Circle,
    STARLING_NEIGHBORS, Swerve, Vehicle, WanderSettings, avoid_obstacles,
};
use engine_core::first_person::{DirectionView, EyePose};
use engine_core::math::acos;
use engine_core::rng::Pcg32;
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Aware, Body, Crowd, DiceSeed, Drive, Eye, Facing, FixedDt, Heard, Key, Keys, Kind, Moved,
    Obstacle, STEP_NOW, Scenery, SenseKind, SenseKinds, Showing, ShownView, Steering, StepNow,
    Velocity, ViewMargin, Viewer, crowd, direction_views, direction_views_with_margin, flip,
    move_bodies, move_bodies_touching, show, steer, step_now,
};
use engine_physics::{Aabb, Actor, ActorGrid, SolidBox, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;
const SPEED: f64 = 60.0;
const FORCE: f64 = 600.0;

/// One kind that senses nothing, flocks with nothing, follows nothing and wanders nowhere, so
/// only what a test turns on steers it.
fn kind() -> SenseKind {
    SenseKind {
        sight: SightSettings { zones: Vec::new() },
        rays: SightRays::new(0),
        scent: ScentSettings {
            still_radius: 0.0,
            carry: 0.0,
            narrow_half_angle: PI / 6.0,
            narrow_speed: 1.0,
            rate: 0.0,
        },
        hearing: HearingSettings {
            threshold: 1.0,
            gain: 0.0,
            max_noises: 0,
        },
        awareness: AwarenessSettings {
            wary: 0.3,
            alarmed: 0.75,
            hysteresis: 0.0,
            decay: 0.0,
            hold_steps: 0,
            memory_slots: 1,
            forget_steps: 1,
        },
        alarm: AlarmSettings {
            call_loudness: 0.0,
            contagion: 0.0,
            spread_steps: 0,
            call_gap_steps: 0,
        },
        flock: FlockSettings {
            radius: 0.0,
            neighbors: 0,
            personal_space: 0.0,
            separation: 0.0,
            alignment: 0.0,
            cohesion: 0.0,
            separation_fades: false,
        },
        leader: LeaderSettings {
            behind: 0.0,
            slowing_distance: 1.0,
            clear_ahead: 0.0,
            clear_half_width: 0.0,
            gain: 1.0,
            swerve: Swerve::Full,
        },
        wander: WanderSettings {
            distance: 0.0,
            radius: 0.0,
            jitter: 0.0,
        },
        eye_height: 1.0,
        stature: Stature {
            base: 0.0,
            height: 1.0,
        },
        avoid_seconds: 1.0,
        contain: None,
        swerve: Swerve::Full,
        heading: HeadingSettings::FREE,
    }
}

/// A world with `kind` as kind 0 and the step a game's would have round its `think`: the
/// crowd, `steer`, `move_bodies`, then `show` and `flip`, so neighbours see each other.
fn world(kind: SenseKind) -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(DiceSeed(1));
    world.insert_resource(Scenery(Solids::new(Vec::new(), None, 64)));
    world.insert_resource(Crowd(ActorGrid::new(
        Aabb::new(IVec2::ZERO, IVec2::new(2000, 2000)),
        64,
    )));
    world.insert_resource(Showing::default());
    world.insert_resource(Heard::default());
    world.insert_resource(SenseKinds(vec![kind]));
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::PrePhysics, steer.after("crowd"));
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::PostPhysics, show);
    phases.add(Phase::PostPhysics, flip.after("show"));
    phases.build(&mut world).expect("build");
    (world, phases)
}

/// An animal of kind 0, 20 across, its corner at `at`, heading along +x at `velocity`.
fn animal(world: &mut World, key: u32, at: IVec2, velocity: Vec2) -> Entity {
    let mut car = Vehicle::new(Vec2::new(1.0, 0.0), FORCE, SPEED);
    car.velocity = velocity;
    world.spawn((
        Key(key),
        Kind(0),
        Aware::default(),
        Body(Actor::new(at, IVec2::new(20, 20), 1, 0)),
        Velocity(Vec2::ZERO),
        Moved::default(),
        Steering(car),
        Drive {
            top_speed: SPEED,
            ..Drive::default()
        },
    ))
}

/// A kind that keeps its distance as the hunt replay's turkeys do: separation 1000 inside 45.
fn crowded() -> SenseKind {
    SenseKind {
        flock: FlockSettings {
            radius: 300.0,
            neighbors: STARLING_NEIGHBORS,
            personal_space: 45.0,
            separation: 1000.0,
            ..kind().flock
        },
        ..kind()
    }
}

fn car(world: &World, e: Entity) -> Vehicle {
    world.get::<Steering>(e).unwrap().0
}

/// The angle between two unit vectors, radians.
fn angle(a: Vec2, b: Vec2) -> f64 {
    acos(a.dot(b).clamp(-1.0, 1.0))
}

// Fix 3: the heading follows the kind's heading settings.

/// An animal standing still, facing +x, made to flee from a threat straight ahead of it: the
/// headings it takes over `steps` steps.
fn turning_round(heading: HeadingSettings, steps: usize) -> Vec<Vec2> {
    let (mut world, mut phases) = world(SenseKind { heading, ..kind() });
    let e = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::ZERO);
    world.get_mut::<Drive>(e).unwrap().flee_from = Some(Vec2::new(1100.0, 1010.0));
    (0..steps)
        .map(|_| {
            phases.run_step(&mut world);
            car(&world, e).heading
        })
        .collect()
}

#[test]
fn with_free_heading_settings_a_fleeing_animal_turns_round_in_a_step() {
    let headings = turning_round(HeadingSettings::FREE, 1);
    assert!(
        angle(headings[0], Vec2::new(-1.0, 0.0)) < 1e-6,
        "{headings:?}"
    );
}

#[test]
fn with_a_turn_rate_the_heading_turns_round_at_that_rate() {
    // Half a turn a second: a half turn takes a second, at most PI / 120 a step.
    let rate = PI;
    let headings = turning_round(
        HeadingSettings {
            turn_rate: rate,
            ..HeadingSettings::FREE
        },
        80,
    );
    let mut before = Vec2::new(1.0, 0.0);
    for (step, h) in headings.iter().enumerate() {
        assert!(
            angle(before, *h) <= rate * DT + 1e-9,
            "step {step}: turned {} from {before:?} to {h:?}",
            angle(before, *h)
        );
        before = *h;
    }
    // Half way round after half a second, all the way round by the end.
    assert!((angle(headings[29], Vec2::new(1.0, 0.0)) - PI / 2.0).abs() < 1e-6);
    assert!(angle(headings[79], Vec2::new(-1.0, 0.0)) < 1e-6);
}

#[test]
fn below_the_kinds_min_speed_the_heading_holds() {
    // A threat straight ahead with a top speed of 0.5: it backs away slower than 1 and keeps
    // facing the way it faced.
    let (mut world, mut phases) = world(SenseKind {
        heading: HeadingSettings {
            min_speed: 1.0,
            ..HeadingSettings::FREE
        },
        ..kind()
    });
    let e = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::ZERO);
    {
        let drive = world.get_mut::<Drive>(e).unwrap();
        drive.flee_from = Some(Vec2::new(1100.0, 1010.0));
        drive.top_speed = 0.5;
    }
    for _ in 0..30 {
        phases.run_step(&mut world);
    }
    assert!(car(&world, e).velocity.x < 0.0);
    assert_eq!(car(&world, e).heading, Vec2::new(1.0, 0.0));
}

// Fix 2: an animal told to stand stops dead, whatever its neighbours ask.

/// A neighbour walking past 30 to the side of a standing animal, inside its personal space,
/// for five seconds: how far the stander's middle went, and the fastest it moved after its
/// first step.
fn passed_by(hold_still: bool, stand: bool) -> (f64, f64) {
    let (mut world, mut phases) = world(crowded());
    let stander = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::ZERO);
    {
        let drive = world.get_mut::<Drive>(stander).unwrap();
        drive.hold_still = hold_still;
        drive.stand = stand;
    }
    animal(
        &mut world,
        1,
        IVec2::new(880, 1030),
        Vec2::new(SPEED * 0.5, 0.0),
    );
    let start = world.get::<Body>(stander).unwrap().middle();
    let mut fastest: f64 = 0.0;
    for step in 0..300 {
        phases.run_step(&mut world);
        if step > 0 {
            fastest = fastest.max(car(&world, stander).speed());
        }
    }
    let end = world.get::<Body>(stander).unwrap().middle();
    ((end - start).length(), fastest)
}

/// The cause: hold-still comes last in the budget, after separation, so a neighbour walking
/// past shoves a holding animal about.
#[test]
fn a_neighbour_walking_past_shoves_an_animal_holding_still() {
    let (moved, fastest) = passed_by(true, false);
    assert!(moved > 0.5, "moved {moved}, fastest {fastest}");
    assert!(fastest > 1.0, "moved {moved}, fastest {fastest}");
}

#[test]
fn an_animal_told_to_stand_stays_where_it_stands() {
    let (moved, fastest) = passed_by(false, true);
    assert_eq!(moved, 0.0);
    assert_eq!(fastest, 0.0);
    // With hold_still set too it is the same: stand wins.
    assert_eq!(passed_by(true, true), (0.0, 0.0));
}

#[test]
fn standing_brakes_with_the_whole_budget_and_nothing_else() {
    let (mut world, mut phases) = world(crowded());
    let e = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::new(SPEED, 0.0));
    {
        // A threat behind it and a wander asked for too: standing wins over both.
        let drive = world.get_mut::<Drive>(e).unwrap();
        drive.stand = true;
        drive.flee_from = Some(Vec2::new(900.0, 1010.0));
        drive.wander = true;
    }
    // A budget of 600 / 60 = 10 a step: 60 to nothing in six steps, then nothing.
    for step in 1..=10 {
        phases.run_step(&mut world);
        let want = (SPEED - 10.0 * f64::from(step)).max(0.0);
        let got = car(&world, e).velocity;
        assert!(
            (got - Vec2::new(want, 0.0)).length() < 1e-9,
            "step {step}: {got:?}, want {want}"
        );
        assert_eq!(car(&world, e).heading, Vec2::new(1.0, 0.0));
    }
    assert_eq!(car(&world, e).velocity, Vec2::ZERO);
}

// Fix 5: the kind's swerve reaches the avoidance terms.

/// An animal walking past a post that reaches 5 into its corridor: its vehicle after one step
/// with the kind's `swerve`, and its velocity before.
fn at_a_post(swerve: Swerve) -> (Vehicle, Vec2) {
    let (mut world, mut phases) = world(SenseKind {
        swerve,
        avoid_seconds: 1.5,
        contain: None,
        ..kind()
    });
    let e = animal(&mut world, 0, IVec2::new(240, 190), Vec2::new(SPEED, 0.0));
    world.spawn((
        Key(1),
        Body(Actor::new(IVec2::new(290, 225), IVec2::new(20, 20), 0, 0)),
        Obstacle { radius: 30.0 },
    ));
    let before = car(&world, e);
    let pos = world.get::<Body>(e).unwrap().middle();
    phases.run_step(&mut world);
    let mut expected = before;
    let mut budget = expected.budget(DT);
    budget.add(avoid_obstacles(
        pos,
        &expected,
        10.0,
        1.5,
        &[Circle {
            center: Vec2::new(300.0, 235.0),
            radius: 30.0,
        }],
        swerve,
    ));
    expected.steer(budget.total(), DT);
    assert_eq!(car(&world, e), expected);
    (expected, before.velocity)
}

#[test]
fn steer_passes_the_kinds_swerve_to_obstacle_avoidance() {
    let (full, start) = at_a_post(Swerve::Full);
    let (eased, _) = at_a_post(Swerve::Eased);
    // Both turn away from the post; the eased one by less.
    assert!(full.velocity.y < 0.0 && eased.velocity.y < 0.0);
    assert!((eased.velocity - start).length() < (full.velocity - start).length());
}

// Fix 9: an animal keeps inside its kind's area.

/// An animal fleeing a threat behind it and to one side, from (1010, 1010) toward the right
/// edge of a field 1200 across, for ten seconds: its middle after each step.
fn fleeing_to_the_edge(contain: Option<Containment>) -> Vec<Vec2> {
    let (mut world, mut phases) = world(SenseKind { contain, ..kind() });
    let e = animal(&mut world, 0, IVec2::new(1000, 1000), Vec2::ZERO);
    world.get_mut::<Drive>(e).unwrap().flee_from = Some(Vec2::new(900.0, 900.0));
    (0..600)
        .map(|_| {
            phases.run_step(&mut world);
            world.get::<Body>(e).unwrap().middle()
        })
        .collect()
}

#[test]
fn without_an_area_a_fleeing_animal_runs_off_the_field() {
    let path = fleeing_to_the_edge(None);
    assert!(path.iter().any(|p| p.x > 1300.0), "{:?}", path.last());
}

#[test]
fn a_fleeing_animal_keeps_inside_its_kinds_area_and_runs_along_its_edge() {
    let field = Containment::rectangle(Vec2::ZERO, Vec2::new(1200.0, 2000.0), 0.5);
    let path = fleeing_to_the_edge(Some(field));
    // Flee pushes straight on with what the budget leaves (600 / 60 = 10 a step), so it may
    // settle as far as that times the half-second look-ahead past the edge, and no farther.
    let most = FORCE * DT * 0.5;
    assert!(
        path.iter().all(|p| p.x <= 1200.0 + most + 1e-9),
        "{:?}",
        path.iter().map(|p| p.x).fold(0.0, f64::max)
    );
    // It never bounces back off the edge.
    assert!(path.windows(2).all(|w| w[1].x >= w[0].x - 1e-9));
    // And it runs on along it, away from the threat.
    let end = *path.last().unwrap();
    assert!(end.x > 1190.0 && end.y > 1300.0, "{end:?}");
}

// Fix 6: a billboard keeps its view until it has turned a margin past the view's edge.

/// A viewer with yaw 0 and one billboard of `views` views, its heading set to each of
/// `headings` in turn, through `direction_views` or, given a margin, through
/// `direction_views_with_margin`: the views it shows.
fn views_shown(
    views: u32,
    mirror: bool,
    margin: Option<f64>,
    headings: &[f64],
) -> Vec<DirectionView> {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.spawn((Key(0), Eye(EyePose::new(Vec3::ZERO)), Viewer));
    let e = world.spawn((
        Key(1),
        Facing {
            heading: 0.0,
            views,
            mirror,
        },
        ShownView::default(),
    ));
    let mut phases = Phases::new();
    match margin {
        Some(m) => {
            world.insert_resource(ViewMargin(m));
            phases.add(Phase::PostPhysics, direction_views_with_margin);
        }
        None => {
            phases.add(Phase::PostPhysics, direction_views);
        }
    }
    phases.build(&mut world).expect("build");
    headings
        .iter()
        .map(|&h| {
            world.get_mut::<Facing>(e).unwrap().heading = h;
            phases.run_step(&mut world);
            world.get::<ShownView>(e).unwrap().0
        })
        .collect()
}

fn changes(shown: &[DirectionView]) -> usize {
    shown.windows(2).filter(|w| w[0] != w[1]).count()
}

const DEGREE: f64 = PI / 180.0;

/// With eight views and the eye's yaw 0, the edge between view 0 and view 1 is at a heading of
/// a half turn and a sixteenth; a heading wavering a degree either side of it, 60 steps.
fn wavering_on_an_edge(edge: f64) -> Vec<f64> {
    (0..60)
        .map(|i| edge + if i % 2 == 0 { -DEGREE } else { DEGREE })
        .collect()
}

#[test]
fn without_a_margin_a_heading_wavering_on_an_edge_flickers_the_view() {
    let shown = views_shown(8, false, None, &wavering_on_an_edge(PI + PI / 8.0));
    assert_eq!(changes(&shown), 59);
}

#[test]
fn with_a_margin_a_heading_wavering_on_an_edge_keeps_its_view() {
    let shown = views_shown(
        8,
        false,
        Some(10.0 * DEGREE),
        &wavering_on_an_edge(PI + PI / 8.0),
    );
    assert_eq!(changes(&shown), 0, "{shown:?}");
    // The same for one mirrored view, wavering where it flips (facing straight away).
    let flips = views_shown(1, true, None, &wavering_on_an_edge(2.0 * PI));
    assert_eq!(changes(&flips), 59);
    let kept = views_shown(1, true, Some(10.0 * DEGREE), &wavering_on_an_edge(2.0 * PI));
    assert_eq!(changes(&kept), 0, "{kept:?}");
}

#[test]
fn past_the_margin_the_view_changes_and_is_kept_on_the_way_back() {
    let edge = PI + PI / 8.0;
    let at = |degrees: f64| edge + degrees * DEGREE;
    let shown = views_shown(
        8,
        false,
        Some(10.0 * DEGREE),
        &[at(-1.0), at(9.0), at(11.0), at(5.0), at(-5.0), at(-11.0)],
    );
    let index: Vec<u32> = shown.iter().map(|v| v.index).collect();
    // View 0 is kept to 10 degrees past its edge, then view 1 to 10 degrees past its own.
    assert_eq!(index, [0, 0, 1, 1, 1, 0]);
}

#[test]
fn a_margin_of_nothing_shows_what_direction_views_shows() {
    let mut rng = Pcg32::new(7, 1);
    let headings: Vec<f64> = (0..400).map(|_| rng.range_f64(-10.0, 10.0)).collect();
    for (views, mirror) in [
        (1, false),
        (1, true),
        (2, true),
        (3, false),
        (8, true),
        (8, false),
    ] {
        assert_eq!(
            views_shown(views, mirror, Some(0.0), &headings),
            views_shown(views, mirror, None, &headings),
            "{views} views, mirror {mirror}"
        );
    }
}

#[test]
fn with_a_margin_and_no_viewer_nothing_changes() {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(ViewMargin(0.2));
    let stale = ShownView(DirectionView {
        index: 3,
        mirrored: false,
    });
    let e = world.spawn((
        Key(1),
        Facing {
            heading: 0.0,
            views: 8,
            mirror: false,
        },
        stale,
    ));
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, direction_views_with_margin);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    assert_eq!(world.get::<ShownView>(e), Some(&stale));
}

// Fix 7: a body pressing into a wall it touches is stopped by it every step, on every side.

/// A body flush against a wall on its `side` (+1 right, -1 left), pushed into it at 18 a
/// second (0.3 a step), its remainder zeroed on each hit as a game's bump does, for 12 steps,
/// moved by `move_bodies` or `move_bodies_touching`: the steps its `Moved` says it was stopped.
fn pressing(side: i32, touching: bool) -> usize {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    let at = if side > 0 { 118 } else { 105 };
    let wall = SolidBox {
        aabb: Aabb::new(IVec2::new(at, 0), IVec2::new(5, 300)),
        layer: 1,
        height: None,
    };
    world.insert_resource(Scenery(Solids::new(vec![wall], None, 64)));
    let e = world.spawn((
        Key(0),
        Body(Actor::new(IVec2::new(110, 100), IVec2::new(8, 8), 1, 1)),
        Velocity(Vec2::new(18.0 * f64::from(side), 0.0)),
        Moved::default(),
    ));
    let mut phases = Phases::new();
    if touching {
        phases.add(Phase::Physics, move_bodies_touching);
    } else {
        phases.add(Phase::Physics, move_bodies);
    }
    phases.build(&mut world).expect("build");
    let mut stopped = 0;
    for _ in 0..12 {
        phases.run_step(&mut world);
        if world.get::<Moved>(e).unwrap().hit_x.is_some() {
            stopped += 1;
            world.get_mut::<Body>(e).unwrap().0.remainder = Vec2::ZERO;
        }
        assert_eq!(world.get::<Body>(e).unwrap().0.pos, IVec2::new(110, 100));
    }
    stopped
}

#[test]
fn move_bodies_stops_a_body_pressing_right_only_now_and_then() {
    assert_eq!(pressing(1, false), 3);
    assert_eq!(pressing(-1, false), 12);
}

#[test]
fn move_bodies_touching_stops_a_body_pressing_on_either_side_every_step() {
    assert_eq!(pressing(1, true), 12);
    assert_eq!(pressing(-1, true), 12);
}
