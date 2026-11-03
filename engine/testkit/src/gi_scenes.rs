//! 3b-GI's standard 2D scenes (`DECISIONS.md`, "3b-GI M1, the scene set" and "step 2 plan";
//! `docs/design/2d-gi.md`, sections 2 and 8.1) as texel grids for the CPU reference
//! ([`crate::gi_reference`]), and the rasterizing that makes them as the engine will: coverage
//! per texel from 16×16 samples, then the decided occluder rule (section 2.2).
//!
//! Every scene is a room: walls 4 texels thick round a 128×128 grid (256×256 for the ringing
//! probe), so the sky never reaches inside. Positions are in texel units, the grid's top left
//! at 0, 0.

use crate::gi_reference::GiScene;
use engine_core::math;

/// A shape to rasterize.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Disc {
        center: (f64, f64),
        radius: f64,
    },
    /// A rectangle `size` wide and tall, turned `angle` radians about its center.
    Rect {
        center: (f64, f64),
        size: (f64, f64),
        angle: f64,
    },
    /// A disc whose alpha is 1 inside `radius - ramp` and falls linearly to 0 at `radius`
    /// (a soft-edged painted rock).
    SoftDisc {
        center: (f64, f64),
        radius: f64,
        ramp: f64,
    },
}

impl Shape {
    /// The shape's alpha at a point: 1 inside, 0 outside, between on a soft edge.
    pub fn alpha_at(&self, (x, y): (f64, f64)) -> f64 {
        match *self {
            Shape::Disc { center, radius } => {
                let (dx, dy) = (x - center.0, y - center.1);
                if dx * dx + dy * dy <= radius * radius {
                    1.0
                } else {
                    0.0
                }
            }
            Shape::Rect {
                center,
                size,
                angle,
            } => {
                let (dx, dy) = (x - center.0, y - center.1);
                let (c, s) = (math::cos(angle), math::sin(angle));
                let (lx, ly) = (dx * c + dy * s, -dx * s + dy * c);
                if lx.abs() <= size.0 / 2.0 && ly.abs() <= size.1 / 2.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Shape::SoftDisc {
                center,
                radius,
                ramp,
            } => {
                let (dx, dy) = (x - center.0, y - center.1);
                let d = math::sqrt(dx * dx + dy * dy);
                ((radius - d) / ramp).clamp(0.0, 1.0)
            }
        }
    }

    /// The texel rows and columns the shape can touch.
    fn bounds(&self, (w, h): (u32, u32)) -> (u32, u32, u32, u32) {
        let (center, reach) = match *self {
            Shape::Disc { center, radius } | Shape::SoftDisc { center, radius, .. } => {
                (center, radius)
            }
            Shape::Rect { center, size, .. } => {
                (center, 0.5 * math::sqrt(size.0 * size.0 + size.1 * size.1))
            }
        };
        let clamp = |v: f64, max: u32| v.floor().clamp(0.0, max as f64) as u32;
        (
            clamp(center.0 - reach, w),
            clamp(center.1 - reach, h),
            clamp(center.0 + reach + 1.0, w),
            clamp(center.1 + reach + 1.0, h),
        )
    }
}

/// Samples a texel side.
const SAMPLES: u32 = 16;

/// Each texel's coverage by `shape` (its alpha averaged over 16×16 samples), 0 to 1.
pub fn coverage(size: (u32, u32), shape: &Shape) -> Vec<f32> {
    let mut out = vec![0.0f32; size.0 as usize * size.1 as usize];
    let (x0, y0, x1, y1) = shape.bounds(size);
    for y in y0..y1 {
        for x in x0..x1 {
            let mut sum = 0.0;
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let p = (
                        x as f64 + (sx as f64 + 0.5) / SAMPLES as f64,
                        y as f64 + (sy as f64 + 0.5) / SAMPLES as f64,
                    );
                    sum += shape.alpha_at(p);
                }
            }
            out[y as usize * size.0 as usize + x as usize] =
                (sum / (SAMPLES * SAMPLES) as f64) as f32;
        }
    }
    out
}

