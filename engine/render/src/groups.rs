//! Layer groups (`DECISIONS.md`, "Layer groups and HDR"): ranges of world layers that render
//! into their own offscreen targets at their own render scale, then composite back to front.
//! Each group sees the camera's view through its parallax and zoom factors, so a far group can
//! scroll slower than the playfield and a near one faster. World layers outside every group
//! draw in implicit groups (scale 1, no parallax or zoom) between them, keeping layer order.
//!
//! A group can be blurred (`DECISIONS.md`, "Per-group blur and per-layer fog"): a separable
//! Gaussian over its target, with sigma a third of its radius, sampled in bilinear pairs
//! ([`blur_taps`]). A blurred group renders a guard band beyond the viewport ([`guard_band`]),
//! so art coming in from off screen blurs in rather than appearing at the edge.

use crate::scene::{Frame, PassFrame, View};
use crate::transform::Affine;
use engine_core::math::exp;
use std::ops::RangeInclusive;

/// The smallest render scale a group takes.
pub const MIN_SCALE: f64 = 0.25;
/// Group scales are rounded to sixteenths.
pub const SCALE_STEPS: f64 = 16.0;
/// The most texels a blur reaches on each side at a group's resolution before its taps spread
/// wider; lower the group's scale to blur further without that.
pub const MAX_BLUR_TEXELS: f64 = 16.0;

/// Ambient occlusion's default radius, in world units (`DECISIONS.md`, "3b-GI M8, shared
/// distance-field effects"; my judgment, to tune against renders).
pub const AO_RADIUS: f64 = 24.0;

/// A GI group's ambient occlusion: how much light a pixel loses for rock around it, from the GI
/// distance field. On the web it isn't drawn yet (native only for now).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmbientOcclusion {
    /// 0 (none) to 1, the share of light lost where rock surrounds a pixel.
    pub strength: f64,
    /// How far around a pixel rock counts, in world units, at least 0.
    pub radius: f64,
}

/// A range of world layers drawn together into one offscreen target.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerGroup {
    pub layers: RangeInclusive<i32>,
    /// The target's size against the output's, [`MIN_SCALE`] to 1.
    pub scale: f64,
    /// How far the group moves with the camera in x and y: 0 stays put (a sky), 1 moves with
    /// the playfield, above 1 rushes past (a foreground).
    pub parallax: (f64, f64),
    /// Multiplies the camera's zoom.
    pub zoom: f64,
    /// The blur's radius in viewport pixels; 0 for none.
    pub blur: f64,
    /// How much the group feeds bloom ([`crate::bloom`]), 0 to 1.
    pub bloom: f64,
    /// Ambient occlusion from the GI field, in a GI group; none by default.
    pub ambient_occlusion: AmbientOcclusion,
}

impl LayerGroup {
    /// `layers` at full scale, moving and zooming with the camera.
    pub fn new(layers: RangeInclusive<i32>) -> Self {
        LayerGroup {
            layers,
            scale: 1.0,
            parallax: (1.0, 1.0),
            zoom: 1.0,
            blur: 0.0,
            bloom: 1.0,
            ambient_occlusion: AmbientOcclusion {
                strength: 0.0,
                radius: AO_RADIUS,
            },
        }
    }

    /// What the group sees of the camera's `view`.
    pub fn view(&self, view: View) -> View {
        View {
            center: (
                view.center.0 * self.parallax.0,
                view.center.1 * self.parallax.1,
            ),
            zoom: view.zoom * self.zoom,
        }
    }
}

/// Checks `groups` and returns them sorted back to front, with their scales rounded to
/// sixteenths. Ranges must not be empty or overlap; scales must be [`MIN_SCALE`] to 1; zooms
/// above zero; parallax finite; blur finite and at least 0; bloom 0 to 1; ambient occlusion's
/// strength 0 to 1 and its radius finite and at least 0.
pub fn validate(groups: &[LayerGroup]) -> Result<Vec<LayerGroup>, String> {
    let mut checked = Vec::with_capacity(groups.len());
    for group in groups {
        let (start, end) = (*group.layers.start(), *group.layers.end());
        if start > end {
            return Err(format!(
                "a group's layers must not be empty: {start}..={end}"
            ));
        }
        if !(MIN_SCALE..=1.0).contains(&group.scale) {
            return Err(format!(
                "a group's scale must be {MIN_SCALE} to 1, not {}",
                group.scale
            ));
        }
        if !(group.zoom.is_finite() && group.zoom > 0.0) {
            return Err(format!(
                "a group's zoom must be above 0, not {}",
                group.zoom
            ));
        }
        if !(group.parallax.0.is_finite() && group.parallax.1.is_finite()) {
            return Err(format!(
                "a group's parallax must be finite, not {:?}",
                group.parallax
            ));
        }
        if !(group.blur.is_finite() && group.blur >= 0.0) {
            return Err(format!(
                "a group's blur must be finite and at least 0, not {}",
                group.blur
            ));
        }
        if !(0.0..=1.0).contains(&group.bloom) {
            return Err(format!(
                "a group's bloom must be 0 to 1, not {}",
                group.bloom
            ));
        }
        let ao = group.ambient_occlusion;
        if !((0.0..=1.0).contains(&ao.strength) && ao.radius.is_finite() && ao.radius >= 0.0) {
            return Err(format!(
                "a group's ambient occlusion needs a strength of 0 to 1 and a finite radius of at \
                 least 0, not {ao:?}"
            ));
        }
        let mut group = group.clone();
        group.scale = (group.scale * SCALE_STEPS).round() / SCALE_STEPS;
        checked.push(group);
    }
    checked.sort_by_key(|g| *g.layers.start());
    for pair in checked.windows(2) {
        if pair[0].layers.end() >= pair[1].layers.start() {
            return Err(format!(
                "layer groups {:?} and {:?} overlap",
                pair[0].layers, pair[1].layers
            ));
        }
    }
    Ok(checked)
}

