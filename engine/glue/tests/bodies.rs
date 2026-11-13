//! Glue step 2, M8: `Body`, `Velocity`, `Moved`, `Scenery`, `Crowd`, and the `crowd` and
//! `move_bodies` systems (`docs/design/g-ecs-glue.md`, section 5, "M8 collision"; section 10,
//! tests 1 and 4).

use engine_core::rng::Pcg32;
use engine_core::state_hash::state_hash;
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{Body, Crowd, FixedDt, Key, Keys, Moved, Scenery, Velocity, crowd, move_bodies};
use engine_physics::{Aabb, Actor, ActorGrid, SolidBox, Solids, TileMap};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const WALLS: u32 = 1 << 0;
const PEOPLE: u32 = 1 << 2;
/// A power of two, so the hand cases move whole units exactly.
const DT: f64 = 1.0 / 64.0;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

/// A walled room with a few blocks in it.
fn solids(rng: &mut Pcg32) -> Solids {
    let mut map = TileMap::new(IVec2::ZERO, IVec2::new(8, 8), 16, 12, WALLS);
    for row in 0..12 {
        for col in 0..16 {
            let edge = row == 0 || row == 11 || col == 0 || col == 15;
            map.set(col, row, edge || rng.below(9) == 0);
        }
    }
    map.outside_solid = true;
    let boxes = vec![SolidBox {
        aabb: b(60, 40, 10, 6),
        layer: WALLS,
        height: None,
    }];
    Solids::new(boxes, Some(map), 16)
}

fn world(solids: Solids) -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(Scenery(solids));
    world.insert_resource(Crowd(ActorGrid::new(b(0, 0, 128, 96), 16)));
    world
}

fn phases(world: &mut World) -> Phases {
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, crowd);
    phases.add(Phase::Physics, move_bodies);
    phases.build(world).expect("build");
    phases
}

fn next(world: &mut World) -> Key {
    world.resource_mut::<Keys>().unwrap().next_key()
}

#[test]
fn the_wrappers_hash_as_the_module_types_do() {
    let mut actor = Actor::new(IVec2::new(3, -4), IVec2::new(5, 6), PEOPLE, WALLS);
    actor.remainder = Vec2::new(0.25, 0.5);
    assert_eq!(state_hash(&Body(actor)), state_hash(&actor));
    let v = Vec2::new(-1.5, 2.25);
    assert_eq!(state_hash(&Velocity(v)), state_hash(&v));
}

#[test]
fn the_wrappers_spawn_and_read_back() {
    let mut rng = Pcg32::new(2, 2);
    let mut world = world(solids(&mut rng));
    let actor = Actor::new(IVec2::new(20, 20), IVec2::new(6, 6), PEOPLE, WALLS);
    let key = next(&mut world);
    let e = world.spawn((
        key,
        Body(actor),
        Velocity(Vec2::new(1.0, 0.0)),
        Moved::default(),
    ));
    assert_eq!(world.get::<Body>(e), Some(&Body(actor)));
    assert_eq!(
        world.get::<Velocity>(e),
        Some(&Velocity(Vec2::new(1.0, 0.0)))
    );
    assert_eq!(world.get::<Moved>(e), Some(&Moved::default()));
}

/// Free places for an actor of `size` in `solids`.
fn free_actor(rng: &mut Pcg32, solids: &Solids, size: IVec2) -> Actor {
    loop {
        let pos = IVec2::new(rng.below(128) as i32, rng.below(96) as i32);
        let mut actor = Actor::new(pos, size, PEOPLE, WALLS);
        actor.remainder = Vec2::new(rng.next_f64(), rng.next_f64());
        if !solids.collides(&actor.aabb(), actor.mask) {
            return actor;
        }
    }
}

#[test]
fn move_bodies_equals_move_x_then_move_y_and_records_the_start_and_the_hits() {
    let mut rng = Pcg32::new(1621, 3);
    for case in 0..20 {
        let room = solids(&mut rng);
        let mut world = world(room.clone());
        let mut phases = phases(&mut world);
        let mut plain: Vec<(Entity, Actor, Vec2)> = Vec::new();
        for _ in 0..30 {
            let size = IVec2::new(1 + rng.below(9) as i32, 1 + rng.below(9) as i32);
            let actor = free_actor(&mut rng, &room, size);
            let v = Vec2::new(rng.range_f64(-900.0, 900.0), rng.range_f64(-900.0, 900.0));
            let key = next(&mut world);
            let e = world.spawn((key, Body(actor), Velocity(v), Moved::default()));
            plain.push((e, actor, v));
        }
        let mut hits = 0;
        for step in 0..10 {
            phases.run_step(&mut world);
            for (e, actor, v) in &mut plain {
                let before = actor.pos;
                let hit_x = actor.move_x(v.x * DT, &room);
                let hit_y = actor.move_y(v.y * DT, &room);
                hits += usize::from(hit_x.is_some()) + usize::from(hit_y.is_some());
                let at = format!("case {case}, step {step}");
                assert_eq!(world.get::<Body>(*e), Some(&Body(*actor)), "{at}");
                let moved = Moved {
                    before,
                    hit_x,
                    hit_y,
                };
                assert_eq!(world.get::<Moved>(*e), Some(&moved), "{at}");
                assert_eq!(world.get::<Velocity>(*e), Some(&Velocity(*v)), "{at}");
            }
        }
        assert!(hits > 0, "case {case} should bump into something");
    }
}

