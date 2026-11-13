//! How the sample game looks (`DECISIONS.md`, "Sample game drawn"), all made in code: an atlas
//! with a stone tile and an exit door, the player, enemies and sparks as shapes, and a HUD and
//! banners in the baked Noto Sans.
//!
//! The [`Render`] state is a resource of the game's world, outside its hash. The `render_sync`
//! system, last in every scene's phases, keeps its scene in step with the simulation: tiles
//! once, then the entities through `engine-extract` (a node made, moved or removed only when
//! something changed), the player blinking while safe, the view from the camera, and the HUD and
//! banner texts picked by id. Every string the
//! game can show is registered at [`load`], since the renderer only reaches the game there.

use crate::{
    ENEMY_SIZE, Level, Lives, PLAYER_SIZE, Player, SPARK_SIZE, Safe, Sc, Score, TILE, VIEW,
};
use engine_core::camera::Camera;
use engine_core::scene::SceneStack;
use engine_ecs::entity::Entity;
use engine_ecs::query::{QueryState, With};
use engine_ecs::world::World;
use engine_extract::{Drawn, Extraction};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::NodeId;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape, Spread, Stop, Stroke};
use engine_render::text::{Font, FontId, Outline, TextSpec};
use engine_render::transform::Transform;

/// The sky behind everything.
pub const CLEAR: Color = Color {
    r: 0.021,
    g: 0.045,
    b: 0.127,
    a: 1.0,
};

pub const STONE: TextureId = TextureId(1);
pub const EXIT: TextureId = TextureId(2);
pub const PLAYER_MESH: MeshId = MeshId(1);
pub const ENEMY_MESH: MeshId = MeshId(2);
pub const SPARK_MESH: MeshId = MeshId(3);
/// The talking sign and its dialogue box (3d step 10c, [`crate::talk`]).
pub const SIGN_MESH: MeshId = MeshId(4);
pub const PANEL_MESH: MeshId = MeshId(5);
pub const SIGN_SIZE: (f64, f64) = (16.0, 20.0);
pub const PANEL_SIZE: (f64, f64) = (VIEW.0 - 16.0, 44.0);
pub const FONT: FontId = FontId(0);
/// `SCORE_TEXT + n` reads "sparks n"; `LIVES_TEXT + n` reads "lives n".
pub const SCORE_TEXT: u32 = 100;
pub const LIVES_TEXT: u32 = 200;
pub const BANNER_PAUSED: u32 = 300;
pub const BANNER_WIN: u32 = 301;
pub const BANNER_OVER: u32 = 302;
/// The highest score and lives the HUD has texts for.
const MOST: u32 = 9;

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

fn srgb(r: u8, g: u8, b: u8) -> Color {
    Color::srgb8(r, g, b, 255)
}

/// Layers: tiles, sparks, enemies, the player; the HUD and banner in the screen pass.
const TILES: i32 = 0;
pub(crate) const SPARKS: i32 = 1;
pub(crate) const ENEMIES: i32 = 2;
pub(crate) const HERO: i32 = 3;

/// The render nodes for the game: its scene, and the extraction that keeps its entities' nodes.
#[derive(Debug, Default)]
pub struct Render {
    pub scene: Scene,
    extraction: Option<Extraction>,
    /// Score, lives and banner nodes, once made.
    hud: Option<[NodeId; 3]>,
    player_visible: bool,
}

impl Render {
    /// Whether the player shows this step (it blinks while safe after a hit).
    pub fn player_visible(&self) -> bool {
        self.player_visible
    }
}

pub(crate) fn mesh(id: MeshId) -> Visual {
    Visual::Mesh {
        mesh: id,
        tint: Color::WHITE,
    }
}

fn text(id: u32) -> Visual {
    Visual::Text {
        text: TextId(id),
        tint: Color::WHITE,
    }
}

fn tile(texture: TextureId) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: TILE,
            height: TILE,
        },
        size: (TILE, TILE),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

/// Makes the tiles and HUD on the first step.
fn build(render: &mut Render, level: &Level, camera: &Camera) -> [NodeId; 3] {
    let scene = &mut render.scene;
    for y in 0..level.height {
        for x in 0..level.width {
            let at = Transform::at(x as f64 * TILE, y as f64 * TILE);
            if level.solid(x as i64, y as i64) {
                scene.add(Pass::World, None, TILES, tile(STONE), at);
            } else if level.is_exit(x, y) {
                scene.add(Pass::World, None, TILES, tile(EXIT), at);
            }
        }
    }
    let score = scene.add(
        Pass::Screen,
        None,
        0,
        text(SCORE_TEXT),
        Transform::at(6.0, 4.0),
    );
    let lives = scene.add(
        Pass::Screen,
        None,
        0,
        text(LIVES_TEXT),
        Transform::at(VIEW.0 - 6.0, 4.0),
    );
    let banner = scene.add(
        Pass::Screen,
        None,
        1,
        text(BANNER_PAUSED),
        Transform::at(VIEW.0 / 2.0, VIEW.1 / 2.0),
    );
    scene.set_visible(banner, false);
    render.scene.teleport_view(View::from_camera(camera));
    [score, lives, banner]
}

