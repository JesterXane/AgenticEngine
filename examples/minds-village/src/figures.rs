//! The showcase's four villager figures, drawn in code: a man, a woman, a child and an elder
//! (`DECISIONS.md`, "Living Minds showcase art, the follow-ups"). They are the code-drawn half
//! of the showcase's art, and go through the asset pipeline's code route: `art/recipes/figure/`
//! holds a recipe for each, and `tests/figure_records.rs` hands their renders to the pipeline.
//!
//! Each is a small cut-out of flat shapes in light tones from the game's palette with a dark ink
//! line round every shape, so the showcase can tint it by its villager's fear. A recipe's seed
//! gives its villager a slightly different build.
//!
//! The player's figure, a traveller in a hooded cloak with a satchel and a staff, is drawn the
//! same way in darker, warmer tones, in four facings with a walk cycle of four frames
//! ([`draw_traveller`]; `DECISIONS.md`, Nov 16, "map build 8, the player's figure").
//!
//! Every shape, proportion and colour choice here is the builder's.

use engine_render::image::Image;

use crate::sim::Figure;

/// A figure's picture, in texels. The showcase draws it at half this size.
pub const FIGURE_SIZE: (u32, u32) = (64, 96);
/// The row a figure's feet stand on.
pub const FOOT_LINE: u32 = 92;

/// The ink line's width, in texels.
const INK_WIDTH: f64 = 1.6;
/// Samples a texel each way, for a smooth edge.
const SAMPLES: u32 = 3;

// Tones from the game's palette (`art/bible.toml`).
const INK: [u8; 3] = [0x3f, 0x2b, 0x22];
const CREAM: [u8; 3] = [0xf5, 0xef, 0xdb];
const PALE_BUFF: [u8; 3] = [0xe6, 0xd3, 0xb6];
const FAWN: [u8; 3] = [0xc7, 0xb6, 0x9f];
const TAUPE: [u8; 3] = [0x80, 0x6f, 0x5e];
// The traveller's darker, warmer tones, from the same palette.
const DEEP_RUSSET: [u8; 3] = [0x6e, 0x2c, 0x15];
const BURNT_SIENNA: [u8; 3] = [0x97, 0x4a, 0x24];
const GREY_BARK: [u8; 3] = [0x5b, 0x4f, 0x43];
const IRON_SHADOW: [u8; 3] = [0x22, 0x13, 0x0f];
const TAWNY: [u8; 3] = [0xd7, 0x9b, 0x5c];

/// How many frames each facing's walk has (`DECISIONS.md`, Nov 16: four, mine): a stride, the
/// passing, the other stride and the passing again.
pub const WALK_FRAMES: usize = 4;

/// How long each frame of the walk is shown, in game seconds: a cycle is half a second, a tile at
/// the walking pace.
pub const STEP_SECONDS: f64 = 0.125;

/// The way the player's figure faces. The sheet holds a row for each, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    /// Toward the viewer, down the map.
    South,
    North,
    West,
    East,
}

impl Facing {
    pub const ALL: [Facing; 4] = [Facing::South, Facing::North, Facing::West, Facing::East];

    /// Its row on the sheet.
    pub fn row(self) -> u32 {
        match self {
            Facing::South => 0,
            Facing::North => 1,
            Facing::West => 2,
            Facing::East => 3,
        }
    }
}

/// The facing a way of walking shows: the larger part of the way wins, a tie going north or
/// south; standing still faces south.
pub fn facing_of((x, y): (f32, f32)) -> Facing {
    if x.abs() > y.abs() {
        if x < 0.0 { Facing::West } else { Facing::East }
    } else if y < 0.0 {
        Facing::North
    } else {
        Facing::South
    }
}

/// The frame of the walk to show after `walking` game seconds of walking, or the passing frame
/// for one standing still (`None`).
pub fn walk_frame(walking: Option<f64>) -> usize {
    match walking {
        Some(seconds) if seconds.is_finite() && seconds >= 0.0 => {
            (seconds / STEP_SECONDS).floor() as usize % WALK_FRAMES
        }
        _ => 1,
    }
}

