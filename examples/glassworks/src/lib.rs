//! 3b-GI's proof level (`docs/design/gi-proof-level.md`; `DECISIONS.md`, "3b-GI proof level"): a
//! drowned glassworks, a half-flooded glassblowers' workshop cut into a cliff. Original, and drawn
//! for now from shapes and art made in code; painted art replaces it piece by piece later. Four
//! screens, left to right, along a camera path:
//! 1. the skylight hall: daylight shafts through broken skylights as dusty rays, mist over the
//!    flooded floor, pale stone bouncing the daylight;
//! 2. the colour room: racks of coloured bottles and a stained-glass screen between the furnace and
//!    the room, throwing tinted pools of light;
//! 3. the furnace: its mouth as the main emitter, embers, a gather of hot glass on a blowpipe, smoke;
//! 4. the cistern: a lantern on a drifting raft, its light reaching the back wall across depth.
//!
//! Run it with `cargo run -p glassworks --bin glassworks-window --release`, or render the held
//! views with `cargo run -p glassworks --bin glassworks-shots --release`.

pub mod host;

use engine_core::math;
use engine_render::scene::NodeId;
use engine_render::atlas::AtlasBuilder;
use engine_render::bloom::Bloom;
use engine_render::color::Color;
use engine_render::finish::{Finish, Vignette};
use engine_render::fog::{Fog, FogRange};
use engine_render::gi::{Gi, GiDomain, GiNode, GiPreset, GiSky, Occlusion};
use engine_render::glint::Glint;
use engine_render::gpu::Gpu;
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::light::{Gloss, Light, LightRange, PointLight, Ray};
use engine_render::particles::{Emitter, Spawn};
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shafts::Shaft;
use engine_render::shapes::{Paint, Part, Path, Shape, Spread, Stop};
use engine_render::transform::Transform;
use engine_render::water::{Ripples, Water};

/// The logical viewport, and the window's size at 2Ã— (1920Ã—1080).
pub const VIEWPORT: (f64, f64) = (960.0, 540.0);
pub const SIZE: (u32, u32) = (1920, 1080);
/// The step, 60 a second.
pub const STEP: f64 = 1.0 / 60.0;

/// Where the camera holds at each screen, left to right: the skylight hall, the colour room, the
/// furnace and the cistern. The colour room's hold sits right of its room's middle, so the
/// stained-glass screen is in view and the furnace's light inside GI's margin, where it reaches the
/// room (lights beyond the margin add nothing).
/// The furnace's hold sits right enough that no sliver of the stained-glass screen shows at its
/// left edge. The pale blocks at the hall's right edge and the cistern's left are the floor
/// stepping up between rooms ([`floor_at`]), meant to run out of frame.
pub const SCREENS: [f64; 4] = [-1440.0, -240.0, 510.0, 1440.0];
pub const SCREEN_NAMES: [&str; 4] = ["skylight hall", "colour room", "furnace", "cistern"];

/// How long the camera holds each screen, and pans between neighbours, in seconds.
pub const HOLD: f64 = 6.0;
pub const PAN: f64 = 5.0;
/// The camera path's length: four holds and three pans.
pub const PATH_LENGTH: f64 = 4.0 * HOLD + 3.0 * PAN;

// The layer groups, back to front, and their layers.
const FAR_LAYER: i32 = -400;
const BACK_LAYER: i32 = -100;
const BACK_PROP_LAYER: i32 = -95;
/// The playfield's layers: first its own wall over the hall and the colour room, which takes the
/// playfield's light (shafts and tinted pools land on it; owner's choice, Nov 9).
pub const WALL_LAYER: i32 = -40;
/// The side of the playfield wall's brick tiles.
pub const WALL_BRICK: f64 = 128.0;
/// How much rock takes GI's light: mostly, so a dim trace of its own paint shows where GI's rock
/// is dark inside, rather than flat black.
pub const ROCK_LIT: f32 = 0.85;
/// The hall's pale slabs take less, so they read as pale stone.
pub const SLAB_LIT: f32 = 0.95;
/// How much the playfield's own wall (brick and plaster) takes GI's light: nearly all, so a
/// pocket GI leaves dark (under the hall's slabs, below the colour room's racks) keeps a dim trace
/// of its own paint rather than going black.
pub const WALL_LIT: f32 = 0.95;
/// The daylight the sky up each skylight emits into GI.
pub const DAYLIGHT: Color = Color {
    r: 1.0,
    g: 1.13,
    b: 1.33,
    a: 1.0,
};
/// The colour room's wall, pale plaster so the tinted pools read on it, just behind the hall's bricks.
pub const PLASTER_LAYER: i32 = WALL_LAYER - 1;
/// Where the colour room begins, going right: the hall's bricks stop here, its plaster starts.
pub const COLOUR_ROOM_START: f64 = -960.0;
const STONE_LAYER: i32 = -2;
const ROCK_LAYER: i32 = 0;
const PROP_LAYER: i32 = 5;
const GLASS_LAYER: i32 = 6;
const WATER_LAYER: i32 = 8;
const NEAR_LAYER: i32 = 100;

/// Each group's parallax: the far cliff, the back wall, the playfield, the near pillars.
pub const PARALLAX: [f64; 4] = [0.3, 0.6, 1.0, 1.3];
/// How far behind the playfield the back wall stands, in its world units: the gap the playfield's
/// lights cross to reach it (3b-GI M11, D with depth). My judgment for this level.
pub const BACK_WALL_GAP: f32 = 80.0;
/// How strongly the playfield's point lights reach the back wall across the gap: about the 3D
/// reference's (M11 measured 0.90 to 0.93).
pub const BACK_WALL_REACH: f32 = 0.9;
/// How strongly the playfield's emitting art lands on the back wall's plane: low, since art on the
/// plane spreads far brighter than the reference (`DECISIONS.md`, "3b-GI M11, an injection's art
/// strength").
pub const BACK_WALL_ART: f32 = 0.02;
/// The most GI quality the back wall's own domain runs at.
pub const BACK_WALL_GI: GiPreset = GiPreset::Low;
/// The back wall skips its cascades while the art reaching it is under this (`BACK_WALL_ART` is).
pub const BACK_WALL_SKIP: f32 = 0.05;

/// The skylights' openings in the hall's ceiling, x from and to.
pub const SKYLIGHTS: [(f64, f64); 2] = [(-1700.0, -1610.0), (-1310.0, -1200.0)];
/// The stained-glass screen's window in the wall between the colour room and the furnace.
pub const SCREEN_WALL: (f64, f64) = (-30.0, 30.0);
pub const SCREEN_WINDOW: (f64, f64) = (-170.0, 145.0);
/// The furnace's body and mouth.
pub const FURNACE: (f64, f64) = (170.0, 530.0);
pub const FURNACE_MOUTH: ((f64, f64), (f64, f64)) = ((290.0, 410.0), (60.0, 150.0));
/// Where the blowpipe lies, its left end (where the gather is), resting on its stand.
pub const PIPE_AT: (f64, f64) = (FURNACE_MOUTH.0.0 - 210.0, FURNACE_MOUTH.1.1 - 30.0);
/// How far along the blowpipe its stand holds it.
pub const PIPE_STAND_AT: f64 = 40.0;
/// The blowpipe's length: from the gather into the furnace's mouth, past its lip.
pub const PIPE_LENGTH: f64 = 215.0;
/// The raft's drift: its middle and how far it swings either way. It swings more than 150 so the
/// lantern crosses the held view, and stays left of the stone at [`RAFT_STONE`].
pub const RAFT_REACH: (f64, f64) = (1360.0, 160.0);
/// Water glints fade out over this many world units toward what stands in or floats on the water.
pub const GLINT_CLEAR_FADE: f64 = 40.0;
/// How far the hall's roof-crack beams lean from straight down, in radians, as its skylights'
/// dusty rays do.
pub const CRACK_LEAN: f64 = 0.12;
/// The raft's half length.
pub const RAFT_HALF: f64 = 60.0;
/// The stone right of the lantern at the cistern's hold: its middle and size.
pub const RAFT_STONE: (f64, f64) = (1640.0, 110.0);
/// The big stone out of the water at the cistern's right end: its middle and size.
pub const BIG_STONE: (f64, f64) = (1810.0, 170.0);
/// The hall's pale slabs, each its middle and top, on pedestals half [`SLAB_LEG_HALF`] wide.
pub const HALL_SLABS: [(f64, f64); 3] = [(-1780.0, 118.0), (-1460.0, 96.0), (-1120.0, 126.0)];
pub const SLAB_LEG_HALF: f64 = 55.0;

/// Coloured bounce, staged where direct light can't reach: a kiln wall right of the furnace,
/// short of the ceiling, shades the corner behind it from the fire; a glazed ceiling above it,
/// lit over the wall's top, is all that corner sees, so its light there is the glaze's colour.
pub const KILN_WALL_AT: f64 = 760.0;
/// How far short of the ceiling the kiln wall stops.
pub const KILN_WALL_GAP: f64 = 90.0;
/// The glazed ceiling's middle and half width, ending short of the cistern.
pub const GLAZED_CEILING: (f64, f64) = (845.0, 145.0);

/// The furnace's light: above its mouth, so it comes down through the stained glass.
pub const FURNACE_LIGHT: (f64, f64) = (350.0, -60.0);
/// Where the water stands: the hall's pool and the cistern, x from and to, and its surface; each
/// from or to an end wall's inner face, so no water lies over its rock.
pub const POOL: (f64, f64, f64) = (-1890.0, -980.0, 150.0);
pub const CISTERN: (f64, f64, f64) = (CISTERN_PIER_AT.1, 1890.0, 205.0);
/// The rock pier between the furnace room and the cistern, x from and to: it ends the furnace
/// room's brick and the glaze, and the cistern's wall lamp hangs on its face, so the lamp moves
/// with the playfield rather than sliding across the back wall in a pan.
pub const CISTERN_PIER_AT: (f64, f64) = (990.0, 1110.0);
/// How deep each water's surface reaches, as its mesh does.
pub const WATER_DEPTH: f64 = 800.0;
/// The water surfaces' looks (`docs/spec/water.md`), my judgment for this level: the hall's pool
/// pale and lively under the daylight, the cistern darker, stiller and a clearer mirror.
pub const POOL_WATER: Water = Water {
    size: (0.0, WATER_DEPTH),
    strength: 0.5,
    fade: 140.0,
    tint: Color {
        r: 0.82,
        g: 0.92,
        b: 1.0,
        a: 1.0,
    },
    gloss: 0.03,
    ripples: Ripples {
        amplitude: 2.5,
        wavelength: 70.0,
        speed: 30.0,
        seed: 11,
    },
};
/// Glints and gloss (`docs/spec/glints.md`), my judgment for this level: wet stone with a broad,
/// soft sheen; small slow glints on the bottles' shoulders; and quicker, smaller ones along the
/// water, dark between twinkles.
pub const STONE_GLOSS: Gloss = Gloss {
    strength: 0.6,
    sharpness: 18.0,
};
pub const BOTTLE_GLINT: Glint = Glint {
    size: 26.0,
    color: Color {
        r: 2.5,
        g: 2.5,
        b: 2.5,
        a: 1.0,
    },
    rate: 0.6,
    low: 0.2,
    seed: 0,
};
pub const WATER_GLINT: Glint = Glint {
    size: 20.0,
    color: Color {
        r: 2.7,
        g: 2.85,
        b: 3.0,
        a: 1.0,
    },
    rate: 0.9,
    low: 0.15,
    seed: 0,
};
/// Light shafts (`docs/spec/shafts.md`), my judgment for this level: cool daylight from the
/// skylights reaching most of the way down, and a warmer, shorter glow from the furnace.
pub const DAYLIGHT_SHAFT: Shaft = Shaft {
    color: Color {
        r: 0.85,
        g: 0.9,
        b: 1.0,
        a: 1.0,
    },
    strength: 0.6,
    radius: 40.0,
    length: 0.9,
    decay: 0.985,
};
pub const FURNACE_SHAFT: Shaft = Shaft {
    color: Color {
        r: 1.0,
        g: 0.55,
        b: 0.2,
        a: 1.0,
    },
    strength: 0.5,
    radius: 50.0,
    length: 0.7,
    decay: 0.98,
};
pub const CISTERN_WATER: Water = Water {
    size: (0.0, WATER_DEPTH),
    strength: 0.6,
    fade: 200.0,
    tint: Color {
        r: 0.75,
        g: 0.88,
        b: 0.95,
        a: 1.0,
    },
    gloss: 0.008,
    ripples: Ripples {
        amplitude: 1.0,
        wavelength: 120.0,
        speed: 12.0,
        seed: 12,
    },
};

