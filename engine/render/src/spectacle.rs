//! Spectacle presets (`DECISIONS.md`, "3c step 7, spectacle presets"): one call adds an effect's
//! nodes to a scene and hands back the moment's screen-side kicks (trauma to add, a screen flash,
//! a hitstop, and for a hit a flash for the struck node), which the game applies itself, as it
//! does its shake. Each preset has a settings struct with defaults; the settings and the emitters
//! they make are my choices, tuned by eye in `examples/juice`.
//!
//! One-off effects are one-shot emitters ([`crate::particles::Window`]) starting at the time
//! given; a fire loops. Particles live in their node's space, so an effect moves with its node.

use crate::color::Color;
use crate::particles::{
    Burst, Collide, Emitter, FireLights, ParticleArt, Response, Ribbon, RibbonKind, RibbonTexture,
    Spawn, Trigger, Window,
};
use crate::scene::{Flash, NodeId, Pass, Scene, ScreenFlash, Visual};
use crate::trail::Trail;
use crate::transform::Transform;
use std::f64::consts::PI;

/// Where an effect goes: its pass, parent (none for a root), layer and place in the parent's
/// space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub pass: Pass,
    pub parent: Option<NodeId>,
    pub layer: i32,
    pub at: (f64, f64),
}

impl Place {
    /// A root in the world pass at `at` on `layer`.
    pub fn world(at: (f64, f64), layer: i32) -> Place {
        Place {
            pass: Pass::World,
            parent: None,
            layer,
            at,
        }
    }
}

/// The screen-side kicks of an effect's moment, for the game to apply this step: `trauma` to
/// add to its [`engine_core::shake::Shake`], a screen flash to set (off for none), seconds of
/// hitstop (0 for none), and a flash for the struck node (a hit's; none otherwise).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kick {
    pub trauma: f64,
    pub flash: ScreenFlash,
    pub hitstop: f64,
    pub node_flash: Option<Flash>,
}

impl Kick {
    /// No kicks.
    pub const NONE: Kick = Kick {
        trauma: 0.0,
        flash: ScreenFlash::OFF,
        hitstop: 0.0,
        node_flash: None,
    };
}

/// What a preset added: its nodes (the first is its root, the one to move or remove), its kicks,
/// and the scene time its last particle is gone (none for one that loops).
#[derive(Clone, Debug, PartialEq)]
pub struct Spectacle {
    pub nodes: Vec<NodeId>,
    pub kick: Kick,
    pub ends: Option<f64>,
}

/// Adds a group root at `place`, then each emitter under it (bursts under the emitter they
/// burst from: `parents[i]` is the index in `emitters` of emitter i's parent, or none).
fn build(scene: &mut Scene, place: Place, emitters: &[(Emitter, Option<usize>)]) -> Vec<NodeId> {
    let root = scene.add(
        place.pass,
        place.parent,
        place.layer,
        Visual::Group,
        Transform::at(place.at.0, place.at.1),
    );
    let mut nodes = vec![root];
    for (e, parent) in emitters {
        let under = parent.map_or(root, |p| nodes[p + 1]);
        let n = scene.add(
            place.pass,
            Some(under),
            place.layer,
            Visual::Particles(*e),
            Transform::IDENTITY,
        );
        nodes.push(n);
    }
    nodes
}

fn once(start: f64, duration: f64) -> Option<Window> {
    Some(Window { start, duration })
}

/// An explosion's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Explosion {
    pub seed: u32,
    /// How far its sparks fly, roughly, in world units.
    pub size: f64,
    /// Its colour at its hottest and as it cools (linear).
    pub hot: Color,
    pub cool: Color,
    pub sparks: u32,
    pub embers: u32,
    /// A floor this far below its centre that embers bounce on and splat (none for none).
    pub floor: Option<f64>,
    pub smoke: bool,
    /// Fire lights on its flash and sparks (0 for none).
    pub lights: u32,
    pub trauma: f64,
    /// The screen flash's amount, in its hot colour.
    pub flash: f32,
    pub hitstop: f64,
}

impl Default for Explosion {
    fn default() -> Self {
        Explosion {
            seed: 0xe4b1_0000,
            size: 60.0,
            hot: Color::linear(1.0, 0.85, 0.5, 1.0),
            cool: Color::linear(0.8, 0.15, 0.02, 1.0),
            sparks: 48,
            embers: 24,
            floor: Some(30.0),
            smoke: true,
            lights: 2,
            trauma: 0.6,
            flash: 0.6,
            hitstop: 0.08,
        }
    }
}

