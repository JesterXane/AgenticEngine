//! M12 pathfinding (`docs/design/g-ecs-glue.md`, section 5, "M12 pathfinding"; `DECISIONS.md`,
//! 2026-11-15, "Track G, ECS glue: path parts for diners"): a game asks for a path with a
//! [`PathRequest`]; [`plan_paths`] plans it on M12's grid for the entity's size class, a few a
//! step, by key; [`follow_paths`] turns it into this step's [`PathSteer`]; and `steer` follows
//! that, last of the decided budget order. Where to go, and what to do on arriving, are the game's.

use engine_behavior::path::{FollowSettings, Follower, NavGrid, SizeClasses, Steer, astar, smooth};
use engine_core::vec::Vec2;
use engine_ecs::Component;
use engine_ecs::commands::Commands;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Query, Without};
use engine_ecs::schedule::Res;

use crate::bodies::Body;
use crate::keys::{Key, Kind};

/// A game's ask: plan a path for this entity to `goal` (world units, on M8's plane) on size
/// class `class`'s grid. [`plan_paths`] uses it up. Saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathRequest {
    pub goal: Vec2,
    pub class: u8,
}

/// Where a [`Path`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Planned and being followed.
    Planned,
    /// No path was found: tried again once this many more steps have run.
    Waiting(u32),
    /// To plan again (a repath, or a stamp across it), as soon as the budget allows.
    Needed,
}

/// An entity's path: M12's [`Follower`] over the planned waypoints, the goal and class it was
/// planned for, the grid nodes it crosses and the grid's revision then (so a stamp across it is
/// seen). M12's follower has private fields, so it isn't saved (Q4): a game asks again after a
/// load.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(opaque)]
pub struct Path {
    follower: Follower,
    goal: Vec2,
    class: u8,
    nodes: Vec<u32>,
    planned: u32,
    state: State,
}

impl Path {
    /// The follower over the planned waypoints (none while waiting).
    pub fn follower(&self) -> &Follower {
        &self.follower
    }

    pub fn goal(&self) -> Vec2 {
        self.goal
    }

    pub fn class(&self) -> u8 {
        self.class
    }

    /// The grid nodes the plan crosses, start to goal.
    pub fn nodes(&self) -> &[u32] {
        &self.nodes
    }

    /// Whether no path was found and it is waiting to try again.
    pub fn waiting(&self) -> bool {
        matches!(self.state, State::Waiting(_))
    }
}

/// What the path asks of the steering this step: M12's [`Steer`]. `Move(zero)` while there is
/// no path to follow. Rewritten every step, so not saved.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct PathSteer(pub Steer);

/// The level's walking grids: M12's size classes, and where the grid lies on M8's plane (cell
/// (0, 0) starts at `origin`, cells `cell` units wide). The game's, and not saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Nav {
    pub classes: SizeClasses,
    pub origin: Vec2,
    pub cell: f64,
}

impl Nav {
    /// The node of `grid` under `pos`, if it is on the grid.
    fn node(&self, grid: &NavGrid, pos: Vec2) -> Option<u32> {
        let c = (pos - self.origin) / self.cell;
        let (x, y) = (c.x.floor(), c.y.floor());
        let inside = x >= 0.0 && y >= 0.0 && x < grid.width() as f64 && y < grid.height() as f64;
        inside.then(|| grid.index(x as u32, y as u32))
    }
}

/// How much planning a step may do: at most `per_step` searches, each expanding at most
/// `node_cap` nodes; and how many steps an entity whose goal couldn't be reached waits before
/// trying again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathBudget {
    pub per_step: u32,
    pub node_cap: u32,
    pub retry_steps: u32,
}

/// How each [`Kind`] follows its path: M12's follow settings (speed, arrival and waypoint radii,
/// what counts as blocked), a row per kind. The game's, and not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PathKinds(pub Vec<FollowSettings>);

impl PathKinds {
    /// `kind`'s row. Panics, naming it, if the table has none.
    pub fn get(&self, kind: Kind) -> &FollowSettings {
        self.0.get(kind.0 as usize).unwrap_or_else(|| {
            panic!(
                "{kind:?} has no row in PathKinds, which has {} rows",
                self.0.len()
            )
        })
    }
}