const SKY: MeshId = MeshId(1);
const CLIFF: MeshId = MeshId(2);
const BACK_WALL: MeshId = MeshId(3);
const BACK_ARCH: MeshId = MeshId(4);
const FLOOR: MeshId = MeshId(5);
const CEILING: [MeshId; 3] = [MeshId(6), MeshId(7), MeshId(8)];
const END_WALLS: [MeshId; 2] = [MeshId(9), MeshId(10)];
const PARTITION_TOP: MeshId = MeshId(11);
const PARTITION_BOTTOM: MeshId = MeshId(12);
const PANES: [MeshId; 3] = [MeshId(13), MeshId(14), MeshId(15)];
const SHELF: MeshId = MeshId(16);
const BOTTLE: MeshId = MeshId(17);
const FURNACE_BODY: MeshId = MeshId(18);
const FURNACE_GLOW: MeshId = MeshId(19);
const CHIMNEY: MeshId = MeshId(20);
const PIPE: MeshId = MeshId(21);
const GATHER: MeshId = MeshId(22);
const RAFT: MeshId = MeshId(23);
const LANTERN: MeshId = MeshId(24);
const PILLAR: MeshId = MeshId(25);
const CHAIN: MeshId = MeshId(26);
const WATER_POOL: MeshId = MeshId(27);
const WATER_CISTERN: MeshId = MeshId(28);
const PALE_SLAB: MeshId = MeshId(29);
const STEPS: MeshId = MeshId(30);
const PLASTER: MeshId = MeshId(31);
const PIPE_STAND: MeshId = MeshId(32);
const STAINED_GLASS: MeshId = MeshId(33);
const FURNACE_PORT: MeshId = MeshId(34);
const SLAB_LEG: MeshId = MeshId(35);
const BRACKET: MeshId = MeshId(36);
const SKY_PATCH: MeshId = MeshId(37);
const GLAZE: MeshId = MeshId(38);
const KILN_WALL: MeshId = MeshId(39);
const BEAM: MeshId = MeshId(40);
const CISTERN_PIER: MeshId = MeshId(41);

const SOFT: TextureId = TextureId(1);
const STONE: TextureId = TextureId(2);
const BRICK: TextureId = TextureId(3);
/// The stones' and bricks' art sides.
pub const STONE_SIDE: u32 = 128;
pub const BRICK_SIDE: u32 = 256;

/// A gentle, repeatable wobble along x.
fn rough(x: f64, seed: f64) -> f64 {
    0.55 * math::sin(x * 0.0071 + seed)
        + 0.3 * math::sin(x * 0.019 + 2.1 * seed)
        + 0.15 * math::sin(x * 0.053 + 4.3 * seed)
}

/// The floor's top at `x`, y down: the hall's pool bottom, the raised workshop floor, the cistern's
/// bottom, with steps between.
pub fn floor_at(x: f64) -> f64 {
    let base = if x < -990.0 {
        212.0
    } else if x < 1000.0 {
        176.0
    } else {
        262.0
    };
    base + 5.0 * rough(x, 1.7)
}

/// The ceiling's underside at `x`.
pub fn ceiling_at(x: f64) -> f64 {
    -228.0 + 18.0 * rough(x, 4.1)
}

/// The camera's middle at `time` along the path: a hold at each screen, eased pans between.
pub fn camera_at(time: f64) -> (f64, f64) {
    let t = time.rem_euclid(PATH_LENGTH);
    let leg = HOLD + PAN;
    let k = ((t / leg).floor() as usize).min(3);
    let into = t - k as f64 * leg;
    if k == 3 || into <= HOLD {
        return (SCREENS[k], 0.0);
    }
    let u = ((into - HOLD) / PAN).clamp(0.0, 1.0);
    let eased = u * u * (3.0 - 2.0 * u);
    (SCREENS[k] + (SCREENS[k + 1] - SCREENS[k]) * eased, 0.0)
}

/// When the camera holds screen `k` at its middle.
pub fn hold_time(k: usize) -> f64 {
    k as f64 * (HOLD + PAN) + HOLD / 2.0
}

/// How many frames the flythrough has: the camera path once, at 60 a second.
pub fn flythrough_frames() -> usize {
    (PATH_LENGTH / STEP).round() as usize
}

/// Frame `k` of the flythrough: where the camera is and the scene's time, `k` steps of 60 a
/// second along the path from its start.
pub fn flythrough_at(k: usize) -> ((f64, f64), f64) {
    let time = k as f64 * STEP;
    (camera_at(time), time)
}

/// Where the raft is at `time`: it drifts back and forth across the cistern, crossing the middle at
/// the cistern's hold, so its lantern moves across the held view (Q8: a moving light settling).
/// It stays left of the stone beside it ([`RAFT_REACH`]): its right end stops short of the stone.
pub fn raft_at(time: f64) -> (f64, f64) {
    let x = RAFT_REACH.0 + RAFT_REACH.1 * math::sin((time - hold_time(3)) * 0.45);
    (x, CISTERN.2 - 4.0 + 2.0 * math::sin(time * 1.3))
}

fn stop(offset: f32, c: [f32; 3]) -> Stop {
    Stop {
        offset,
        color: Color::linear(c[0], c[1], c[2], 1.0),
    }
}

/// A vertical gradient from `a` at `y0` to `b` at `y1`.
fn down(y0: f32, y1: f32, a: [f32; 3], b: [f32; 3]) -> Paint {
    Paint::Linear {
        start: (0.0, y0),
        end: (0.0, y1),
        stops: vec![stop(0.0, a), stop(1.0, b)],
        spread: Spread::Pad,
    }
}

fn shape(points: &[(f32, f32)], paint: Paint) -> Shape {
    Shape {
        parts: vec![Part::fill(Path::polygon(points), paint)],
        pen: None,
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64, paint: Paint) -> Shape {
    shape(
        &[
            (x0 as f32, y0 as f32),
            (x1 as f32, y0 as f32),
            (x1 as f32, y1 as f32),
            (x0 as f32, y1 as f32),
        ],
        paint,
    )
}

/// The rock below (`below` true) or above an edge from `x0` to `x1`, out to `far` in y.
fn band(x0: f64, x1: f64, far: f64, edge: impl Fn(f64) -> f64, paint: Paint) -> Shape {
    let mut points = Vec::new();
    let mut x = x0;
    while x < x1 {
        points.push((x as f32, edge(x) as f32));
        x += 12.0;
    }
    points.push((x1 as f32, edge(x1) as f32));
    points.push((x1 as f32, far as f32));
    points.push((x0 as f32, far as f32));
    shape(&points, paint)
}

/// A soft round glow's art.
fn soft_disc() -> Image {
    let side = 64u32;
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let dx = (x as f64 + 0.5) / side as f64 * 2.0 - 1.0;
            let dy = (y as f64 + 0.5) / side as f64 * 2.0 - 1.0;
            let d = (dx * dx + dy * dy).sqrt().min(1.0);
            let a = (1.0 - d) * (1.0 - d);
            rgba.extend([255, 255, 255, (a * 255.0).round() as u8]);
        }
    }
    Image::new((side, side), rgba).expect("the art's size matches its bytes")
}

/// Value noise, 0 to 1, smooth across cells of `cell` texels, repeatable by `seed`.
fn noise(x: f64, y: f64, cell: f64, seed: u32) -> f64 {
    let hash = |i: i64, j: i64| {
        let mut h =
            (i as u32).wrapping_mul(0x8da6_b343) ^ (j as u32).wrapping_mul(0xd816_3841) ^ seed;
        h ^= h >> 13;
        h = h.wrapping_mul(0x9e37_79b1);
        h ^= h >> 16;
        (h & 0xffff) as f64 / 65535.0
    };
    let (fx, fy) = (x / cell, y / cell);
    let (i, j) = (fx.floor() as i64, fy.floor() as i64);
    let (u, v) = (fx - fx.floor(), fy - fy.floor());
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let a = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * u;
    let b = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * u;
    a + (b - a) * v
}

/// The back wall's brickwork, [`BRICK_SIDE`] square and tiling: courses of warm brick with mortar
/// lines, each brick's tone and a fine grain varied by noise.
pub fn brick_art() -> Image {
    let side = BRICK_SIDE;
    let (bw, bh) = (64.0, 24.0);
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let (fx, fy) = (x as f64, y as f64);
            let row = (fy / bh).floor();
            let shift = if row as i64 % 2 == 0 { 0.0 } else { bw / 2.0 };
            let col = ((fx + shift) / bw).floor();
            let (in_x, in_y) = ((fx + shift).rem_euclid(bw), fy.rem_euclid(bh));
            let mortar = in_x < 3.0 || in_y < 3.0;
            let tone = 0.75 + 0.25 * noise(col * 7.0, row * 5.0, 1.0, 11);
            let grain = 0.88 + 0.12 * noise(fx, fy, 3.0, 23);
            let (r, g, b) = if mortar {
                (0.55, 0.52, 0.47)
            } else {
                (0.62 * tone, 0.44 * tone, 0.36 * tone)
            };
            let byte = |v: f64| ((v * grain).clamp(0.0, 1.0) * 255.0).round() as u8;
            rgba.extend([byte(r), byte(g), byte(b), 255]);
        }
    }
    Image::new((side, side), rgba).expect("the art's size matches its bytes")
}