/// An explosion at `place` going off at scene time `now`: a flash core, a ring of streaking
/// sparks, embers that bounce on its floor and splat, smoke, and fire lights; trauma, a flash
/// and a short hitstop.
pub fn explosion(scene: &mut Scene, place: Place, now: f64, s: &Explosion) -> Spectacle {
    let size = s.size.max(1.0);
    let lights = (s.lights > 0).then_some(FireLights {
        count: s.lights.min(crate::particles::MAX_FIRE_LIGHTS),
        strength: 0.05,
        radius: size * 3.0,
    });
    let core = Emitter {
        spawn: Spawn::Box {
            size: (size * 0.3, size * 0.3),
        },
        size: (size * 0.45, size * 0.1),
        color: (s.hot, s.cool),
        glow: true,
        gi: 1.0,
        lights,
        window: once(now, 0.02),
        ..Emitter::new(s.seed, 150.0, 0.25)
    };
    let sparks = Emitter {
        velocity: (size * 4.0, 0.0),
        spread: PI,
        speed_spread: 0.5,
        gravity: (0.0, size * 1.5),
        drag: 2.0,
        size: (size * 0.06, size * 0.02),
        color: (s.hot, s.cool),
        glow: true,
        streak: 0.04,
        window: once(now, 0.02),
        ..Emitter::new(s.seed + 1, s.sparks.max(1) as f64 / 0.02, 0.7)
    };
    let embers = Emitter {
        velocity: (0.0, -size * 3.0),
        spread: 1.2,
        speed_spread: 0.6,
        gravity: (0.0, size * 6.0),
        size: (size * 0.05, size * 0.04),
        color: (s.hot, s.cool),
        glow: true,
        collide: s.floor.map(|y| Collide {
            point: (0.0, y),
            normal: (0.0, -1.0),
            response: Response::Bounce {
                restitution: 0.35,
                friction: 0.3,
            },
            splat: 0.004,
        }),
        window: once(now, 0.02),
        ..Emitter::new(s.seed + 2, s.embers.max(1) as f64 / 0.02, 1.6)
    };
    let mut emitters = vec![(core, None), (sparks, None), (embers, None)];
    let mut ends = now + 0.02 + 1.6;
    if s.smoke {
        let smoke = Emitter {
            spawn: Spawn::Box {
                size: (size * 0.5, size * 0.3),
            },
            velocity: (0.0, -size * 0.6),
            spread: 0.5,
            size: (size * 0.3, size * 0.9),
            color: (
                Color::linear(0.12, 0.11, 0.1, 0.6),
                Color::linear(0.0, 0.0, 0.0, 0.0),
            ),
            window: once(now + 0.05, 0.3),
            ..Emitter::new(s.seed + 3, 40.0, 1.8)
        };
        emitters.push((smoke, None));
        ends = ends.max(now + 0.05 + 0.3 + 1.8);
    }
    Spectacle {
        nodes: build(scene, place, &emitters),
        kick: Kick {
            trauma: s.trauma,
            flash: ScreenFlash {
                color: s.hot,
                amount: s.flash,
            },
            hitstop: s.hitstop,
            node_flash: None,
        },
        ends: Some(ends),
    }
}

/// A hit's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    pub seed: u32,
    /// The struck surface's normal, facing out (any length but 0), in the place's space.
    pub normal: (f64, f64),
    pub sparks: u32,
    pub color: Color,
    /// How fast its sparks fly off, in world units a second.
    pub speed: f64,
    /// Whether sparks falling back onto the surface splat there.
    pub splat: bool,
    /// The struck node's flash amount (white), for the game to set on it.
    pub node_flash: f32,
    pub trauma: f64,
    pub hitstop: f64,
}

impl Default for Impact {
    fn default() -> Self {
        Impact {
            seed: 0x1a9a_0000,
            normal: (0.0, -1.0),
            sparks: 12,
            color: Color::linear(1.0, 0.9, 0.6, 1.0),
            speed: 160.0,
            splat: true,
            node_flash: 1.0,
            trauma: 0.15,
            hitstop: 0.05,
        }
    }
}