/// The player's entity.
fn player_of(world: &mut World) -> Option<Entity> {
    let mut query = QueryState::<Entity, With<Player>>::new(world);
    let mut found = None;
    query.for_each(world, |e| found = Some(e));
    found
}

/// Last in every scene's phases: brings the scene up to date with this step. An exclusive system:
/// it reads the world and writes the render nodes, the entities' through extraction.
pub(crate) fn render_sync(world: &mut World) {
    let mut render = world
        .remove_resource::<Render>()
        .expect("the render nodes are a resource");
    render.scene.begin_step();
    let camera = world.resource::<Camera>().expect("the camera").clone();
    let hud = match render.hud {
        Some(hud) => {
            render.scene.set_view(View::from_camera(&camera));
            hud
        }
        None => {
            let level = world.resource::<Level>().expect("the level");
            let hud = build(&mut render, level, &camera);
            render.hud = Some(hud);
            hud
        }
    };
    // Blink five times a second of scaled time while safe; Drawn changes only on a flip.
    let safe = world.resource::<Safe>().and_then(|s| s.0.as_ref());
    render.player_visible = safe.is_none_or(|safe| (safe.total() * 10.0).floor() as i64 % 2 == 0);
    if let Some(player) = player_of(world)
        && world
            .get::<Drawn>(player)
            .is_some_and(|d| d.visible != render.player_visible)
        && let Some(drawn) = world.get_mut::<Drawn>(player)
    {
        drawn.visible = render.player_visible;
    }
    let mut extraction = render
        .extraction
        .take()
        .unwrap_or_else(|| Extraction::new(world));
    extraction.run(world, &mut render.scene);
    render.extraction = Some(extraction);
    let score = world.resource::<Score>().map_or(0, |s| s.0);
    let lives = world.resource::<Lives>().map_or(0, |l| l.0);
    let top = world
        .resource::<SceneStack<Sc>>()
        .and_then(|s| s.top().copied());
    let [score_node, lives_node, banner] = hud;
    render
        .scene
        .set_visual(score_node, text(SCORE_TEXT + score.min(MOST)));
    render
        .scene
        .set_visual(lives_node, text(LIVES_TEXT + lives.min(MOST)));
    let shown = match top {
        Some(Sc::Paused) => Some(BANNER_PAUSED),
        Some(Sc::Win) => Some(BANNER_WIN),
        Some(Sc::Over) => Some(BANNER_OVER),
        Some(Sc::Play) | None => None,
    };
    render.scene.set_visible(banner, shown.is_some());
    if let Some(id) = shown {
        render.scene.set_visual(banner, text(id));
    }
    world.insert_resource(render);
}

/// A 16x16 stone brick tile: two courses of bricks with mortar, lightly mottled.
fn stone() -> Image {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let joint = if y < 8 { 0 } else { 8 };
            let mortar = y == 0 || y == 8 || x == joint;
            let noise = ((x * 7 + y * 13 + (x * y) % 5) % 9) as i32 - 4;
            let shade = |base: i32| (base + noise * 3).clamp(0, 255) as u8;
            let [r, g, b] = if mortar {
                [56, 52, 66]
            } else {
                [shade(112), shade(104), shade(126)]
            };
            rgba.extend([r, g, b, 255]);
        }
    }
    Image::new((16, 16), rgba).expect("16x16")
}

/// A 16x16 glowing door: a wooden frame around warm light, brighter toward the middle.
fn exit_door() -> Image {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16i32 {
        for x in 0..16i32 {
            let frame = !(2..=13).contains(&x) || y < 2;
            let px = if frame {
                [92, 60, 34, 255]
            } else {
                let d = (x - 8).abs() + (y - 9).abs();
                let glow = (255 - d * 9).clamp(120, 255) as u8;
                [255, glow, (glow / 3).max(40), 255]
            };
            rgba.extend(px);
        }
    }
    Image::new((16, 16), rgba).expect("16x16")
}

fn player_shape() -> Shape {
    let (w, h) = (PLAYER_SIZE.0 as f32, PLAYER_SIZE.1 as f32);
    let body = Path::rounded_rect(0.0, 0.0, w, h, 4.0);
    let mut eyes = Path::circle(7.0, 5.0, 1.7);
    eyes.extend(&Path::circle(10.2, 5.0, 1.7));
    let mut pupils = Path::circle(7.6, 5.2, 0.8);
    pupils.extend(&Path::circle(10.6, 5.2, 0.8));
    Shape {
        parts: vec![
            Part::fill(body.clone(), Paint::Solid(srgb(255, 150, 40))),
            Part::stroke(body, Stroke::new(1.0), Paint::Solid(srgb(130, 60, 12))),
            Part::fill(eyes, Paint::Solid(Color::WHITE)),
            Part::fill(pupils, Paint::Solid(srgb(30, 20, 40))),
        ],
        pen: None,
    }
}