/// How a node occludes (`docs/design/2d-gi.md` 2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Opaque where coverage × alpha ≥ 0.5, clear elsewhere (the default).
    Binary,
    /// Coverage × alpha as transmittance.
    Fractional,
    /// Emits by coverage and never occludes (additive glows).
    Glow,
}

/// What a shape is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// Radiance, linear RGB.
    pub emission: [f32; 3],
    pub albedo: [f32; 3],
    pub alpha: f32,
    /// The node's straight color (art × tint, linear): a fractional node passes
    /// (1 − a) × mix(1, this, a) per channel (`DECISIONS.md`, "3b-GI M2, the continuous tint
    /// rule").
    pub color: [f32; 3],
    pub mode: Mode,
}

impl Paint {
    /// An opaque, non-emitting surface of `albedo`.
    pub fn solid(albedo: f32) -> Paint {
        Paint {
            emission: [0.0; 3],
            albedo: [albedo; 3],
            alpha: 1.0,
            color: [1.0; 3],
            mode: Mode::Binary,
        }
    }

    /// An opaque light of radiance `emission`.
    pub fn light(emission: [f32; 3]) -> Paint {
        Paint {
            emission,
            albedo: [0.0; 3],
            alpha: 1.0,
            color: [1.0; 3],
            mode: Mode::Binary,
        }
    }
}

/// Draws `shape` in `paint` over the texels it covers. Binary: opaque with the paint's emission
/// and albedo where coverage × alpha ≥ 0.5. Fractional: transmittance (1 − a) × mix(1, color, a)
/// per channel, a = coverage × alpha, with the paint's emission and albedo. Glow: emission × coverage added, opacity
/// and albedo kept.
pub fn draw(scene: &mut GiScene, shape: &Shape, paint: &Paint) {
    for (i, &c) in coverage(scene.size, shape).iter().enumerate() {
        if c <= 0.0 {
            continue;
        }
        let a = c * paint.alpha;
        match paint.mode {
            Mode::Binary => {
                if a >= 0.5 {
                    scene.opacity[i] = [1.0; 3];
                    scene.emission[i] = paint.emission;
                    scene.albedo[i] = paint.albedo;
                }
            }
            Mode::Fractional => {
                scene.opacity[i] = paint.color.map(|t| 1.0 - (1.0 - a) * (1.0 - a + a * t));
                scene.emission[i] = paint.emission;
                scene.albedo[i] = paint.albedo;
            }
            Mode::Glow => {
                for k in 0..3 {
                    scene.emission[i][k] += paint.emission[k] * c;
                }
            }
        }
    }
}

/// The walls' thickness.
const WALL: f64 = 4.0;

/// An empty room of `side` texels, its walls of `albedo`.
pub fn room(side: u32, albedo: f32) -> GiScene {
    let mut scene = GiScene::new((side, side));
    let s = side as f64;
    let wall = Paint::solid(albedo);
    for (center, size) in [
        ((s / 2.0, WALL / 2.0), (s, WALL)),
        ((s / 2.0, s - WALL / 2.0), (s, WALL)),
        ((WALL / 2.0, s / 2.0), (WALL, s)),
        ((s - WALL / 2.0, s / 2.0), (WALL, s)),
    ] {
        let rect = Shape::Rect {
            center,
            size,
            angle: 0.0,
        };
        draw(&mut scene, &rect, &wall);
    }
    scene
}

/// A disc light of radius 3 and radiance 8.
fn lamp(scene: &mut GiScene, center: (f64, f64)) {
    let disc = Shape::Disc {
        center,
        radius: 3.0,
    };
    draw(scene, &disc, &Paint::light([8.0; 3]));
}

fn rect(center: (f64, f64), size: (f64, f64)) -> Shape {
    Shape::Rect {
        center,
        size,
        angle: 0.0,
    }
}

/// Q5 and Q7: a closed box with walls of `albedo` (0.9, and 0.99 to stress) and a 4×4 light
/// of radiance 8 in its middle.
pub fn closed_box(albedo: f32) -> GiScene {
    let mut scene = room(128, albedo);
    draw(
        &mut scene,
        &rect((64.0, 64.0), (4.0, 4.0)),
        &Paint::light([8.0; 3]),
    );
    scene
}