/// A hit at `place` at scene time `now`: a small burst of sparks off the struck surface (they
/// splat when they fall back onto it), a white flash for the struck node, a little trauma and a
/// tiny hitstop.
pub fn impact(scene: &mut Scene, place: Place, now: f64, s: &Impact) -> Spectacle {
    let len = (s.normal.0 * s.normal.0 + s.normal.1 * s.normal.1).sqrt();
    let n = if len > 0.0 {
        (s.normal.0 / len, s.normal.1 / len)
    } else {
        (0.0, -1.0)
    };
    let sparks = Emitter {
        velocity: (n.0 * s.speed, n.1 * s.speed),
        spread: 1.1,
        speed_spread: 0.5,
        gravity: (0.0, s.speed * 2.5),
        size: (3.0, 1.0),
        color: (s.color, Color::linear(0.6, 0.2, 0.05, 1.0)),
        glow: true,
        streak: 0.02,
        collide: s.splat.then_some(Collide {
            point: (0.0, 0.0),
            normal: n,
            response: Response::Stop,
            splat: 0.01,
        }),
        window: once(now, 0.01),
        ..Emitter::new(s.seed, s.sparks.max(1) as f64 / 0.01, 0.5)
    };
    Spectacle {
        nodes: build(scene, place, &[(sparks, None)]),
        kick: Kick {
            trauma: s.trauma,
            flash: ScreenFlash::OFF,
            hitstop: s.hitstop,
            node_flash: (s.node_flash > 0.0).then(|| Flash::white(s.node_flash)),
        },
        ends: Some(now + 0.01 + 0.5),
    }
}

/// A fire's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fire {
    pub seed: u32,
    /// Its base's width, and how high its flames rise, in world units.
    pub width: f64,
    pub height: f64,
    pub hot: Color,
    pub cool: Color,
    /// Flames a second.
    pub rate: f64,
    pub embers: bool,
    pub smoke: bool,
    /// Fire lights (0 for none).
    pub lights: u32,
}

impl Default for Fire {
    fn default() -> Self {
        Fire {
            seed: 0xf14e_0000,
            width: 30.0,
            height: 50.0,
            hot: Color::linear(1.0, 0.6, 0.15, 1.0),
            cool: Color::linear(0.5, 0.06, 0.0, 1.0),
            rate: 120.0,
            embers: true,
            smoke: true,
            lights: 2,
        }
    }
}

/// A looping fire or torch at `place`: flames rising and fading, rising embers, smoke, and fire
/// lights. No kicks; it never ends.
pub fn fire(scene: &mut Scene, place: Place, s: &Fire) -> Spectacle {
    let rise = s.height.max(1.0);
    let flames = Emitter {
        spawn: Spawn::Box {
            size: (s.width, 3.0),
        },
        velocity: (0.0, -rise * 1.2),
        spread: 0.25,
        speed_spread: 0.4,
        gravity: (0.0, -rise * 0.4),
        drag: 0.8,
        wobble: (s.width * 0.1, 1.5),
        size: (s.width * 0.18, s.width * 0.04),
        color: (s.hot, s.cool),
        glow: true,
        gi: 0.5,
        lights: (s.lights > 0).then_some(FireLights {
            count: s.lights.min(crate::particles::MAX_FIRE_LIGHTS),
            strength: 0.01,
            radius: rise * 4.0,
        }),
        ..Emitter::new(s.seed, s.rate.max(1.0), 0.9)
    };
    let mut emitters = vec![(flames, None)];
    if s.embers {
        let embers = Emitter {
            spawn: Spawn::Box {
                size: (s.width * 0.6, 2.0),
            },
            velocity: (0.0, -rise * 2.0),
            spread: 0.4,
            speed_spread: 0.5,
            wobble: (s.width * 0.3, 0.8),
            size: (1.5, 0.5),
            color: (s.hot, s.cool),
            glow: true,
            ..Emitter::new(s.seed + 1, 6.0, 1.6)
        };
        emitters.push((embers, None));
    }
    if s.smoke {
        let smoke = Emitter {
            spawn: Spawn::Box {
                size: (s.width * 0.5, 2.0),
            },
            velocity: (0.0, -rise * 0.7),
            spread: 0.2,
            wobble: (s.width * 0.2, 0.4),
            size: (s.width * 0.3, s.width),
            color: (
                Color::linear(0.08, 0.08, 0.08, 0.35),
                Color::linear(0.0, 0.0, 0.0, 0.0),
            ),
            ..Emitter::new(s.seed + 2, 8.0, 2.5)
        };
        // Smoke behind the flames: first in the tree, so drawn first.
        emitters.insert(0, (smoke, None));
    }
    Spectacle {
        nodes: build(scene, place, &emitters),
        kick: Kick::NONE,
        ends: None,
    }
}

/// A magic orb's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Magic {
    pub seed: u32,
    pub color: Color,
    /// The orb's radius in world units.
    pub radius: f64,
    /// Sparkles: one bursting from each of the glow's particles (30 a second), each with a short
    /// trail.
    pub sparkles: bool,
    /// Seconds of the orb's trail (0 for none).
    pub trail: f64,
}

