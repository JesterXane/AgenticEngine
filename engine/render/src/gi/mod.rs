//! 2D global illumination's settings (`DECISIONS.md`, the "3b-GI M2" rows; `docs/design/2d-gi.md`,
//! sections 2.2 and 7): the renderer's [`Gi`], the scene's per-layer [`GiLayers`] ranges, each
//! node's [`GiNode`] override, and [`role`](internal::role), what each drawn item does in GI.
//!
//! - Layers occlude by default, and their glows and emitter nodes emit. `occluding` ranges say the
//!   same explicitly, `emissive_only` ranges emit but never occlude, `none` ranges do neither.
//! - Sprites occlude by their art's alpha × tint alpha and meshes by their vertex colors' alpha,
//!   binary at coverage × alpha ≥ 0.5 unless a node says otherwise. Text never occludes or emits
//!   without an override. Lights, rays, distortion and groups never do.
//! - Glows (alpha 0) never occlude, and emit what they draw where their layer emits.
//! - An emitter node emits its color where its art covers, and occludes by its layer's rule.
//! - Overrides win over the layer.
//!
//! The whole API, in a game's setup (`docs/spec/gi.md`; names as built, `DECISIONS.md`, "3b-GI
//! M12"). GI's internals, which games don't need, are in [`internal`].
//!
//! ```
//! use engine_render::color::Color;
//! use engine_render::gi::{
//!     Gi, GiDebug, GiDomain, GiHeights, GiLayers, GiNode, GiPreset, GiSky, Occlusion, GI_DISC_BUDGET,
//!     GI_ELEVATION, GI_HEIGHT_SCALE, GI_RIM,
//! };
//! use engine_render::renderer::Renderer;
//! use engine_render::scene::NodeId;
//! use engine_render::scene::Scene;
//!
//! fn set_up(renderer: &mut Renderer, scene: &mut Scene, nodes: [NodeId; 6]) -> Result<(), String> {
//!     // Which layer groups get GI, and how: here groups 0 to 2, each in its own domain, the
//!     // playfield's (1) lights reaching the background (0) 59 world units behind it.
//!     renderer.set_gi(Some(Gi {
//!         preset: GiPreset::Auto,
//!         domains: vec![GiDomain::group(0..=2).inject_at(1, 0, 1.0, 59.0)],
//!         bounce: 1.0,
//!         rim: GI_RIM,
//!         disc_budget: GI_DISC_BUDGET,
//!         elevation: GI_ELEVATION,
//!         height_scale: GI_HEIGHT_SCALE,
//!         sky: GiSky::Above,
//!     }))?;
//!     // A top-down game's domain instead: heights decide what blocks light.
//!     let _top_down = GiDomain::group(0..=0).heights(GiHeights::March);
//!     // Per layer range: the backdrop emits and blocks nothing; the foreground neither.
//!     scene.set_gi_layers(vec![GiLayers::emissive_only(-30..=-20), GiLayers::none(20..=30)])?;
//!     // Per node: rock, tinted glass, lava, a pillar 48 world units tall, mist, and a ghost.
//!     let [rock, glass, lava, pillar, mist, ghost] = nodes;
//!     scene.set_gi(rock, Some(GiNode::occluder(Occlusion::Binary { threshold: 0.5 })))?;
//!     let blue = Color::linear(0.6, 0.8, 1.0, 1.0);
//!     scene.set_gi(glass, Some(GiNode::occluder(Occlusion::Transmittance).albedo(blue)))?;
//!     scene.set_gi(lava, Some(GiNode::emitter(Color::linear(4.0, 1.2, 0.2, 1.0))))?;
//!     let tall = GiNode::occluder(Occlusion::Binary { threshold: 0.5 }).height(48.0);
//!     scene.set_gi(pillar, Some(tall))?;
//!     scene.set_gi(mist, Some(GiNode::medium(Color::linear(0.7, 0.75, 0.8, 1.0))))?;
//!     scene.set_gi(ghost, Some(GiNode::none()))?;
//!     // Lights need nothing: every light in a GI group lights it. And a view to check it all.
//!     renderer.set_gi_debug(Some(GiDebug::LightOnly));
//!     Ok(())
//! }
//! ```