fn enemy_shape() -> Shape {
    let (w, h) = (ENEMY_SIZE.0 as f32, ENEMY_SIZE.1 as f32);
    let color = srgb(200, 50, 96);
    let spikes = Path::polygon(&[
        (1.0, 5.0),
        (3.0, 0.0),
        (5.0, 4.0),
        (7.0, 0.0),
        (9.0, 4.0),
        (11.0, 0.0),
        (13.0, 5.0),
    ]);
    let body = Path::rounded_rect(0.0, 3.0, w, h - 3.0, 3.0);
    let mut eyes = Path::circle(4.0, 7.0, 1.6);
    eyes.extend(&Path::circle(10.0, 7.0, 1.6));
    Shape {
        parts: vec![
            Part::fill(spikes, Paint::Solid(color)),
            Part::fill(body, Paint::Solid(color)),
            Part::fill(eyes, Paint::Solid(srgb(255, 240, 220))),
        ],
        pen: None,
    }
}

fn spark_shape() -> Shape {
    let c = (SPARK_SIZE.0 as f32 / 2.0, SPARK_SIZE.1 as f32 / 2.0);
    let stop = |offset, color| Stop { offset, color };
    Shape {
        parts: vec![
            Part::fill(
                Path::circle(c.0, c.1, 6.0),
                Paint::Radial {
                    center: c,
                    radius: 6.0,
                    stops: vec![
                        stop(0.0, srgb(255, 250, 200)),
                        stop(0.4, Color::srgb8(255, 220, 90, 230)),
                        stop(1.0, Color::TRANSPARENT),
                    ],
                    spread: Spread::Pad,
                },
            ),
            Part::fill(Path::circle(c.0, c.1, 2.0), Paint::Solid(Color::WHITE)),
        ],
        pen: None,
    }
}

/// A wooden sign on a post.
fn sign_shape() -> Shape {
    let (w, h) = (SIGN_SIZE.0 as f32, SIGN_SIZE.1 as f32);
    let wood = srgb(150, 100, 56);
    let dark = srgb(84, 52, 26);
    let post = Path::rect(w / 2.0 - 1.5, 8.0, 3.0, h - 8.0);
    let board = Path::rounded_rect(0.0, 0.0, w, 10.0, 2.0);
    let mut lines = Path::rect(3.0, 3.0, w - 6.0, 1.0);
    lines.extend(&Path::rect(3.0, 6.0, w - 8.0, 1.0));
    Shape {
        parts: vec![
            Part::fill(post, Paint::Solid(dark)),
            Part::fill(board.clone(), Paint::Solid(wood)),
            Part::stroke(board, Stroke::new(1.0), Paint::Solid(dark)),
            Part::fill(lines, Paint::Solid(dark)),
        ],
        pen: None,
    }
}

/// The dialogue box: dark and half see-through, with a light edge.
fn panel_shape() -> Shape {
    let (w, h) = (PANEL_SIZE.0 as f32, PANEL_SIZE.1 as f32);
    let panel = Path::rounded_rect(0.0, 0.0, w, h, 4.0);
    Shape {
        parts: vec![
            Part::fill(panel.clone(), Paint::Solid(Color::srgb8(16, 18, 34, 215))),
            Part::stroke(panel, Stroke::new(1.0), Paint::Solid(srgb(220, 210, 170))),
        ],
        pen: None,
    }
}

/// The game's HUD or banner text: white with a thin outline.
fn label(string: &str, size: f32, anchor: (f32, f32)) -> TextSpec {
    let mut spec = TextSpec::new(FONT, string, size);
    spec.anchor = anchor;
    spec.outline = Some(Outline {
        width: size / 16.0,
        color: srgb(10, 10, 20),
    });
    spec
}

/// Loads everything the game draws into `renderer`: the tile atlas, the shapes, the font and
/// every text it can show.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(STONE, stone());
    atlas.add(EXIT, exit_door());
    renderer.load_atlas(gpu, &atlas)?;
    renderer.add_shape(gpu, PLAYER_MESH, player_shape())?;
    renderer.add_shape(gpu, ENEMY_MESH, enemy_shape())?;
    renderer.add_shape(gpu, SPARK_MESH, spark_shape())?;
    renderer.add_shape(gpu, SIGN_MESH, sign_shape())?;
    renderer.add_shape(gpu, PANEL_MESH, panel_shape())?;
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    for n in 0..=MOST {
        renderer.set_text(
            TextId(SCORE_TEXT + n),
            label(&format!("sparks {n}"), 10.0, (0.0, 0.0)),
        )?;
        renderer.set_text(
            TextId(LIVES_TEXT + n),
            label(&format!("lives {n}"), 10.0, (1.0, 0.0)),
        )?;
    }
    for (id, words) in [
        (BANNER_PAUSED, "Paused"),
        (BANNER_WIN, "You win!"),
        (BANNER_OVER, "Game over"),
    ] {
        renderer.set_text(TextId(id), label(words, 24.0, (0.5, 0.5)))?;
    }
    crate::talk::load_texts(renderer)?;
    Ok(())
}