#[test]
fn a_body_without_moved_still_moves_and_one_without_velocity_stays() {
    let mut world = world(Solids::new(Vec::new(), None, 16));
    let mut phases = phases(&mut world);
    let actor = Actor::new(IVec2::new(10, 10), IVec2::new(4, 4), PEOPLE, WALLS);
    let k = next(&mut world);
    let moving = world.spawn((k, Body(actor), Velocity(Vec2::new(64.0, -128.0))));
    let k = next(&mut world);
    let still = world.spawn((k, Body(actor), Moved::default()));
    phases.run_step(&mut world);
    assert_eq!(world.get::<Body>(moving).unwrap().0.pos, IVec2::new(11, 8));
    assert_eq!(world.get::<Body>(still), Some(&Body(actor)));
    assert_eq!(world.get::<Moved>(still), Some(&Moved::default()));
}

#[test]
fn crowd_holds_every_keyed_body_where_it_stood_at_the_steps_start() {
    let mut rng = Pcg32::new(7, 7);
    let room = solids(&mut rng);
    let mut world = world(room.clone());
    let mut phases = phases(&mut world);
    let mut bodies: Vec<(Key, Actor)> = Vec::new();
    for i in 0..40 {
        let size = IVec2::new(2 + rng.below(8) as i32, 2 + rng.below(8) as i32);
        let mut actor = free_actor(&mut rng, &room, size);
        actor.layer = if i % 3 == 0 { WALLS } else { PEOPLE };
        let v = Vec2::new(rng.range_f64(-300.0, 300.0), rng.range_f64(-300.0, 300.0));
        let key = next(&mut world);
        world.spawn((key, Body(actor), Velocity(v), Moved::default()));
        bodies.push((key, actor));
    }
    // A body with no key isn't in the crowd: the grid is keyed by `Key`.
    let loner = free_actor(&mut rng, &room, IVec2::new(4, 4));
    world.spawn((Body(loner), Velocity(Vec2::ZERO)));
    for step in 0..5 {
        let mut expected = ActorGrid::new(b(0, 0, 128, 96), 16);
        for &(key, _) in &bodies {
            let e = world.resource::<Keys>().unwrap().entity(key).unwrap();
            let body = world.get::<Body>(e).unwrap().0;
            expected.insert(key, body.aabb(), body.layer);
        }
        phases.run_step(&mut world);
        let grid = &world.resource::<Crowd>().unwrap().0;
        assert_eq!(grid.len(), bodies.len(), "step {step}");
        for probe in 0..50 {
            let at = b(
                rng.below(128) as i32 - 8,
                rng.below(96) as i32 - 8,
                rng.below(40) as i32,
                rng.below(40) as i32,
            );
            for mask in [PEOPLE, WALLS, PEOPLE | WALLS] {
                assert_eq!(
                    grid.query(&at, mask),
                    expected.query(&at, mask),
                    "step {step}, probe {probe}, mask {mask}"
                );
            }
        }
    }
}

#[test]
fn bodies_moved_in_physics_reach_the_crowd_on_the_next_step() {
    let mut world = world(Solids::new(Vec::new(), None, 16));
    let mut phases = phases(&mut world);
    let actor = Actor::new(IVec2::new(10, 10), IVec2::new(4, 4), PEOPLE, WALLS);
    let key = next(&mut world);
    world.spawn((
        key,
        Body(actor),
        Velocity(Vec2::new(640.0, 0.0)),
        Moved::default(),
    ));
    let at_start = b(10, 10, 4, 4);
    let after_one = b(20, 10, 4, 4);
    phases.run_step(&mut world);
    let grid = &world.resource::<Crowd>().unwrap().0;
    assert_eq!(grid.query(&at_start, PEOPLE), vec![key]);
    assert_eq!(grid.query(&after_one, PEOPLE), vec![]);
    phases.run_step(&mut world);
    let grid = &world.resource::<Crowd>().unwrap().0;
    assert_eq!(grid.query(&after_one, PEOPLE), vec![key]);
    assert_eq!(grid.query(&b(10, 10, 2, 4), PEOPLE), vec![]);
}

#[test]
fn a_game_system_orders_after_move_bodies_by_name() {
    // The bump reactions are the game's, ordered after `move_bodies` by its function name.
    fn bounce(mut q: engine_ecs::query::Query<(&mut Velocity, &Moved)>) {
        q.for_each(|(v, moved)| {
            if moved.hit_x.is_some() {
                v.0.x = -v.0.x;
            }
        });
    }
    let wall = SolidBox {
        aabb: b(20, 0, 4, 40),
        layer: WALLS,
        height: None,
    };
    let mut world = world(Solids::new(vec![wall], None, 16));
    let mut phases = Phases::new();
    phases.add(Phase::Physics, move_bodies);
    phases.add(Phase::Physics, bounce.after("move_bodies"));
    phases.build(&mut world).expect("build");
    let actor = Actor::new(IVec2::new(10, 10), IVec2::new(4, 4), PEOPLE, WALLS);
    let key = next(&mut world);
    let e = world.spawn((
        key,
        Body(actor),
        Velocity(Vec2::new(640.0, 0.0)),
        Moved::default(),
    ));
    phases.run_step(&mut world);
    assert_eq!(world.get::<Body>(e).unwrap().0.pos, IVec2::new(16, 10));
    assert_eq!(
        world.get::<Velocity>(e),
        Some(&Velocity(Vec2::new(-640.0, 0.0)))
    );
}
