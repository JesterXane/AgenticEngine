//! GI option B (M5-Q12), emulated outside the GI code through its public API: one top-down GI
//! domain over the roaming area, fixed in the world. It is a second renderer drawing a flat
//! floor-plan scene (scene x = floor x, scene y = floor depth) of footprints: discs where trunks,
//! stones and animals stand, each as tall as the thing (height-aware natively, `GiHeights::March`;
//! flat on the web), and the campfire as an emitter and a point light 0.5 m up.
//!
//! What the real B would do on the GPU, this does on the CPU: the floor plan's settled surface
//! light is read back (`Renderer::read_gi_surface`), each billboard's tint is the light at its
//! foot (on the side facing the eye), and the projective ground (B1) samples the same map per
//! pixel. So the floor plan's GI cost is measured as the GPU runs it, but the read at each
//! billboard is a constant tint per sprite: light doesn't rise with height up the sprite.

use crate::hunt::{
    AMBIENT, DISC, FIRE_AT, FIRE_CORE, FIRE_LIGHT, FIRE_RADIUS, Kind, Thing, texture_size,
};
use engine_render::color::Color;
use engine_render::gi::{Gi, GiDomain, GiHeights, GiNode, GiPreset, GiSky, Occlusion};
use engine_render::gpu::{Gpu, Target};
use engine_render::groups::LayerGroup;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, View, Visual};
use engine_render::transform::Transform;

/// The floor plan's view: its centre, and a logical viewport whose GI margin (25% each side)
/// reaches the roaming area's edges, x -405 to 405 and depth -102 to 903.
pub const CENTER: (f64, f64) = (0.0, 400.0);
pub const VIEWPORT: (f64, f64) = (540.0, 670.0);
/// Output pixels per logical pixel of the floor plan's target: Low's quarter scale then gives a
/// GI texel of 2 units (20 cm), Medium and High 1 unit.
pub const PIXELS_PER_LOGICAL: f64 = 2.0;

pub fn size() -> (u32, u32) {
    (
        (VIEWPORT.0 * PIXELS_PER_LOGICAL) as u32,
        (VIEWPORT.1 * PIXELS_PER_LOGICAL) as u32,
    )
}

pub fn gi(preset: GiPreset, heights: GiHeights) -> Gi {
    Gi {
        preset,
        domains: vec![GiDomain::group(0..=0).heights(heights)],
        bounce: 0.5,
        rim: engine_render::gi::GI_RIM,
        disc_budget: engine_render::gi::GI_DISC_BUDGET,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }
}

fn disc(r: f64, tint: Color) -> Visual {
    let (w, h) = texture_size(DISC);
    Visual::Sprite(Sprite {
        texture: DISC,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: w as f64,
            height: h as f64,
        },
        size: (2.0 * r, 2.0 * r),
        anchor: (0.5, 0.5),
        tint,
    })
}

/// The floor plan's scene.
pub fn scene(things: &[Thing]) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new(CENTER, 1.0));
    let ambient = Color::linear(AMBIENT[0], AMBIENT[1], AMBIENT[2], 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, ambient)])
        .unwrap();
    for t in things {
        let Some((r, height)) = t.footprint else {
            continue;
        };
        let albedo = match t.kind {
            Kind::Pine | Kind::Oak => Color::linear(0.08, 0.06, 0.045, 1.0),
            Kind::Stone => Color::linear(0.16, 0.15, 0.14, 1.0),
            _ => Color::linear(0.20, 0.12, 0.07, 1.0),
        };
        let node = scene.add(
            Pass::World,
            None,
            0,
            disc(r, Color::WHITE),
            Transform::at(t.x, t.depth),
        );
        scene
            .set_gi(
                node,
                Some(
                    GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
                        .albedo(albedo)
                        .height(height as f32),
                ),
            )
            .unwrap();
    }
    let ember = scene.add(
        Pass::World,
        None,
        0,
        disc(2.5, Color::WHITE),
        Transform::at(FIRE_AT.0, FIRE_AT.1),
    );
    scene
        .set_gi(
            ember,
            Some(GiNode::emitter(Color::linear(3.0, 1.4, 0.45, 1.0)).height(3.0)),
        )
        .unwrap();
    let mut light = PointLight::new(
        Color::linear(FIRE_LIGHT[0], FIRE_LIGHT[1], FIRE_LIGHT[2], 1.0),
        FIRE_RADIUS,
        FIRE_CORE,
    );
    light.height = 5.0;
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(light)),
        Transform::at(FIRE_AT.0, FIRE_AT.1),
    );
    scene
}

