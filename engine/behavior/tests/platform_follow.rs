//! Track I step 2, paths planned over the platformer graph and followed with the creature's own
//! movement (`DECISIONS.md`, 2026-11-18, "Track I step 2, planning and following"): a path between
//! the spans under two points, a follower that hands back movement intents, its repaths, and the
//! proof: an engine-physics actor, driven by the intents, crossing gaps to a ledge.

use engine_behavior::path::{
    Intent, LinkKind, MoveProfile, NavZones, PlanError, PlatformFollower, PlatformGraph,
    PlatformSettings,
};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, SolidBox, Solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

const HOPPER: &str = r#"
[movement]
walk = 120.0
jump_height = 96.0
jump_speed = 200.0
gravity = 2000.0
max_fall = 900.0
size = [20, 30]
kinds = ["walk", "jump"]
"#;

fn hopper() -> MoveProfile {
    MoveProfile::read(HOPPER).unwrap()
}

/// Ground A, a gap, ground B with a ledge C 70 above its far end, a gap, ground D.
fn room() -> Solids {
    Solids::new(
        vec![
            b(0, 400, 300, 40),
            b(380, 400, 320, 40),
            b(560, 330, 140, 20),
            b(780, 400, 300, 40),
        ],
        None,
        64,
    )
}

fn settings() -> PlatformSettings {
    PlatformSettings {
        arrive_radius: 4.0,
        point_radius: 3.0,
        min_progress: 0.5,
        blocked_steps: 90,
    }
}

fn graph() -> PlatformGraph {
    PlatformGraph::build(&room(), &NavZones::default(), &hopper())
}

#[test]
fn a_path_runs_between_the_spans_under_its_points() {
    let g = graph();
    let start = g.span_under((40.0, 400.0)).unwrap();
    assert_eq!(g.spans()[start as usize].a, (0.0, 400.0));
    // Standing a little above the floor still finds it, within the creature's own height.
    assert_eq!(g.span_under((40.0, 380.0)), Some(start));
    assert_eq!(g.span_under((40.0, 300.0)), None, "100 up is out of reach");
    let path = g.plan((40.0, 400.0), (900.0, 400.0), 1000).unwrap();
    let kinds: Vec<LinkKind> = path.legs.iter().map(|l| l.kind).collect();
    // The ledge overhangs B's far end, so every jump from B toward D hits it: the way is up onto the
    // ledge and over.
    assert_eq!(
        kinds,
        vec![LinkKind::Jump, LinkKind::Jump, LinkKind::Jump],
        "A to B, B to the ledge, the ledge to D"
    );
    assert_eq!(path.legs[1].to, g.span_under((640.0, 330.0)).unwrap());
    assert_eq!(path.goal, (900.0, 400.0));
    assert_eq!(
        g.plan((40.0, 400.0), (900.0, 100.0), 1000).unwrap_err(),
        PlanError::NoGoal
    );
    assert_eq!(
        g.plan((40.0, 100.0), (900.0, 400.0), 1000).unwrap_err(),
        PlanError::NoStart
    );
}

#[test]
fn the_follower_runs_to_the_take_off_jumps_holds_and_arrives() {
    let g = graph();
    let path = g.plan((40.0, 400.0), (450.0, 400.0), 1000).unwrap();
    let leg = path.legs[0].clone();
    assert_eq!(leg.kind, LinkKind::Jump);
    let mut f = PlatformFollower::new(path, settings(), &g);
    assert_eq!(f.step(&g, (40.0, 400.0), true), Intent::Run(1.0));
    assert_eq!(f.step(&g, leg.leave, true), Intent::Jump(1.0));
    // Still on the ground the step after the jump was asked for: hold on.
    assert_eq!(f.step(&g, leg.leave, true), Intent::Air(1.0));
    assert_eq!(
        f.step(&g, (leg.leave.0 + 20.0, 360.0), false),
        Intent::Air(1.0)
    );
    // Landed on B: on to the goal.
    assert_eq!(f.step(&g, (420.0, 400.0), true), Intent::Run(1.0));
    assert_eq!(f.step(&g, (448.0, 400.0), true), Intent::Arrived);
}

#[test]
fn landing_off_plan_asks_for_a_repath() {
    let g = graph();
    let path = g.plan((40.0, 400.0), (450.0, 400.0), 1000).unwrap();
    let leave = path.legs[0].leave;
    let mut f = PlatformFollower::new(path, settings(), &g);
    f.step(&g, leave, true);
    f.step(&g, (leave.0 + 10.0, 380.0), false);
    // Came down short, back on A.
    assert_eq!(f.step(&g, (leave.0 + 2.0, 400.0), true), Intent::Repath);
}

#[test]
fn no_progress_for_a_while_asks_for_a_repath() {
    let g = graph();
    let path = g.plan((40.0, 400.0), (450.0, 400.0), 1000).unwrap();
    let mut f = PlatformFollower::new(path, settings(), &g);
    let mut last = Intent::Arrived;
    for _ in 0..=90 {
        last = f.step(&g, (40.0, 400.0), true);
    }
    assert_eq!(last, Intent::Repath);
}