use crate::color::Color;
use std::ops::RangeInclusive;

/// What the renderer and the tests use, not for games.
pub mod internal;

/// How a GI domain is sized and sampled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiQuality {
    /// GI texels per output pixel, above 0 and at most 4.
    pub scale: f32,
    /// Cascade 0's probe spacing in GI texels, at least 1 (used from M3).
    pub spacing: u32,
    /// How far the domain reaches past the view on each side, as a share of the view, at least 0.
    pub margin: f32,
    /// Rays each direction of each probe averages, at least 1. More soften small emitters' ringing.
    pub rays: u32,
    /// Cascade levels with probe spacing under this use the bilinear fix, the rest a plain merge
    /// ([`GI_FIX_UNDER`] by default). [`GI_FIX_ALWAYS`] fixes every level.
    pub fix_under: u32,
}

impl GiQuality {
    /// This quality with each knob no finer than `cap`'s: scale, rays and the bilinear fix's reach
    /// at most `cap`'s, probe spacing at least `cap`'s. The margin stays this one's, so every domain
    /// reaches as far past the view.
    pub fn no_finer_than(self, cap: GiQuality) -> GiQuality {
        GiQuality {
            scale: self.scale.min(cap.scale),
            spacing: self.spacing.max(cap.spacing),
            margin: self.margin,
            rays: self.rays.min(cap.rays),
            fix_under: self.fix_under.min(cap.fix_under),
        }
    }

    fn check(&self) -> Result<(), String> {
        let q = self;
        if !(q.scale > 0.0 && q.scale <= 4.0) {
            return Err(format!("GI scale {} isn't above 0 and at most 4", q.scale));
        }
        if q.rays < 1 {
            return Err("GI needs at least 1 ray per direction".into());
        }
        if q.fix_under < 1 {
            return Err("GI's fix_under must be at least 1".into());
        }
        if q.spacing < 1 {
            return Err("GI probe spacing must be at least 1".into());
        }
        if !(q.margin.is_finite() && q.margin >= 0.0) {
            return Err(format!(
                "GI margin {} isn't finite and at least 0",
                q.margin
            ));
        }
        Ok(())
    }
}

/// A quality preset (`DECISIONS.md`, "3b-GI design approvals" and "3b-GI M2, part (a)").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiPreset {
    /// GI scale 1/4, probes 1 apart.
    Low,
    /// GI scale 1/2, probes 2 apart.
    Medium,
    /// GI scale 1/2, probes 1 apart (`DECISIONS.md`, "3b-GI, the cost spike").
    High,
    /// Full scale, probes 1 apart: native, for GPUs above the desktop floor (`DECISIONS.md`, "Native
    /// comes first").
    Ultra,
    /// Follows the machine (`DECISIONS.md`, "GI follows the machine"): the renderer starts from the
    /// device's type or a stored level, then climbs into spare frame time and backs off when it runs
    /// over. See [`gi_auto_level`](internal::gi_auto_level) and [`GiAuto`](internal::GiAuto).
    Auto,
    Custom(GiQuality),
}

impl GiPreset {
    pub fn quality(&self) -> GiQuality {
        let preset = |scale, spacing| GiQuality {
            scale,
            spacing,
            margin: 0.25,
            rays: 1,
            fix_under: GI_FIX_UNDER,
        };
        match *self {
            GiPreset::Low => preset(0.25, 1),
            GiPreset::Medium => preset(0.5, 2),
            GiPreset::High => preset(0.5, 1),
            GiPreset::Ultra => preset(1.0, 1),
            // The renderer replaces Auto with a level as it's set; alone, it reads as Medium.
            GiPreset::Auto => preset(0.5, 2),
            GiPreset::Custom(quality) => quality,
        }
    }
}