/// Where Q2's probe region is centered: behind the thin wall from the light.
pub const THIN_WALL_PROBE: (f64, f64) = (96.5, 64.5);

/// Q2: a light (radius 3, radiance 8) left of a wall `thickness` texels thick (none at 0),
/// moved `offset` texels right and turned `angle_degrees`; black walls, so only direct light
/// reaches the probe region.
pub fn thin_wall(thickness: f64, offset: f64, angle_degrees: f64) -> GiScene {
    let mut scene = room(128, 0.0);
    lamp(&mut scene, (32.0, 64.0));
    if thickness > 0.0 {
        let wall = Shape::Rect {
            center: (64.0 + offset, 64.0),
            size: (thickness, 120.0),
            angle: angle_degrees.to_radians(),
        };
        draw(&mut scene, &wall, &Paint::solid(0.0));
    }
    scene
}

/// Q1: one small bright light (2×2 texels, radiance 8) in an empty 256×256 box, black walls.
pub fn ringing_probe() -> GiScene {
    let mut scene = room(256, 0.0);
    draw(
        &mut scene,
        &rect((128.0, 128.0), (2.0, 2.0)),
        &Paint::light([8.0; 3]),
    );
    scene
}

/// Section 3.3: `n` single-texel lights of radiance 1 at distinct, seeded positions inside a
/// grey room (albedo 0.5).
pub fn small_lights(n: usize) -> GiScene {
    let mut scene = room(128, 0.5);
    let mut rng = engine_core::rng::Pcg32::new(0x6131, 3);
    let mut placed = 0;
    while placed < n {
        let x = 8 + (rng.next_u32() % 112);
        let y = 8 + (rng.next_u32() % 112);
        let i = scene.index(x, y);
        if scene.emission[i][0] > 0.0 {
            continue;
        }
        scene.emission[i] = [1.0; 3];
        scene.opacity[i] = [1.0; 3];
        placed += 1;
    }
    scene
}

/// Large area lights: a warm 40×4 strip and a cool 4×40 bar in a grey room.
pub fn area_lights() -> GiScene {
    let mut scene = room(128, 0.5);
    draw(
        &mut scene,
        &rect((40.0, 30.0), (40.0, 4.0)),
        &Paint::light([2.0, 1.8, 1.4]),
    );
    draw(
        &mut scene,
        &rect((96.0, 88.0), (4.0, 40.0)),
        &Paint::light([0.8, 0.9, 1.4]),
    );
    scene
}

/// Dense occluders: 3×3 blocks (albedo 0.6) every 10 texels round a central light.
pub fn dense_occluders() -> GiScene {
    let mut scene = room(128, 0.5);
    for by in 0..11 {
        for bx in 0..11 {
            let center = (14.0 + 10.0 * bx as f64, 14.0 + 10.0 * by as f64);
            if (center.0 - 64.0).abs() < 8.0 && (center.1 - 64.0).abs() < 8.0 {
                continue;
            }
            draw(&mut scene, &rect(center, (3.0, 3.0)), &Paint::solid(0.6));
        }
    }
    lamp(&mut scene, (64.0, 64.0));
    scene
}

/// Q6's probe point: just right of the white wall's face.
pub const BLEED_WHITE_FACE: (f64, f64) = (24.5, 64.5);
/// A texel inside the red wall.
pub const BLEED_RED_TEXEL: (u32, u32) = (108, 64);
/// The red wall's albedo, and its luminance (Rec. 709 weights) as grey.
const RED: [f32; 3] = [0.9, 0.1, 0.1];

