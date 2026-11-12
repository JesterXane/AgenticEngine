//! Occlusion of sight by scenery (M13-Q3 C): three rays from the eye, to the target's feet,
//! middle and head, each through the solids' segment cast, and the fraction that arrive is the
//! target's visible fraction. The design document quotes an article on Splinter Cell: Blacklist
//! (its \[P5\]) for the approach, with rays "from its eyes to eight of the bones"; three points
//! were decided here.
//!
//! The rays are 3D: x and y are the floor plane and z is height, as in M9. A solid blocks sight
//! when it is on a layer in the sight mask, and only at the heights of its height span, so a
//! low fence hides a hunter's legs and a wall with no span hides everything.

use engine_core::vec::{Vec2, Vec3};
use engine_physics::Solids;

use super::sight::{Eye, SightSettings, Sighting, Target};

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
/// its head, straight above `target`, and a ray arrives when no solid on a layer in `mask`
/// meets it ([`Solids::cast`]). A target standing inside such a solid is hidden, and an eye
/// inside one sees nothing.
pub fn visible_fraction(
    solids: &Solids,
    mask: u32,
    eye: Vec3,
    target: Vec2,
    stature: &Stature,
) -> f64 {
    let heights = [
        stature.base,
        stature.base + stature.height / 2.0,
        stature.base + stature.height,
    ];
    let arrived = heights
        .iter()
        .filter(|&&z| {
            solids
                .cast(eye, Vec3::from_plane(target, z), mask)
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
        mask: u32,
    ) -> Option<Sighting> {
        self.see(eye, target)?;
        let from = Vec3::from_plane(eye.pos, eye_height);
        let fraction = visible_fraction(solids, mask, from, target.pos, stature);
        self.see(
            eye,
            &Target {
                visible: target.visible * fraction,
                ..*target
            },
        )
    }
}