/// A plan from `from` to `goal` on `class`'s grid: A*, smoothed, at cell centres; or, when there
/// is none, a path waiting `retry_steps`.
fn plan(nav: &Nav, budget: &PathBudget, from: Vec2, goal: Vec2, class: u8) -> Path {
    let grid = nav.classes.grid(class as usize);
    let found = match (nav.node(grid, from), nav.node(grid, goal)) {
        (Some(start), Some(end)) => astar(grid, start, end, budget.node_cap).ok(),
        _ => None,
    };
    match found {
        Some(path) => {
            let points = smooth(grid, &path.nodes)
                .iter()
                .map(|&n| grid.center(n, nav.origin, nav.cell))
                .collect();
            Path {
                follower: Follower::new(points),
                goal,
                class,
                nodes: path.nodes,
                planned: grid.revision(),
                state: State::Planned,
            }
        }
        None => Path {
            follower: Follower::new(Vec::new()),
            goal,
            class,
            nodes: Vec::new(),
            planned: grid.revision(),
            state: State::Waiting(budget.retry_steps),
        },
    }
}

/// One plan to make this step.
struct Ask {
    key: Key,
    entity: Entity,
    from: Vec2,
    goal: Vec2,
    class: u8,
    new: bool,
}

/// For `Phase::PrePhysics`, after the game's `think`: plans paths, at most
/// [`PathBudget::per_step`] a step, in key order. A plan is due for each new [`PathRequest`]
/// (which it uses up), each path that asked for a repath, each path a stamp has changed the
/// grid under since it was planned, and each waiting path whose wait is over. Plans not made
/// this step are made on a later one. It plans from the middle of the entity's [`Body`].
pub fn plan_paths(
    (budget, nav): (Res<PathBudget>, Res<Nav>),
    mut commands: Commands,
    mut requests: Query<(Entity, &Key, &Body, &PathRequest)>,
    mut paths: Query<(Entity, &Key, &Body, &mut Path), Without<PathRequest>>,
) {
    let mut asks: Vec<Ask> = Vec::new();
    paths.for_each(|(entity, &key, body, path)| {
        let due = match path.state {
            State::Planned => nav
                .classes
                .grid(path.class as usize)
                .changed_since(path.planned, &path.nodes),
            State::Waiting(steps) => {
                let left = steps.saturating_sub(1);
                path.state = State::Waiting(left);
                left == 0
            }
            State::Needed => true,
        };
        if due {
            // Planned again when the budget reaches it, this step or a later one.
            path.state = State::Needed;
            asks.push(Ask {
                key,
                entity,
                from: body.middle(),
                goal: path.goal,
                class: path.class,
                new: false,
            });
        }
    });
    requests.for_each(|(entity, &key, body, request)| {
        asks.push(Ask {
            key,
            entity,
            from: body.middle(),
            goal: request.goal,
            class: request.class,
            new: true,
        });
    });
    asks.sort_by_key(|a| a.key);
    for ask in asks.into_iter().take(budget.per_step as usize) {
        let path = plan(&nav, &budget, ask.from, ask.goal, ask.class);
        if ask.new {
            commands.remove::<PathRequest>(ask.entity);
            commands.insert(ask.entity, path);
            commands.insert(ask.entity, PathSteer(Steer::Move(Vec2::ZERO)));
        } else if let Some((_, _, _, mut_path)) = paths.get_mut(ask.entity) {
            *mut_path = path;
        }
    }
}

/// For `Phase::PrePhysics`, after [`plan_paths`] and before `steer`: each planned path's
/// [`Follower::update`] from the middle of its body, with its kind's [`PathKinds`] row, into
/// [`PathSteer`]. A repath it asks for is planned by [`plan_paths`] on a later step; until a
/// path is planned, and while a new [`PathRequest`] waits for the budget, the entity is asked to
/// stand still, so an old path's arrival isn't reported for a new goal.
pub fn follow_paths(
    kinds: Res<PathKinds>,
    mut paths: Query<(
        &Kind,
        &Body,
        &mut Path,
        &mut PathSteer,
        Option<&PathRequest>,
    )>,
) {
    paths.for_each(|(&kind, body, path, steer, request)| {
        if request.is_some() {
            steer.0 = Steer::Move(Vec2::ZERO);
            return;
        }
        steer.0 = match path.state {
            State::Planned => {
                let step = path.follower.update(body.middle(), kinds.get(kind));
                if step == Steer::Repath {
                    path.state = State::Needed;
                }
                step
            }
            State::Waiting(_) | State::Needed => Steer::Move(Vec2::ZERO),
        };
    });
}