/// One group's part of a frame: its world items, seen through its view, and no screen items.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupFrame {
    pub group: LayerGroup,
    /// Made for layers outside every group.
    pub implicit: bool,
    pub frame: Frame,
}

/// Splits `frame`'s world pass by `groups` (checked by [`validate`]), back to front. Groups
/// with nothing to draw are left out. The screen pass is drawn apart, after the groups.
pub fn split(frame: &Frame, groups: &[LayerGroup], viewport: (f64, f64)) -> Vec<GroupFrame> {
    let mut out: Vec<(Option<usize>, GroupFrame)> = Vec::new();
    for item in &frame.world.items {
        let index = groups.iter().position(|g| g.layers.contains(&item.layer));
        match out.last_mut() {
            Some((last, group)) if *last == index => {
                group.frame.world.items.push(item.clone());
                if group.implicit {
                    // An implicit group spans the layers it was made for.
                    group.group.layers = *group.group.layers.start()..=item.layer;
                }
            }
            _ => {
                let (group, view, matrix, views) = match index {
                    Some(i) => {
                        let g = &groups[i];
                        let view = g.view(frame.view);
                        let step = |v: View| g.view(v).matrix(viewport);
                        let views = (step(frame.views.0), step(frame.views.1));
                        (g.clone(), view, view.matrix(viewport), views)
                    }
                    None => (
                        LayerGroup::new(item.layer..=item.layer),
                        frame.view,
                        frame.world.view,
                        frame.world.views,
                    ),
                };
                out.push((
                    index,
                    GroupFrame {
                        group,
                        implicit: index.is_none(),
                        frame: Frame {
                            world: PassFrame {
                                view: matrix,
                                views,
                                items: vec![item.clone()],
                                fog: frame.world.fog.clone(),
                                lighting: frame.world.lighting.clone(),
                                wind: frame.world.wind,
                                gi_layers: frame.world.gi_layers.clone(),
                                gi_lit_fog: false,
                            },
                            screen: PassFrame {
                                view: Affine::IDENTITY,
                                views: (Affine::IDENTITY, Affine::IDENTITY),
                                items: Vec::new(),
                                fog: Vec::new(),
                                lighting: Vec::new(),
                                wind: frame.screen.wind,
                                gi_layers: Vec::new(),
                                gi_lit_fog: false,
                            },
                            view,
                            views: frame.views,
                            time: frame.time,
                            bloom: frame.bloom,
                            finish: frame.finish,
                            motion_blur: frame.motion_blur,
                        },
                    },
                ));
            }
        }
    }
    out.into_iter().map(|(_, group)| group).collect()
}

/// A Gaussian blur's taps for a `radius` in texels, sigma a third of it: the center's
/// `(0, weight)`, then `(offset, weight)` pairs sampled on both sides. Neighbouring texels
/// pair into one bilinear sample between them, weighted by both. Past [`MAX_BLUR_TEXELS`] the
/// taps spread wider. The weights sum to 1 with the side taps counted twice.
pub fn blur_taps(radius: f64) -> Vec<(f64, f64)> {
    if radius <= 0.0 {
        return vec![(0.0, 1.0)];
    }
    let spread = (radius / MAX_BLUR_TEXELS).max(1.0);
    let reach = radius / spread;
    // At most the cap, even where rounding leaves the reach a hair above it.
    let n = (reach.ceil() as usize).min(MAX_BLUR_TEXELS as usize);
    let sigma = reach / 3.0;
    let weights: Vec<f64> = (0..=n)
        .map(|i| exp(-((i * i) as f64) / (2.0 * sigma * sigma)))
        .collect();
    let total = weights[0] + 2.0 * weights[1..].iter().sum::<f64>();
    let mut taps = vec![(0.0, weights[0] / total)];
    for first in (1..=n).step_by(2) {
        let a = weights[first];
        let b = weights.get(first + 1).copied().unwrap_or(0.0);
        let offset = (first as f64 * a + (first + 1) as f64 * b) / (a + b);
        taps.push((offset * spread, (a + b) / total));
    }
    taps
}

/// A blurred group's guard band on each axis, in texels of its `size` target (without the
/// band): whole texels covering `blur` viewport pixels of `viewport`.
pub fn guard_band(blur: f64, size: (u32, u32), viewport: (f64, f64)) -> (u32, u32) {
    let side = |texels: u32, pixels: f64| (blur * texels as f64 / pixels).ceil() as u32;
    (side(size.0, viewport.0), side(size.1, viewport.1))
}
