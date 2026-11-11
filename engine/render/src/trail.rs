//! Node trails (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"): a strip behind a moving
//! node, such as a sword tip or a dashing character. Unlike particles, a node's past isn't
//! closed form, so the scene keeps a short history of where the trailed point was at each step
//! ([`crate::scene::Scene::set_trail`]), stamped with the node's clock: slow motion packs the
//! places closer and hitstop holds the trail still. The history comes from the scene's own
//! steps, so a replay that makes the same steps draws the same trail.

use crate::color::Color;
use crate::particles::{ParticleArt, RibbonPoint, RibbonTexture};
use std::collections::VecDeque;

/// The most places a trail keeps (the oldest go first): at 60 steps a second, a little over a
/// second of history. A longer trail on a fast step rate is cut short.
pub const MAX_TRAIL_SAMPLES: usize = 64;

/// A node's trail settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    /// The trailed point, in the node's own space (its origin by default; a sword's tip, say).
    pub offset: (f64, f64),
    /// How far back it reaches, in seconds of the node's clock (above 0).
    pub seconds: f64,
    /// Its width at the head and at the tail (at least 0).
    pub width: (f64, f64),
    /// Its colour (linear, premultiplied) at the head.
    pub color: Color,
    /// How much its colour fades by the tail (0 to 1): the tail's colour × (1 − fade).
    pub fade: f64,
    /// What it draws: a soft strip (`ParticleArt::Dot`, soft across it) or a sprite run along it.
    pub art: ParticleArt,
    /// Added over what's behind (light), rather than blended over it.
    pub glow: bool,
    pub texture: RibbonTexture,
}

impl Trail {
    /// A soft, stretched trail `seconds` long from the node's origin, 4 units wide at the head and
    /// 0 at the tail, fading out, blended.
    pub fn new(seconds: f64, color: Color) -> Trail {
        Trail {
            offset: (0.0, 0.0),
            seconds,
            width: (4.0, 0.0),
            color,
            fade: 1.0,
            art: ParticleArt::Dot,
            glow: false,
            texture: RibbonTexture::Stretch,
        }
    }

    /// Finite numbers: seconds and a tile above 0, widths and colour at least 0, a fade of 0 to 1.
    pub fn check(&self) -> Result<(), String> {
        let finite = |v: (f64, f64)| v.0.is_finite() && v.1.is_finite();
        if !finite(self.offset) {
            return Err("a trail's offset must be finite".into());
        }
        if !(self.seconds.is_finite() && self.seconds > 0.0) {
            return Err(format!(
                "a trail's seconds must be above 0, not {}",
                self.seconds
            ));
        }
        if !(finite(self.width) && self.width.0 >= 0.0 && self.width.1 >= 0.0) {
            return Err("a trail's widths must be at least 0".into());
        }
        if !(0.0..=1.0).contains(&self.fade) {
            return Err("a trail's fade must be 0 to 1".into());
        }
        let c = self.color;
        if ![c.r, c.g, c.b, c.a]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
        {
            return Err("a trail's colour must be finite and at least 0".into());
        }
        if let RibbonTexture::Tile { length } = self.texture
            && !(length.is_finite() && length > 0.0)
        {
            return Err("a trail's tile length must be above 0".into());
        }
        Ok(())
    }
}

/// Adds the place `at` at clock time `time` to `history` (oldest first): a time the same as the
/// newest replaces it (hitstop holds the clock), a time before it starts the history again (the
/// clock ran back), and past [`MAX_TRAIL_SAMPLES`] the oldest goes.
pub fn record(history: &mut VecDeque<(f64, (f64, f64))>, time: f64, at: (f64, f64)) {
    match history.back() {
        Some(&(newest, _)) if time == newest => {
            history.pop_back();
        }
        Some(&(newest, _)) if time < newest => history.clear(),
        _ => {}
    }
    history.push_back((time, at));
    while history.len() > MAX_TRAIL_SAMPLES {
        history.pop_front();
    }
}

/// The points `trail` draws, head first: the head `head` at clock time `now`, then each kept
/// place older than `now` and within its seconds, newest first, then its tail end where the
/// history reaches past the seconds (placed between the two kept places either side of it). A
/// point `f` back along the trail (its age over the seconds, 0 to 1) is `width` from head to
/// tail by `f` and the trail's colour × (1 − fade × f); stretched, its u is f; tiled, the
/// distance back from the head over the tile length. Fewer than two points draw nothing: none.
pub fn trail_points(
    trail: &Trail,
    history: &VecDeque<(f64, (f64, f64))>,
    now: f64,
    head: (f64, f64),
) -> Vec<RibbonPoint> {
    let cutoff = now - trail.seconds;
    let mut placed: Vec<(f64, (f64, f64))> = vec![(now, head)];
    for &(time, at) in history.iter().rev() {
        if time >= now {
            continue;
        }
        if time <= cutoff {
            // The tail end, between this place and the newer one before it.
            let &(t1, p1) = placed.last().unwrap();
            let s = if t1 > time {
                (cutoff - time) / (t1 - time)
            } else {
                0.0
            };
            let tail = (at.0 + (p1.0 - at.0) * s, at.1 + (p1.1 - at.1) * s);
            placed.push((cutoff, tail));
            break;
        }
        placed.push((time, at));
        if placed.len() == MAX_TRAIL_SAMPLES {
            break;
        }
    }
    if placed.len() < 2 {
        return Vec::new();
    }
    let mut along = 0.0;
    let mut previous = head;
    placed
        .into_iter()
        .map(|(time, at)| {
            let f = ((now - time) / trail.seconds).clamp(0.0, 1.0);
            let (dx, dy) = (at.0 - previous.0, at.1 - previous.1);
            along += (dx * dx + dy * dy).sqrt();
            previous = at;
            let keep = (1.0 - trail.fade * f) as f32;
            let c = trail.color;
            RibbonPoint {
                position: at,
                width: trail.width.0 + (trail.width.1 - trail.width.0) * f,
                f,
                color: Color {
                    r: c.r * keep,
                    g: c.g * keep,
                    b: c.b * keep,
                    a: c.a * keep,
                },
                u: match trail.texture {
                    RibbonTexture::Stretch => f,
                    RibbonTexture::Tile { length } => along / length,
                },
            }
        })
        .collect()
}