impl Default for Magic {
    fn default() -> Self {
        Magic {
            seed: 0x3a61_0000,
            color: Color::linear(0.5, 0.7, 1.0, 1.0),
            radius: 6.0,
            sparkles: true,
            trail: 0.3,
        }
    }
}

/// A glowing orb at `place`, for the game to move by its root node: a glow of soft particles,
/// a node trail behind it, and sparkles that burst from it and leave short trails. Particles live
/// in the orb's space, so they travel with it; its trail shows where it has been. No kicks; it
/// loops until removed.
pub fn magic(scene: &mut Scene, place: Place, s: &Magic) -> Spectacle {
    let r = s.radius.max(0.5);
    let glow = Emitter {
        spawn: Spawn::Box {
            size: (r * 0.5, r * 0.5),
        },
        size: (r * 2.0, r * 1.2),
        color: (s.color, Color::linear(0.0, 0.0, 0.0, 0.0)),
        glow: true,
        gi: 0.5,
        ..Emitter::new(s.seed, 30.0, 0.3)
    };
    // The sparkles: a birth burst off the glow's particles, a few of them, each a short trail.
    let sparkle = Emitter {
        velocity: (r * 6.0, 0.0),
        spread: PI,
        speed_spread: 0.6,
        drag: 3.0,
        color: (s.color, Color::linear(0.0, 0.0, 0.0, 0.0)),
        glow: true,
        burst: Some(Burst {
            trigger: Trigger::Birth,
            count: 1,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ribbon: Some(Ribbon {
            kind: RibbonKind::Trail {
                seconds: 0.15,
                points: 6,
            },
            width: (1.5, 0.0),
            fade: 1.0,
            texture: RibbonTexture::Stretch,
        }),
        ..Emitter::new(s.seed + 1, 1.0, 0.4)
    };
    let emitters = if s.sparkles {
        vec![(glow, None), (sparkle, Some(0))]
    } else {
        vec![(glow, None)]
    };
    let nodes = build(scene, place, &emitters);
    if s.trail > 0.0 {
        let trail = Trail {
            width: (r * 1.6, 0.0),
            glow: true,
            ..Trail::new(s.trail, s.color)
        };
        scene
            .set_trail(nodes[0], Some(trail))
            .expect("a valid trail");
    }
    Spectacle {
        nodes,
        kick: Kick::NONE,
        ends: None,
    }
}

/// A cartoon puff's settings (`DECISIONS.md`, 2026-11-13, "Track G, a cartoon puff preset in the
/// particles").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puff {
    pub seed: u32,
    /// How wide its cloud is at its fullest, roughly, in world units.
    pub size: f64,
    /// Its front blobs' and pop's colour, and its back blobs' (linear).
    pub light: Color,
    pub shade: Color,
    /// How many blobs its cloud has, at least 2: half behind (rounded up), the rest in front.
    pub blobs: u32,
    /// A pop as it goes off: a quick swelling flash and a ring of dots flung out.
    pub pop: bool,
    /// Small glowing sparkles flung out as it billows (0 for none), and their colour.
    pub sparkles: u32,
    pub sparkle: Color,
    /// What its cloud's blobs draw: soft round dots ([`ParticleArt::Dot`], the default), or a
    /// sprite (a hard-edged or outlined blob, tinted by their colours). The pop and sparkles stay
    /// dots.
    pub art: ParticleArt,
}

impl Default for Puff {
    fn default() -> Self {
        Puff {
            seed: 0x9cff_0000,
            size: 60.0,
            light: Color::linear(1.0, 0.99, 0.95, 1.0),
            shade: Color::linear(0.95, 0.91, 0.82, 1.0),
            blobs: 16,
            pop: true,
            sparkles: 6,
            sparkle: Color::linear(1.0, 0.95, 0.7, 1.0),
            art: ParticleArt::Dot,
        }
    }
}

/// How long a one-shot part of a puff spends being born: a power of two, so `rate × window`
/// slots is exact.
const PUFF_WINDOW: f64 = 1.0 / 64.0;

/// A cartoon puff at `place` going off at scene time `now`, for a hit that turns something into
/// a cloud: a pop (a quick swelling flash and a ring of dots), then a cluster of round soft blobs
/// that billow out and up, swell past their size and settle back (a little bounce), hold, then
/// shrink away; small sparkles if asked. Over in under a second; no kicks. Each blob is four
/// stages (swell, settle, hold, shrink), each the death burst of the one before, carrying on its
/// motion.
pub fn puff(scene: &mut Scene, place: Place, now: f64, s: &Puff) -> Spectacle {
    let size = s.size.max(1.0);
    let seed = |k: u32| s.seed.wrapping_add(k);
    let once_now = once(now, PUFF_WINDOW);
    let gone = Color::linear(0.0, 0.0, 0.0, 0.0);
    let longest = |e: &Emitter| e.life * (1.0 + e.life_spread);
    let mut emitters: Vec<(Emitter, Option<usize>)> = Vec::new();
    let mut ends = now;
    if s.pop {
        // A soft disc swelling fast and fading: the pop's flash, behind the cloud.
        let flash = Emitter {
            size: (size * 0.3, size * 1.1),
            color: (s.light, gone),
            window: once_now,
            ..Emitter::new(seed(0), 1.0 / PUFF_WINDOW, 0.12)
        };
        // A ring of dots flung out to the cloud's edge, stopped by drag.
        let ring = Emitter {
            velocity: (size * 6.0, 0.0),
            spread: PI,
            drag: 12.0,
            size: (size * 0.12, size * 0.03),
            color: (s.light, gone),
            window: once_now,
            ..Emitter::new(seed(1), 16.0 / PUFF_WINDOW, 0.25)
        };
        ends = ends.max(now + PUFF_WINDOW + longest(&flash).max(longest(&ring)));
        emitters.push((flash, None));
        emitters.push((ring, None));
    }
    let blobs = s.blobs.max(2);
    let back = blobs.div_ceil(2);
    // Each layer: its colour, blobs, seed, launch speed, spread and fullest size. The back
    // billows every way; the front, drawn over it, mostly up, so the shade shows below and
    // around.
    let layers = [
        (s.shade, back, seed(2), size * 1.3, PI, size * 0.62),
        (s.light, blobs - back, seed(6), size * 1.6, 1.3, size * 0.5),
    ];
    // Each later stage carries on where the one before died, moving as it was.
    let carry = Some(Burst {
        trigger: Trigger::Death,
        count: 1,
        inherit_velocity: 1.0,
        inherit_color: false,
    });
    for (color, count, seed, speed, spread, full) in layers {
        // The swell: out and up from a small cluster, slowed by drag, rising.
        let swell = Emitter {
            spawn: Spawn::Box {
                size: (size * 0.3, size * 0.2),
            },
            life_spread: 0.3,
            velocity: (0.0, -speed),
            spread,
            speed_spread: 0.5,
            gravity: (0.0, -size * 0.6),
            drag: 6.0,
            size: (full * 0.25, full),
            color: (color, color),
            art: s.art,
            window: once_now,
            ..Emitter::new(seed, count as f64 / PUFF_WINDOW, 0.12)
        };
        // The bounce back.
        let settle = Emitter {
            spawn: Spawn::Point,
            life_spread: 0.0,
            velocity: (0.0, 0.0),
            spread: 0.0,
            speed_spread: 0.0,
            size: (full, full * 0.82),
            burst: carry,
            window: None,
            seed: seed.wrapping_add(1),
            life: 0.1,
            ..swell
        };
        let hold = Emitter {
            size: (full * 0.82, full * 0.72),
            seed: seed.wrapping_add(2),
            life: 0.28,
            ..settle
        };
        let shrink = Emitter {
            life_spread: 0.3,
            size: (full * 0.72, 0.0),
            // Fading to a quarter as it goes (premultiplied, so every component).
            color: (
                color,
                color.multiply(Color {
                    r: 0.25,
                    g: 0.25,
                    b: 0.25,
                    a: 0.25,
                }),
            ),
            seed: seed.wrapping_add(3),
            life: 0.3,
            ..settle
        };
        ends = ends
            .max(now + PUFF_WINDOW + longest(&swell) + settle.life + hold.life + longest(&shrink));
        let at = emitters.len();
        emitters.push((swell, None));
        emitters.push((settle, Some(at)));
        emitters.push((hold, Some(at + 1)));
        emitters.push((shrink, Some(at + 2)));
    }
    if s.sparkles > 0 {
        let start = now + 0.06;
        let sparkles = Emitter {
            velocity: (size * 4.0, 0.0),
            spread: PI,
            speed_spread: 0.4,
            drag: 5.0,
            life_spread: 0.3,
            size: (size * 0.1, 0.0),
            color: (s.sparkle, gone),
            glow: true,
            window: once(start, PUFF_WINDOW),
            ..Emitter::new(seed(10), s.sparkles as f64 / PUFF_WINDOW, 0.45)
        };
        ends = ends.max(start + PUFF_WINDOW + longest(&sparkles));
        emitters.push((sparkles, None));
    }
    Spectacle {
        nodes: build(scene, place, &emitters),
        kick: Kick::NONE,
        ends: Some(ends),
    }
}