/// Layer groups (by their index in [`crate::renderer::Renderer::set_groups`]) that get GI, how
/// the domain treats height, and how light crosses between its groups.
///
/// Light across layer groups (M11; `DECISIONS.md`, "3b-GI M11, light across layer groups"): each
/// group has its own domain, and its light stays in it unless an injection carries it into
/// another's (design 4.7's option D, with depth: the owner's choice after measuring A to D).
/// Natively only, for now.
#[derive(Clone, Debug, PartialEq)]
pub struct GiDomain {
    pub first: usize,
    pub last: usize,
    pub heights: GiHeights,
    /// Groups whose own domain runs at no more than a preset: each knob no finer than the preset's,
    /// the margin the game's (`DECISIONS.md`, "3b-GI's cost"). Set with [`GiDomain::at_most`].
    pub caps: Vec<(usize, GiPreset)>,
    /// Groups that skip their distance field and cascades when nothing of their own is in GI and
    /// every injection into them crosses a gap with art below a strength (`DECISIONS.md`, "3b-GI's
    /// cost"). Set with [`GiDomain::skip_faint`].
    pub skips: Vec<(usize, f32)>,
    /// Each injection adds the light a group's emitters and lights give into another group's
    /// domain, where they appear on screen, at a strength. No shadow crosses.
    pub injections: Vec<GiInjection>,
}

/// One group's emitters and lights reaching another's domain ([`GiDomain::inject`],
/// [`GiDomain::inject_at`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiInjection {
    pub from: usize,
    pub to: usize,
    /// The point and spot lights' strength, finite and at least 0: 1 adds them at their own
    /// brightness.
    pub strength: f32,
    /// The strength of what draws on `to`'s plane, finite and at least 0: emitting art, emitter
    /// nodes, sprite and mesh lights (`DECISIONS.md`, "3b-GI M11, an injection's art strength"). [`GiDomain::inject`] and
    /// [`GiDomain::inject_at`] set it to `strength`; [`GiDomain::art`] sets it apart, since art on
    /// the plane spreads far brighter than the 3D reference (about 90× at 1).
    pub art: f32,
    /// How far behind or in front of `from`'s plane `to`'s lies, in `to`'s world units, finite and
    /// at least 0 (`DECISIONS.md`, "3b-GI M11", D with depth): a point or spot light then arrives
    /// as a light that far off the plane, spreading smoothly, rather than where it stands. 0 keeps
    /// it on the plane. Emitting art arrives on the plane either way.
    pub gap: f32,
    /// Whether the gap comes from the two groups' depths ([`GiInjection::gap_between`];
    /// `DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth"): set by [`GiDomain::inject`], which
    /// passes no gap; [`GiDomain::inject_at`]'s gap is the game's.
    pub gap_from_depths: bool,
}

impl GiInjection {
    /// The gap from group `from` to group `to`: their depths' difference in world units when the
    /// injection takes its gap from depths and both groups have one, else [`GiInjection::gap`].
    pub fn gap_between(
        &self,
        from: &crate::groups::LayerGroup,
        to: &crate::groups::LayerGroup,
    ) -> f32 {
        match (self.gap_from_depths, from.depth, to.depth) {
            (true, Some(a), Some(b)) => (b - a).abs() as f32,
            _ => self.gap,
        }
    }
}

impl GiDomain {
    /// Plain 2D GI for these groups, each in its own domain.
    pub fn group(groups: RangeInclusive<usize>) -> GiDomain {
        GiDomain {
            first: *groups.start(),
            last: *groups.end(),
            heights: GiHeights::Flat,
            caps: Vec::new(),
            skips: Vec::new(),
            injections: Vec::new(),
        }
    }

    /// The same groups, treating height as `heights` says.
    pub fn heights(mut self, heights: GiHeights) -> GiDomain {
        self.heights = heights;
        self
    }