/// A rough stone's height at (dx, dy), each -1 to 1 across its art, or none outside it.
fn stone_height(dx: f64, dy: f64) -> Option<f64> {
    let (ex, ey) = (dx / 0.94, (dy - 0.1) / 0.8);
    let r = (ex * ex + ey * ey).sqrt();
    let edge = 0.88 + 0.08 * noise(dx * 40.0 + 100.0, dy * 40.0 + 100.0, 9.0, 5);
    if r >= edge {
        return None;
    }
    let dome = (1.0 - (r / edge) * (r / edge)).sqrt();
    // Two octaves, the second turned against the first, so the value noise's grid doesn't show as
    // stripes in the normals.
    let (rx, ry) = (0.8 * dx - 0.6 * dy, 0.6 * dx + 0.8 * dy);
    let lumps = 0.6 * noise(dx * 64.0 + 64.0, dy * 64.0 + 64.0, 18.0, 7)
        + 0.4 * noise(rx * 64.0 + 91.0, ry * 64.0 + 37.0, 9.0, 8);
    Some((0.6 * dome + 0.2 * lumps * dome).clamp(0.0, 1.0))
}

/// A cistern stone's art, normal map and height map, [`STONE_SIDE`] square (3b-GI M7: lit from GI's
/// direction).
pub fn stone_art() -> [Image; 3] {
    let side = STONE_SIDE;
    let at = |x: f64, y: f64| {
        let dx = (x + 0.5) / side as f64 * 2.0 - 1.0;
        let dy = (y + 0.5) / side as f64 * 2.0 - 1.0;
        stone_height(dx, dy)
    };
    let texels = (side * side * 4) as usize;
    let (mut art, mut normal, mut height) = (
        Vec::with_capacity(texels),
        Vec::with_capacity(texels),
        Vec::with_capacity(texels),
    );
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    for y in 0..side {
        for x in 0..side {
            let (fx, fy) = (x as f64, y as f64);
            let here = at(fx, fy);
            let h = here.unwrap_or(0.0);
            let slope = |a: Option<f64>, b: Option<f64>| {
                (a.unwrap_or(0.0) - b.unwrap_or(0.0)) * side as f64 / 8.0
            };
            // A normal's y is up, and the art's rows go down.
            let (nx, ny) = (
                -slope(at(fx + 1.0, fy), at(fx - 1.0, fy)),
                slope(at(fx, fy + 1.0), at(fx, fy - 1.0)),
            );
            let length = (nx * nx + ny * ny + 1.0).sqrt();
            let encode = |v: f64| byte(v / length * 0.5 + 0.5);
            let shade = 0.5 + 0.3 * h;
            art.extend([
                byte(shade * 0.92),
                byte(shade * 0.96),
                byte(shade),
                if here.is_some() { 255 } else { 0 },
            ]);
            normal.extend([encode(nx), encode(ny), encode(1.0), 255]);
            height.extend([byte(h), 0, 0, 255]);
        }
    }
    let image = |rgba| Image::new((side, side), rgba).expect("the art's size matches its bytes");
    [image(art), image(normal), image(height)]
}

/// A bottle's outline, about 14 wide and 34 tall, its base at 0.
fn bottle() -> Shape {
    shape(
        &[
            (-7.0, 0.0),
            (7.0, 0.0),
            (7.0, -20.0),
            (3.0, -26.0),
            (3.0, -34.0),
            (-3.0, -34.0),
            (-3.0, -26.0),
            (-7.0, -20.0),
        ],
        Paint::Solid(Color::WHITE),
    )
}

/// The furnace's brick body: a squat dome with its mouth cut from the front, x 0 at its middle.
fn furnace_body() -> Shape {
    let half = (FURNACE.1 - FURNACE.0) / 2.0;
    // Its base at 0, on the floor.
    let mut points = vec![(-half as f32, 0.0)];
    for k in 0..=20 {
        let a = std::f64::consts::PI * k as f64 / 20.0;
        let x = -half * math::cos(a);
        let y = -150.0 - 110.0 * math::sin(a);
        points.push((x as f32, y as f32));
    }
    points.push((half as f32, 0.0));
    let ((m0, m1), (top, bottom)) = FURNACE_MOUTH;
    let middle = (FURNACE.0 + FURNACE.1) / 2.0;
    let (m0, m1) = ((m0 - middle) as f32, (m1 - middle) as f32);
    let (top, bottom) = (
        (top - floor_at(middle)) as f32,
        (bottom - floor_at(middle)) as f32,
    );
    // Dark, sooty brick, lighter where the fire's glow reaches its lower flanks.
    let brick = down(-260.0, 0.0, [0.10, 0.06, 0.05], [0.24, 0.12, 0.08]);
    let mouth = Path::polygon(&[
        (m0, bottom),
        (m1, bottom),
        (m1, top + 14.0),
        (0.5 * (m0 + m1), top),
        (m0, top + 14.0),
    ]);
    // A lip of firebrick round the mouth, lit by the fire.
    let lip = Path::polygon(&[
        (m0 - 14.0, bottom),
        (m1 + 14.0, bottom),
        (m1 + 14.0, top + 8.0),
        (0.5 * (m0 + m1), top - 16.0),
        (m0 - 14.0, top + 8.0),
    ]);
    Shape {
        parts: vec![
            Part::fill(Path::polygon(&points), brick),
            Part::fill(
                lip,
                down(top - 16.0, bottom, [0.75, 0.38, 0.16], [0.45, 0.20, 0.09]),
            ),
            Part::fill(mouth, Paint::Solid(Color::linear(0.02, 0.01, 0.01, 1.0))),
        ],
        pen: None,
    }
}

