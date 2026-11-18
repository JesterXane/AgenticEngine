//! Emissive props (track O step 4; `DECISIONS.md`, 2026-11-18, "Track O step 4, emissive props"
//! and "how the glue keeps an emissive prop in the scene"): a [`Glowing`] entity with extract's
//! [`Placed`] is glowing art plus its point light. [`GlowSync`], run beside `Extraction`, keeps
//! the art in the scene, self-lit by its glow, and the light as the art's child, so it
//! glows, lights what is near as drawn, and the light query (`engine_render::probe`) sees it like
//! any point light. One glow level scales the light's colour and blends the art from self-lit
//! (glow 1) to lit like any sprite (glow 0: the ambient and nearby lights, never black;
//! `DECISIONS.md`, 2026-11-18, "Emissive props at low glow").

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::{Changed, QueryState, Without};
use engine_ecs::world::World;
use engine_extract::Placed;
use engine_render::color::Color;
use engine_render::light::{Light, PointLight};
use engine_render::scene::{NodeId, Pass, Scene, Visual};
use engine_render::transform::Transform;

/// Glowing art and its point light. Drawing isn't saved, as `Drawn` isn't.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glowing {
    pub pass: Pass,
    pub layer: i32,
    /// What glows: self-lit by the glow level (`Scene::set_lit` 1 − glow), its tint as painted
    /// up to glow 1; above 1 a sprite's tint is scaled by the glow. Other visuals draw as given.
    pub art: Visual,
    /// Its light, in world units (track O step 1), on the art's layer.
    pub light: PointLight,
    /// Where the light sits on the art, in the art's units.
    pub light_at: (f64, f64),
    /// 0 (out: the art lit like any sprite, the light dark) up; scales the light's colour and
    /// blends the art from lit to self-lit; below 0 counts as 0.
    pub glow: f32,
    pub visible: bool,
}
impl Component for Glowing {}

impl Glowing {
    /// Shown at full glow on `layer` of `pass`, the light at the art's origin.
    pub fn new(pass: Pass, layer: i32, art: Visual, light: PointLight) -> Glowing {
        Glowing {
            pass,
            layer,
            art,
            light,
            light_at: (0.0, 0.0),
            glow: 1.0,
            visible: true,
        }
    }

    /// With its light at `at` on the art.
    pub fn light_at(self, at: (f64, f64)) -> Glowing {
        Glowing {
            light_at: at,
            ..self
        }
    }

    fn level(&self) -> f32 {
        if self.glow > 0.0 { self.glow } else { 0.0 }
    }

    /// How much the scene's light changes the art: 1 − glow, clamped 0 to 1.
    fn lit(&self) -> f32 {
        1.0 - self.level().min(1.0)
    }

    /// The art as drawn at its glow level: its tint as painted, brighter above glow 1.
    fn art_drawn(&self) -> Visual {
        match self.art {
            Visual::Sprite(mut sprite) => {
                sprite.tint = scaled(sprite.tint, self.level().max(1.0));
                Visual::Sprite(sprite)
            }
            other => other,
        }
    }

    /// The light as drawn at its glow level.
    fn light_drawn(&self) -> Visual {
        let mut light = self.light;
        light.color = scaled(light.color, self.level());
        Visual::Light(Light::Point(light))
    }
}

fn scaled(c: Color, k: f32) -> Color {
    Color::linear(c.r * k, c.g * k, c.b * k, c.a)
}

/// Where a prop is drawn: its art's node and its light's (the art's child).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlowNode {
    pub art: NodeId,
    pub light: NodeId,
}
impl Component for GlowNode {}

/// What one run did, for overlays and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Glowed {
    pub made: usize,
    pub moved: usize,
    pub restyled: usize,
    pub removed: usize,
}

/// One world's emissive props kept in one scene, as `Extraction` keeps drawn entities: its
/// queries remember when they last ran, so each run sees only what changed since.
pub struct GlowSync {
    new: QueryState<(Entity, &'static Glowing, &'static Placed), Without<GlowNode>>,
    moved: QueryState<(&'static Placed, &'static GlowNode), Changed<Placed>>,
    restyled: QueryState<(&'static Glowing, &'static GlowNode), Changed<Glowing>>,
    tracked: Vec<(Entity, NodeId)>,
}

impl std::fmt::Debug for GlowSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlowSync")
            .field("tracked", &self.tracked.len())
            .finish()
    }
}

/// Sets both nodes' look and visibility from `glowing`.
fn restyle(scene: &mut Scene, glowing: &Glowing, nodes: &GlowNode) {
    scene.set_visual(nodes.art, glowing.art_drawn());
    scene.set_lit(nodes.art, glowing.lit());
    scene.set_visual(nodes.light, glowing.light_drawn());
    scene.set_transform(
        nodes.light,
        Transform::at(glowing.light_at.0, glowing.light_at.1),
    );
    scene.set_visible(nodes.art, glowing.visible);
    scene.set_visible(nodes.light, glowing.visible);
}

impl GlowSync {
    pub fn new(world: &mut World) -> GlowSync {
        GlowSync {
            new: QueryState::new(world),
            moved: QueryState::new(world),
            restyled: QueryState::new(world),
            tracked: Vec::new(),
        }
    }

    /// Brings `scene` up to date with `world`'s emissive props: a new one gets its art and light,
    /// a moved one's art moves (its light with it), a changed one is drawn again at its glow
    /// level and visibility, and a gone one's nodes are removed.
    pub fn run(&mut self, world: &mut World, scene: &mut Scene) -> Glowed {
        let mut done = Glowed::default();
        self.tracked.retain(|&(entity, art)| {
            let alive = world.contains(entity);
            if !alive {
                // The light goes with it, as its child.
                scene.remove(art);
                done.removed += 1;
            }
            alive
        });
        self.moved.for_each(world, |(placed, nodes)| {
            scene.set_transform(nodes.art, placed.0);
            done.moved += 1;
        });
        self.restyled.for_each(world, |(glowing, nodes)| {
            restyle(scene, glowing, nodes);
            done.restyled += 1;
        });
        let mut made: Vec<(Entity, GlowNode)> = Vec::new();
        self.new.for_each(world, |(entity, glowing, placed)| {
            let art = scene.add(
                glowing.pass,
                None,
                glowing.layer,
                glowing.art_drawn(),
                placed.0,
            );
            scene.set_lit(art, glowing.lit());
            let light = scene.add(
                glowing.pass,
                Some(art),
                glowing.layer,
                glowing.light_drawn(),
                Transform::at(glowing.light_at.0, glowing.light_at.1),
            );
            let nodes = GlowNode { art, light };
            scene.set_visible(art, glowing.visible);
            scene.set_visible(light, glowing.visible);
            made.push((entity, nodes));
        });
        for &(entity, nodes) in &made {
            world.insert(entity, nodes);
        }
        done.made = made.len();
        self.tracked
            .extend(made.into_iter().map(|(entity, nodes)| (entity, nodes.art)));
        done
    }
}
