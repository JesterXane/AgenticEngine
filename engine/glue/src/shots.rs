//! M9 projectiles as components and systems (`docs/design/g-ecs-glue.md`, section 5, "M9
//! projectiles"): shots that fly their arcs in the step's wind, hurt cards that follow the bodies
//! they belong to, and the hits, sent as messages sorted by shot key. What a hit does and when to
//! fire are the game's.

use engine_core::animation::ClipId;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_ecs::Component;
use engine_ecs::commands::CommandBuffer;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::message::MessageWriter;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_physics::{
    ActorGrid, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileHit, ProjectileKind,
};

use crate::awareness::WindNow;
use crate::bodies::{Body, Moved, Scenery};
use crate::clock::FixedDt;
use crate::keys::{Key, Keys};

/// A projectile in flight: its kind (a row of [`ProjectileKinds`]) and its flight, keyed by
/// [`Key`] for the targets it has passed through.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub kind: u16,
    pub flight: Projectile<Key>,
    /// Steps it has spent stopped, for [`spent_shots`].
    pub stopped_for: u32,
}

/// Not reflected yet: saves come with the glue's step 13.
impl Component for Shot {}

impl StateHash for Shot {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.kind.hash_state(hasher);
        self.flight.hash_state(hasher);
        self.stopped_for.hash_state(hasher);
    }
}

/// What shots can hit on an entity: its card this step, its shape (a row of [`HurtShapes`]), its
/// target layers, the clip frame it shows for zones that follow animation, and half its card's
/// thickness. [`cards`] sets the card of one with a [`Body`]; a game sets other cards itself.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct Hurtbox {
    pub card: HurtCard,
    pub shape: u16,
    pub layer: u32,
    pub pose: Option<(ClipId, usize)>,
    pub half_depth: f64,
}

/// The projectile kinds, a row per [`Shot::kind`]: the game's settings, not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectileKinds(pub Vec<ProjectileKind>);

/// The hurt shapes, a row per [`Hurtbox::shape`]: the game's settings, not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HurtShapes(pub Vec<HurtShape>);

/// The direction on the plane that cards face away from: the viewer's forward, which the game
/// sets each step (from its first-person eye once the glue's M5 part is built).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardForward(pub Vec2);

/// The grid of card footprints [`fly_shots`] narrows each shot's targets with, keyed by [`Key`].
/// The game makes it with the field's bounds and a cell size. Rebuilt every step; not saved.
#[derive(Clone, Debug)]
pub struct CardGrid(pub ActorGrid<Key>);

/// When [`spent_shots`] removes a shot: once it has been stopped for more than `linger_steps`
/// steps, or has flown more than `max_flight` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShotLimits {
    pub linger_steps: u32,
    pub max_flight: f64,
}

/// The middle of a box's whole units, on the ground: where a standing card's anchor is.
fn ground(pos: IVec2, size: IVec2) -> Vec3 {
    Vec3::new(
        pos.x as f64 + 0.5 * size.x as f64,
        pos.y as f64 + 0.5 * size.y as f64,
        0.0,
    )
}

/// For `Phase::Physics`, after `move_bodies`: each [`Hurtbox`] with a [`Body`] gets
/// [`HurtCard::facing`] the [`CardForward`], from the middle of its box at the step's start
/// ([`Moved::before`]; its place now without one) to the middle now.
pub fn cards(forward: Res<CardForward>, mut boxes: Query<(&Body, Option<&Moved>, &mut Hurtbox)>) {
    boxes.for_each(|(body, moved, hurtbox)| {
        let actor = &body.0;
        let before = moved.map_or(actor.pos, |m| m.before);
        hurtbox.card = HurtCard::facing(
            ground(actor.pos, actor.size),
            ground(before, actor.size),
            forward.0,
            hurtbox.half_depth,
        );
    });
}

fn shape_of(shapes: &HurtShapes, shape: u16) -> &HurtShape {
    shapes.0.get(shape as usize).unwrap_or_else(|| {
        panic!(
            "hurt shape {shape} has no row in HurtShapes, which has {} rows",
            shapes.0.len()
        )
    })
}