/// The floor plan's renderer, set up and drawing into its own target.
pub struct FloorGi {
    pub renderer: Renderer,
    pub target: Target,
    pub scene: Scene,
}

/// The settled floor light: the domain and its surface texels.
pub struct FloorLight {
    pub origin: (f64, f64),
    pub texel: f64,
    pub size: (u32, u32),
    pub texels: Vec<[f32; 4]>,
}

impl FloorLight {
    /// Bilinear light (rgb) and 1 − sky visibility (a) at floor (x, depth).
    pub fn at(&self, x: f64, depth: f64) -> [f32; 4] {
        let u = (x - self.origin.0) / self.texel - 0.5;
        let v = (depth - self.origin.1) / self.texel - 0.5;
        let (w, h) = (self.size.0 as i64, self.size.1 as i64);
        let (x0, y0) = (u.floor() as i64, v.floor() as i64);
        let (fx, fy) = ((u - x0 as f64) as f32, (v - y0 as f64) as f32);
        let get =
            |x: i64, y: i64| self.texels[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        let (a, b, c, d) = (
            get(x0, y0),
            get(x0 + 1, y0),
            get(x0, y0 + 1),
            get(x0 + 1, y0 + 1),
        );
        let mut out = [0.0; 4];
        for i in 0..4 {
            let top = a[i] + (b[i] - a[i]) * fx;
            let bottom = c[i] + (d[i] - c[i]) * fx;
            out[i] = top + (bottom - top) * fy;
        }
        out
    }

    /// The light a billboard reads: the floor light at its foot, moved toward the eye past its
    /// footprint (the face the player sees), as GI's read lights a surface: rgb + ambient × sky.
    pub fn tint(&self, t: &Thing, eye: (f64, f64)) -> Color {
        let (dx, dd) = (eye.0 - t.x, eye.1 - t.depth);
        let len = (dx * dx + dd * dd).sqrt().max(1e-6);
        let reach = t.footprint.map_or(0.0, |(r, _)| r) + 1.5 * self.texel;
        let l = self.at(t.x + dx / len * reach, t.depth + dd / len * reach);
        let sky = 1.0 - l[3];
        Color::linear(
            l[0] + AMBIENT[0] * sky,
            l[1] + AMBIENT[1] * sky,
            l[2] + AMBIENT[2] * sky,
            1.0,
        )
    }
}

impl FloorGi {
    pub fn new(
        gpu: &Gpu,
        things: &[Thing],
        gi: Gi,
        load: &dyn Fn(&Gpu, &mut Renderer) -> Result<(), String>,
    ) -> Result<FloorGi, String> {
        let mut renderer = Renderer::with_samples(gpu, 1)?;
        load(gpu, &mut renderer)?;
        renderer.set_groups(vec![LayerGroup::new(0..=0)])?;
        renderer.set_gi(Some(gi))?;
        Ok(FloorGi {
            renderer,
            target: Target::new(gpu, size()),
            scene: scene(things),
        })
    }

    pub fn render(&mut self, gpu: &Gpu) {
        let frame = self.scene.frame(1.0, VIEWPORT);
        self.renderer
            .render(gpu, &frame, VIEWPORT, &self.target, Color::BLACK);
    }

    pub async fn light(&self, gpu: &Gpu) -> Result<FloorLight, String> {
        let domain = self.renderer.read_gi_inputs(gpu, 0).await?.domain;
        let texels = self.renderer.read_gi_surface(gpu, 0).await?;
        Ok(FloorLight {
            origin: domain.origin,
            texel: domain.texel,
            size: domain.size,
            texels,
        })
    }
}