/// Makes the level's art and shapes.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(SOFT, soft_disc());
    atlas.add(BRICK, brick_art());
    renderer.load_atlas(gpu, &atlas)?;
    // Its own page, so art without maps skips reading GI's direction.
    let mut stones = AtlasBuilder::new(4);
    let [stone, normal, height] = stone_art();
    stones.add_normal(STONE, stone, normal, Some(height))?;
    renderer.load_atlas(gpu, &stones)?;

    let stone_floor = down(150.0, 330.0, [0.34, 0.33, 0.31], [0.10, 0.10, 0.11]);
    let ceiling = down(-420.0, -200.0, [0.05, 0.05, 0.06], [0.22, 0.21, 0.20]);
    let (s0, s1) = (SKYLIGHTS[0], SKYLIGHTS[1]);
    let window = SCREEN_WINDOW;
    let middle = (FURNACE.0 + FURNACE.1) / 2.0;
    let mouth_top = FURNACE_MOUTH.1.0 - floor_at(middle);
    let mouth_bottom = FURNACE_MOUTH.1.1 - floor_at(middle);
    let (m0, m1) = (FURNACE_MOUTH.0.0 - middle, FURNACE_MOUTH.0.1 - middle);
    let shapes: Vec<(MeshId, Shape)> = vec![
        (
            SKY,
            rect(
                -2400.0,
                -900.0,
                2400.0,
                900.0,
                down(-600.0, 200.0, [0.42, 0.58, 0.78], [0.10, 0.16, 0.24]),
            ),
        ),
        (
            CLIFF,
            band(
                -2400.0,
                2400.0,
                900.0,
                |x| -60.0 + 90.0 * rough(x * 0.8, 2.0),
                down(-150.0, 300.0, [0.16, 0.20, 0.24], [0.05, 0.06, 0.08]),
            ),
        ),
        // The back wall, in its own group's world: brick tiles are sprites over it; this is the
        // plaster behind, whole: the sky and the cliff show only through the skylights.
        // The furnace's side port, in the dome's left flank, relative to its base there: wholly
        // inside the flank, so the dome's outline runs unbroken past it.
        (FURNACE_PORT, {
            let quad = Path::polygon(&[(5.0, -112.0), (19.0, -112.0), (19.0, -62.0), (5.0, -62.0)]);
            Shape {
                parts: vec![Part::fill(
                    quad,
                    Paint::Solid(Color::linear(1.0, 0.75, 0.4, 1.0)),
                )],
                pen: None,
            }
        }),
        // The stained-glass screen as the eye sees it, filling the window: three panes, lit from
        // behind, in their leading (GI's panes, thin, are what the light passes).
        (STAINED_GLASS, {
            let (x0, x1) = (SCREEN_WALL.0 as f32, SCREEN_WALL.1 as f32);
            let (y0, y1) = (SCREEN_WINDOW.0 as f32, SCREEN_WINDOW.1 as f32);
            let third = (y1 - y0) / 3.0;
            let quad =
                |a: f32, b: f32, c: f32, d: f32| Path::polygon(&[(a, b), (c, b), (c, d), (a, d)]);
            let glass = [
                Color::linear(0.75, 0.30, 0.03, 1.0),
                Color::linear(0.06, 0.55, 0.12, 1.0),
                Color::linear(0.07, 0.16, 0.75, 1.0),
            ];
            let lead = Paint::Solid(Color::linear(0.03, 0.03, 0.035, 1.0));
            let mut parts: Vec<Part> = glass
                .iter()
                .enumerate()
                .map(|(k, c)| {
                    let top = y0 + third * k as f32;
                    Part::fill(quad(x0, top, x1, top + third), Paint::Solid(*c))
                })
                .collect();
            // The leading: the frame, the bars between panes, and a mullion down the middle.
            let w = 3.0;
            parts.push(Part::fill(quad(x0, y0, x0 + w, y1), lead.clone()));
            parts.push(Part::fill(quad(x1 - w, y0, x1, y1), lead.clone()));
            parts.push(Part::fill(quad(-w / 2.0, y0, w / 2.0, y1), lead.clone()));
            for k in 0..=3 {
                let y = y0 + third * k as f32;
                parts.push(Part::fill(
                    quad(x0, y - w / 2.0, x1, y + w / 2.0),
                    lead.clone(),
                ));
            }
            Shape { parts, pen: None }
        }),
        // The pier between the furnace room and the cistern, floor to ceiling.
        (
            CISTERN_PIER,
            rect(
                CISTERN_PIER_AT.0,
                -800.0,
                CISTERN_PIER_AT.1,
                800.0,
                down(-300.0, 300.0, [0.16, 0.15, 0.15], [0.05, 0.05, 0.06]),
            ),
        ),
        // A rough timber, 1 long and 22 thick, stretched and turned in the near layer.
        (
            BEAM,
            rect(
                0.0,
                -11.0,
                1.0,
                11.0,
                Paint::Solid(Color::linear(0.010, 0.008, 0.008, 1.0)),
            ),
        ),
        // The blowpipe's stand: a post from the pipe down to the floor, and its foot.
        (PIPE_STAND, {
            let tall = (floor_at(PIPE_AT.0 + PIPE_STAND_AT) - PIPE_AT.1) as f32;
            let iron = Paint::Solid(Color::linear(0.10, 0.10, 0.11, 1.0));
            Shape {
                parts: vec![
                    Part::fill(
                        Path::polygon(&[(-2.5, 0.0), (2.5, 0.0), (2.5, tall), (-2.5, tall)]),
                        iron.clone(),
                    ),
                    Part::fill(
                        Path::polygon(&[
                            (-14.0, tall - 4.0),
                            (14.0, tall - 4.0),
                            (14.0, tall),
                            (-14.0, tall),
                        ]),
                        iron.clone(),
                    ),
                    // The yoke the pipe lies in.
                    Part::fill(
                        Path::polygon(&[
                            (-7.0, -5.0),
                            (-5.0, -5.0),
                            (0.0, 1.0),
                            (5.0, -5.0),
                            (7.0, -5.0),
                            (0.0, 3.0),
                        ]),
                        iron,
                    ),
                ],
                pen: None,
            }
        }),
        // The colour room's pale plaster, in the playfield's world.
        (
            PLASTER,
            rect(
                COLOUR_ROOM_START,
                -260.0,
                SCREEN_WALL.0,
                300.0,
                down(-260.0, 300.0, [0.74, 0.70, 0.64], [0.50, 0.47, 0.44]),
            ),
        ),
        (
            BACK_WALL,
            band(
                -1500.0,
                1500.0,
                700.0,
                |x| {
                    let _ = x;
                    -700.0
                },
                down(-300.0, 300.0, [0.46, 0.42, 0.37], [0.20, 0.18, 0.17]),
            ),
        ),
        (
            BACK_ARCH,
            // A tall arch's dark opening, set into the back wall behind the cistern.
            shape(
                &[
                    (-70.0, 200.0),
                    (70.0, 200.0),
                    (70.0, -40.0),
                    (40.0, -95.0),
                    (0.0, -112.0),
                    (-40.0, -95.0),
                    (-70.0, -40.0),
                ],
                // The passage beyond: dark above, a little cool light from further in below.
                down(-112.0, 200.0, [0.02, 0.02, 0.03], [0.07, 0.09, 0.12]),
            ),
        ),
        (FLOOR, band(-2400.0, 2400.0, 900.0, floor_at, stone_floor)),
        (
            CEILING[0],
            band(-2400.0, s0.0, -1200.0, ceiling_at, ceiling.clone()),
        ),
        (
            CEILING[1],
            band(s0.1, s1.0, -1200.0, ceiling_at, ceiling.clone()),
        ),
        (CEILING[2], band(s1.1, 2400.0, -1200.0, ceiling_at, ceiling)),
        (
            END_WALLS[0],
            rect(
                -2400.0,
                -800.0,
                -1890.0,
                800.0,
                down(-300.0, 300.0, [0.62, 0.60, 0.56], [0.28, 0.27, 0.26]),
            ),
        ),
        (
            END_WALLS[1],
            rect(
                1890.0,
                -800.0,
                2400.0,
                800.0,
                down(-300.0, 300.0, [0.30, 0.30, 0.32], [0.10, 0.10, 0.12]),
            ),
        ),
        // The wall between the colour room and the furnace, with the stained glass's window.
        (
            PARTITION_TOP,
            rect(
                SCREEN_WALL.0,
                -800.0,
                SCREEN_WALL.1,
                window.0,
                down(
                    -300.0,
                    window.0 as f32,
                    [0.10, 0.09, 0.09],
                    [0.24, 0.22, 0.21],
                ),
            ),
        ),
        (
            PARTITION_BOTTOM,
            rect(
                SCREEN_WALL.0,
                window.1,
                SCREEN_WALL.1,
                800.0,
                down(
                    window.1 as f32,
                    260.0,
                    [0.24, 0.22, 0.21],
                    [0.08, 0.08, 0.08],
                ),
            ),
        ),
        // The stained glass: three panes, amber, green and blue, each thin (GI's glass passes per
        // world unit crossed).
        (
            PANES[0],
            rect(
                -3.0,
                window.0,
                3.0,
                window.0 + 105.0,
                Paint::Solid(Color::linear(1.0, 0.4, 0.05, 0.2)),
            ),
        ),
        (
            PANES[1],
            rect(
                -3.0,
                window.0 + 105.0,
                3.0,
                window.0 + 210.0,
                Paint::Solid(Color::linear(0.1, 0.9, 0.15, 0.2)),
            ),
        ),
        (
            PANES[2],
            rect(
                -3.0,
                window.0 + 210.0,
                3.0,
                window.1,
                Paint::Solid(Color::linear(0.04, 0.12, 1.0, 0.3)),
            ),
        ),
        (
            SHELF,
            rect(
                -130.0,
                -4.0,
                130.0,
                4.0,
                Paint::Solid(Color::linear(0.28, 0.18, 0.10, 1.0)),
            ),
        ),
        (BOTTLE, bottle()),
        // The sky up a skylight's shaft, one unit wide, stretched across each opening.
        (
            SKY_PATCH,
            // Its bottom at 0, placed at the ceiling's underside: up the shaft only.
            rect(
                0.0,
                -320.0,
                1.0,
                0.0,
                down(-320.0, 0.0, [0.16, 0.30, 0.62], [0.62, 0.74, 0.92]),
            ),
        ),
        // A block of blue-green glazed tiles by the furnace, to show its colour bouncing.
        (
            GLAZE,
            // Hung under the ceiling, its top at 0.
            {
                let half = GLAZED_CEILING.1 as f32;
                let quad = |a: f32, b: f32, c: f32, d: f32| {
                    Path::polygon(&[(a, b), (c, b), (c, d), (a, d)])
                };
                // Tiles 20 wide, glazed, with dark grout between.
                let tiles = (0..(2.0 * half / 20.0) as i32).map(|k| {
                    let x = -half + 20.0 * k as f32;
                    let shade = if k % 2 == 0 {
                        [0.05, 0.55, 0.6]
                    } else {
                        [0.04, 0.45, 0.52]
                    };
                    Part::fill(
                        quad(x + 1.0, 0.0, x + 19.0, 16.0),
                        down(0.0, 16.0, shade, [0.03, 0.32, 0.36]),
                    )
                });
                let mut parts = vec![Part::fill(
                    quad(-half, 0.0, half, 16.0),
                    Paint::Solid(Color::linear(0.03, 0.04, 0.04, 1.0)),
                )];
                parts.extend(tiles);
                Shape { parts, pen: None }
            },
        ),
        (KILN_WALL, {
            let top = (ceiling_at(KILN_WALL_AT) + KILN_WALL_GAP - floor_at(KILN_WALL_AT)) as f32;
            // Its base at 0, on the floor.
            rect(
                -28.0,
                top as f64,
                28.0,
                0.0,
                down(top, 0.0, [0.30, 0.17, 0.12], [0.18, 0.10, 0.08]),
            )
        }),
        // A shelf's bracket, under one end: an iron L with a brace.
        (BRACKET, {
            let iron = Paint::Solid(Color::linear(0.05, 0.05, 0.055, 1.0));
            Shape {
                parts: vec![
                    Part::fill(
                        Path::polygon(&[(-1.5, 4.0), (1.5, 4.0), (1.5, 26.0), (-1.5, 26.0)]),
                        iron.clone(),
                    ),
                    Part::fill(
                        Path::polygon(&[
                            (1.5, 4.0),
                            (16.0, 4.0),
                            (16.0, 6.0),
                            (3.0, 24.0),
                            (1.5, 24.0),
                        ]),
                        iron,
                    ),
                ],
                pen: None,
            }
        }),
        (FURNACE_BODY, furnace_body()),
        (
            FURNACE_GLOW,
            shape(
                &[
                    (m0 as f32, mouth_bottom as f32),
                    (m1 as f32, mouth_bottom as f32),
                    (m1 as f32, (mouth_top + 14.0) as f32),
                    ((0.5 * (m0 + m1)) as f32, mouth_top as f32),
                    (m0 as f32, (mouth_top + 14.0) as f32),
                ],
                Paint::Radial {
                    center: (
                        (0.5 * (m0 + m1)) as f32,
                        ((mouth_top + mouth_bottom) * 0.5) as f32,
                    ),
                    radius: 80.0,
                    stops: vec![stop(0.0, [1.0, 0.85, 0.55]), stop(1.0, [0.9, 0.35, 0.08])],
                    spread: Spread::Pad,
                },
            ),
        ),
        (CHIMNEY, {
            // Down to the dome's crown, 260 above the furnace's base.
            let crown = floor_at((FURNACE.0 + FURNACE.1) / 2.0) - 255.0;
            rect(
                -26.0,
                -800.0,
                26.0,
                crown,
                down(-500.0, crown as f32, [0.06, 0.05, 0.05], [0.24, 0.14, 0.10]),
            )
        }),
        (
            PIPE,
            rect(
                0.0,
                -1.5,
                PIPE_LENGTH,
                1.5,
                Paint::Solid(Color::linear(0.12, 0.12, 0.13, 1.0)),
            ),
        ),
        (
            GATHER,
            Shape {
                parts: vec![Part::fill(
                    Path::circle(0.0, 0.0, 14.0),
                    Paint::Solid(Color::WHITE),
                )],
                pen: None,
            },
        ),
        (
            RAFT,
            rect(
                -RAFT_HALF,
                -6.0,
                RAFT_HALF,
                6.0,
                down(-6.0, 6.0, [0.30, 0.20, 0.12], [0.12, 0.08, 0.05]),
            ),
        ),
        (
            LANTERN,
            shape(
                &[
                    (-11.0, -19.0),
                    (11.0, -19.0),
                    (14.0, 12.0),
                    (0.0, 22.0),
                    (-14.0, 12.0),
                ],
                Paint::Solid(Color::linear(1.0, 0.85, 0.55, 1.0)),
            ),
        ),
        (
            PILLAR,
            rect(
                -34.0,
                -900.0,
                34.0,
                900.0,
                down(-400.0, 400.0, [0.012, 0.010, 0.010], [0.004, 0.004, 0.005]),
            ),
        ),
        (CHAIN, {
            // Links 10 tall, alternating seen face-on and edge-on, up 600, and a hook.
            let iron = Paint::Solid(Color::linear(0.03, 0.03, 0.035, 1.0));
            let quad =
                |a: f32, b: f32, c: f32, d: f32| Path::polygon(&[(a, b), (c, b), (c, d), (a, d)]);
            let mut parts: Vec<Part> = (0..60)
                .map(|k| {
                    let top = -600.0 + 10.0 * k as f32;
                    let half = if k % 2 == 0 { 3.5 } else { 1.5 };
                    Part::fill(quad(-half, top, half, top + 9.0), iron.clone())
                })
                .collect();
            parts.push(Part::fill(
                Path::polygon(&[
                    (-1.5, 0.0),
                    (1.5, 0.0),
                    (1.5, 10.0),
                    (7.0, 6.0),
                    (8.0, 9.0),
                    (1.0, 14.0),
                    (-1.5, 12.0),
                ]),
                iron,
            ));
            Shape { parts, pen: None }
        }),
        (
            WATER_POOL,
            rect(
                POOL.0,
                POOL.2,
                POOL.1,
                800.0,
                // Pale and lively under the daylight, darkening with depth.
                down(POOL.2 as f32, 300.0, [0.50, 0.62, 0.68], [0.12, 0.18, 0.24]),
            ),
        ),
        (
            WATER_CISTERN,
            rect(
                CISTERN.0,
                CISTERN.2,
                CISTERN.1,
                800.0,
                down(
                    CISTERN.2 as f32,
                    320.0,
                    [0.12, 0.24, 0.28],
                    [0.02, 0.05, 0.08],
                ),
            ),
        ),
        (
            PALE_SLAB,
            rect(
                -90.0,
                -10.0,
                90.0,
                10.0,
                down(-10.0, 10.0, [0.80, 0.78, 0.72], [0.55, 0.53, 0.50]),
            ),
        ),
        // A pale slab's pedestal, one unit tall, stretched to the floor where it stands.
        (
            SLAB_LEG,
            rect(
                -SLAB_LEG_HALF,
                0.0,
                SLAB_LEG_HALF,
                1.0,
                down(0.0, 1.0, [0.46, 0.44, 0.41], [0.24, 0.23, 0.22]),
            ),
        ),
        (
            // The stone lip that holds the hall's pool at its right end (its surface stands above
            // the next room's floor), stepping down to that floor; from the water's edge, so none
            // lies over it.
            STEPS,
            {
                let (edge, top) = (POOL.1 as f32, POOL.2 as f32 - 8.0);
                shape(
                    &[
                        (edge, top),
                        (edge + 24.0, top),
                        (edge + 24.0, 196.0),
                        (-940.0, 196.0),
                        (-940.0, 240.0),
                        (edge, 240.0),
                    ],
                    down(170.0, 230.0, [0.32, 0.31, 0.29], [0.14, 0.14, 0.15]),
                )
            },
        ),
    ];
    for (id, s) in shapes {
        renderer.add_shape(gpu, id, s)?;
    }
    Ok(())
}

