//! Hurt cards, hit zones and the order of hits (track G, M9 step 4; `DECISIONS.md`, "Track G
//! wave 2: M2, M5, M6 rest, M7, M9 and M13": shots hit camera-facing cards (a world box without
//! billboards); zones as Rust values plus per-frame overrides; hits come back sorted, with a
//! pierce count).
//!
//! A target is hit on a **card**: a thin slab standing on the plane, turned to face the camera
//! as the target's billboard is, so the zones match the drawn art from any side. Zones are
//! boxes on the card in (across, up) units from the card's anchor. The camera's direction is
//! simulation state the game passes in, so the result replays.
//!
//! The first-person view (M5) is not built yet, so nothing here reads a camera type: a card
//! takes the camera's forward direction on the plane as a plain vector.

use engine_core::animation::ClipId;
use engine_core::vec::{IVec2, Vec2, Vec3};

use crate::aabb::Aabb;
use crate::solids::{SolidRef, Solids};
use crate::sweep::{Box3, sweep_sphere};

/// One named zone of a kind of target: a box on its card, with what a hit there is worth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub name: &'static str,
    /// The box's lower corner on the card: across, then up, from the card's anchor.
    pub min: Vec2,
    /// Its upper corner.
    pub max: Vec2,
    /// What the game multiplies a hit's damage by.
    pub multiplier: f64,
    /// Where zones overlap, the highest priority is the one hit.
    pub priority: i32,
}

/// A zone's box on one frame of one clip, replacing the zone's own box while that frame shows.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ZoneFrame {
    clip: ClipId,
    frame: usize,
    zone: u32,
    min: Vec2,
    max: Vec2,
}

/// The hit zones of one kind of target, written as Rust values. A zone is named in results by
/// its index in the list given to [`HurtShape::new`].
#[derive(Clone, Debug, PartialEq)]
pub struct HurtShape {
    zones: Vec<Zone>,
    frames: Vec<ZoneFrame>,
}

fn check_zone_box(min: Vec2, max: Vec2) {
    assert!(
        min.x <= max.x && min.y <= max.y,
        "a zone needs min <= max on both axes: {min:?} to {max:?}"
    );
}

impl HurtShape {
    /// Panics if a zone's box has `min` above `max` on either axis.
    pub fn new(zones: Vec<Zone>) -> Self {
        for zone in &zones {
            check_zone_box(zone.min, zone.max);
        }
        HurtShape {
            zones,
            frames: Vec::new(),
        }
    }

    /// Gives zone `zone` a different box while frame `frame` of clip `clip` shows (the frame
    /// index is the one `engine_core::animation::Player::frame` returns). A second override
    /// for the same zone and frame replaces the first. Panics if the shape has no such zone, or
    /// if the box has `min` above `max`.
    pub fn with_frame(
        mut self,
        clip: ClipId,
        frame: usize,
        zone: u32,
        min: Vec2,
        max: Vec2,
    ) -> Self {
        assert!(
            (zone as usize) < self.zones.len(),
            "the shape has no zone {zone}: it has {}",
            self.zones.len()
        );
        check_zone_box(min, max);
        self.frames
            .retain(|f| !(f.clip == clip && f.frame == frame && f.zone == zone));
        self.frames.push(ZoneFrame {
            clip,
            frame,
            zone,
            min,
            max,
        });
        self
    }

    pub fn zones(&self) -> &[Zone] {
        &self.zones
    }

    /// The index of the first zone with this name.
    pub fn zone_named(&self, name: &str) -> Option<u32> {
        self.zones
            .iter()
            .position(|z| z.name == name)
            .map(|i| i as u32)
    }

    /// The `(min, max)` box of a zone while `pose` (a clip and its frame) shows: the override
    /// for that frame if there is one, the zone's own box otherwise. Panics if the shape has no
    /// such zone.
    pub fn zone_box(&self, zone: u32, pose: Option<(ClipId, usize)>) -> (Vec2, Vec2) {
        let own = &self.zones[zone as usize];
        pose.and_then(|(clip, frame)| {
            self.frames
                .iter()
                .find(|f| f.clip == clip && f.frame == frame && f.zone == zone)
        })
        .map_or((own.min, own.max), |f| (f.min, f.max))
    }
}

/// The across axis of every card for a camera looking along `forward` on the plane: the
/// camera's right, a unit vector. With x to the right, y forward and z up this is the
/// right-handed `forward cross up`; a game whose plane runs the other way passes its own
/// `right` to [`HurtCard`]. Panics if `forward` is zero or not finite.
pub fn card_right(forward: Vec2) -> Vec2 {
    let right = Vec2::new(forward.y, -forward.x).normalized_or_zero();
    assert!(
        right != Vec2::ZERO,
        "a card needs a forward direction: {forward:?}"
    );
    right
}