    /// The same groups, with group `from`'s emitters and lights also lighting group `to`'s
    /// domain at `strength` (option D): on `to`'s plane, or across the two groups' depth
    /// difference when both have a depth.
    pub fn inject(mut self, from: usize, to: usize, strength: f32) -> GiDomain {
        self.injections.push(GiInjection {
            from,
            to,
            strength,
            art: strength,
            gap: 0.0,
            gap_from_depths: true,
        });
        self
    }

    /// As [`GiDomain::inject`], with `to`'s plane `gap` world units off `from`'s: its point and
    /// spot lights arrive as lights that far away (D with depth).
    pub fn inject_at(mut self, from: usize, to: usize, strength: f32, gap: f32) -> GiDomain {
        self.injections.push(GiInjection {
            from,
            to,
            strength,
            art: strength,
            gap,
            gap_from_depths: false,
        });
        self
    }

    /// The same groups, with the last injection's art (what arrives on its plane) at `strength`
    /// rather than its lights' strength. With no injection yet it does nothing.
    pub fn art(mut self, strength: f32) -> GiDomain {
        if let Some(last) = self.injections.last_mut() {
            last.art = strength;
        }
        self
    }

    /// The same groups, with `group`'s own domain at no more than `preset`: a coarser GI for a group
    /// whose light matters less, such as a soft back wall. Setting a group again replaces its cap.
    pub fn at_most(mut self, group: usize, preset: GiPreset) -> GiDomain {
        self.caps.retain(|(g, _)| *g != group);
        self.caps.push((group, preset));
        self
    }

    /// The same groups, with `group` skipping its distance field and cascades on frames when it has
    /// no occluders, emitters, lights or medium of its own and every injection into it crosses a
    /// gap with art under `below`: its light is then the lights across the gap, and its art is
    /// dropped. Setting a group again replaces its threshold.
    pub fn skip_faint(mut self, group: usize, below: f32) -> GiDomain {
        self.skips.retain(|(g, _)| *g != group);
        self.skips.push((group, below));
        self
    }

    /// The art strength under which `group` may skip its cascades, if it may.
    pub fn skip_below(&self, group: usize) -> Option<f32> {
        self.skips
            .iter()
            .find(|(g, _)| *g == group)
            .map(|(_, below)| *below)
    }

    /// The quality `group`'s domain runs at under the game's `game`: `game` itself unless capped.
    pub fn quality(&self, group: usize, game: GiQuality) -> GiQuality {
        match self.caps.iter().find(|(g, _)| *g == group) {
            Some((_, cap)) => game.no_finer_than(cap.quality()),
            None => game,
        }
    }

    /// Whether `group` is one of the domain's.
    pub fn has(&self, group: usize) -> bool {
        self.first <= group && group <= self.last
    }
}

/// How a GI domain treats height (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"), for
/// top-down and isometric games. In a height-aware domain each occluder stands as tall as its
/// [`GiNode::height`], and one with no height set stays full height, blocking at every height; a
/// node's art receives light at its height, the floor and nodes without one at 0; point and spot
/// lights shine from [`crate::light::PointLight::height`], other emitters from their node's
/// height; and the sky comes from above, over walls. Natively only, for now: on the web every
/// domain is flat.
///
/// The owner kept the design's option (a), the height-field march, over height slices after
/// measuring both against the CPU reference (`DECISIONS.md`, "3b-GI M10", 2026-11-08).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GiHeights {
    /// Plain 2D: every occluder blocks at every height (the default).
    #[default]
    Flat,
    /// The height-field march: a ray rises or falls in a straight line from the probe's height
    /// toward what it reaches, and an occluder blocks it only where it stands taller. Exact along
    /// each cascade's own interval and for each point or spot light's own ray; levels merge
    /// through each other's horizon, which is approximate.
    March,
}

impl GiHeights {
    /// What this build does with it: natively as set, on the web always flat, for now.
    pub fn built(self) -> GiHeights {
        if cfg!(target_arch = "wasm32") {
            GiHeights::Flat
        } else {
            self
        }
    }
}