/// The level's depth, back to front: the far cliff and sky, the back wall, the playfield and the
/// near pillars and chains.
pub fn groups() -> Vec<LayerGroup> {
    let mut far = LayerGroup::new(FAR_LAYER - 10..=FAR_LAYER + 10);
    far.parallax = (PARALLAX[0], PARALLAX[0]);
    far.scale = 0.5;
    far.blur = 2.0;
    far.bloom = 0.0;
    let mut back = LayerGroup::new(BACK_LAYER - 10..=BACK_LAYER + 10);
    back.parallax = (PARALLAX[1], PARALLAX[1]);
    back.ambient_occlusion.strength = 0.4;
    let mut play = LayerGroup::new(-50..=50);
    // Ambient occlusion from GI's field (3b-GI M8), a strength chosen by eye: short of full, so
    // pockets under the hall's slabs keep some light.
    play.ambient_occlusion.strength = 0.6;
    play.ambient_occlusion.radius = 70.0;
    let mut near = LayerGroup::new(NEAR_LAYER - 5..=NEAR_LAYER + 5);
    near.parallax = (PARALLAX[3], PARALLAX[3]);
    // Close to the camera, so well out of focus.
    near.blur = 8.0;
    near.bloom = 0.0;
    vec![far, back, play, near]
}

/// GI over the back wall (group 1) and the playfield (2), each its own domain, the playfield's
/// point lights reaching the back wall across its gap (3b-GI M11, D with depth), at `preset`.
pub fn gi(preset: GiPreset) -> Gi {
    Gi {
        preset,
        domains: vec![
            GiDomain::group(1..=2)
                .inject_at(2, 1, BACK_WALL_REACH, BACK_WALL_GAP)
                .art(BACK_WALL_ART)
                // The back wall's light is soft, mostly the playfield's lights across the gap: its
                // own domain runs coarser ("3b-GI's cost").
                .at_most(1, BACK_WALL_GI)
                // With nothing of its own in GI and only faint art reaching it, it skips its
                // cascades: its light is the playfield's lights across the gap.
                .skip_faint(1, BACK_WALL_SKIP),
        ],
        bounce: 1.0,
        rim: 1.0,
        disc_budget: engine_render::gi::GI_DISC_BUDGET,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Above,
    }
}

/// Media and depth injection are native only for now (3b-GI M9, M11).
const NATIVE_MEDIA: bool = !cfg!(target_arch = "wasm32");

struct Build<'a> {
    scene: &'a mut Scene,
}

impl Build<'_> {
    fn mesh(&mut self, layer: i32, mesh: MeshId, at: (f64, f64), node: Option<GiNode>) -> NodeId {
        self.mesh_tinted(layer, mesh, at, Color::WHITE, node)
    }

    /// A water surface over `(from, to, surface)`, its top edge on the surface, on the water's
    /// layer; `look` gives everything but its width.
    fn water(&mut self, (from, to, surface): (f64, f64, f64), look: Water) {
        let water = Water {
            size: (to - from, look.size.1),
            ..look
        };
        let at = Transform::at(from, surface);
        self.scene
            .add(Pass::World, None, WATER_LAYER, Visual::Water(water), at);
    }

    fn mesh_tinted(
        &mut self,
        layer: i32,
        mesh: MeshId,
        at: (f64, f64),
        tint: Color,
        node: Option<GiNode>,
    ) -> NodeId {
        let visual = Visual::Mesh { mesh, tint };
        let handle = self
            .scene
            .add(Pass::World, None, layer, visual, Transform::at(at.0, at.1));
        self.scene.set_gi(handle, node).expect("a valid GI node");
        handle
    }

    /// A soft glow of `size` at `at`: its own light, not lit by anything.
    fn glow(&mut self, layer: i32, at: (f64, f64), size: f64, color: [f32; 3]) -> NodeId {
        let visual = Visual::Sprite(Sprite {
            texture: SOFT,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 64.0,
            },
            size: (size, size),
            anchor: (0.5, 0.5),
            tint: Color::glow(color[0], color[1], color[2]),
        });
        let node = self
            .scene
            .add(Pass::World, None, layer, visual, Transform::at(at.0, at.1));
        self.scene.set_lit(node, 0.0);
        node
    }

    /// A small lamp on a wall bracket at `at`, glowing, its light `light` (a point light 380 across).
    fn wall_lamp(&mut self, at: (f64, f64), light: Color) {
        let holder = Visual::Mesh {
            mesh: BRACKET,
            tint: Color::WHITE,
        };
        let bracket_at = Transform {
            translation: (at.0 - 18.0, at.1 - 20.0),
            rotation: 0.0,
            scale: (1.2, 1.2),
        };
        let bracket = self
            .scene
            .add(Pass::World, None, PROP_LAYER - 1, holder, bracket_at);
        self.scene
            .set_gi(bracket, Some(GiNode::none()))
            .expect("a valid GI node");
        let small = Visual::Mesh {
            mesh: LANTERN,
            tint: Color::linear(2.4, 1.7, 0.8, 1.0),
        };
        let small_at = Transform {
            translation: at,
            rotation: 0.0,
            scale: (0.5, 0.5),
        };
        let small = self
            .scene
            .add(Pass::World, None, PROP_LAYER, small, small_at);
        self.scene
            .set_gi(small, Some(GiNode::none()))
            .expect("a valid GI node");
        self.scene
            .set_glow(
                small,
                Some(engine_render::halo::Glow::new(
                    Color::glow(0.9, 0.6, 0.25),
                    18.0,
                )),
            )
            .expect("a valid glow");
        self.scene.set_lit(small, 0.0);
        let lamp = self.glow(PROP_LAYER, at, 16.0, [1.2, 0.8, 0.35]);
        self.scene
            .set_gi(lamp, Some(GiNode::none()))
            .expect("a valid GI node");
        self.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            Visual::Light(Light::Point(PointLight::new(light, 380.0, 60.0))),
            Transform::at(at.0, at.1),
        );
    }

    /// A wisp of soft art at `at`, `size`, turned `rotation`: as GI's medium (its coverage a
    /// density per world unit, so faint) and as what the eye sees, which takes no part in GI.
    fn wisp(
        &mut self,
        at: (f64, f64),
        size: (f64, f64),
        rotation: f64,
        color: [f32; 3],
        seen: f32,
    ) {
        let art = |alpha: f32| {
            Visual::Sprite(Sprite {
                texture: SOFT,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 64.0,
                    height: 64.0,
                },
                size,
                anchor: (0.5, 0.5),
                tint: Color::linear(color[0], color[1], color[2], alpha),
            })
        };
        let place = Transform {
            translation: at,
            rotation,
            scale: (1.0, 1.0),
        };
        if NATIVE_MEDIA {
            let medium = self
                .scene
                .add(Pass::World, None, PROP_LAYER, art(0.06), place);
            let grey = Color::linear(color[0] * 0.8, color[1] * 0.8, color[2] * 0.8, 1.0);
            self.scene
                .set_gi(medium, Some(GiNode::medium(grey)))
                .expect("a valid GI node");
        }
        let visible = self
            .scene
            .add(Pass::World, None, PROP_LAYER, art(seen), place);
        self.scene
            .set_gi(visible, Some(GiNode::none()))
            .expect("a valid GI node");
        // Smoke takes little light, so it reads as haze rather than glow.
        self.scene.set_lit(visible, 0.3);
    }

    fn stone(&mut self, x: f64, size: f64) {
        self.stone_on(x, size, floor_at(x) + size * 0.12, STONE_LAYER);
    }

    /// A cistern stone of `size` whose base is at `base` on `layer`.
    fn stone_on(&mut self, x: f64, size: f64, base: f64, layer: i32) {
        let side = STONE_SIDE as f64;
        let visual = Visual::Sprite(Sprite {
            texture: STONE,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: side,
                height: side,
            },
            size: (size, size * 0.8),
            anchor: (0.5, 1.0),
            tint: Color::WHITE,
        });
        let at = Transform::at(x, base);
        let node = self.scene.add(Pass::World, None, layer, visual, at);
        self.scene
            .set_gi(node, Some(GiNode::none()))
            .expect("a valid GI node");
        // Wet stone catches the light (`docs/spec/glints.md`).
        self.scene
            .set_gloss(node, Some(STONE_GLOSS))
            .expect("a valid gloss");
    }

    /// Glints along a water surface `(from, to, surface)`, every `step` units, just above its
    /// mesh, so the water mirrors them too; none within `clear` (x from and to), where something
    /// stands in or floats on the water, and fading out over [`GLINT_CLEAR_FADE`] toward it, so one
    /// the drifting raft nears dims rather than vanishing from one frame to the next.
    fn water_glints(
        &mut self,
        (from, to, surface): (f64, f64, f64),
        step: f64,
        seed: u32,
        clear: &[(f64, f64)],
    ) {
        let mut k = 0;
        let mut x = from + step / 2.0;
        while x < to {
            // Off the even spacing a little, from fixed noise.
            let shift = (noise(x, surface, 1.0, seed) * 2.0 - 1.0) * step * 0.3;
            let at_x = x + shift;
            let glint_seed = seed + k;
            k += 1;
            x += step;
            // How far outside the nearest clear range, 0 inside one.
            let gap = clear
                .iter()
                .map(|(a, b)| (a - at_x).max(at_x - b).max(0.0))
                .fold(f64::MAX, f64::min);
            if gap <= 0.0 {
                continue;
            }
            let fade = (gap / GLINT_CLEAR_FADE).min(1.0) as f32;
            let c = WATER_GLINT.color;
            let glint = Glint {
                seed: glint_seed,
                color: Color::linear(c.r * fade, c.g * fade, c.b * fade, c.a),
                ..WATER_GLINT
            };
            let at = Transform::at(at_x, surface - 1.0);
            self.scene
                .add(Pass::World, None, WATER_LAYER + 1, Visual::Glint(glint), at);
        }
    }

    /// Brick tiles of `side` on `layer`, tinted `tint`, across `xs` and `ys`, where `keep` says:
    /// they take light and block none.
    fn bricks(
        &mut self,
        layer: i32,
        (xs, ys): ((f64, f64), (f64, f64)),
        side: f64,
        tint: Color,
        keep: impl Fn(f64, f64) -> bool,
    ) {
        let mut y = ys.0;
        while y < ys.1 {
            let mut x = xs.0;
            while x < xs.1 {
                if keep(x + side / 2.0, y + side / 2.0) {
                    let visual = Visual::Sprite(Sprite {
                        texture: BRICK,
                        source: Rect {
                            x: 0.0,
                            y: 0.0,
                            width: BRICK_SIDE as f64,
                            height: BRICK_SIDE as f64,
                        },
                        size: (side, side),
                        anchor: (0.0, 0.0),
                        tint,
                    });
                    let node =
                        self.scene
                            .add(Pass::World, None, layer, visual, Transform::at(x, y));
                    self.scene
                        .set_gi(node, Some(GiNode::none()))
                        .expect("a valid GI node");
                    if layer == WALL_LAYER {
                        self.scene.set_lit(node, WALL_LIT);
                    }
                }
                x += side;
            }
            y += side;
        }
    }
}

