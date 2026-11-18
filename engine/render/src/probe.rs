//! The gameplay light query (track O step 2; `DECISIONS.md`, 2026-11-17, "Track O step 2, the
//! gameplay light query"): how lit a point or a box on a layer is, and by which lights, matching
//! what the renderer draws. Games compare the answer's luminance against a threshold.
//!
//! - **What counts:** the frame's point and spot lights ([`PointLight`]), cones included, each
//!   by [`point_light_sample`]: the same windowed inverse-square falloff and cone the renderer
//!   draws, times the light's colour, measured in the plane. Ambient, shape lights, rays, GI and
//!   particles' fire lights are left out, as are hidden lights and lights that fail their check
//!   (the renderer skips those too).
//! - **World units:** a light's reach is in world units whatever its node's scale (track O step
//!   1); its node places it and turns a spot's cone.
//! - **Layers:** only the lights that light the asked layer count, as drawn. A light lights its
//!   layer group's layers ([`crate::groups::split`]): the explicit group it is in, or, outside
//!   every group, the implicit group of drawn layers it shares with no drawn layer of an explicit
//!   group between them. Without groups every light lights every layer.
//! - **Boxes:** each light is counted at the box's point nearest that light, where it is
//!   brightest.

use engine_core::transform::Affine;

use crate::groups::LayerGroup;
use crate::light::{Light, PointLight, point_light_sample};
use crate::scene::{Frame, NodeId, Rect, Visual};

/// Where the light is asked for, in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightArea {
    Point((f64, f64)),
    Box(Rect),
}

/// How lit an area is: the summed light (linear RGB) and its luminance, and each light that
/// reached it, strongest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightReading {
    pub color: [f32; 3],
    pub luminance: f32,
    pub lights: Vec<LitBy>,
}

/// One light's share of a [`LightReading`]: its node, its light there and that light's
/// luminance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LitBy {
    pub node: NodeId,
    pub color: [f32; 3],
    pub luminance: f32,
}

/// Rec. 709's luminance of linear light (0.2126, 0.7152, 0.0722), the weights the renderer's
/// shaders use.
pub fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

struct Probed {
    node: NodeId,
    layer: i32,
    light: PointLight,
    at: (f64, f64),
    facing: f64,
}

/// A frame's point lights, gathered once to answer many queries ([`LightProbe::at`]).
pub struct LightProbe {
    lights: Vec<Probed>,
    groups: Vec<LayerGroup>,
    /// The drawn layers that are in an explicit group, sorted.
    grouped: Vec<i32>,
}

impl LightProbe {
    /// The world pass's lights of `frame`, lighting layers as `groups` (the renderer's, as set
    /// with `set_groups`; none for one implicit group) split them.
    pub fn new(frame: &Frame, groups: &[LayerGroup]) -> LightProbe {
        let index = |layer: i32| groups.iter().position(|g| g.layers.contains(&layer));
        let mut grouped: Vec<i32> = frame
            .world
            .items
            .iter()
            .map(|item| item.layer)
            .filter(|&layer| index(layer).is_some())
            .collect();
        grouped.sort_unstable();
        grouped.dedup();
        let lights = frame
            .world
            .items
            .iter()
            .filter_map(|item| match &item.visual {
                Visual::Light(Light::Point(light)) if light.check().is_ok() => Some(Probed {
                    node: item.node,
                    layer: item.layer,
                    light: *light,
                    at: item.transform.apply((0.0, 0.0)),
                    facing: facing(&item.transform),
                }),
                _ => None,
            })
            .collect();
        LightProbe {
            lights,
            groups: groups.to_vec(),
            grouped,
        }
    }

    /// Whether a light on layer `light` lights layer `layer`.
    fn lights(&self, light: i32, layer: i32) -> bool {
        let index = |layer: i32| self.groups.iter().position(|g| g.layers.contains(&layer));
        match (index(light), index(layer)) {
            (Some(a), Some(b)) => a == b,
            (None, None) => {
                let (low, high) = (light.min(layer), light.max(layer));
                !self.grouped.iter().any(|&l| low < l && l < high)
            }
            _ => false,
        }
    }

    /// How lit `area` on `layer` is.
    pub fn at(&self, layer: i32, area: LightArea) -> LightReading {
        let mut lights: Vec<LitBy> = self
            .lights
            .iter()
            .filter(|p| self.lights(p.layer, layer))
            .filter_map(|p| {
                let point = match area {
                    LightArea::Point(point) => point,
                    LightArea::Box(r) => (
                        p.at.0.clamp(r.x, r.x + r.width),
                        p.at.1.clamp(r.y, r.y + r.height),
                    ),
                };
                let color = point_light_sample(&p.light, p.at, p.facing, point).color;
                (color.iter().any(|&c| c > 0.0)).then(|| LitBy {
                    node: p.node,
                    color,
                    luminance: luminance(color),
                })
            })
            .collect();
        // Strongest first; ties keep the frame's order.
        lights.sort_by(|a, b| b.luminance.total_cmp(&a.luminance));
        let mut color = [0.0; 3];
        for l in &lights {
            for (sum, c) in color.iter_mut().zip(l.color) {
                *sum += c;
            }
        }
        LightReading {
            color,
            luminance: luminance(color),
            lights,
        }
    }
}

/// The angle of the transform's x axis (a spot points along it), y down.
fn facing(m: &Affine) -> f64 {
    engine_core::math::atan2(m.m[1], m.m[0])
}
