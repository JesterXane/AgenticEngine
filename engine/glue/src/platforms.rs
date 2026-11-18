//! Track I step 3, platformer creatures in the ECS (`DECISIONS.md`, 2026-11-18, "Track I step 3,
//! platformer actions in the glue"). As M12's path parts do for the grid:
//! - a game asks for a route with a [`PlatformRequest`];
//! - [`plan_platform_routes`] plans it on the creature's graph, a few a step, by key;
//! - [`follow_platform_routes`] turns it into this step's [`PlatformMove`], the movement intent
//!   the game's controller acts on.
//!
//! On top, a game's behaviour tree sets a [`PlatformAct`] (patrol, go to, chase, flee), and
//! [`platform_actions`] turns it into requests. The graphs are the game's: [`PlatformNav`] holds
//! one per movement profile, built from the room and rebuilt when its solids change; a rebuilt
//! graph's new fingerprint makes followers ask for a repath.

use engine_behavior::path::{Intent, PlatformFollower, PlatformGraph, PlatformSettings, SpanKind};
use engine_core::vec::Vec2;
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, Without};
use engine_ecs::schedule::Res;

use crate::bodies::{Body, Scenery};
use crate::keys::{Key, Kind};

/// The bottom middle of a body's box, with the part of a unit it has yet to move: where it
/// stands.
pub fn feet(body: &Body) -> (f64, f64) {
    let a = &body.0;
    (
        a.pos.x as f64 + a.remainder.x + a.size.x as f64 / 2.0,
        (a.pos.y + a.size.y) as f64 + a.remainder.y,
    )
}

/// A game's ask: plan a route for this entity to `goal` on its kind's graph. Used up by
/// [`plan_platform_routes`].
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct PlatformRequest {
    pub goal: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Planned,
    /// No route was found: tried again once this many more steps have run.
    Waiting(u32),
    /// To plan again as soon as the budget allows.
    Needed,
}

/// An entity's route: the follower over its planned path, and the goal it was planned for. Not
/// saved (the follower's fields are private); a game asks again after a load.
#[derive(Component, Clone, Debug)]
#[component(opaque)]
pub struct PlatformRoute {
    follower: Option<PlatformFollower>,
    goal: Vec2,
    state: State,
}

impl PlatformRoute {
    /// The follower, once a path is planned.
    pub fn follower(&self) -> Option<&PlatformFollower> {
        self.follower.as_ref()
    }

    pub fn goal(&self) -> Vec2 {
        self.goal
    }

    /// Whether no route was found and it is waiting to try again.
    pub fn waiting(&self) -> bool {
        matches!(self.state, State::Waiting(_))
    }
}

/// This step's movement intent for the game's controller. While there is no route to follow, it
/// is to stand: `Run(0)` on the ground, `Air(0)` in the air. Rewritten every step.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct PlatformMove(pub Intent);

/// What a platformer creature is doing, as its behaviour tree decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlatformAction {
    /// Walk to `a`, then `b`, then `a` again, on and on.
    Patrol { a: Vec2, b: Vec2 },
    /// Go to a point.
    GoTo(Vec2),
    /// Follow another entity's body.
    Chase(Key),
    /// Run from another entity's body, to the reachable floor farthest from it.
    Flee(Key),
}

/// The action a game's tree has set, and how far [`platform_actions`] has got with it. Set it
/// with [`PlatformAct::set`]; setting a different action starts it afresh.
#[derive(Component, Clone, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct PlatformAct {
    action: Option<PlatformAction>,
    started: bool,
    toward_b: bool,
    /// The span the chased or fled-from body was on when last planned for.
    their_span: Option<u32>,
    since: u32,
}

impl PlatformAct {
    pub fn new(action: Option<PlatformAction>) -> PlatformAct {
        PlatformAct {
            action,
            ..PlatformAct::default()
        }
    }

    /// Sets this step's action; a different one starts afresh.
    pub fn set(&mut self, action: Option<PlatformAction>) {
        if action != self.action {
            *self = PlatformAct::new(action);
        }
    }

    pub fn action(&self) -> Option<PlatformAction> {
        self.action
    }
}

/// The room's graphs, one per movement profile. The game's: it builds them from the room and
/// rebuilds them when the room's solids change. Not saved.
#[derive(Clone, Debug, Default)]
pub struct PlatformNav {
    pub graphs: Vec<PlatformGraph>,
}

/// One [`Kind`]'s row: which graph it moves on, how it follows, how often a chase plans again
/// while its target stays on one span, and how far (milliseconds of travel) a flight may reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlatformKind {
    pub graph: usize,
    pub follow: PlatformSettings,
    pub chase_steps: u32,
    pub flee_reach: u64,
}

/// A row per [`Kind`]. The game's, and not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlatformKinds(pub Vec<PlatformKind>);