/// A GI debug view ([`crate::renderer::Renderer::set_gi_debug`]), drawn in place of each GI
/// group's items through its own view (`DECISIONS.md`, "3b-GI M2").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiDebug {
    /// Albedo where texels occlude, scaled by 1 − transmittance (the albedo target); black where
    /// clear.
    Occlusion,
    /// Emission, through the normal final pass.
    Emission,
    /// The signed distance field: outside, grey rising with distance (saturating at 48 GI
    /// texels) with a darker line every 8; inside, red deepening with depth.
    DistanceField,
    /// GI's light without albedo: the surface light the group's art reads (M12; `DECISIONS.md`,
    /// "3b-GI M12").
    LightOnly,
    /// One cascade level, 0 the nearest: each texel shows its probe's mean light over the level's
    /// directions. A level past the domain's last shows the last.
    Cascade(u32),
    /// GI's light direction, from cascade 1's directions weighted by their light: red rises to the
    /// right, green downward, grey where light comes evenly from every way.
    Directional,
    /// What surfaces reflect into the next frame's rays: the surface light times albedo times
    /// [`Gi::bounce`].
    Bounce,
    /// Occluders thinner than GI's minimum of 2 texels, which can leak: magenta where an occluding
    /// texel has free texels on both sides along a row, a column or a diagonal; other occluders
    /// dark grey.
    ThinOccluders,
    /// A height-aware domain's heights ([`GiHeights`]), over its tallest: occluder tops in red
    /// (full height white), receiver heights in green, emitter heights in blue; a flat domain
    /// dark grey.
    Heights,
}

/// The most lights a domain's table holds: a mark's index is its row + 1, which a half float
/// holds exactly up to 2048.
pub const GI_MAX_LIGHTS: usize = 2047;

/// Cascade levels with probe spacing under this many GI texels merge with the bilinear fix, those
/// from it up plainly (`DECISIONS.md`, "3b-GI, the cost spike").
pub const GI_FIX_UNDER: u32 = 8;

/// A `fix_under` above any probe spacing: the bilinear fix on every level.
pub const GI_FIX_ALWAYS: u32 = 1 << 24;

/// How many small glowing shapes become discs per domain by default (`DECISIONS.md`, "3b-GI, small
/// glowing shapes"). A judgment: each costs like a point light, and M6 measures it.
pub const GI_DISC_BUDGET: usize = 256;

/// What rays leaving a domain see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiSky {
    /// The layer's ambient light, through every side of the domain (decided; used from M3).
    Ambient,
    /// The layer's ambient light, only for rays leaving through the domain's top: for caves, whose
    /// off-screen ends would otherwise let sky in (`DECISIONS.md`, "3b-GI, rock and sky"). A cave
    /// taller than the view still takes sky from above until its roof comes into range.
    Above,
}

/// How far light reaches into rock by default, in world units (`DECISIONS.md`, "3b-GI, rock and sky").
pub const GI_RIM: f32 = 10.0;

/// The renderer's GI settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Gi {
    pub preset: GiPreset,
    pub domains: Vec<GiDomain>,
    /// How much of bounced light counts, at least 0 (0: direct light only; used from M4).
    pub bounce: f32,
    /// How far light reaches into rock, in world units, at least 0. Rock keeps a lit edge this wide
    /// and is dark inside it.
    pub rim: f32,
    /// How many small glowing shapes per domain become analytic discs each frame
    /// ([`gi_small_disc`](internal::gi_small_disc)), in scene order; past it they draw into emission, where they can ring. 0
    /// turns discs off. See [`GI_DISC_BUDGET`].
    pub disc_budget: usize,
    /// How far above the sprite's plane GI's light comes from on mapped art, in degrees from 0 to
    /// 90: each direction's light comes from (cos e × its direction, sin e). See [`GI_ELEVATION`].
    pub elevation: f32,
    /// How tall a height map's 1 is, in world units, above 0. See [`GI_HEIGHT_SCALE`].
    pub height_scale: f32,
    pub sky: GiSky,
}