fn kind_of(kinds: &ProjectileKinds, kind: u16) -> &ProjectileKind {
    kinds.0.get(kind as usize).unwrap_or_else(|| {
        panic!(
            "projectile kind {kind} has no row in ProjectileKinds, which has {} rows",
            kinds.0.len()
        )
    })
}

/// What [`fly_shots`] reads of each target.
type Targets = (&'static Key, &'static Hurtbox);
/// What [`fly_shots`] reads and writes of each shot.
type Flying = (&'static Key, &'static mut Shot);

/// For `Phase::Physics`, after [`cards`]: every shot flies a step in [`WindNow`] past the
/// scenery, against the hurtboxes the [`CardGrid`] finds near its chord. The hits are sent as
/// [`ProjectileHit`] messages, sorted by shot key and then in the order each shot met them, so
/// the order rows are stored in never shows.
#[expect(
    clippy::too_many_arguments,
    reason = "a system's parameters are what it reads"
)]
pub fn fly_shots(
    dt: Res<FixedDt>,
    wind: Res<WindNow>,
    scenery: Res<Scenery>,
    kinds: Res<ProjectileKinds>,
    shapes: Res<HurtShapes>,
    mut grid: ResMut<CardGrid>,
    (mut boxes, mut shots): (Query<Targets>, Query<Flying>),
    mut sent: MessageWriter<ProjectileHit<Key>>,
) {
    let (dt, wind) = (dt.0, wind.0.velocity);
    let mut targets: Vec<(Key, Hurtbox)> = Vec::new();
    boxes.for_each(|(&key, hurtbox)| targets.push((key, *hurtbox)));
    targets.sort_by_key(|t| t.0);
    grid.0.clear();
    for (key, hurtbox) in &targets {
        let shape = shape_of(&shapes, hurtbox.shape);
        grid.0
            .insert(*key, hurtbox.card.footprint(shape), hurtbox.layer);
    }
    let target = |key: Key| {
        let i = targets
            .binary_search_by_key(&key, |t| t.0)
            .expect("the grid holds only hurtboxes' keys");
        let hurtbox = &targets[i].1;
        HurtTarget {
            key,
            layer: hurtbox.layer,
            card: hurtbox.card,
            shape: shape_of(&shapes, hurtbox.shape),
            pose: hurtbox.pose,
        }
    };
    let mut hits: Vec<ProjectileHit<Key>> = Vec::new();
    shots.for_each(|(&key, shot)| {
        if shot.flight.stopped {
            return;
        }
        let kind = kind_of(&kinds, shot.kind);
        let chord = shot.flight.chord(kind, dt, wind);
        let near = grid.0.query(&chord.footprint(), kind.target_mask);
        hits.extend(shot.flight.step(
            key,
            kind,
            dt,
            wind,
            &scenery.0,
            near.iter().map(|&k| target(k)),
        ));
    });
    // Stable, so each shot's own hits keep the order it met them in.
    hits.sort_by_key(|hit| hit.projectile);
    for hit in hits {
        sent.send(hit);
    }
}

/// For `Phase::Physics`, after the game's hit reactions: despawns each shot past its
/// [`ShotLimits`], counting the steps a stopped shot has waited.
pub fn spent_shots(
    limits: Res<ShotLimits>,
    mut commands: engine_ecs::commands::Commands,
    mut shots: Query<(Entity, &mut Shot)>,
) {
    shots.for_each(|(e, shot)| {
        if shot.flight.stopped {
            shot.stopped_for += 1;
        }
        if shot.stopped_for > limits.linger_steps || shot.flight.time > limits.max_flight {
            commands.despawn(e);
        }
    });
}

/// Spawns a [`Shot`] of `kind` leaving `origin` at `velocity` in the wind `wind` (a vector on the
/// plane), with a new key, which it returns. When to fire is the game's.
pub fn launch(
    commands: &mut CommandBuffer,
    keys: &mut Keys,
    kinds: &ProjectileKinds,
    kind: u16,
    origin: Vec3,
    velocity: Vec3,
    wind: Vec2,
) -> Key {
    let key = keys.next_key();
    let flight = Projectile::launch(kind_of(kinds, kind), origin, velocity, wind);
    commands.spawn((
        key,
        Shot {
            kind,
            flight,
            stopped_for: 0,
        },
    ));
    key
}
