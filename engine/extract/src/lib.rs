//! Extraction (`DECISIONS.md`, "ECS Phase 6, the engine port" and "ECS Phase 6 step 5, extraction"):
//! the renderer keeps its own retained [`Scene`], and game entities live in the ECS. An
//! [`Extraction`] copies what changed from one to the other each step:
//!
//! - an entity with [`Drawn`] and [`Placed`] but no node gets one, and [`DrawNode`] records it;
//! - an entity whose [`Placed`] changed has its node moved;
//! - an entity whose [`Drawn`] changed has its node's visual and visibility set;
//! - an entity that's gone has its node removed.
//!
//! A still entity costs one change-tick test. Removal checks each tracked entity is still alive,
//! which costs one lookup per drawn entity each run (my judgment: simpler than despawn tracking,
//! and cheap next to the moves).

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Changed, QueryState, Without};
use engine_ecs::world::World;
use engine_render::scene::{NodeId, Pass, Scene, Visual};
use engine_render::transform::Transform;

/// Where an entity is drawn: its transform in the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed(pub Transform);
impl Component for Placed {}

/// What an entity draws, in which pass and on which layer, and whether it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub pass: Pass,
    pub layer: i32,
    pub visual: Visual,
    pub visible: bool,
}
impl Component for Drawn {}

impl Drawn {
    /// Shown, on `layer` of `pass`.
    pub fn new(pass: Pass, layer: i32, visual: Visual) -> Drawn {
        Drawn {
            pass,
            layer,
            visual,
            visible: true,
        }
    }
}

/// The scene node extraction made for an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawNode(pub NodeId);
impl Component for DrawNode {}

/// What one run did, for overlays and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extracted {
    pub made: usize,
    pub moved: usize,
    pub restyled: usize,
    pub removed: usize,
}

/// One world's extraction into one scene. Its queries remember when they last ran, so each run
/// sees only what changed since.
pub struct Extraction {
    new: QueryState<(Entity, &'static Drawn, &'static Placed), Without<DrawNode>>,
    moved: QueryState<(&'static Placed, &'static DrawNode), Changed<Placed>>,
    restyled: QueryState<(&'static Drawn, &'static DrawNode), Changed<Drawn>>,
    tracked: Vec<(Entity, NodeId)>,
}

impl std::fmt::Debug for Extraction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extraction")
            .field("tracked", &self.tracked.len())
            .finish()
    }
}

impl Extraction {
    pub fn new(world: &mut World) -> Extraction {
        Extraction {
            new: QueryState::new(world),
            moved: QueryState::new(world),
            restyled: QueryState::new(world),
            tracked: Vec::new(),
        }
    }

    /// Brings `scene` up to date with `world`'s drawn entities.
    pub fn run(&mut self, world: &mut World, scene: &mut Scene) -> Extracted {
        let mut done = Extracted::default();
        // Gone: their nodes go too.
        self.tracked.retain(|&(entity, node)| {
            let alive = world.contains(entity);
            if !alive {
                scene.remove(node);
                done.removed += 1;
            }
            alive
        });
        // Moved and restyled, before new ones get nodes (a new entity's node is made in place).
        self.moved.for_each(world, |(placed, node)| {
            scene.set_transform(node.0, placed.0);
            done.moved += 1;
        });
        self.restyled.for_each(world, |(drawn, node)| {
            scene.set_visual(node.0, drawn.visual);
            scene.set_visible(node.0, drawn.visible);
            done.restyled += 1;
        });
        // New: a node each, in the order the query visits them.
        let mut made: Vec<(Entity, NodeId)> = Vec::new();
        self.new.for_each(world, |(entity, drawn, placed)| {
            let node = scene.add(drawn.pass, None, drawn.layer, drawn.visual, placed.0);
            scene.set_visible(node, drawn.visible);
            made.push((entity, node));
        });
        for &(entity, node) in &made {
            world.insert(entity, DrawNode(node));
        }
        done.made = made.len();
        self.tracked.extend(made);
        done
    }
}