/// [`Gi::elevation`]'s default: art facing the viewer keeps 71% of plain art's light (`DECISIONS.md`,
/// "3b-GI M7, reading cascade 1").
pub const GI_ELEVATION: f32 = 45.0;

/// [`Gi::height_scale`]'s default (`DECISIONS.md`, "3b-GI M7, height self-shadowing"): a judgment.
pub const GI_HEIGHT_SCALE: f32 = 16.0;

impl Gi {
    /// At least one domain, none empty or overlapping; bounce and rim finite and at least 0; a custom
    /// preset's scale above 0 and at most 1, spacing at least 1, margin finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.height_scale.is_finite() && self.height_scale > 0.0) {
            return Err(format!(
                "GI height scale {} isn't finite and above 0",
                self.height_scale
            ));
        }
        if !(0.0..=90.0).contains(&self.elevation) {
            return Err(format!(
                "GI elevation {} isn't from 0 to 90 degrees",
                self.elevation
            ));
        }
        if !(self.bounce.is_finite() && self.bounce >= 0.0) {
            return Err(format!(
                "GI bounce {} isn't finite and at least 0",
                self.bounce
            ));
        }
        if !(self.rim.is_finite() && self.rim >= 0.0) {
            return Err(format!("GI rim {} isn't finite and at least 0", self.rim));
        }
        if self.domains.is_empty() {
            return Err("GI needs at least one domain".into());
        }
        let mut domains = self.domains.clone();
        domains.sort_by_key(|d| d.first);
        for (k, d) in domains.iter().enumerate() {
            if d.first > d.last {
                return Err(format!("GI domain {}..={} is empty", d.first, d.last));
            }
            if k > 0 && d.first <= domains[k - 1].last {
                return Err(format!("GI domains overlap at group {}", d.first));
            }
            for i in &d.injections {
                if !(d.has(i.from) && d.has(i.to)) || i.from == i.to {
                    return Err(format!(
                        "GI injection {} to {} isn't between two of the domain's groups",
                        i.from, i.to
                    ));
                }
                if !(i.strength.is_finite() && i.strength >= 0.0) {
                    return Err(format!(
                        "GI injection strength {} isn't finite and at least 0",
                        i.strength
                    ));
                }
                if !(i.art.is_finite() && i.art >= 0.0) {
                    return Err(format!(
                        "GI injection art strength {} isn't finite and at least 0",
                        i.art
                    ));
                }
                if !(i.gap.is_finite() && i.gap >= 0.0) {
                    return Err(format!(
                        "GI injection gap {} isn't finite and at least 0",
                        i.gap
                    ));
                }
            }
        }
        for d in &domains {
            for (group, cap) in &d.caps {
                if !d.has(*group) {
                    return Err(format!(
                        "GI cap on group {group}, which isn't one of the domain's"
                    ));
                }
                if *cap == GiPreset::Auto {
                    return Err("a GI cap is a fixed preset, not Auto".into());
                }
                cap.quality().check()?;
            }
            for (group, below) in &d.skips {
                if !d.has(*group) {
                    return Err(format!(
                        "GI skip on group {group}, which isn't one of the domain's"
                    ));
                }
                if !(below.is_finite() && *below >= 0.0) {
                    return Err(format!(
                        "GI skip threshold {below} isn't finite and at least 0"
                    ));
                }
            }
        }
        self.preset.quality().check()
    }
}

/// How an occluding node turns its coverage × alpha into occlusion (design 2.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occlusion {
    /// Opaque where coverage × alpha is at least `threshold` (above 0, at most 1), clear elsewhere.
    Binary { threshold: f32 },
    /// Coverage × alpha as partial transmittance, tinted by the node's color.
    Transmittance,
}