/// Q6: a white wall (albedo 0.9) facing a saturated red one across the room, and a light near
/// the red wall with a black shield on its left, so the white wall gets no direct light. With
/// `red` false the red wall is grey of the same luminance.
pub fn bleed_box(red: bool) -> GiScene {
    let mut scene = room(128, 0.5);
    draw(
        &mut scene,
        &rect((20.0, 64.0), (8.0, 80.0)),
        &Paint::solid(0.9),
    );
    let luminance = 0.2126 * RED[0] + 0.7152 * RED[1] + 0.0722 * RED[2];
    let albedo = if red { RED } else { [luminance; 3] };
    let wall = Paint {
        albedo,
        ..Paint::solid(0.0)
    };
    draw(&mut scene, &rect((108.0, 64.0), (8.0, 80.0)), &wall);
    draw(
        &mut scene,
        &rect((84.0, 64.0), (2.0, 24.0)),
        &Paint::solid(0.0),
    );
    lamp(&mut scene, (90.0, 64.0));
    scene
}

/// Q8: a room of mean albedo 0.8 with two pillars, its lamp lit or dark (the lamp's body
/// occludes either way, so only the emission changes).
pub fn switch_room(on: bool) -> GiScene {
    let mut scene = room(128, 0.8);
    for x in [40.0, 88.0] {
        draw(
            &mut scene,
            &rect((x, 64.0), (6.0, 40.0)),
            &Paint::solid(0.8),
        );
    }
    let lamp = Shape::Disc {
        center: (64.0, 64.0),
        radius: 3.0,
    };
    let emission = if on { [8.0; 3] } else { [0.0; 3] };
    draw(&mut scene, &lamp, &Paint::light(emission));
    scene
}

/// Q9: a thick grey wall (albedo 0.7) in the middle, lit from its left.
pub fn lit_wall() -> GiScene {
    let mut scene = room(128, 0.5);
    draw(
        &mut scene,
        &rect((64.0, 64.0), (16.0, 64.0)),
        &Paint::solid(0.7),
    );
    lamp(&mut scene, (24.0, 64.0));
    scene
}

/// Q4: a grey room with a light at `center` (outside the grid draws nothing), for a light
/// moving in from off-screen.
pub fn light_entry(center: (f64, f64)) -> GiScene {
    let mut scene = room(128, 0.5);
    lamp(&mut scene, center);
    scene
}

/// The occluder set's room: grey, its light left of where each occluder goes.
pub fn occluder_room() -> GiScene {
    let mut scene = room(128, 0.5);
    lamp(&mut scene, (24.0, 64.0));
    scene
}

/// Section 2.2: a soft-edged painted rock (radius 20, alpha falling to 0 over its outer 12
/// texels, albedo 0.6) in `mode`.
pub fn soft_rock(mode: Mode) -> GiScene {
    let mut scene = occluder_room();
    let rock = Shape::SoftDisc {
        center: (72.0, 64.0),
        radius: 20.0,
        ramp: 12.0,
    };
    let paint = Paint {
        mode,
        ..Paint::solid(0.6)
    };
    draw(&mut scene, &rock, &paint);
    scene
}

/// Section 2.2: a glow (alpha 0, warm) over a wall: it lights the wall and casts no shadow.
pub fn glow_over_wall() -> GiScene {
    let mut scene = occluder_room();
    draw(
        &mut scene,
        &rect((80.0, 64.0), (4.0, 80.0)),
        &Paint::solid(0.5),
    );
    let glow = Paint {
        emission: [2.0, 1.2, 0.4],
        albedo: [0.0; 3],
        alpha: 0.0,
        color: [1.0; 3],
        mode: Mode::Glow,
    };
    let disc = Shape::Disc {
        center: (80.0, 64.0),
        radius: 10.0,
    };
    draw(&mut scene, &disc, &glow);
    scene
}

/// A texel inside the glass pane, a point behind it from the light, and the glass's color.
pub const GLASS_TEXEL: (u32, u32) = (64, 64);
pub const GLASS_PROBE: (f64, f64) = (96.5, 64.5);
pub const GLASS_COLOR: [f32; 3] = [0.6, 0.8, 0.9];