/// A flat shape. Points are across from the figure's middle and up from its feet.
#[derive(Clone, Copy)]
enum Shape {
    Ellipse {
        middle: (f64, f64),
        radius: (f64, f64),
    },
    /// Four corners, in order round the shape.
    Quad([(f64, f64); 4]),
}

/// How a figure's build varies with its seed.
struct Build {
    /// Its height, about 1.
    tall: f64,
    /// Its width, about 1.
    broad: f64,
    /// How far its head leans across from its feet, in texels.
    lean: f64,
    /// A little more or less of whatever each figure has most of: a hat's crown, a skirt's hem.
    more: f64,
    /// How far apart it stands.
    stance: f64,
}

/// SplitMix64, to turn a seed into a build.
fn next(state: &mut u64) -> f64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    // From -1 to 1.
    (z >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
}

impl Build {
    fn of(seed: u64) -> Build {
        let mut state = seed;
        Build {
            tall: 1.0 + 0.04 * next(&mut state),
            broad: 1.0 + 0.08 * next(&mut state),
            lean: 1.5 * next(&mut state),
            more: next(&mut state),
            stance: next(&mut state),
        }
    }

    /// A point across and up, as a place in the picture.
    fn place(&self, (across, up): (f64, f64)) -> (f64, f64) {
        (
            f64::from(FIGURE_SIZE.0) / 2.0 + across * self.broad + self.lean * up / 80.0,
            f64::from(FOOT_LINE) - up * self.tall,
        )
    }
}

/// How far a point is outside a shape, in texels: nothing or less inside it.
fn outside(shape: &Shape, build: &Build, (x, y): (f64, f64)) -> f64 {
    match *shape {
        Shape::Ellipse { middle, radius } => {
            let (cx, cy) = build.place(middle);
            let (rx, ry) = (radius.0 * build.broad, radius.1 * build.tall);
            let (dx, dy) = ((x - cx) / rx, (y - cy) / ry);
            ((dx * dx + dy * dy).sqrt() - 1.0) * rx.min(ry)
        }
        Shape::Quad(corners) => {
            let placed = corners.map(|corner| build.place(corner));
            // Which way round the corners go decides which side of an edge is out.
            let mut twice_area = 0.0;
            for at in 0..4 {
                let (a, b) = (placed[at], placed[(at + 1) % 4]);
                twice_area += a.0 * b.1 - b.0 * a.1;
            }
            let turn = if twice_area < 0.0 { -1.0 } else { 1.0 };
            let mut furthest = f64::NEG_INFINITY;
            for at in 0..4 {
                let (a, b) = (placed[at], placed[(at + 1) % 4]);
                let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                let length = (ex * ex + ey * ey).sqrt().max(1.0e-9);
                let out = turn * ((x - a.0) * ey - (y - a.1) * ex) / length;
                furthest = furthest.max(out);
            }
            furthest
        }
    }
}

