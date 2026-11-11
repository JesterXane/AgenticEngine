//! 3b-C's gate scene (`DECISIONS.md`, "3b-C gate"): art generated through the asset pipeline and
//! reduced to true pixel art (`cargo xtask gen-pixel-art`), drawn from one nearest-sampled atlas
//! under a camera that scrolls by fractions of an art pixel. World units are art pixels; y is
//! down. At a whole scale every device pixel should be one of the art's palette colours; at 4.5x,
//! sharp-bilinear blends only along texel edges.

pub mod host;

use engine_core::math::sin;
use engine_render::atlas::{AtlasBuilder, Sampling};
use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::{AtlasHandle, Renderer};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;

/// The logical view, in art pixels: 16:9. 1920 by 1080 is 7.5 times it, so a 1080p window
/// draws it at 7x with bars.
pub const VIEW: (f64, f64) = (256.0, 144.0);
/// The step, 60 a second.
pub const STEP: f64 = 1.0 / 60.0;

/// The art, by texture id, with its size in art pixels.
pub const BACKDROP: (TextureId, (f64, f64)) = (TextureId(1), (336.0, 192.0));
pub const WALL: (TextureId, (f64, f64)) = (TextureId(2), (64.0, 64.0));
pub const LANTERN: (TextureId, (f64, f64)) = (TextureId(3), (18.0, 81.0));
pub const LAMPLIGHTER: (TextureId, (f64, f64)) = (TextureId(4), (67.0, 67.0));

/// The wall's top, where the figure and the lanterns stand.
pub const GROUND: f64 = 24.0;
/// How far the camera pans each way from the middle, in art pixels.
pub const REACH: f64 = 150.0;
/// One pan there and back, in seconds.
pub const PERIOD: f64 = 20.0;
/// How much of the camera's travel the backdrop follows: 0.75 makes it move a quarter as fast as
/// the wall on screen, so it reads as far off. Its 336 pixels cover the view while the camera
/// stays within (336 - 256) / 2 / (1 - 0.75) = 160 of the middle.
pub const PARALLAX: f64 = 0.75;
/// Where the lanterns stand along the wall, and the figure beside the middle one.
pub const LANTERNS: [f64; 3] = [-120.0, 20.0, 140.0];
pub const FIGURE: f64 = -30.0;
/// Where the backdrop's bottom sits: its height below the view's top, so its top band (the
/// night sky's darkest, starry rows) is in view and its bottom is behind the wall.
pub const BACKDROP_BASE: f64 = BACKDROP.1.1 - VIEW.1 / 2.0;
/// Where the wall's tiles run, left edge first: wide enough for the view at either end of the pan.
pub const WALL_FROM: f64 = -320.0;
pub const WALL_TILES: usize = 11;

const ART: [(TextureId, &[u8]); 4] = [
    (BACKDROP.0, include_bytes!("../assets/night-town.png")),
    (WALL.0, include_bytes!("../assets/stone-wall.png")),
    (LANTERN.0, include_bytes!("../assets/street-lantern.png")),
    (LAMPLIGHTER.0, include_bytes!("../assets/lamplighter.png")),
];

/// The shared palette the art was reduced to, as straight sRGB.
pub fn palette() -> Result<Vec<[u8; 3]>, String> {
    let image = Image::decode_png(include_bytes!("../assets/palette.png"))?;
    Ok(image
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect())
}

/// Turns HDR off and loads the art as one nearest-sampled atlas without mips (`DECISIONS.md`,
/// "3b-C step 1"). HDR's `Rg11b10Ufloat` scene target can't hold every 8-bit colour, so exact
/// pixel art renders SDR (`DECISIONS.md`, "3b-C gate, exact colour"). Returns the atlas.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<AtlasHandle, String> {
    renderer.set_hdr(gpu, false)?;
    let mut atlas = AtlasBuilder::new(0);
    atlas.set_sampling(Sampling::Nearest);
    for (id, bytes) in ART {
        atlas.add(id, Image::decode_png(bytes)?);
    }
    renderer.load_atlas(gpu, &atlas)
}

/// The camera's x at `time`: a slow pan there and back, which passes through fractional
/// positions every frame.
pub fn camera_at(time: f64) -> f64 {
    REACH * sin(time * std::f64::consts::TAU / PERIOD)
}

fn sprite((texture, size): (TextureId, (f64, f64)), anchor: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: size.0,
            height: size.1,
        },
        size,
        anchor,
        tint: Color::WHITE,
    })
}

fn at(x: f64, y: f64) -> Transform {
    Transform {
        translation: (x, y),
        rotation: 0.0,
        scale: (1.0, 1.0),
    }
}

/// The scene with the camera at `camera` (its x; it looks at the wall's height 0).
pub fn scene(camera: f64) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((camera, 0.0), 1.0));
    // Pixel art keeps its colours: no tone mapping and no dither, so the 8-bit frame skips the
    // final pass and every texel lands as painted.
    scene
        .set_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .expect("a valid finish");
    // The backdrop's top meets the view's, so its starry band shows; its bottom hides behind the wall.
    scene.add(
        Pass::World,
        None,
        0,
        sprite(BACKDROP, (0.5, 1.0)),
        at(camera * PARALLAX, BACKDROP_BASE),
    );
    for k in 0..WALL_TILES {
        let x = WALL_FROM + k as f64 * WALL.1.0;
        scene.add(
            Pass::World,
            None,
            1,
            sprite(WALL, (0.0, 0.0)),
            at(x, GROUND),
        );
    }
    for x in LANTERNS {
        scene.add(
            Pass::World,
            None,
            2,
            sprite(LANTERN, (0.5, 1.0)),
            at(x, GROUND),
        );
    }
    scene.add(
        Pass::World,
        None,
        3,
        sprite(LAMPLIGHTER, (0.5, 1.0)),
        at(FIGURE, GROUND),
    );
    scene
}