/// The back wall's ambient: dim, since nothing in its GI domain shades it from the sky, so it is
/// lit mostly by the playfield's lights across depth.
pub const BACK_AMBIENT: Color = Color {
    r: 0.035,
    g: 0.04,
    b: 0.055,
    a: 1.0,
};

/// The level at `time`, seen from `center` at `zoom`.
pub fn level(center: (f64, f64), zoom: f64, time: f64) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new(center, zoom));
    scene.teleport_time(time);
    // The workshop's ambient is the sky: GI lets it in only where the sky is seen, down through
    // the hall's skylights, so it is bright, as daylight is beside the dark inside.
    let sky = Color::linear(10.0, 12.0, 15.0, 1.0);
    scene
        .teleport_lighting(vec![
            LightRange::new(BACK_LAYER - 10..=BACK_LAYER + 10, BACK_AMBIENT),
            LightRange::new(-50..=50, sky),
        ])
        .expect("valid ranges");
    let haze = Fog {
        color: Color::linear(0.30, 0.38, 0.48, 1.0),
        heights: (-300.0, 300.0),
        amounts: (0.15, 0.55),
        desaturate: 0.3,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    // Mist low over the water (3b-GI M9): a GI medium that dims what crosses it and glows where lit.
    let mist = Fog {
        color: Color::linear(0.55, 0.62, 0.72, 1.0),
        heights: (60.0, 230.0),
        amounts: (0.0, 0.5),
        desaturate: 0.1,
        densities: (0.0, 0.01),
        ..Fog::NONE
    };
    // The back wall sits in cool air, further away than the playfield.
    let back_haze = Fog {
        color: Color::linear(0.10, 0.13, 0.20, 1.0),
        heights: (-300.0, 300.0),
        amounts: (0.06, 0.14),
        desaturate: 0.2,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    let mut fog = vec![
        FogRange::new(FAR_LAYER - 10..=FAR_LAYER + 10, haze),
        FogRange::new(BACK_LAYER - 10..=BACK_LAYER + 10, back_haze),
    ];
    if NATIVE_MEDIA {
        fog.push(FogRange::new(-50..=-3, mist));
    }
    scene.teleport_fog(fog).expect("valid fog");
    scene
        .teleport_bloom(Bloom::new(0.45, 1.05))
        .expect("valid bloom");
    scene
        .teleport_finish(Finish {
            exposure: 0.8,
            tone_map: true,
            dither: true,
            grade: None,
            vignette: Some(Vignette {
                strength: 0.35,
                radius: 0.75,
                softness: 0.5,
                color: Color::BLACK,
            }),
        })
        .expect("a valid finish");

    let mut b = Build { scene: &mut scene };
    // The far group: the sky and the cliff beyond the skylights.
    b.mesh(FAR_LAYER - 5, SKY, (0.0, 0.0), None);
    b.mesh(FAR_LAYER, CLIFF, (0.0, 0.0), None);
    // The workshop's back wall (the back group): plaster and brick that take light and block none,
    // seen behind the furnace and the cistern. The
    // playfield's lights reach it across depth (3b-GI M11).
    b.mesh(BACK_LAYER, BACK_WALL, (0.0, 0.0), Some(GiNode::none()));
    let back_tint = Color::linear(0.85, 0.85, 0.85, 1.0);
    b.bricks(
        BACK_PROP_LAYER,
        ((-1500.0, 1500.0), (-400.0, 380.0)),
        96.0,
        back_tint,
        |_, _| true,
    );
    b.mesh(
        BACK_PROP_LAYER + 1,
        BACK_ARCH,
        (SCREENS[3] * PARALLAX[1], 0.0),
        Some(GiNode::none()),
    );
    // The playfield's own wall over the hall and the colour room, up to the stained-glass screen:
    // it takes the playfield's GI, so the shafts and the tinted pools land on it. Brick over the
    // hall, whole (the sky shows only through the skylights); pale plaster in the colour room.
    let plaster = b.mesh(PLASTER_LAYER, PLASTER, (0.0, 0.0), Some(GiNode::none()));
    b.scene.set_lit(plaster, WALL_LIT);
    let wall_tint = Color::linear(0.9, 0.9, 0.9, 1.0);
    b.bricks(
        WALL_LAYER,
        // From behind the end wall, so the last whole tile ends where the plaster starts.
        ((-1984.0, SCREEN_WALL.0), (-260.0, 300.0)),
        WALL_BRICK,
        wall_tint,
        |x, y| {
            let _ = y;
            x + WALL_BRICK / 2.0 <= COLOUR_ROOM_START
        },
    );

    // The playfield's rock: floor, ceiling with its skylights, end walls, the partition.
    // Rock is dark inside under GI (light reaches only its rim), so it takes GI's light only in
    // part and shows its own paint, dim, rather than black.
    let rock: Vec<MeshId> = [FLOOR, PARTITION_TOP, PARTITION_BOTTOM, STEPS]
        .into_iter()
        .chain(CEILING)
        .chain(END_WALLS)
        .collect();
    for id in rock {
        let handle = b.mesh(ROCK_LAYER, id, (0.0, 0.0), None);
        b.scene.set_lit(handle, ROCK_LIT);
    }

    // 1, the skylight hall: pale slabs that bounce the daylight, and dusty shafts through the
    // skylights (3b-GI M9: dust lit by GI, a medium with density).
    let pale = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
        .albedo(Color::linear(0.97, 0.95, 0.9, 1.0));
    // The sky seen up each skylight's shaft, behind the ceiling's opening.
    for (x0, x1) in SKYLIGHTS {
        let visual = Visual::Mesh {
            mesh: SKY_PATCH,
            tint: Color::WHITE,
        };
        // Up from the ceiling's highest underside across the opening, so none hangs into the room.
        let top = (0..=8)
            .map(|k| ceiling_at(x0 + (x1 - x0) * k as f64 / 8.0))
            .fold(f64::MAX, f64::min);
        let at = Transform {
            translation: (x0, top),
            rotation: 0.0,
            scale: (x1 - x0, 1.0),
        };
        let sky = b.scene.add(Pass::World, None, WALL_LAYER + 1, visual, at);
        // It emits daylight into GI as well: GI's sky lights what sees it as ambient, outside
        // GI's own light, so it can't bounce; this daylight does, off the pale stone.
        b.scene
            .set_gi(sky, Some(GiNode::emitter(DAYLIGHT)))
            .expect("a valid GI node");
        b.scene.set_lit(sky, 0.0);
    }
    for (x, y) in HALL_SLABS {
        let slab = b.mesh(ROCK_LAYER, PALE_SLAB, (x, y), Some(pale));
        // Pale stone, seen as such rather than as GI's dark rock inside.
        b.scene.set_lit(slab, SLAB_LIT);
        // Its pedestal down to the floor: stone in the slab's shade, lit by what bounces.
        let leg = Visual::Mesh {
            mesh: SLAB_LEG,
            tint: Color::WHITE,
        };
        let at = Transform {
            translation: (x, y + 10.0),
            rotation: 0.0,
            scale: (1.0, floor_at(x) - (y + 10.0)),
        };
        let leg = b.scene.add(Pass::World, None, ROCK_LAYER - 1, leg, at);
        b.scene
            .set_gi(leg, Some(GiNode::none()))
            .expect("a valid GI node");
        b.scene.set_lit(leg, SLAB_LIT);
    }
    for (k, (x0, x1)) in SKYLIGHTS.iter().enumerate() {
        let width = x1 - x0;
        let shaft = Ray {
            length: 640.0,
            widths: (width - 6.0, width * 2.6),
            softness: 0.85,
            color: Color::linear(1.9, 2.15, 2.5, 1.0),
            dust: 0.3,
            dust_scale: 60.0,
            speed: 5.0 + k as f64,
            density: if NATIVE_MEDIA { 0.002 } else { 0.0 },
        };
        let at = Transform {
            translation: ((x0 + x1) / 2.0 - 20.0, ceiling_at(*x0) - 40.0),
            rotation: std::f64::consts::FRAC_PI_2 - 0.12,
            scale: (1.0, 1.0),
        };
        b.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            Visual::Light(Light::Ray(shaft)),
            at,
        );
        // The beam the eye sees: a ray in the air draws additively, so it shows over the open hall
        // where the dust (lit only on the playfield's surfaces) has nothing behind it.
        let beam = Ray {
            color: Color::linear(0.45, 0.50, 0.62, 1.0),
            density: 0.0,
            ..shaft
        };
        b.scene
            .add(Pass::World, None, PROP_LAYER, Visual::Ray(beam), at);
    }
    // Thin shafts through cracks in the hall's roof, slanted as the daylight is, dusty in GI.
    for (k, (x, width)) in [
        (-1850.0, 10.0),
        (-1530.0, 16.0),
        (-1420.0, 8.0),
        (-1110.0, 14.0),
    ]
    .into_iter()
    .enumerate()
    {
        // Each ends at the first surface it meets: a slab's top or the pool.
        let top = ceiling_at(x) - 10.0;
        let (lean, down) = (math::sin(CRACK_LEAN), math::cos(CRACK_LEAN));
        let reach = |surface: f64| (surface - top) / down;
        let length = HALL_SLABS
            .iter()
            .map(|(sx, sy)| (sx, reach(sy - 10.0)))
            .filter(|(sx, t)| (x + t * lean - **sx).abs() < 90.0)
            .map(|(_, t)| t)
            .fold(reach(POOL.2), f64::min);
        let crack = Ray {
            length,
            widths: (width, width * 3.0),
            softness: 0.9,
            color: Color::linear(1.2, 1.35, 1.6, 1.0),
            dust: 0.45,
            dust_scale: 30.0,
            speed: 3.0 + k as f64,
            density: if NATIVE_MEDIA { 0.002 } else { 0.0 },
        };
        let at = Transform {
            translation: (x, top),
            rotation: std::f64::consts::FRAC_PI_2 - CRACK_LEAN,
            scale: (1.0, 1.0),
        };
        b.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            Visual::Light(Light::Ray(crack)),
            at,
        );
        let seen = Ray {
            color: Color::linear(0.22, 0.25, 0.32, 1.0),
            density: 0.0,
            ..crack
        };
        b.scene
            .add(Pass::World, None, PROP_LAYER, Visual::Ray(seen), at);
        // The crack itself: a slit of sky through the ceiling where the beam starts, leaning
        // with it, wholly inside the rock (its bottom above the ceiling's underside across it).
        let bottom = (0..=4)
            .map(|j| ceiling_at(x - width / 2.0 + width * j as f64 / 4.0))
            .fold(f64::MAX, f64::min)
            - 0.5;
        let slit = Visual::Mesh {
            mesh: SKY_PATCH,
            tint: Color::WHITE,
        };
        let slit_at = Transform {
            translation: (x - width / 2.0, bottom),
            rotation: -CRACK_LEAN,
            scale: (width, 0.12),
        };
        let slit = b
            .scene
            .add(Pass::World, None, ROCK_LAYER + 1, slit, slit_at);
        b.scene
            .set_gi(slit, Some(GiNode::none()))
            .expect("a valid GI node");
        b.scene.set_lit(slit, 0.0);
    }
    // Dust motes drifting through the hall, lit by the shafts they cross.
    let motes = Emitter {
        spawn: Spawn::Box {
            size: (900.0, 420.0),
        },
        velocity: (6.0, 4.0),
        spread: 1.2,
        speed_spread: 0.6,
        wobble: (10.0, 0.25),
        life_spread: 0.5,
        size: (4.0, 4.0),
        color: (
            Color::linear(1.0, 0.97, 0.9, 0.0),
            Color::linear(1.0, 0.97, 0.9, 0.0),
        ),
        ..Emitter::new(32, 70.0, 9.0)
    };
    let fade = Emitter {
        color: (
            Color::linear(1.6, 1.55, 1.45, 0.9),
            Color::linear(1.6, 1.55, 1.45, 0.0),
        ),
        ..motes
    };
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Particles(fade),
        Transform::at(SCREENS[0], ceiling_at(SCREENS[0]) + 260.0),
    );
    // The pool: what the eye sees, and a faint medium that dims light crossing it.
    let pool = b.mesh_tinted(
        WATER_LAYER,
        WATER_POOL,
        (0.0, 0.0),
        Color::linear(1.0, 1.0, 1.0, 0.55),
        Some(GiNode::none()),
    );
    // Pale under the daylight: part of its own paint shows wherever GI's light is dim.
    b.scene.set_lit(pool, 0.85);
    // And its surface: the hall mirrored in it, rippling in the daylight.
    b.water(POOL, POOL_WATER);
    // None on the slabs' pedestals, which stand in it.
    let pedestals: Vec<(f64, f64)> = HALL_SLABS
        .iter()
        .map(|(x, _)| (x - SLAB_LEG_HALF - 10.0, x + SLAB_LEG_HALF + 10.0))
        .collect();
    b.water_glints(POOL, 90.0, 300, &pedestals);

    // 2, the colour room: racks of coloured bottles, and the stained glass in the partition.
    let bottle_colors = [
        [1.0, 0.45, 0.1],
        [0.2, 0.85, 0.35],
        [0.25, 0.4, 1.0],
        [0.95, 0.2, 0.25],
        [0.9, 0.8, 0.2],
    ];
    let mut n = 0;
    for (rack, y) in [
        (-580.0, 70.0),
        (-580.0, 128.0),
        (-170.0, 52.0),
        (-170.0, 112.0),
    ] {
        b.mesh(PROP_LAYER, SHELF, (rack, y), None);
        // Brackets under both ends, into the wall.
        for (end, flip) in [(-110.0, 1.0), (110.0, -1.0)] {
            let visual = Visual::Mesh {
                mesh: BRACKET,
                tint: Color::WHITE,
            };
            let at = Transform {
                translation: (rack + end, y),
                rotation: 0.0,
                scale: (flip, 1.0),
            };
            let bracket = b.scene.add(Pass::World, None, PROP_LAYER - 1, visual, at);
            b.scene
                .set_gi(bracket, Some(GiNode::none()))
                .expect("a valid GI node");
        }
        for k in 0..8 {
            // The colours in turn, stepping by 2 so neighbours differ.
            let c = bottle_colors[(2 * n) % bottle_colors.len()];
            n += 1;
            // Each bottle its own height, width and place, from fixed noise.
            let jitter = |seed: u32| noise(n as f64 * 7.3, rack, 1.0, seed) * 2.0 - 1.0;
            // Clear of the brackets' posts at the shelf's ends, which hang into the row below.
            let x = rack - 91.0 + 26.0 * k as f64 + 5.0 * jitter(11);
            let scale = (1.0 + 0.15 * jitter(12), 1.05 + 0.25 * jitter(13));
            let glass = GiNode::occluder(Occlusion::Transmittance)
                .albedo(Color::linear(c[0], c[1], c[2], 1.0));
            let visual = Visual::Mesh {
                mesh: BOTTLE,
                tint: Color::linear(c[0], c[1], c[2], 0.12),
            };
            let at = Transform {
                translation: (x, y - 4.0),
                rotation: 0.0,
                scale,
            };
            let handle = b.scene.add(Pass::World, None, GLASS_LAYER, visual, at);
            b.scene
                .set_gi(handle, Some(glass))
                .expect("a valid GI node");
            // Glass in GI reads as rock inside; it shows its own colour, as backlit glass does.
            b.scene.set_lit(handle, 0.7);
            // A glint on its right shoulder, as the furnace's light catches it.
            let glint = Glint {
                seed: 100 + n as u32,
                ..BOTTLE_GLINT
            };
            let shoulder = Transform::at(x + 5.0 * scale.0, y - 4.0 - 22.0 * scale.1);
            b.scene.add(
                Pass::World,
                None,
                GLASS_LAYER,
                Visual::Glint(glint),
                shoulder,
            );
        }
    }
    for pane in PANES {
        let handle = b.mesh(
            GLASS_LAYER,
            pane,
            (0.0, 0.0),
            Some(GiNode::occluder(Occlusion::Transmittance)),
        );
        b.scene.set_lit(handle, 0.5);
    }
    // The screen as seen: lit from behind by the furnace, so it shows its own colour.
    let screen = b.mesh(
        GLASS_LAYER + 1,
        STAINED_GLASS,
        (0.0, 0.0),
        Some(GiNode::none()),
    );
    b.scene.set_lit(screen, 0.0);

    // A dim lamp over the left rack, so the room's lower left, which the screen's light doesn't
    // reach, isn't crushed to black.
    b.wall_lamp((-575.0, -20.0), Color::linear(0.8, 0.6, 0.35, 1.0));

    // 3, the furnace: its body, its glowing mouth (an emitter), its chimney, embers, a gather of hot
    // glass on a blowpipe, and smoke.
    let middle = (FURNACE.0 + FURNACE.1) / 2.0;
    let base = floor_at(middle);
    // The body is seen, not in GI: from the side its mouth faces the room, so the fire's light
    // spreads out rather than staying shut in the brick.
    let body = b.mesh(
        ROCK_LAYER,
        FURNACE_BODY,
        (middle, base),
        Some(GiNode::none()),
    );
    // Its brick stays dark beside the fire's light, so it reads as a solid mass, outlined.
    b.scene.set_lit(body, 0.0);
    b.scene
        .set_outline(
            body,
            Some(engine_render::halo::Outline::new(
                Color::linear(0.02, 0.01, 0.01, 1.0),
                3.0,
            )),
        )
        .expect("a valid outline");
    let heat = Color::linear(2.4, 1.0, 0.3, 1.0);
    let mouth = b.mesh(
        PROP_LAYER,
        FURNACE_GLOW,
        (middle, base),
        Some(GiNode::emitter(heat)),
    );
    b.scene.set_lit(mouth, 0.0);
    // Soft halos on what glows (the references' lamps and embers carry them).
    b.scene
        .set_glow(
            mouth,
            Some(engine_render::halo::Glow::new(
                Color::glow(1.2, 0.5, 0.12),
                30.0,
            )),
        )
        .expect("a valid glow");
    // The flue, brick seen down to the dome, not in GI.
    let flue = b.mesh(ROCK_LAYER, CHIMNEY, (middle, 0.0), Some(GiNode::none()));
    b.scene.set_lit(flue, 0.5);
    // The fire's light, falling off across the room.
    let furnace_light = PointLight::new(Color::linear(3.2, 2.4, 1.5, 1.0), 650.0, 170.0);
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Light(Light::Point(furnace_light)),
        Transform::at(FURNACE_LIGHT.0, FURNACE_LIGHT.1),
    );
    // A block of glazed tiles beside the furnace: its blue-green bounces onto the wall above it.
    // Coloured bounce: the kiln wall shades the corner behind it from the fire, and the glazed
    // ceiling above, lit over the wall's top, bounces its blue-green into that corner.
    let kiln = b.mesh(
        ROCK_LAYER,
        KILN_WALL,
        (KILN_WALL_AT, floor_at(KILN_WALL_AT)),
        None,
    );
    b.scene.set_lit(kiln, ROCK_LIT);
    // The furnace room has the playfield's own brick wall (owner's choice, Nov 10), so its
    // shadows, occlusion, the smoke's dimming and bounce land on it; it ends at the cistern,
    // whose wall is the back group's, lit across depth.
    b.bricks(
        WALL_LAYER,
        ((SCREEN_WALL.1, CISTERN_PIER_AT.0), (-300.0, 300.0)),
        WALL_BRICK / 2.0,
        Color::linear(0.9, 0.9, 0.9, 1.0),
        |x, _| x > SCREEN_WALL.1 && x < CISTERN_PIER_AT.0,
    );
    let glaze = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
        .albedo(Color::linear(0.05, 0.75, 0.8, 1.0));
    // From above the ceiling's highest underside across it down past its lowest, so it lines
    // the ceiling with no gap (the rock covers what's inside it).
    let under = |k: usize| {
        ceiling_at(GLAZED_CEILING.0 - GLAZED_CEILING.1 + GLAZED_CEILING.1 * k as f64 / 8.0)
    };
    let low = (0..=16).map(under).fold(f64::MIN, f64::max);
    let high = (0..=16).map(under).fold(f64::MAX, f64::min);
    let glazed_at = (GLAZED_CEILING.0, low + 2.0);
    let visual = Visual::Mesh {
        mesh: GLAZE,
        tint: Color::WHITE,
    };
    let at = Transform {
        translation: (glazed_at.0, high - 2.0),
        rotation: 0.0,
        scale: (1.0, (glazed_at.1 + 16.0 - (high - 2.0)) / 16.0),
    };
    let glazed = b.scene.add(Pass::World, None, PROP_LAYER, visual, at);
    b.scene
        .set_gi(glazed, Some(glaze))
        .expect("a valid GI node");
    // Seen as its glaze, not GI's dark rock inside.
    b.scene.set_lit(glazed, 0.8);
    // The side port toward the stained glass, and its glow: the furnace's light that the screen
    // colours.
    let port_base = floor_at(FURNACE.0);
    let port = b.mesh(
        PROP_LAYER,
        FURNACE_PORT,
        (FURNACE.0, port_base),
        Some(GiNode::emitter(heat)),
    );
    b.scene.set_lit(port, 0.0);
    // Tight, so it lights the glass beside it without washing the furnace room's left side.
    let port_light = PointLight::new(Color::linear(2.3, 2.2, 2.4, 1.0), 650.0, 170.0);
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Light(Light::Point(port_light)),
        Transform::at(FURNACE.0 - 12.0, port_base - 87.0),
    );
    // Embers rising from the mouth: glowing particles that light the room through GI.
    let embers = Emitter {
        spawn: Spawn::Line { length: 90.0 },
        velocity: (0.0, -55.0),
        spread: 0.45,
        speed_spread: 0.4,
        gravity: (0.0, -18.0),
        drag: 0.35,
        wobble: (7.0, 0.7),
        life_spread: 0.4,
        size: (6.0, 1.5),
        color: (
            Color::linear(6.0, 2.4, 0.5, 1.0),
            Color::linear(1.2, 0.2, 0.05, 0.0),
        ),
        glow: true,
        gi: 0.6,
        ..Emitter::new(31, 14.0, 2.8)
    };
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Particles(embers),
        Transform::at(middle, FURNACE_MOUTH.1.0 - 6.0),
    );
    let pipe_at = PIPE_AT;
    b.mesh(PROP_LAYER, PIPE, pipe_at, Some(GiNode::none()));
    let stand_at = (pipe_at.0 + PIPE_STAND_AT, pipe_at.1);
    b.mesh(PROP_LAYER, PIPE_STAND, stand_at, Some(GiNode::none()));
    let gather = b.mesh_tinted(
        PROP_LAYER,
        GATHER,
        (pipe_at.0 - 6.0, pipe_at.1),
        Color::linear(3.0, 0.9, 0.15, 1.0),
        Some(GiNode::emitter(Color::linear(9.0, 3.6, 1.0, 1.0))),
    );
    b.scene.set_lit(gather, 0.0);
    b.scene
        .set_glow(
            gather,
            Some(engine_render::halo::Glow::new(
                Color::glow(1.4, 0.45, 0.08),
                22.0,
            )),
        )
        .expect("a valid glow");
    // The gather's heat: a glow round it and a little light on what's near.
    let gather_at = (pipe_at.0 - 6.0, pipe_at.1);
    b.glow(PROP_LAYER, gather_at, 44.0, [1.6, 0.5, 0.07]);
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Light(Light::Point(PointLight::new(
            Color::linear(1.8, 0.8, 0.25, 1.0),
            160.0,
            25.0,
        ))),
        Transform::at(gather_at.0, gather_at.1),
    );
    b.wisp(
        (middle - 30.0, ceiling_at(middle) + 70.0),
        (150.0, 80.0),
        -0.2,
        [0.12, 0.11, 0.10],
        0.75,
    );
    b.wisp(
        (middle + 70.0, ceiling_at(middle) + 40.0),
        (180.0, 70.0),
        0.15,
        [0.11, 0.10, 0.10],
        0.7,
    );

    // 4, the cistern: stones lit from GI's direction (3b-GI M7), the water, and a lantern on a
    // drifting raft, its light reaching the back wall across depth (3b-GI M11).
    for (x, size) in [(1170.0, 80.0), (1300.0, 70.0), (1480.0, 80.0)] {
        b.stone(x, size);
    }
    // A big stone out of the water at the cistern's right end, behind the water's surface: in
    // the air, its normal map shows the lantern's side lit and the far side dark (3b-GI M7).
    b.stone_on(BIG_STONE.0, BIG_STONE.1, CISTERN.2 + 60.0, STONE_LAYER);
    // And one right of where the lantern is at the cistern's hold, its near side toward it.
    b.stone_on(RAFT_STONE.0, RAFT_STONE.1, CISTERN.2 + 36.0, STONE_LAYER);
    // Drips from the cistern's ceiling, streaking as they fall.
    let drips = Emitter {
        spawn: Spawn::Line { length: 800.0 },
        velocity: (0.0, 40.0),
        gravity: (0.0, 420.0),
        life_spread: 0.15,
        size: (2.2, 2.2),
        color: (
            Color::linear(1.1, 1.25, 1.5, 0.85),
            Color::linear(1.1, 1.25, 1.5, 0.6),
        ),
        streak: 0.035,
        ..Emitter::new(33, 7.0, 1.05)
    };
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Particles(drips),
        Transform::at(SCREENS[3], ceiling_at(SCREENS[3]) + 4.0),
    );
    let raft = raft_at(time);
    b.mesh(PROP_LAYER, RAFT, raft, Some(GiNode::none()));
    // On the raft: the lantern's shape reaches 22 below its middle, the raft's top is 6 above its.
    // The pier the lamp hangs on: seen, not in GI, so the lamp's light still reaches the back wall.
    let pier = b.mesh(ROCK_LAYER, CISTERN_PIER, (0.0, 0.0), Some(GiNode::none()));
    // Dark stone: it takes some of the lamp's light, not so much it outshines the lantern.
    b.scene.set_lit(pier, 0.5);
    // A lamp on a bracket on the pier, so the cistern's left side isn't a void: bright enough
    // that its pool shows on the brick through the back wall's haze; the raft's lantern stays the
    // bright source.
    b.wall_lamp((1080.0, 30.0), Color::linear(2.2, 1.6, 0.85, 1.0));
    let lantern_at = (raft.0, raft.1 - 6.0 - 22.0);
    let lantern = b.mesh_tinted(
        PROP_LAYER,
        LANTERN,
        lantern_at,
        Color::linear(6.0, 4.4, 2.0, 1.0),
        Some(GiNode::none()),
    );
    b.scene.set_lit(lantern, 0.0);
    b.scene
        .set_glow(
            lantern,
            Some(engine_render::halo::Glow::new(
                Color::glow(1.3, 0.85, 0.35),
                32.0,
            )),
        )
        .expect("a valid glow");
    let warm = Color::linear(5.0, 3.6, 1.9, 1.0);
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Light(Light::Point(PointLight::new(warm, 480.0, 110.0))),
        Transform::at(lantern_at.0, lantern_at.1),
    );
    b.mesh_tinted(
        WATER_LAYER,
        WATER_CISTERN,
        (0.0, 0.0),
        Color::linear(1.0, 1.0, 1.0, 0.6),
        Some(GiNode::none()),
    );
    // Its surface: darker and stiller than the hall's, the raft's lantern mirrored in it.
    b.water(CISTERN, CISTERN_WATER);
    // None on the raft where it is now, or on the two stones out of the water.
    let clear = [
        (raft.0 - RAFT_HALF - 10.0, raft.0 + RAFT_HALF + 10.0),
        (
            RAFT_STONE.0 - RAFT_STONE.1 / 2.0 - 10.0,
            RAFT_STONE.0 + RAFT_STONE.1 / 2.0 + 10.0,
        ),
        (
            BIG_STONE.0 - BIG_STONE.1 / 2.0 - 10.0,
            BIG_STONE.0 + BIG_STONE.1 / 2.0 + 10.0,
        ),
    ];
    b.water_glints(CISTERN, 130.0, 400, &clear);

    // Light shafts (`docs/spec/shafts.md`): daylight under each skylight and the furnace's glow,
    // in the air on the props' layer, so the chain, the glass and the near pillars cut them and
    // the walls behind don't.
    for (from, to) in SKYLIGHTS {
        let x = (from + to) / 2.0;
        let at = Transform::at(x, ceiling_at(x) + 30.0);
        b.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            Visual::Shaft(DAYLIGHT_SHAFT),
            at,
        );
    }
    let at = Transform::at(FURNACE_LIGHT.0, FURNACE_LIGHT.1);
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        Visual::Shaft(FURNACE_SHAFT),
        at,
    );

    // Near the camera: pillars and hanging chains, dark, between the screens.
    // Clear of each held view's subject. The cistern's stands left of the lantern's whole drift.
    for x in [-2000.0, -800.0, 100.0, 1200.0, 2400.0] {
        b.mesh(NEAR_LAYER, PILLAR, (x * PARALLAX[3], 0.0), None);
    }
    for (x, y) in [
        (-1600.0, -40.0),
        // Between the colour room's two racks, clear of the bottles.
        (-345.0, 70.0),
        (700.0, -170.0),
        (1750.0, 10.0),
    ] {
        b.mesh(NEAR_LAYER, CHAIN, (x * PARALLAX[3], y), None);
    }
    // Fallen and hanging timbers across the near layer, in silhouette, each its own length and
    // angle. The hall's runs out of frame at both ends, across its lower left corner.
    for (x, y, length, angle) in [
        (-1900.0, 40.0, 520.0, 0.6),
        (-1080.0, -420.0, 420.0, 0.5),
        (-120.0, 360.0, 380.0, 0.22),
        (820.0, -400.0, 460.0, -0.6),
        (1660.0, 380.0, 560.0, 0.3),
    ] {
        let visual = Visual::Mesh {
            mesh: BEAM,
            tint: Color::WHITE,
        };
        let at = Transform {
            translation: (x * PARALLAX[3], y),
            rotation: angle,
            scale: (length, 1.0),
        };
        b.scene.add(Pass::World, None, NEAR_LAYER, visual, at);
    }
    scene
}
