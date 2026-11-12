//! Occlusion of sight by scenery (M13-Q3 C): three rays from the eye, to the target's feet,
//! middle and head, each through the solids' cast, and the fraction that arrive is the target's
//! visible fraction. The design document quotes an article on Splinter Cell: Blacklist (its
//! \[P5\]) for the approach, with rays "from its eyes to eight of the bones"; three points were
//! decided here.
//!
//! The rays are 3D: x and y are the floor plane and z is height, as in M9. A solid blocks sight
//! when it is on a layer in the sight mask, and only at the heights of its height span, so a
//! low fence hides a hunter's legs and a wall with no span hides everything.
//!
//! A sight ray has a small thickness (`DECISIONS.md`, "Track G, the modules' second passes",
//! Nov 11): it is cast as a very thin box, so it cannot slip between two solids that touch. In
//! M9's cast touching doesn't count, and that rule is unchanged: a ray with no thickness that
//! ran exactly along the face two wall tiles share would touch both and meet neither.

use engine_core::vec::{Vec2, Vec3};
use engine_physics::Solids;

use super::sight::{Eye, SightSettings, Sighting, Target};

/// How far a sight ray reaches to each side of its line unless the game says otherwise: a
/// sixty-fourth of a world unit. Solids sit on whole units, so any two that don't touch are at
/// least a unit apart, and a ray this thin still passes down the middle of the narrowest gap.
pub const DEFAULT_RAY_HALF: f64 = 1.0 / 64.0;

/// What sight rays are cast against, and how thick they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightRays {
    /// The solid layers that block sight.
    pub mask: u32,
    /// How far a ray reaches to each side of its line on the plane, in world units. It has no
    /// thickness upward, so heights are judged on the line itself. 0 is a bare line, which can
    /// pass along a seam between two solids.
    pub half: f64,
}

impl SightRays {
    /// Rays against the layers in `mask`, of the default thickness ([`DEFAULT_RAY_HALF`]).
    pub const fn new(mask: u32) -> Self {
        SightRays {
            mask,
            half: DEFAULT_RAY_HALF,
        }
    }
}

/// How a target stands up from the plane, for the rays to aim at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stature {
    /// The height of its feet above the plane: 0 on the ground, more for a bird in the air.
    pub base: f64,
    /// How tall it is from its feet to the top of its head.
    pub height: f64,
}

/// The fraction of a target at `target` that an eye at `eye` can see past `solids`: 0, a
/// third, two thirds or 1. A ray goes from the eye to the target's feet, to its middle and to
/// its head, straight above `target`, and a ray arrives when no solid on a layer in the rays'
/// mask meets it ([`Solids::cast_box`], with the rays' thickness on the plane). A target
/// standing inside such a solid is hidden, and an eye inside one sees nothing.
pub fn visible_fraction(
    solids: &Solids,
    rays: &SightRays,
    eye: Vec3,
    target: Vec2,
    stature: &Stature,
) -> f64 {
    let heights = [
        stature.base,
        stature.base + stature.height / 2.0,
        stature.base + stature.height,
    ];
    let half = Vec3::new(rays.half, rays.half, 0.0);
    let arrived = heights
        .iter()
        .filter(|&&z| {
            solids
                .cast_box(eye, Vec3::from_plane(target, z), half, rays.mask)
                .is_none()
        })
        .count();
    arrived as f64 / heights.len() as f64
}

impl SightSettings {
    /// [`SightSettings::see`] with scenery in the way. The zones are checked first, so no ray
    /// is cast at a target the eye couldn't see in the open; then the target's `visible` is
    /// multiplied by its [`visible_fraction`] from an eye `eye_height` above the plane. `None`
    /// when the target is outside every zone or nothing of it shows.
    pub fn see_among(
        &self,
        eye: &Eye,
        eye_height: f64,
        target: &Target,
        stature: &Stature,
        solids: &Solids,
        rays: &SightRays,
    ) -> Option<Sighting> {
        self.see(eye, target)?;
        let from = Vec3::from_plane(eye.pos, eye_height);
        let fraction = visible_fraction(solids, rays, from, target.pos, stature);
        self.see(
            eye,
            &Target {
                visible: target.visible * fraction,
                ..*target
            },
        )
    }
}