/// Where a target's card is during one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HurtCard {
    /// The card's anchor now, at the end of the step: the point its zones are measured from
    /// (for a standing animal, the middle of its feet).
    pub anchor: Vec3,
    /// The anchor at the start of the step. The card is taken to move straight between the
    /// two, so a fast target can't jump over a shot.
    pub previous: Vec3,
    /// The across axis: a unit vector on the plane. Up is always +z.
    pub right: Vec2,
    /// Half the card's thickness, along the direction it faces. A card of no thickness is hit
    /// only by a projectile that has some size.
    pub half_depth: f64,
}

/// The zone a move met on one card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneHit {
    /// The zone's index in its [`HurtShape`].
    pub zone: u32,
    /// Where along the move, as a fraction in `[0, 1]`.
    pub t: f64,
}

impl HurtCard {
    /// A card facing a camera that looks along `forward` on the plane (plane-aligned
    /// billboards: every card faces the same way, whatever its place on screen).
    pub fn facing(anchor: Vec3, previous: Vec3, forward: Vec2, half_depth: f64) -> Self {
        HurtCard {
            anchor,
            previous,
            right: card_right(forward),
            half_depth,
        }
    }

    /// A target with no billboard: a box along the world's axes, with across along +x and its
    /// thickness along y.
    pub fn world_box(anchor: Vec3, previous: Vec3, half_depth: f64) -> Self {
        HurtCard {
            anchor,
            previous,
            right: Vec2::new(1.0, 0.0),
            half_depth,
        }
    }

    /// A world offset in the card's own axes: across, depth (the way the card faces), up.
    fn in_card_axes(&self, offset: Vec3) -> Vec3 {
        let flat = offset.xy();
        let facing = Vec2::new(-self.right.y, self.right.x);
        Vec3::new(flat.dot(self.right), flat.dot(facing), offset.z)
    }

    /// The first zone of `shape` met by a projectile that is a sphere of radius `radius`
    /// (`DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos",
    /// M9 item 6) whose centre goes straight from `from` to `to` during the step, with the
    /// zones read on `pose`. Zones met at the same time are told apart by priority (highest
    /// first), then by their order in the shape. Touching doesn't count.
    pub fn sweep(
        &self,
        shape: &HurtShape,
        pose: Option<(ClipId, usize)>,
        from: Vec3,
        to: Vec3,
        radius: f64,
    ) -> Option<ZoneHit> {
        let start = self.in_card_axes(from - self.previous);
        let end = self.in_card_axes(to - self.previous);
        let motion = self.in_card_axes(self.anchor - self.previous);
        let mut best: Option<(ZoneHit, i32)> = None;
        for (index, zone) in shape.zones.iter().enumerate() {
            let (min, max) = shape.zone_box(index as u32, pose);
            let slab = Box3 {
                min: Vec3::new(min.x, -self.half_depth, min.y),
                max: Vec3::new(max.x, self.half_depth, max.y),
            };
            let Some(t) = sweep_sphere(start, end, radius, &slab, motion) else {
                continue;
            };
            let better =
                best.is_none_or(|(b, priority)| t < b.t || (t == b.t && zone.priority > priority));
            if better {
                let hit = ZoneHit {
                    zone: index as u32,
                    t,
                };
                best = Some((hit, zone.priority));
            }
        }
        best.map(|(hit, _)| hit)
    }
}

/// One target as a move sees it.
#[derive(Clone, Copy, Debug)]
pub struct HurtTarget<'a, K> {
    /// The game's name for the target (an ECS game uses `Entity`). Each key should be given
    /// once.
    pub key: K,
    /// The layers the target is on (a bit set), matched against [`Chord::target_mask`].
    pub layer: u32,
    pub card: HurtCard,
    pub shape: &'a HurtShape,
    /// The clip and frame the target shows, for zones that follow animation.
    pub pose: Option<(ClipId, usize)>,
}

/// One straight piece of a projectile's flight: a step's worth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chord {
    pub from: Vec3,
    pub to: Vec3,
    /// The projectile's radius: it is a sphere (the field kept its name from when it was a
    /// cube's half size, the same number).
    /// Zero is a point.
    pub half: f64,
    /// The solid layers that stop it.
    pub solid_mask: u32,
    /// The target layers it can hit.
    pub target_mask: u32,
}

/// What a move met.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck<K> {
    Solid(SolidRef),
    Target {
        key: K,
        /// The zone's index in the target's [`HurtShape`].
        zone: u32,
    },
}

/// One thing a move met, and where along the move (a fraction in `[0, 1]`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact<K> {
    pub t: f64,
    pub what: Struck<K>,
}

/// Everything a move met, in order, ending with what stopped it (if anything did).
#[derive(Clone, Debug, PartialEq)]
pub struct Contacts<K> {
    pub list: Vec<Contact<K>>,
    /// Whether the last contact stopped the projectile: a solid, or a target met with no
    /// pierce left.
    pub stopped: bool,
}