/// What a node does in GI, overriding its layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiNodeKind {
    Occluder(Occlusion),
    /// Emits this color (linear, at least 0) where its art covers.
    Emitter(Color),
    /// Neither occludes nor emits.
    None,
}

/// A node's GI override: what it does, the albedo it reflects with (else its art's color ×
/// tint), and its height toward the viewer in world units, used by height-aware domains
/// ([`GiHeights`]; with none, an occluder is full height and a receiver or emitter at 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiNode {
    pub kind: GiNodeKind,
    pub albedo: Option<Color>,
    pub height: Option<f32>,
}

impl GiNode {
    fn of(kind: GiNodeKind) -> GiNode {
        GiNode {
            kind,
            albedo: None,
            height: None,
        }
    }

    pub fn occluder(occlusion: Occlusion) -> GiNode {
        GiNode::of(GiNodeKind::Occluder(occlusion))
    }

    pub fn emitter(color: Color) -> GiNode {
        GiNode::of(GiNodeKind::Emitter(color))
    }

    pub fn none() -> GiNode {
        GiNode::of(GiNodeKind::None)
    }

    /// A participating medium (M9; `DECISIONS.md`, "3b-GI M9, participating media"): smoke, mist or
    /// dust whose coverage is its density. Light through it loses some of itself, tinted by its art
    /// and tint, per world unit crossed; what it catches it scatters as `color`.
    pub fn medium(color: Color) -> GiNode {
        GiNode::occluder(Occlusion::Transmittance).albedo(color)
    }

    pub fn albedo(mut self, albedo: Color) -> GiNode {
        self.albedo = Some(albedo);
        self
    }

    pub fn height(mut self, height: f32) -> GiNode {
        self.height = Some(height);
        self
    }

    /// A binary threshold above 0 and at most 1; an emitter's color finite and at least 0; an
    /// albedo's color 0 to 1; a finite height.
    pub fn check(&self) -> Result<(), String> {
        let rgb = |c: Color| [c.r, c.g, c.b];
        match self.kind {
            GiNodeKind::Occluder(Occlusion::Binary { threshold }) => {
                if !(threshold > 0.0 && threshold <= 1.0) {
                    return Err(format!(
                        "GI threshold {threshold} isn't above 0 and at most 1"
                    ));
                }
            }
            GiNodeKind::Emitter(color) => {
                if !rgb(color).iter().all(|v| v.is_finite() && *v >= 0.0) {
                    return Err(format!("GI emitter {color:?} isn't finite and at least 0"));
                }
            }
            GiNodeKind::Occluder(Occlusion::Transmittance) | GiNodeKind::None => {}
        }
        if let Some(albedo) = self.albedo
            && !rgb(albedo).iter().all(|v| (0.0..=1.0).contains(v))
        {
            return Err(format!("GI albedo {albedo:?} isn't 0 to 1"));
        }
        if let Some(height) = self.height
            && !height.is_finite()
        {
            return Err(format!("GI height {height} isn't finite"));
        }
        Ok(())
    }
}

/// What a range of layers does in GI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiLayerKind {
    /// Occludes; glows and emitter nodes emit (also what uncovered layers do).
    Occluding,
    /// Glows and emitter nodes emit; nothing occludes.
    EmissiveOnly,
    /// Neither occludes nor emits.
    None,
}

/// A range of layers, `first` to `last` inclusive, and what they do in GI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GiLayers {
    pub kind: GiLayerKind,
    pub first: i32,
    pub last: i32,
}

impl GiLayers {
    fn of(kind: GiLayerKind, layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers {
            kind,
            first: *layers.start(),
            last: *layers.end(),
        }
    }

    pub fn occluding(layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers::of(GiLayerKind::Occluding, layers)
    }

    pub fn emissive_only(layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers::of(GiLayerKind::EmissiveOnly, layers)
    }

    pub fn none(layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers::of(GiLayerKind::None, layers)
    }
}
