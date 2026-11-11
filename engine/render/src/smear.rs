//! Smears (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"): a fast-moving sprite node
//! stretched along its motion by its speed, as a particle streaks, or an artist's smear frame
//! swapped in above a set speed; the artist's frame wins where one applies. A node's speed is how
//! far its origin moved over the last step, over its clock's time for that step
//! ([`crate::scene::DrawItem::velocity`]), so hitstop (a held clock) smears nothing.

use crate::scene::{Rect, Sprite, TextureId};
use crate::transform::Affine;

/// An artist's smear frame: drawn in place of the sprite's art (its size and anchor kept) once
/// the node moves at least `speed` world units a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SmearFrame {
    pub speed: f64,
    pub texture: TextureId,
    pub source: Rect,
}

/// A sprite node's smear settings ([`crate::scene::Scene::set_smear`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Smear {
    /// Seconds of motion it stretches by: it grows `speed × stretch` world units longer along
    /// its motion, about its origin (at least 0; 0 for none).
    pub stretch: f64,
    /// Artist frames, any order; the fastest one reached is drawn.
    pub frames: Vec<SmearFrame>,
}

impl Smear {
    /// A stretch of `seconds` and no artist frames.
    pub fn stretch(seconds: f64) -> Smear {
        Smear {
            stretch: seconds,
            frames: Vec::new(),
        }
    }

    /// A stretch of at least 0 and frames at finite speeds of at least 0, all finite.
    pub fn check(&self) -> Result<(), String> {
        if !(self.stretch.is_finite() && self.stretch >= 0.0) {
            return Err(format!(
                "a smear's stretch must be at least 0, not {}",
                self.stretch
            ));
        }
        if self
            .frames
            .iter()
            .any(|f| !(f.speed.is_finite() && f.speed >= 0.0))
        {
            return Err("a smear frame's speed must be finite and at least 0".into());
        }
        Ok(())
    }
}

/// What a sprite node with `smear` draws moving at `velocity` (pass units a second): `sprite`
/// with the fastest artist frame reached and `transform` unchanged; or with none reached,
/// `sprite` with `transform` (its node's, into its pass's space) stretched along its motion about
/// its origin so its extent that way grows by `speed × stretch`. Still, it's unchanged.
pub fn smeared(
    smear: &Smear,
    sprite: Sprite,
    transform: Affine,
    velocity: (f64, f64),
) -> (Sprite, Affine) {
    let speed = (velocity.0 * velocity.0 + velocity.1 * velocity.1).sqrt();
    if !(speed.is_finite() && speed > 0.0) {
        return (sprite, transform);
    }
    let reached = smear
        .frames
        .iter()
        .filter(|f| speed >= f.speed)
        .max_by(|a, b| a.speed.total_cmp(&b.speed));
    if let Some(f) = reached {
        let art = Sprite {
            texture: f.texture,
            source: f.source,
            ..sprite
        };
        return (art, transform);
    }
    if smear.stretch <= 0.0 {
        return (sprite, transform);
    }
    // Its quad's sides in the pass, and its extent along the motion.
    let d = (velocity.0 / speed, velocity.1 / speed);
    let [a, b, c, dd, e, f] = transform.m;
    let (w, h) = sprite.size;
    let along = (d.0 * a + d.1 * b).abs() * w + (d.0 * c + d.1 * dd).abs() * h;
    if along <= 0.0 {
        return (sprite, transform);
    }
    let k = speed * smear.stretch / along;
    // I + k d dᵀ about the origin (e, f).
    let (xx, xy, yy) = (1.0 + k * d.0 * d.0, k * d.0 * d.1, 1.0 + k * d.1 * d.1);
    let stretch = Affine {
        m: [xx, xy, xy, yy, e - (xx * e + xy * f), f - (xy * e + yy * f)],
    };
    (sprite, stretch.then_local(transform))
}