/// Section 2.2: a pane of tinted glass (alpha 0.5) 2 texels thick, the decided minimum, in
/// `mode`: binary casts a full shadow; fractional passes (0.5 × (0.5 + 0.5 × color))² along its
/// normal
/// (`DECISIONS.md`, "3b-GI, glass depth").
pub fn glass(mode: Mode) -> GiScene {
    let mut scene = occluder_room();
    let paint = Paint {
        emission: [0.0; 3],
        albedo: [0.1; 3],
        alpha: 0.5,
        color: GLASS_COLOR,
        mode,
    };
    draw(&mut scene, &rect((64.0, 64.0), (2.0, 60.0)), &paint);
    scene
}

/// A texel inside the threshold occluder.
pub const THRESHOLD_TEXEL: (u32, u32) = (64, 64);

/// Section 2.2: an occluder of `alpha` (0.5 occludes, 0.49 doesn't), binary.
pub fn threshold(alpha: f32) -> GiScene {
    let mut scene = occluder_room();
    let paint = Paint {
        alpha,
        ..Paint::solid(0.5)
    };
    draw(&mut scene, &rect((64.0, 64.0), (4.0, 40.0)), &paint);
    scene
}

/// The sphere scenes' lights (`DECISIONS.md`, "3b-GI M1 step 2b"; design 6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereLights {
    /// One lamp 32 texels from the sphere's middle at `k` × 45°, counted up from the right
    /// (`k` from 0 to 7): the moving light.
    Orbit(u32),
    /// Lamps left and right.
    Opposite,
    /// A 40-texel strip above: a large area light.
    Strip,
}

/// A 32-texel sphere (opaque, white: albedo 1, the art's color) at the middle of a grey room,
/// under `lights`.
pub fn sphere_room(lights: SphereLights) -> GiScene {
    use crate::gi_sprites::{SPHERE_CENTER, SPHERE_ORIGIN, sphere_normal};
    let mut scene = room(128, 0.5);
    for y in 0..32 {
        for x in 0..32 {
            if sphere_normal(x, y).is_some() {
                let i = scene.index(SPHERE_ORIGIN.0 as u32 + x, SPHERE_ORIGIN.1 as u32 + y);
                scene.opacity[i] = [1.0; 3];
                scene.albedo[i] = [1.0; 3];
            }
        }
    }
    let (cx, cy) = SPHERE_CENTER;
    match lights {
        SphereLights::Orbit(k) => {
            let angle = (k as f64 * 45.0).to_radians();
            lamp(
                &mut scene,
                (cx + 32.0 * math::cos(angle), cy - 32.0 * math::sin(angle)),
            );
        }
        SphereLights::Opposite => {
            lamp(&mut scene, (cx - 32.0, cy));
            lamp(&mut scene, (cx + 32.0, cy));
        }
        SphereLights::Strip => {
            draw(
                &mut scene,
                &rect((cx, 22.0), (40.0, 4.0)),
                &Paint::light([2.0; 3]),
            );
        }
    }
    scene
}

/// A texel inside each of the heights scene's walls, and the wall's height.
pub const HEIGHT_WALLS: [((u32, u32), f64); 3] =
    [((76, 64), 8.0), ((52, 64), 16.0), ((64, 76), 32.0)];

/// Design 6.2's top-down scene at 16 texels a unit (`DECISIONS.md`, "3b-GI M1 step 2c"): a lamp
/// of radius 2 at height 16 in the middle of a room whose walls stand 64 tall, and walls 4
/// thick and 16 long, 12 texels out, of heights 8 (right), 16 (left) and 32 (below).
pub fn height_walls() -> crate::gi_heights::HeightScene {
    use crate::gi_heights::{HeightScene, Lamp};
    let mut scene = HeightScene::new((128, 128));
    for (center, size) in [
        ((64.0, WALL / 2.0), (128.0, WALL)),
        ((64.0, 128.0 - WALL / 2.0), (128.0, WALL)),
        ((WALL / 2.0, 64.0), (WALL, 128.0)),
        ((128.0 - WALL / 2.0, 64.0), (WALL, 128.0)),
    ] {
        scene.column(&rect(center, size), 64.0);
    }
    scene.column(&rect((76.0, 64.0), (4.0, 16.0)), 8.0);
    scene.column(&rect((52.0, 64.0), (4.0, 16.0)), 16.0);
    scene.column(&rect((64.0, 76.0), (16.0, 4.0)), 32.0);
    scene.lamps.push(Lamp {
        center: [64.0, 64.0, 16.0],
        radius: 2.0,
        radiance: [8.0; 3],
    });
    scene
}