impl PlatformKinds {
    /// `kind`'s row. Panics, naming it, if the table has none.
    pub fn get(&self, kind: Kind) -> &PlatformKind {
        self.0.get(kind.0 as usize).unwrap_or_else(|| {
            panic!(
                "{kind:?} has no row in PlatformKinds, which has {} rows",
                self.0.len()
            )
        })
    }
}

impl PlatformNav {
    fn graph(&self, row: &PlatformKind) -> &PlatformGraph {
        self.graphs.get(row.graph).unwrap_or_else(|| {
            panic!(
                "graph {} isn't in PlatformNav, which has {}",
                row.graph,
                self.graphs.len()
            )
        })
    }
}

/// How much route planning a step may do, and how long an unreachable goal waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlatformBudget {
    pub per_step: u32,
    pub node_cap: u32,
    pub retry_steps: u32,
}

fn dist(p: (f64, f64), q: (f64, f64)) -> f64 {
    let (dx, dy) = (p.0 - q.0, p.1 - q.1);
    engine_core::math::sqrt(dx * dx + dy * dy)
}

/// The middle of the floor reachable from `from` within `reach` milliseconds farthest from
/// `threat`; ties go to the cheaper, then the lower index.
fn refuge(graph: &PlatformGraph, from: (f64, f64), threat: (f64, f64), reach: u64) -> Option<Vec2> {
    let start = graph.span_under(from)?;
    let mut best: Option<(f64, u64, u32)> = None;
    for (node, cost) in graph.reachable(start, reach) {
        let span = &graph.spans()[node as usize];
        if span.kind != SpanKind::Floor {
            continue;
        }
        let d = dist(span.middle(), threat);
        let better = match best {
            None => true,
            Some((bd, bc, _)) => d > bd || (d == bd && cost < bc),
        };
        if better {
            best = Some((d, cost, node));
        }
    }
    best.map(|(_, _, node)| {
        let m = graph.spans()[node as usize].middle();
        Vec2::new(m.0, m.1)
    })
}

/// For `Phase::PrePhysics`, after the game's `think` and before [`plan_platform_routes`]: turns
/// each [`PlatformAct`] into [`PlatformRequest`]s.
/// - **Patrol** asks for `a`, and for the other end each time the creature arrives.
/// - **Go to** asks once for its point.
/// - **Chase** asks for the target's feet when the target's span changes, and every
///   `chase_steps` steps while it stays on one.
/// - **Flee** asks for the reachable floor farthest from the threat (within `flee_reach`), when
///   it starts and when the threat's span changes.
/// - **No action** drops the route, so the creature stands.
///
/// A target or threat whose body is gone is ignored for the step.
#[allow(clippy::type_complexity)]
pub fn platform_actions(
    (nav, kinds): (Res<PlatformNav>, Res<PlatformKinds>),
    mut commands: Commands,
    mut bodies: Query<(&Key, &Body)>,
    mut acts: Query<(
        Entity,
        &Kind,
        &Body,
        &mut PlatformAct,
        Option<&PlatformMove>,
        Option<&PlatformRoute>,
    )>,
) {
    let mut placed: Vec<(Key, (f64, f64))> = Vec::new();
    bodies.for_each(|(&key, body)| placed.push((key, feet(body))));
    placed.sort_by_key(|p| p.0);
    let body_of = |key: Key| {
        placed
            .binary_search_by_key(&key, |p| p.0)
            .ok()
            .map(|i| placed[i].1)
    };
    acts.for_each(|(entity, &kind, body, act, moved, route)| {
        let row = kinds.get(kind);
        let graph = nav.graph(row);
        let arrived = moved.is_some_and(|m| m.0 == Intent::Arrived);
        let mut want: Option<Vec2> = None;
        let mut ask = |goal: Vec2| want = Some(goal);
        match act.action {
            None => {
                if route.is_some() {
                    commands.remove::<PlatformRoute>(entity);
                    commands.insert(entity, PlatformMove(Intent::Run(0.0)));
                }
            }
            Some(PlatformAction::GoTo(goal)) => {
                if !act.started {
                    act.started = true;
                    ask(goal);
                }
            }
            Some(PlatformAction::Patrol { a, b }) => {
                if !act.started {
                    act.started = true;
                    ask(a);
                } else if arrived {
                    act.toward_b = !act.toward_b;
                    ask(if act.toward_b { b } else { a });
                }
            }
            Some(PlatformAction::Chase(target)) => {
                let Some(at) = body_of(target) else { return };
                let span = graph.span_under(at);
                act.since += 1;
                if !act.started || span != act.their_span || act.since >= row.chase_steps {
                    act.started = true;
                    act.their_span = span;
                    act.since = 0;
                    ask(Vec2::new(at.0, at.1));
                }
            }
            Some(PlatformAction::Flee(threat)) => {
                let Some(at) = body_of(threat) else { return };
                let span = graph.span_under(at);
                if !act.started || span != act.their_span {
                    act.started = true;
                    act.their_span = span;
                    if let Some(goal) = refuge(graph, feet(body), at, row.flee_reach) {
                        ask(goal);
                    }
                }
            }
        }
        if let Some(goal) = want {
            commands.insert(entity, PlatformRequest { goal });
        }
    });
}