/// Everything one straight move meets, in order: by time; at the same time a solid before a
/// target; targets at the same time by key. Each target is met once, in its best zone
/// ([`HurtCard::sweep`]).
///
/// A solid always stops the move. A projectile passes through `pierce` targets and is stopped
/// by the next one; nothing after the stop is listed, nor is a target met at the same time as
/// the solid that stops the move. Targets whose keys are in `passed` (those it went through on
/// earlier steps) are left out, so a slow projectile still inside a target doesn't hit it
/// again. The order `targets` come in doesn't matter.
pub fn contacts<'a, K, I>(
    chord: &Chord,
    solids: &Solids,
    targets: I,
    pierce: u32,
    passed: &[K],
) -> Contacts<K>
where
    K: Copy + Ord,
    I: IntoIterator<Item = HurtTarget<'a, K>>,
{
    let wall = solids.cast_sphere(chord.from, chord.to, chord.half, chord.solid_mask);
    let mut met: Vec<(f64, K, u32)> = targets
        .into_iter()
        .filter(|target| target.layer & chord.target_mask != 0 && !passed.contains(&target.key))
        .filter_map(|target| {
            let hit =
                target
                    .card
                    .sweep(target.shape, target.pose, chord.from, chord.to, chord.half)?;
            // A solid met at the same time comes first, and it stops the move.
            wall.is_none_or(|w| hit.t < w.t)
                .then_some((hit.t, target.key, hit.zone))
        })
        .collect();
    met.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let mut list = Vec::new();
    let mut left = pierce;
    for (t, key, zone) in met {
        list.push(Contact {
            t,
            what: Struck::Target { key, zone },
        });
        if left == 0 {
            return Contacts {
                list,
                stopped: true,
            };
        }
        left -= 1;
    }
    if let Some(wall) = wall {
        list.push(Contact {
            t: wall.t,
            what: Struck::Solid(wall.solid),
        });
    }
    Contacts {
        list,
        stopped: wall.is_some(),
    }
}

/// The whole-unit box on the plane around `min..max`, rounded outward with a little slack so
/// that rounding in the corners can't leave anything out. Coordinates are kept within a
/// billion units of the origin, which keeps the box's far corner inside i32.
fn plane_box(min: Vec2, max: Vec2) -> Aabb {
    const LIMIT: f64 = 1.0e9;
    let slack = |x: f64| 1.0e-9 * (1.0 + x.abs());
    let low = |x: f64| (x - slack(x)).floor().clamp(-LIMIT, LIMIT) as i32;
    let high = |x: f64| (x + slack(x)).ceil().clamp(-LIMIT, LIMIT) as i32;
    let pos = IVec2::new(low(min.x), low(min.y));
    Aabb::new(pos, IVec2::new(high(max.x), high(max.y)) - pos)
}

impl Chord {
    /// A whole-unit box on the plane holding everywhere the projectile can be during this
    /// move, for asking an [`crate::ActorGrid`] of card footprints ([`HurtCard::footprint`])
    /// which targets are worth testing. It reaches one and a half times the radius past the
    /// move's ends: more than the sphere needs, kept from when the projectile was a cube that
    /// could be turned to face any card (it changes which targets are tested, never a result).
    pub fn footprint(&self) -> Aabb {
        let reach = 1.5 * self.half;
        let (a, b) = (self.from.xy(), self.to.xy());
        plane_box(
            Vec2::new(a.x.min(b.x) - reach, a.y.min(b.y) - reach),
            Vec2::new(a.x.max(b.x) + reach, a.y.max(b.y) + reach),
        )
    }
}

impl HurtCard {
    /// A whole-unit box on the plane holding every zone of `shape`, on every frame, wherever
    /// the card is during the step. Whenever [`HurtCard::sweep`] finds a hit, this box and the
    /// move's [`Chord::footprint`] overlap.
    pub fn footprint(&self, shape: &HurtShape) -> Aabb {
        // The furthest any zone reaches to either side, over its own box and its overrides.
        let boxes = shape
            .zones
            .iter()
            .map(|z| (z.min.x, z.max.x))
            .chain(shape.frames.iter().map(|f| (f.min.x, f.max.x)));
        let (mut left, mut right) = (0.0f64, 0.0f64);
        for (min, max) in boxes {
            left = left.min(min);
            right = right.max(max);
        }
        let facing = Vec2::new(-self.right.y, self.right.x);
        let mut min = Vec2::new(f64::INFINITY, f64::INFINITY);
        let mut max = Vec2::new(f64::NEG_INFINITY, f64::NEG_INFINITY);
        for anchor in [self.previous.xy(), self.anchor.xy()] {
            for across in [left, right] {
                for depth in [-self.half_depth, self.half_depth] {
                    let corner = anchor + self.right * across + facing * depth;
                    min = Vec2::new(min.x.min(corner.x), min.y.min(corner.y));
                    max = Vec2::new(max.x.max(corner.x), max.y.max(corner.y));
                }
            }
        }
        plane_box(min, max)
    }
}