#[test]
fn a_rebuilt_graph_asks_for_a_repath() {
    let g = graph();
    let path = g.plan((40.0, 400.0), (450.0, 400.0), 1000).unwrap();
    let mut f = PlatformFollower::new(path, settings(), &g);
    let mut moved = room();
    moved.add_box(b(1200, 400, 100, 40));
    let rebuilt = PlatformGraph::build(&moved, &NavZones::default(), &hopper());
    assert_ne!(g.fingerprint(), rebuilt.fingerprint());
    assert_eq!(f.step(&rebuilt, (40.0, 400.0), true), Intent::Repath);
    assert_eq!(
        graph().fingerprint(),
        g.fingerprint(),
        "the same room, the same graph"
    );
}

/// The test's controller: an engine-physics actor moved by the follower's intents at the
/// profile's own speeds and gravity, 60 steps a second.
struct Body {
    actor: Actor,
    vy: f64,
}

impl StateHash for Body {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.actor.pos.x.hash_state(hasher);
        self.actor.pos.y.hash_state(hasher);
        self.vy.hash_state(hasher);
    }
}

impl Body {
    fn feet(&self) -> (f64, f64) {
        let a = &self.actor;
        (
            a.pos.x as f64 + a.size.x as f64 / 2.0,
            (a.pos.y + a.size.y) as f64,
        )
    }

    fn grounded(&self, solids: &Solids) -> bool {
        self.vy >= 0.0 && self.actor.ground(solids).is_some()
    }

    fn act(&mut self, intent: Intent, p: &MoveProfile, solids: &Solids, dt: f64) {
        let vx = match intent {
            Intent::Run(d) => d * p.walk,
            Intent::Jump(d) => {
                self.vy = -p.jump_launch();
                d * p.jump_speed
            }
            Intent::Air(d) => d * p.jump_speed,
            _ => 0.0,
        };
        self.actor.move_x(vx * dt, solids);
        self.vy = (self.vy + p.gravity * dt).min(p.max_fall);
        if self.actor.move_y(self.vy * dt, solids).is_some() {
            self.vy = 0.0;
            self.actor.remainder.y = 0.0;
        }
    }
}

/// The actor's run from A to the ledge: how many steps it took, whether it arrived, and the
/// replay hash of every step's position.
fn run_to_the_ledge() -> (usize, bool, u64) {
    let solids = room();
    let p = hopper();
    let g = graph();
    let goal = (640.0, 330.0);
    let mut body = Body {
        actor: Actor::new(IVec2::new(30, 370), IVec2::new(20, 30), 1, u32::MAX),
        vy: 0.0,
    };
    let mut f = PlatformFollower::new(g.plan(body.feet(), goal, 1000).unwrap(), settings(), &g);
    let mut hasher = StateHasher::new();
    for step in 0..900 {
        let grounded = body.grounded(&solids);
        let intent = match f.step(&g, body.feet(), grounded) {
            Intent::Repath => {
                f = PlatformFollower::new(g.plan(body.feet(), goal, 1000).unwrap(), settings(), &g);
                f.step(&g, body.feet(), grounded)
            }
            i => i,
        };
        if intent == Intent::Arrived {
            return (step, true, hasher.finish());
        }
        body.act(intent, &p, &solids, 1.0 / 60.0);
        body.hash_state(&mut hasher);
    }
    (900, false, hasher.finish())
}

/// Recorded natively on 2026-11-18, the first run (see `docs/spec/behavior.md`).
const LEDGE_RUN: u64 = 0x3727a261c0b29bf0;

#[test]
fn a_physics_actor_follows_the_path_across_a_gap_and_up_to_a_ledge() {
    let (steps, arrived, hash) = run_to_the_ledge();
    assert!(arrived, "reached the ledge in {steps} steps");
    assert_eq!(run_to_the_ledge().2, hash, "the same every run");
    let path = graph().plan((40.0, 400.0), (640.0, 330.0), 1000).unwrap();
    let kinds: Vec<LinkKind> = path.legs.iter().map(|l| l.kind).collect();
    assert_eq!(
        kinds,
        vec![LinkKind::Jump, LinkKind::Jump],
        "the gap, then the ledge"
    );
    assert_eq!(hash, LEDGE_RUN, "{hash:#018x} in {steps} steps");
}

#[test]
fn reachable_lists_every_span_within_a_cost_and_its_cost() {
    let g = graph();
    let a = g.span_under((40.0, 400.0)).unwrap();
    let all = g.reachable(a, u64::MAX);
    assert_eq!(all.len(), g.spans().len(), "every span is reachable from A");
    assert_eq!(all.iter().find(|r| r.0 == a).unwrap().1, 0);
    let to_b = g.plan((40.0, 400.0), (450.0, 400.0), 1000).unwrap().cost;
    let b = g.span_under((450.0, 400.0)).unwrap();
    assert_eq!(
        all.iter().find(|r| r.0 == b).unwrap().1,
        to_b,
        "the same cost A* finds"
    );
    let near = g.reachable(a, to_b - 1);
    assert_eq!(near, vec![(a, 0)], "B is just out of a smaller limit");
}