fn quad(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> Shape {
    Shape::Quad([a, b, c, d])
}

fn ellipse(middle: (f64, f64), radius: (f64, f64)) -> Shape {
    Shape::Ellipse { middle, radius }
}

/// A figure's shapes, the ones behind first, each with its colour.
fn parts(figure: Figure, build: &Build) -> Vec<(Shape, [u8; 3])> {
    let (more, stance) = (build.more, build.stance);
    match figure {
        Figure::Man => {
            let apart = 1.0 + 0.8 * stance;
            let crown = 82.0 + 1.5 * more;
            vec![
                // Breeches and hose.
                (
                    quad(
                        (-8.0 - apart, 0.0),
                        (-2.0 - apart, 0.0),
                        (-1.0, 34.0),
                        (-9.0, 34.0),
                    ),
                    FAWN,
                ),
                (
                    quad(
                        (2.0 + apart, 0.0),
                        (8.0 + apart, 0.0),
                        (9.0, 34.0),
                        (1.0, 34.0),
                    ),
                    FAWN,
                ),
                // Sleeves, then the doublet over them.
                (
                    quad((-14.0, 36.0), (-10.5, 36.0), (-9.0, 59.0), (-13.0, 57.0)),
                    CREAM,
                ),
                (
                    quad((10.5, 36.0), (14.0, 36.0), (13.0, 57.0), (9.0, 59.0)),
                    CREAM,
                ),
                (
                    quad((-11.0, 28.0), (11.0, 28.0), (10.0, 60.0), (-10.0, 60.0)),
                    PALE_BUFF,
                ),
                (ellipse((0.0, 67.0), (6.5, 7.0)), PALE_BUFF),
                // A tall-crowned hat.
                (
                    quad((-6.0, 73.0), (6.0, 73.0), (4.5, crown), (-4.5, crown)),
                    TAUPE,
                ),
                (ellipse((0.0, 73.5), (11.0, 2.2)), TAUPE),
            ]
        }
        Figure::Woman => {
            let hem = 15.0 + 1.5 * more;
            vec![
                (ellipse((-4.0 - stance, 1.5), (3.5, 1.8)), TAUPE),
                (ellipse((4.0 + stance, 1.5), (3.5, 1.8)), TAUPE),
                (
                    quad((-hem, 2.0), (hem, 2.0), (8.0, 44.0), (-8.0, 44.0)),
                    FAWN,
                ),
                (
                    quad((-8.0, 6.0), (8.0, 6.0), (5.0, 43.0), (-5.0, 43.0)),
                    CREAM,
                ),
                (
                    quad((-13.0, 38.0), (-9.5, 38.0), (-8.0, 58.0), (-12.0, 56.0)),
                    CREAM,
                ),
                (
                    quad((9.5, 38.0), (13.0, 38.0), (12.0, 56.0), (8.0, 58.0)),
                    CREAM,
                ),
                (
                    quad((-8.0, 44.0), (8.0, 44.0), (9.0, 59.0), (-9.0, 59.0)),
                    PALE_BUFF,
                ),
                // A coif behind the face.
                (ellipse((0.0, 68.5), (8.5, 8.5)), CREAM),
                (ellipse((0.0, 66.0), (6.0, 6.5)), PALE_BUFF),
            ]
        }
        Figure::Child => {
            let apart = 0.5 + 0.6 * stance;
            let cap = 3.5 + 0.6 * more;
            vec![
                (
                    quad(
                        (-6.0 - apart, 0.0),
                        (-1.5 - apart, 0.0),
                        (-1.0, 20.0),
                        (-6.5, 20.0),
                    ),
                    FAWN,
                ),
                (
                    quad(
                        (1.5 + apart, 0.0),
                        (6.0 + apart, 0.0),
                        (6.5, 20.0),
                        (1.0, 20.0),
                    ),
                    FAWN,
                ),
                (
                    quad((-12.0, 28.0), (-9.0, 28.0), (-7.5, 44.0), (-11.0, 42.0)),
                    CREAM,
                ),
                (
                    quad((9.0, 28.0), (12.0, 28.0), (11.0, 42.0), (7.5, 44.0)),
                    CREAM,
                ),
                // A smock.
                (
                    quad((-10.5, 15.0), (10.5, 15.0), (8.0, 45.0), (-8.0, 45.0)),
                    CREAM,
                ),
                (ellipse((0.0, 53.0), (7.0, 7.5)), PALE_BUFF),
                (ellipse((0.0, 58.5), (7.5, cap)), FAWN),
            ]
        }
        Figure::Elder => {
            let stoop = 5.0 + 1.0 * more;
            vec![
                // A staff, held out in front.
                (
                    quad((14.5, 0.0), (17.5, 0.0), (18.0, 60.0), (15.0, 60.0)),
                    FAWN,
                ),
                (ellipse((-4.0 - stance, 1.5), (3.5, 1.8)), TAUPE),
                (ellipse((3.0 + stance, 1.5), (3.5, 1.8)), TAUPE),
                // A long coat, the back bent forward.
                (
                    quad(
                        (-11.0, 3.0),
                        (10.0, 3.0),
                        (stoop + 5.0, 55.0),
                        (stoop - 10.0, 52.0),
                    ),
                    FAWN,
                ),
                // The arm that holds the staff.
                (
                    quad(
                        (stoop + 2.0, 49.0),
                        (stoop + 5.0, 52.0),
                        (17.5, 42.0),
                        (15.5, 38.5),
                    ),
                    CREAM,
                ),
                (ellipse((stoop + 2.0, 60.0), (6.5, 7.0)), PALE_BUFF),
                (
                    quad(
                        (stoop - 3.5, 66.0),
                        (stoop + 7.5, 66.0),
                        (stoop + 6.0, 72.0),
                        (stoop - 2.0, 72.0),
                    ),
                    TAUPE,
                ),
                (ellipse((stoop + 2.0, 66.3), (10.0, 2.0)), TAUPE),
            ]
        }
    }
}

/// A figure's shadow: its shape, spread and softened, in black, the same size as its picture.
/// The showcase draws it behind the figure so a pale figure reads on a pale picture
/// (`DECISIONS.md`, "Living Minds showcase, figures that read on the pictures").
pub fn shadow(figure: &Image) -> Image {
    /// How far the shadow spreads past the figure, in texels.
    const SPREAD: i64 = 7;
    let (width, height) = figure.size();
    let alpha = |x: i64, y: i64| -> u32 {
        if x < 0 || y < 0 || x >= i64::from(width) || y >= i64::from(height) {
            0
        } else {
            u32::from(figure.rgba()[((y as u32 * width + x as u32) * 4 + 3) as usize])
        }
    };
    // Two passes of a box blur, across then down, are close to a soft round one.
    let span = (2 * SPREAD + 1) as u32;
    let mut across = vec![0_u32; (width * height) as usize];
    for y in 0..i64::from(height) {
        for x in 0..i64::from(width) {
            let sum: u32 = (-SPREAD..=SPREAD).map(|dx| alpha(x + dx, y)).sum();
            across[(y as u32 * width + x as u32) as usize] = sum / span;
        }
    }
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..i64::from(height) {
        for x in 0..i64::from(width) {
            let sum: u32 = (-SPREAD..=SPREAD)
                .map(|dy| {
                    let row = y + dy;
                    if row < 0 || row >= i64::from(height) {
                        0
                    } else {
                        across[(row as u32 * width + x as u32) as usize]
                    }
                })
                .sum();
            // Twice the blurred shape, so it is solid under the figure and fades past its edge.
            let soft = (2 * sum / span).min(255);
            rgba.extend_from_slice(&[0, 0, 0, soft as u8]);
        }
    }
    Image::new((width, height), rgba).expect("a shadow has its figure's pixels")
}

/// Draws a figure with a recipe's seed: the same seed, the same picture.
pub fn draw(figure: Figure, seed: u64) -> Image {
    let build = Build::of(seed);
    let parts = parts(figure, &build);
    paint(&parts, &build)
}

/// The traveller's shapes facing south, north or west (east is west turned over), at frame
/// `step` of the walk, the ones behind first.
fn traveller_parts(facing: Facing, step: usize, build: &Build) -> Vec<(Shape, [u8; 3])> {
    // The passing frames lift the body over the leg.
    let lift = if step % 2 == 1 { 2.5 } else { 0.0 };
    let hem = 14.0 - 1.5 * build.more;
    let up = |(x, y): (f64, f64)| (x, y + lift);
    let mut shapes = Vec::new();
    match facing {
        Facing::South | Facing::North => {
            let front = facing == Facing::South;
            // The staff on the traveller's right: the viewer's left from the front.
            let side = if front { -1.0 } else { 1.0 };
            shapes.push((
                quad(
                    up((side * 17.5, -lift)),
                    up((side * 14.5, -lift)),
                    up((side * 14.5, 74.0)),
                    up((side * 17.5, 74.0)),
                ),
                TAWNY,
            ));
            // The legs below the hem; a stride lifts one foot.
            for (across, raised) in [(-5.0, step == 0), (5.0, step == 2)] {
                let foot = if raised { 3.0 } else { 0.0 };
                shapes.push((
                    quad(
                        (across - 3.0, foot + 1.0),
                        (across + 3.0, foot + 1.0),
                        (across + 2.5, 22.0 + lift),
                        (across - 2.5, 22.0 + lift),
                    ),
                    GREY_BARK,
                ));
                shapes.push((ellipse((across, foot + 1.8), (4.0, 2.2)), GREY_BARK));
            }
            // The cloak, from the shoulders to the hem.
            shapes.push((
                quad(
                    up((-14.0, hem)),
                    up((14.0, hem)),
                    up((11.0, 62.0)),
                    up((-11.0, 62.0)),
                ),
                DEEP_RUSSET,
            ));
            if front {
                // The tunic where the cloak falls open, the satchel's strap and the satchel.
                shapes.push((
                    quad(
                        up((-4.0, hem + 2.0)),
                        up((4.0, hem + 2.0)),
                        up((3.0, 58.0)),
                        up((-3.0, 58.0)),
                    ),
                    BURNT_SIENNA,
                ));
                shapes.push((
                    quad(
                        up((7.0, 62.0)),
                        up((10.0, 60.0)),
                        up((-7.0, 34.0)),
                        up((-10.0, 36.0)),
                    ),
                    TAUPE,
                ));
                shapes.push((
                    quad(
                        up((-15.0, 25.0)),
                        up((-5.0, 25.0)),
                        up((-5.0, 37.0)),
                        up((-15.0, 37.0)),
                    ),
                    TAUPE,
                ));
                // The hand on the staff, the hood and the face in it.
                shapes.push((ellipse(up((-16.0, 44.0)), (3.0, 3.0)), PALE_BUFF));
                shapes.push((ellipse(up((0.0, 69.0)), (10.0, 10.5)), DEEP_RUSSET));
                shapes.push((ellipse(up((0.0, 66.5)), (5.5, 6.0)), PALE_BUFF));
            } else {
                // The satchel's strap across the back, and the hood's point down it.
                shapes.push((
                    quad(
                        up((-7.0, 62.0)),
                        up((-10.0, 60.0)),
                        up((7.0, 34.0)),
                        up((10.0, 36.0)),
                    ),
                    TAUPE,
                ));
                shapes.push((ellipse(up((16.0, 44.0)), (3.0, 3.0)), PALE_BUFF));
                shapes.push((
                    quad(
                        up((-4.0, 61.0)),
                        up((4.0, 61.0)),
                        up((1.5, 50.0)),
                        up((-1.5, 50.0)),
                    ),
                    BURNT_SIENNA,
                ));
                shapes.push((ellipse(up((0.0, 69.0)), (10.0, 10.5)), DEEP_RUSSET));
            }
        }
        Facing::West | Facing::East => {
            // Walking left. The far leg is the darker; a stride sets the feet apart.
            let (near, far) = match step {
                0 => (-10.0, 9.0),
                1 => (-2.0, 1.0),
                2 => (9.0, -10.0),
                _ => (1.0, -2.0),
            };
            for (foot, colour) in [(far, IRON_SHADOW), (near, GREY_BARK)] {
                shapes.push((
                    quad(
                        (foot - 3.0, 1.0),
                        (foot + 3.0, 1.0),
                        (2.5, 22.0 + lift),
                        (-2.5, 22.0 + lift),
                    ),
                    colour,
                ));
                shapes.push((ellipse((foot - 1.0, 1.8), (4.5, 2.2)), colour));
            }
            // The satchel at the hip behind, the cloak flaring back, the hood and a face.
            shapes.push((
                quad(
                    up((5.0, 25.0)),
                    up((14.0, 25.0)),
                    up((14.0, 37.0)),
                    up((5.0, 37.0)),
                ),
                TAUPE,
            ));
            shapes.push((
                quad(
                    up((-9.0, hem)),
                    up((12.0, hem)),
                    up((7.0, 62.0)),
                    up((-6.0, 62.0)),
                ),
                DEEP_RUSSET,
            ));
            shapes.push((ellipse(up((-1.0, 69.0)), (8.0, 10.0)), DEEP_RUSSET));
            shapes.push((ellipse(up((-6.0, 66.0)), (3.0, 5.0)), PALE_BUFF));
            // The staff held out in front of the face, leaning forward, and the hand on it.
            shapes.push((
                quad(
                    up((-10.5, -lift)),
                    up((-7.5, -lift)),
                    up((-11.5, 74.0)),
                    up((-14.5, 74.0)),
                ),
                TAWNY,
            ));
            shapes.push((ellipse(up((-11.4, 44.0)), (3.0, 3.0)), PALE_BUFF));
        }
    }
    shapes
}

/// Draws the player's figure with a recipe's seed: a sheet of every facing's walk, a row a facing
/// (in [`Facing::ALL`]'s order) and a column a frame, each frame [`FIGURE_SIZE`]. The same seed,
/// the same sheet.
pub fn draw_traveller(seed: u64) -> Image {
    let build = Build {
        // No lean, so the left turned over is the right.
        lean: 0.0,
        ..Build::of(seed)
    };
    let (width, height) = FIGURE_SIZE;
    let columns = WALK_FRAMES as u32;
    let sheet_width = width * columns;
    let mut rgba = vec![0_u8; (sheet_width * height * 4 * 4) as usize];
    for facing in Facing::ALL {
        for step in 0..WALK_FRAMES {
            let drawn = if facing == Facing::East {
                Facing::West
            } else {
                facing
            };
            let frame = paint(&traveller_parts(drawn, step, &build), &build);
            for y in 0..height {
                for x in 0..width {
                    let from_x = if facing == Facing::East {
                        width - 1 - x
                    } else {
                        x
                    };
                    let from = ((y * width + from_x) * 4) as usize;
                    let to_x = step as u32 * width + x;
                    let to_y = facing.row() * height + y;
                    let to = ((to_y * sheet_width + to_x) * 4) as usize;
                    rgba[to..to + 4].copy_from_slice(&frame.rgba()[from..from + 4]);
                }
            }
        }
    }
    Image::new((sheet_width, height * 4), rgba).expect("a sheet has its frames' pixels")
}

/// One frame of the traveller's sheet: `facing`, at frame `step` of the walk.
pub fn traveller_frame(sheet: &Image, facing: Facing, step: usize) -> Image {
    let (width, height) = FIGURE_SIZE;
    let sheet_width = sheet.size().0;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let row = facing.row() * height + y;
        let from = ((row * sheet_width + (step % WALK_FRAMES) as u32 * width) * 4) as usize;
        rgba.extend_from_slice(&sheet.rgba()[from..from + (width * 4) as usize]);
    }
    Image::new(FIGURE_SIZE, rgba).expect("a frame has its size's pixels")
}