/// The layered diorama's layers, back to front.
pub const BACKGROUND: usize = 0;
pub const PLAYFIELD: usize = 1;
pub const FOREGROUND: usize = 2;

/// The foreground's depth: parallax 1.2 with the camera 64 texels out, 64 / 1.2 − 64.
const FOREGROUND_DEPTH: f64 = 64.0 / 1.2 - 64.0;

/// The layered diorama's receivers: (what, x, y, depth). Free and fractional texels read at
/// their layer's mid-plane; the opaque background reads one unit in front of its face
/// (design 4.5; `DECISIONS.md`, "3b-GI M1 step 2d").
pub const LAYERED_RECEIVERS: [(&str, [f64; 3]); 6] = [
    ("playfield near the lamp", [64.5, 60.5, 0.0]),
    ("playfield behind a pillar", [108.5, 76.5, 0.0]),
    ("playfield ground", [64.5, 103.5, 0.0]),
    ("background behind the lamp", [64.5, 72.5, 59.0]),
    ("background behind a pillar", [92.5, 80.5, 59.0]),
    (
        "foreground leaf near the lamp",
        [109.5, 72.5, FOREGROUND_DEPTH],
    ),
];

/// Design 6.3's parallax diorama for the layered reference (`DECISIONS.md`, "3b-GI M1 step
/// 2d"): 128×128 cards in slabs 8 thick at depths from parallax with the camera 64 texels out.
/// - Background (parallax 0.5, depth 64): a rock wall (albedo 0.4) over the whole card, with a
///   dim cool glow patch.
/// - Playfield (depth 0): ground, two pillars, and a warm lamp of radius 3 at mid-height.
/// - Foreground (parallax 1.2, depth −10.7): two dark leaf bars near the sides, fractional at
///   alpha 0.6.
pub fn layered_diorama() -> crate::gi_layers::LayeredScene {
    use crate::gi_heights::Lamp;
    use crate::gi_layers::{Layer, LayeredScene};
    let card = |depth| Layer {
        depth,
        thickness: 8.0,
        grid: GiScene::new((128, 128)),
    };
    let (mut back, mut play, mut front) = (card(64.0), card(0.0), card(FOREGROUND_DEPTH));
    draw(
        &mut back.grid,
        &rect((64.0, 64.0), (128.0, 128.0)),
        &Paint::solid(0.4),
    );
    let glow = Paint {
        emission: [0.2, 0.35, 0.6],
        ..Paint::solid(0.4)
    };
    let patch = Shape::Disc {
        center: (96.0, 40.0),
        radius: 8.0,
    };
    draw(&mut back.grid, &patch, &glow);
    draw(
        &mut play.grid,
        &rect((64.0, 116.0), (128.0, 24.0)),
        &Paint::solid(0.5),
    );
    for x in [36.0, 92.0] {
        draw(
            &mut play.grid,
            &rect((x, 80.0), (8.0, 48.0)),
            &Paint::solid(0.5),
        );
    }
    let leaf = [0.35, 0.5, 0.3];
    let leaves = Paint {
        emission: [0.0; 3],
        albedo: leaf,
        alpha: 0.6,
        color: leaf,
        mode: Mode::Fractional,
    };
    for x in [14.0, 114.0] {
        draw(&mut front.grid, &rect((x, 64.0), (10.0, 100.0)), &leaves);
    }
    LayeredScene {
        size: (128, 128),
        layers: vec![back, play, front],
        lamps: vec![(
            PLAYFIELD,
            Lamp {
                center: [64.0, 72.0, 0.0],
                radius: 3.0,
                radiance: [8.0, 4.8, 2.0],
            },
        )],
        sky: [0.0; 3],
    }
}