/// For `Phase::PrePhysics`, after [`platform_actions`]: plans routes, at most
/// [`PlatformBudget::per_step`] a step, in key order. A plan is due for each new
/// [`PlatformRequest`] (which it uses up), each route that asked for a repath, and each waiting
/// route whose wait is over; plans not made this step are made on a later one. It plans from the
/// body's feet on its kind's graph. A plan falls due only while the body is grounded: in the air,
/// a new path would have no span to start from, so it waits for the landing.
#[allow(clippy::type_complexity)]
pub fn plan_platform_routes(
    (budget, nav, kinds, scenery): (
        Res<PlatformBudget>,
        Res<PlatformNav>,
        Res<PlatformKinds>,
        Res<Scenery>,
    ),
    mut commands: Commands,
    mut requests: Query<(Entity, &Key, &Kind, &Body, &PlatformRequest)>,
    mut routes: Query<(Entity, &Key, &Kind, &Body, &mut PlatformRoute), Without<PlatformRequest>>,
) {
    struct Ask {
        key: Key,
        entity: Entity,
        kind: Kind,
        from: (f64, f64),
        goal: Vec2,
        new: bool,
    }
    let mut asks: Vec<Ask> = Vec::new();
    routes.for_each(|(entity, &key, &kind, body, route)| {
        let grounded = body.0.ground(&scenery.0).is_some();
        let due = match route.state {
            State::Planned => false,
            State::Waiting(steps) => {
                let left = steps.saturating_sub(1);
                route.state = State::Waiting(left);
                left == 0
            }
            State::Needed => true,
        };
        // Due but in the air: it stays Needed, and is planned once the body lands.
        if due {
            route.state = State::Needed;
        }
        if due && grounded {
            asks.push(Ask {
                key,
                entity,
                kind,
                from: feet(body),
                goal: route.goal,
                new: false,
            });
        }
    });
    requests.for_each(|(entity, &key, &kind, body, request)| {
        if body.0.ground(&scenery.0).is_none() {
            return;
        }
        asks.push(Ask {
            key,
            entity,
            kind,
            from: feet(body),
            goal: request.goal,
            new: true,
        });
    });
    asks.sort_by_key(|a| a.key);
    for ask in asks.into_iter().take(budget.per_step as usize) {
        let row = kinds.get(ask.kind);
        let graph = nav.graph(row);
        let route = match graph.plan(ask.from, (ask.goal.x, ask.goal.y), budget.node_cap) {
            Ok(path) => PlatformRoute {
                follower: Some(PlatformFollower::new(path, row.follow, graph)),
                goal: ask.goal,
                state: State::Planned,
            },
            Err(_) => PlatformRoute {
                follower: None,
                goal: ask.goal,
                state: State::Waiting(budget.retry_steps),
            },
        };
        if ask.new {
            commands.remove::<PlatformRequest>(ask.entity);
            commands.insert(ask.entity, route);
            commands.insert(ask.entity, PlatformMove(Intent::Run(0.0)));
        } else if let Some((_, _, _, _, r)) = routes.get_mut(ask.entity) {
            *r = route;
        }
    }
}

/// For `Phase::PrePhysics`, after [`plan_platform_routes`] and before the game's controller: each
/// planned route's [`PlatformFollower::step`] from the body's feet, grounded if something is
/// under its box in [`Scenery`], into [`PlatformMove`]. A repath it asks for (an off-plan landing,
/// no progress, or a rebuilt graph) is planned by [`plan_platform_routes`] on a later step; until
/// then, and while a new request waits on the ground, the creature is asked to stand; in the air it
/// keeps to its current route until it lands.
pub fn follow_platform_routes(
    (nav, kinds, scenery): (Res<PlatformNav>, Res<PlatformKinds>, Res<Scenery>),
    mut routes: Query<(
        &Kind,
        &Body,
        &mut PlatformRoute,
        &mut PlatformMove,
        Option<&PlatformRequest>,
    )>,
) {
    routes.for_each(|(&kind, body, route, moved, request)| {
        let grounded = body.0.ground(&scenery.0).is_some();
        let stand = if grounded {
            Intent::Run(0.0)
        } else {
            Intent::Air(0.0)
        };
        if request.is_some() && grounded {
            moved.0 = stand;
            return;
        }
        let row = kinds.get(kind);
        let graph = nav.graph(row);
        moved.0 = match (route.state, route.follower.as_mut()) {
            (State::Planned, Some(follower)) => {
                let intent = follower.step(graph, feet(body), grounded);
                if intent == Intent::Repath {
                    route.state = State::Needed;
                    stand
                } else {
                    intent
                }
            }
            _ => stand,
        };
    });
}