/// Paints shapes, the ones behind first, each with its ink line, into a figure-sized picture.
fn paint(parts: &[(Shape, [u8; 3])], build: &Build) -> Image {
    let (width, height) = FIGURE_SIZE;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let (mut sum, mut hits) = ([0_u32; 3], 0_u32);
            for sub_y in 0..SAMPLES {
                for sub_x in 0..SAMPLES {
                    let at = (
                        f64::from(x) + (f64::from(sub_x) + 0.5) / f64::from(SAMPLES),
                        f64::from(y) + (f64::from(sub_y) + 0.5) / f64::from(SAMPLES),
                    );
                    // The shape in front wins: its colour inside it, ink just outside it.
                    let colour = parts.iter().rev().find_map(|(shape, fill)| {
                        let out = outside(shape, build, at);
                        if out <= 0.0 {
                            Some(*fill)
                        } else if out <= INK_WIDTH {
                            Some(INK)
                        } else {
                            None
                        }
                    });
                    if let Some(colour) = colour {
                        for (total, part) in sum.iter_mut().zip(colour) {
                            *total += u32::from(part);
                        }
                        hits += 1;
                    }
                }
            }
            if hits == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let alpha = hits * 255 / (SAMPLES * SAMPLES);
                rgba.extend_from_slice(&[
                    (sum[0] / hits) as u8,
                    (sum[1] / hits) as u8,
                    (sum[2] / hits) as u8,
                    alpha as u8,
                ]);
            }
        }
    }
    Image::new(FIGURE_SIZE, rgba).expect("a figure's picture has its size's pixels")
}
