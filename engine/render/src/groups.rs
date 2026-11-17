//! Layer groups (`DECISIONS.md`, "Layer groups and HDR"): ranges of world layers that render
//! into their own offscreen targets at their own render scale, then composite back to front.
//! Each group sees the camera's view through its parallax and zoom factors, so a far group can
//! scroll slower than the playfield and a near one faster. World layers outside every group
//! draw in implicit groups (scale 1, no parallax or zoom) between them, keeping layer order.
//!
//! A group can have a depth (`DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth" and "Track G
//! wave 1, the builders' questions"): with the view's distance `D` in front of the playfield plane
//! and the group `d` behind it, it draws at `s = D / (D + d)` and scrolls by `s`, its art-directed
//! factors multiplying: its view is (center · parallax, zoom · s · zoom factor). A group at or
//! behind the camera isn't drawn. A billboard group also draws each node at its Z, at
//! `D / (D + d + z)` about the view's center, still facing the camera.
//!
//! A group can be blurred (`DECISIONS.md`, "Per-group blur and per-layer fog"): a separable
//! Gaussian over its target, with sigma a third of its radius, sampled in bilinear pairs
//! ([`blur_taps`]). A blurred group renders a guard band beyond the viewport ([`guard_band`]),
//! so art coming in from off screen blurs in rather than appearing at the edge.

use crate::scene::{DrawItem, Frame, PassFrame, View};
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
    /// How far behind the playfield plane the group lies, in world units (finite; negative is in
    /// front): under a view with a distance it draws in perspective. None, the default, keeps the
    /// group flat, as before.
    pub depth: Option<f64>,
    /// Whether nodes with a Z draw at their own depth inside the group (billboard Z): only in a
    /// group with a depth, under a view with a distance. Off by default.
    pub billboard: bool,
    /// Whether the group draws with a depth pass (M4 step 8; `DECISIONS.md`, "M4 step 8, the
    /// opt-in depth pass"): its sprites and meshes marked opaque ([`crate::scene::Scene::set_opaque`])
    /// write depth first, front to back, and its other sprites and meshes draw in their order with
    /// the depth test on; its text, particles, rays and glints draw after, without depth. Off by
    /// default.
    pub depth_pass: bool,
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
            depth: None,
            billboard: false,
            depth_pass: false,
        }
    }

    /// The scale the group's depth gives it under `view`: `D / (D + depth)` with a depth and a
    /// distance `D` above 0 and finite, else 1; none when the group is at or behind the camera,
    /// so it isn't drawn.
    /// With an eye, see [`crate::first_person::depth_scale`].
    pub fn depth_scale(&self, view: View) -> Option<f64> {
        if let Some(eye) = view.eye {
            return crate::first_person::depth_scale(self, eye, view.zoom);
        }
        match (self.depth, perspective(view)) {
            (Some(depth), Some(distance)) => {
                let far = distance + depth;
                if far > 0.0 {
                    Some(distance / far)
                } else {
                    None
                }
            }
            _ => Some(1.0),
        }
    }

    /// What the group sees of the camera's `view`: its center times the parallax, its zoom
    /// times the depth's scale and the zoom factor (a group at or behind the camera, which isn't
    /// drawn, takes no depth scale), and the camera's rotation as it is (3b-C step 5).
    /// With an eye, see [`crate::first_person::group_view`].
    pub fn view(&self, view: View) -> View {
        if view.eye.is_some() {
            return crate::first_person::group_view(self, view);
        }
        let center = (
            view.center.0 * self.parallax.0,
            view.center.1 * self.parallax.1,
        );
        let s = self.depth_scale(view).unwrap_or(1.0);
        View {
            center,
            zoom: view.zoom * s * self.zoom,
            ..view
        }
    }

    /// Projects a billboard group's `item` by its Z at each step (see the module's notes), seen
    /// through `views` (interpolated, previous, current). False when it is at or behind the camera.
    fn billboard(&self, item: &mut DrawItem, views: [View; 3]) -> bool {
        let Some(depth) = self.depth else {
            return true;
        };
        let project = |view: View, z: Option<f64>, transform| {
            let (Some(distance), Some(z)) = (perspective(view), z) else {
                return Some(transform);
            };
            let far = distance + depth;
            let to = far + z;
            if !(far > 0.0 && to > 0.0) {
                return None;
            }
            let r = far / to;
            let (x, y) = self.view(view).center;
            let about = Affine {
                m: [r, 0.0, 0.0, r, x * (1.0 - r), y * (1.0 - r)],
            };
            Some(about.then_local(transform))
        };
        let Some(transform) = project(views[0], item.z, item.transform) else {
            return false;
        };
        item.previous = project(views[1], item.z_previous, item.previous).unwrap_or(transform);
        item.current = project(views[2], item.z_current, item.current).unwrap_or(transform);
        item.transform = transform;
        true
    }
}

/// Group blur from depth (M4 step 7, 3b-D 2d; `DECISIONS.md`, track G "M4 depth"; design M4-Q12
/// A), set on a scene ([`crate::scene::Scene::set_depth_blur`]). Each group with a depth blurs as
/// a thin lens would, `aperture · |d − f| / d`, with `d` its distance from the camera (the view's
/// distance plus its depth) and `f` the focus's, capped at `max`, added to its own blur. So the
/// focus is sharp, a group far behind it nears `aperture`, and one in front of it can pass that.
/// It needs a view with a distance (a flat view has no lens), and isn't used under an eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthBlur {
    /// The depth in focus, in world units behind the playfield plane (0: the playfield).
    pub focus: f64,
    /// The blur, in viewport pixels, of something infinitely far behind the focus.
    pub aperture: f64,
    /// The most blur depth gives, in viewport pixels.
    pub max: f64,
}

