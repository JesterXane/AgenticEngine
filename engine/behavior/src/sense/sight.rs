//! Sight (M13-Q2 C): zones around an eye, each a range, a half-angle and a detection rate. A
//! typical animal has a short all-round circle, a main cone and a long narrow cone, the shape
//! the Splinter Cell: Blacklist article calls "a coffin" (\[P5\] in the design document).

use core::f64::consts::PI;

use engine_core::math::cos;
use engine_core::vec::Vec2;

/// One zone of sight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightZone {
    /// How far the zone reaches from the eye, in world units. A target exactly at the range is
    /// inside.
    pub range: f64,
    /// Half the zone's angle in radians, measured from the facing direction. `PI` or more is
    /// all round, and needs no facing.
    pub half_angle: f64,
    /// Awareness gained per second from a fully visible target whose factors are 1.
    pub rate: f64,
}

/// An animal kind's sight: its zones. Where zones overlap, the highest rate counts.
#[derive(Clone, Debug, PartialEq)]
pub struct SightSettings {
    pub zones: Vec<SightZone>,
}

/// Where an animal looks from, on the floor plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub pos: Vec2,
    /// The direction it faces, of any length. Zero means no direction: only all-round zones
    /// see.
    pub facing: Vec2,
}

/// One thing an animal might see, as the game describes it for this check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub pos: Vec2,
    /// The game's factor for how the target is moving: 1 is the plain rate, more is easier to
    /// see (running), less is harder (creeping), 0 is never seen.
    pub movement: f64,
    /// The game's factor for the target's posture (standing, crouched, prone), as `movement`.
    pub posture: f64,
    /// The fraction of the target that scenery leaves showing, 0 to 1 (clamped).
    pub visible: f64,
}

impl Target {
    /// A target in plain view with both factors at 1.
    pub fn plain(pos: Vec2) -> Self {
        Target {
            pos,
            movement: 1.0,
            posture: 1.0,
            visible: 1.0,
        }
    }
}

/// What one look at one target found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sighting {
    /// Awareness gained per second while this lasts: the zone's rate times the target's
    /// movement, posture and visible fraction. Always above 0.
    pub rate: f64,
    /// From the eye to the target.
    pub distance: f64,
    /// The unit direction from the eye to the target (zero when the target is on the eye).
    pub direction: Vec2,
    /// The index of the zone whose rate counted.
    pub zone: u32,
}

impl SightSettings {
    /// Looks at one target. `None` when it is outside every zone, or when its factors or its
    /// visible fraction bring the rate to nothing.
    pub fn see(&self, eye: &Eye, target: &Target) -> Option<Sighting> {
        let offset = target.pos - eye.pos;
        let distance = offset.length();
        let direction = offset.normalized_or_zero();
        let facing = eye.facing.normalized_or_zero();
        // The cosine of the angle between the facing and the target.
        let along = facing.dot(direction);
        let has_facing = facing != Vec2::ZERO;
        let mut best: Option<(u32, f64)> = None;
        for (i, zone) in self.zones.iter().enumerate() {
            if distance > zone.range || distance.is_nan() {
                continue;
            }
            // A target on the eye is at no angle, so it is inside every cone.
            let in_cone = zone.half_angle >= PI
                || distance == 0.0
                || (has_facing && along >= cos(zone.half_angle));
            if !in_cone {
                continue;
            }
            if best.is_none_or(|(_, rate)| zone.rate > rate) {
                best = Some((i as u32, zone.rate));
            }
        }
        let (zone, zone_rate) = best?;
        let rate = zone_rate
            * positive(target.movement)
            * positive(target.posture)
            * positive(target.visible).min(1.0);
        (rate > 0.0).then_some(Sighting {
            rate,
            distance,
            direction,
            zone,
        })
    }

    /// The longest range of any zone: nothing farther than this is ever seen, so a game can
    /// skip the check.
    pub fn reach(&self) -> f64 {
        self.zones.iter().fold(0.0, |far, z| far.max(z.range))
    }
}

/// `x` when it is above 0, else 0 (NaN included).
fn positive(x: f64) -> f64 {
    if x > 0.0 { x } else { 0.0 }
}