impl DepthBlur {
    /// The focus finite; the aperture and the cap finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !self.focus.is_finite() {
            return Err(format!(
                "a depth blur's focus must be finite, not {}",
                self.focus
            ));
        }
        for (what, v) in [("aperture", self.aperture), ("max", self.max)] {
            if !(v.is_finite() && v >= 0.0) {
                return Err(format!(
                    "a depth blur's {what} must be finite and at least 0, not {v}"
                ));
            }
        }
        Ok(())
    }

    /// The blur radius, in viewport pixels, of a group at `depth` under a camera `distance` in
    /// front of the playfield: 0 without a distance, or with the group or the focus at or behind
    /// the camera.
    pub fn radius(&self, distance: Option<f64>, depth: f64) -> f64 {
        let Some(distance) = distance else {
            return 0.0;
        };
        let (d, f) = (distance + depth, distance + self.focus);
        if !(d > 0.0 && f > 0.0) {
            return 0.0;
        }
        (self.aperture * (d - f).abs() / d).min(self.max)
    }

    /// `from` toward `to` by `t`, field by field; one side off blends from or to an aperture of 0
    /// with the other's focus and cap, so turning it on or off fades rather than snaps.
    pub fn lerp(from: Option<DepthBlur>, to: Option<DepthBlur>, t: f64) -> Option<DepthBlur> {
        let mix = |a: DepthBlur, b: DepthBlur| DepthBlur {
            focus: a.focus + (b.focus - a.focus) * t,
            aperture: a.aperture + (b.aperture - a.aperture) * t,
            max: a.max + (b.max - a.max) * t,
        };
        let off = |x: DepthBlur| DepthBlur { aperture: 0.0, ..x };
        if t >= 1.0 {
            return to;
        }
        if t <= 0.0 {
            return from;
        }
        match (from, to) {
            (None, None) => None,
            (Some(a), None) => Some(mix(a, off(a))),
            (None, Some(b)) => Some(mix(off(b), b)),
            (Some(a), Some(b)) => Some(mix(a, b)),
        }
    }
}

/// A view's distance where perspective can use it: above 0 and finite.
fn perspective(view: View) -> Option<f64> {
    view.distance.filter(|d| *d > 0.0 && d.is_finite())
}

/// Checks `groups` and returns them sorted back to front, with their scales rounded to
/// sixteenths. Ranges must not be empty or overlap; scales must be [`MIN_SCALE`] to 1; zooms
/// above zero; parallax finite; blur finite and at least 0; bloom 0 to 1; ambient occlusion's
/// strength 0 to 1 and its radius finite and at least 0; depths finite.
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
        if group.depth.is_some_and(|d| !d.is_finite()) {
            return Err(format!(
                "a group's depth must be finite, not {:?}",
                group.depth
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
/// with nothing to draw, or at or behind the camera, are left out. A group's items get its depth
/// added to theirs, and a billboard group's items are projected by their Z. The screen pass is
/// drawn apart, after the groups.
pub fn split(frame: &Frame, groups: &[LayerGroup], viewport: (f64, f64)) -> Vec<GroupFrame> {
    let mut out: Vec<(Option<usize>, GroupFrame)> = Vec::new();
    let views = [frame.view, frame.views.0, frame.views.1];
    for item in &frame.world.items {
        let index = groups.iter().position(|g| g.layers.contains(&item.layer));
        let mut item = item.clone();
        if let (Some(g), Some(ground)) = (index.map(|i| &groups[i]), item.ground.as_mut()) {
            // A ground is its own geometry, not on the group's plane: it draws through the eye at
            // the group's parallax and zoom factor wherever the plane is (M5 step 6).
            ground.views = views.map(|v| crate::ground::group_view(g, v));
        } else if let Some(g) = index.map(|i| &groups[i]) {
            if g.depth_scale(frame.view).is_none() {
                continue;
            }
            // Under an eye a depth group is placed by `first_person` (M5 step 2).
            if frame.view.eye.is_some() && g.depth.is_some() {
                if !crate::first_person::place(g, &mut item, views) {
                    continue;
                }
            } else {
                item.depth = match (g.depth, item.z) {
                    (Some(d), Some(z)) => Some(d + z),
                    (Some(d), None) => Some(d),
                    (None, z) => z,
                };
                if g.billboard && !g.billboard(&mut item, views) {
                    continue;
                }
            }
        }
        let item = &item;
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
                        // A step at or behind the camera takes this frame's view.
                        let step = |v: View| match g.depth_scale(v) {
                            Some(_) => g.view(v).matrix(viewport),
                            None => view.matrix(viewport),
                        };
                        let views = (step(frame.views.0), step(frame.views.1));
                        let mut group = g.clone();
                        // Blur from depth (M4 step 7), added to the group's own.
                        if let (Some(blur), Some(depth), None) =
                            (frame.depth_blur, g.depth, frame.view.eye)
                        {
                            group.blur += blur.radius(perspective(frame.view), depth);
                        }
                        (group, view, view.matrix(viewport), views)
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
                            real_time: frame.real_time,
                            bloom: frame.bloom,
                            finish: frame.finish,
                            motion_blur: frame.motion_blur,
                            screen_flash: frame.screen_flash,
                            depth_blur: frame.depth_blur,
                            #[cfg(feature = "debug-view")]
                            debug: Vec::new(),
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
