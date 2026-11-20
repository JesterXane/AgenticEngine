//! Track L shown (`DECISIONS.md`, 2026-11-19, "Track L, the tutorial page" through "Track L step 4,
//! lanternfold's first page"): engine-story's tutorial page in the screen pass, with a small paper
//! figure and card painted in code.
//!
//! - **l1:** three pages folding up, a third, two thirds and all the way.
//! - **l2:** the engine's fallback glyphs, keys and pad buttons, with a game's own picture for
//!   Space beside the engine's cap for it.
//! - **l3, l4:** one page before and after the device changes: the keyboard's glyph (the game's
//!   picture), then, once a pad button is pressed, the pad's (the engine's cap).

use engine_assets::{Registry, RegistryBuilder, Texture};
use engine_core::bone_clip::BoneClip;
use engine_cutout::figure::{Figure, View, ViewClip};
use engine_cutout::{PartArt, Rig, RigFile};
use engine_platform::input::{ActionMap, Button, InputEvent, Key, PadButton, PadSlot};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Scene, TextureId, Visual};
use engine_render::shapes::Shape;
use engine_render::transform::Transform;
use engine_story::glyph::{button_for, fallback, glyph_name};
use engine_story::{FOLD_TIME, Figures, Page, PageDoc};

pub const SIZE: (u32, u32) = (960, 540);
const VIEWPORT: (f64, f64) = (960.0, 540.0);
/// The rig's pictures' first texture id, clear of the registry's.
const RIG_TEXTURES: u32 = 500;
/// The glyph meshes: keyboard's and pad's for the device pages, then the sheet's.
const KEY_MESH: MeshId = MeshId(100);
const PAD_MESH: MeshId = MeshId(101);
const SHEET_MESH: u32 = 200;

/// A page file at `size`, its figure and glyph placed for it.
fn page_text(size: (u32, u32)) -> String {
    format!(
        r#"
[page]
name = "page/hop"
card = "page/paper"
size = [{}, {}]

[figure]
name = "hopper"
clip = "hop"
at = [0.5, 0.7]
scale = {:.3}

[glyph]
action = "jump"
at = [0.5, 0.84]
size = {}
"#,
        size.0,
        size.1,
        size.1 as f64 / 202.0 * 1.2,
        size.1 / 7
    )
}

fn painted(w: u32, h: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend(texel(x, y));
        }
    }
    Image::new((w, h), rgba).expect("a painted image")
}

fn encoded(image: Image) -> Vec<u8> {
    image.encode_png().expect("a painted PNG")
}

fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 12)
}

/// The inked ground stroke the figure stands on: at 0.7 of the card's height (where the page
/// puts the feet), across its middle, tapering at its ends.
fn ground(x: u32, y: u32) -> bool {
    let reach = 34_i64 - (y as i64 - 84).abs() * 12;
    (y == 84 || y == 85) && (x as i64 - 80).abs() <= reach
}

/// The card: cream paper with a ragged, inked edge, and a ground stroke under the feet.
fn card() -> Image {
    let (w, h) = (160, 120);
    painted(w, h, |x, y| {
        let rag = |t: u32, side: u32| 2 + hash(t / 5, side) % 4;
        let inside = [
            x as i64 - rag(y, 0) as i64,
            (w - 1 - x) as i64 - rag(y, 1) as i64,
            y as i64 - rag(x, 2) as i64,
            (h - 1 - y) as i64 - rag(x, 3) as i64,
        ]
        .into_iter()
        .min()
        .unwrap_or(0);
        let grain = (hash(x / 2, y / 2) % 10) as u8;
        if inside < 0 {
            [0, 0, 0, 0]
        } else if inside < 1 || ground(x, y) {
            [70, 52, 42, 255]
        } else {
            [232 + grain / 2, 222 + grain / 2, 198 + grain, 255]
        }
    })
}

/// The game's own picture for Space: a long wooden key with a carved bar (to tell it from the
/// engine's cap).
fn space_picture() -> Image {
    let (w, h) = (90, 30);
    painted(w, h, |x, y| {
        let edge = x < 2 || y < 2 || x >= w - 2 || y >= h - 2;
        let bar = (20..70).contains(&x) && (13..17).contains(&y);
        if edge || bar {
            [60, 36, 22, 255]
        } else {
            let g = (hash(x / 3, y) % 14) as u8;
            [168 + g, 120 + g, 72, 255]
        }
    })
}

/// The hopper's rig: a body, a head, two arms and two legs, each painted in code and cut whole.
const RIG: &str = r#"format = 1
id = "hopper"
master = "masters/demo/hopper.png"
master_sha256 = "painted in code"
class = "demo"

[[part]]
id = "head"
parent = "body"
pivot = [50, 26]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "arm-near"
parent = "body"
pivot = [58, 32]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "body"
pivot = [50, 62]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "leg-near"
parent = "body"
pivot = [54, 62]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "leg-far"
parent = "body"
pivot = [46, 62]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "arm-far"
parent = "body"
pivot = [42, 32]
outline = [[0, 0], [1, 0], [1, 1]]
"#;

/// Part `id` cut whole at `crop` (x, y, w, h in the master), its picture `rgb` inside `shape`.
fn part(
    id: &str,
    crop: (u32, u32, u32, u32),
    rgb: [u8; 3],
    shape: fn(f64, f64) -> bool,
) -> PartArt {
    let (x, y, w, h) = crop;
    let inside =
        |px: u32, py: u32| shape((px as f64 + 0.5) / w as f64, (py as f64 + 0.5) / h as f64);
    let picture = painted(w, h, |px, _| {
        let shade = if px * 3 < w { 18 } else { 0 };
        [
            rgb[0].saturating_sub(shade),
            rgb[1].saturating_sub(shade),
            rgb[2].saturating_sub(shade),
            255,
        ]
    });
    // The cutter's mask covers the whole master (100 by 100), the part's shape at its crop.
    let mask = painted(100, 100, |mx, my| {
        let local = (mx.checked_sub(x), my.checked_sub(y));
        if let (Some(px), Some(py)) = local
            && px < w
            && py < h
            && inside(px, py)
        {
            [255; 4]
        } else {
            [0, 0, 0, 0]
        }
    });
    let log = format!(
        "format = 1\nasset = \"{id}\"\n\n[[event]]\nkind = \"cut\"\nactor = \"tool\"\ncrop = [{x}, {y}, {w}, {h}]\nscale = 1\n"
    );
    PartArt::new(id, encoded(picture), encoded(mask), log)
}

fn round(u: f64, v: f64) -> bool {
    let (du, dv) = (u - 0.5, v - 0.5);
    du * du + dv * dv <= 0.25
}

fn limb(u: f64, v: f64) -> bool {
    (u - 0.5).abs() <= 0.5 - 0.15 * v && v <= 1.0
}

fn torso(u: f64, v: f64) -> bool {
    let half = 0.32 + 0.18 * v;
    (u - 0.5).abs() <= half
}

/// The hopper's rig, its pictures from texture [`RIG_TEXTURES`].
pub fn rig() -> Rig {
    let teal = [42, 118, 132];
    let skin = [246, 226, 204];
    Rig::read(
        "hopper",
        (50.0, 96.0),
        RIG_TEXTURES,
        vec![RigFile::new(
            RIG,
            vec![
                part("head", (40, 6, 20, 22), skin, round),
                part("arm-near", (56, 30, 7, 26), teal, limb),
                part("body", (40, 24, 20, 40), teal, torso),
                part("leg-near", (51, 60, 8, 36), [30, 64, 72], limb),
                part("leg-far", (41, 60, 8, 36), [24, 52, 60], limb),
                part("arm-far", (37, 30, 7, 26), [32, 92, 104], limb),
            ],
        )],
    )
    .expect("the hopper's rig reads")
}

/// The hopper looping `clip` ("hop": a crouch, a spring up with the legs tucked and the arms
/// thrown up, a fall and a landing, 1.2 s).
pub fn hopper(clip: &str) -> Result<Figure, String> {
    let rig = rig();
    let body = rig.moves(
        "body",
        &[
            (0.0, (0.0, 0.0), 0.0),
            (0.2, (0.0, 6.0), 0.05),
            (0.45, (0.0, -34.0), -0.05),
            (0.65, (0.0, -40.0), 0.0),
            (0.9, (0.0, -6.0), 0.02),
            (1.0, (0.0, 5.0), 0.0),
            (1.2, (0.0, 0.0), 0.0),
        ],
    );
    let tuck = |side: f64| {
        [
            (0.0, 0.0),
            (0.2, 0.25 * side),
            (0.45, 0.9 * side),
            (0.65, 0.8 * side),
            (0.9, 0.1 * side),
            (1.2, 0.0),
        ]
    };
    let arms = |side: f64| {
        [
            (0.0, 0.1 * side),
            (0.2, 0.5 * side),
            (0.45, -2.3 * side),
            (0.65, -2.0 * side),
            (0.9, -0.4 * side),
            (1.2, 0.1 * side),
        ]
    };
    let clip_bones = BoneClip {
        tracks: vec![
            body,
            rig.turns("leg-near", &tuck(-1.0)),
            rig.turns("leg-far", &tuck(1.0)),
            rig.turns("arm-near", &arms(-1.0)),
            rig.turns("arm-far", &arms(1.0)),
        ],
    };
    Figure::new(
        vec![View {
            rig,
            clips: vec![ViewClip::looping("hop", 1.2, clip_bones)],
        }],
        clip,
    )
}

/// The registry's pictures: the card and the game's Space.
pub fn registry() -> Registry<Texture> {
    let mut b = RegistryBuilder::new();
    b.add("page/paper", "painted in code").expect("once");
    b.add("glyph/keyboard/space", "painted in code")
        .expect("once");
    b.finish_at(1)
}

fn sizes(name: &str) -> Option<(f64, f64)> {
    match name {
        "page/paper" => Some((160.0, 120.0)),
        "glyph/keyboard/space" => Some((90.0, 30.0)),
        _ => None,
    }
}

fn atlas(registry: &Registry<Texture>) -> Result<AtlasBuilder, String> {
    let mut atlas = AtlasBuilder::new(0);
    let id = |n: &str| TextureId(registry.get(n).expect("registered").id());
    atlas.add(id("page/paper"), card());
    atlas.add(id("glyph/keyboard/space"), space_picture());
    rig().add_to(&mut atlas)?;
    Ok(atlas)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Act {
    Jump,
}

/// Jump on Space or the pad's south button, Space first.
pub fn map() -> ActionMap<Act> {
    let mut map = ActionMap::new();
    map.bind_button(Act::Jump, Button::Key(Key::Space));
    map.bind_button(Act::Jump, Button::Pad(PadSlot::Any, PadButton::South));
    map
}

fn figures() -> Figures {
    let mut f = Figures::new();
    f.add("hopper", hopper);
    f
}

fn new_scene() -> Scene {
    let mut scene = Scene::default();
    scene
        .teleport_lighting(vec![LightRange::new(
            -2000..=2000,
            Color::linear(1.0, 1.0, 1.0, 1.0),
        )])
        .expect("one ambient range");
    scene
}

/// The table under the pages: a dark wood board across the shot.
fn board(scene: &mut Scene) {
    scene.add(
        Pass::Screen,
        None,
        -10,
        Visual::Mesh {
            mesh: BOARD_MESH,
            tint: Color::WHITE,
        },
        Transform::IDENTITY,
    );
}

const BOARD_MESH: MeshId = MeshId(99);

fn board_shape() -> Shape {
    use engine_render::shapes::{Paint, Part, Path};
    let mut parts = vec![Part::fill(
        Path::rect(0.0, 0.0, 960.0, 540.0),
        Paint::Solid(Color::srgb8(58, 44, 38, 255)),
    )];
    for i in 0..9 {
        let y = 30.0 + i as f32 * 62.0;
        parts.push(Part::fill(
            Path::rect(0.0, y, 960.0, 2.0),
            Paint::Solid(Color::srgb8(48, 36, 31, 255)),
        ));
    }
    Shape { parts, pen: None }
}

async fn draw(gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Result<Vec<u8>, String> {
    let target = Target::new(gpu, SIZE);
    renderer.render(
        gpu,
        &scene.frame(1.0, VIEWPORT),
        VIEWPORT,
        &target,
        Color::srgb8(30, 24, 22, 255),
    );
    read_rgba(gpu, &target).await
}

/// A page built at `at` (its bottom middle) at `size`, opened and stepped `seconds`.
fn page_at(
    scene: &mut Scene,
    registry: &Registry<Texture>,
    size: (u32, u32),
    at: (f64, f64),
    seconds: f64,
) -> Result<Page, String> {
    let doc = PageDoc::read(&page_text(size))?;
    let mut page = Page::build(&doc, scene, registry, sizes, &figures(), at, 10)?;
    page.open();
    let mut left = seconds;
    while left > 1e-9 {
        let dt = left.min(1.0 / 60.0);
        scene.begin_step();
        page.step(scene, dt);
        left -= dt;
    }
    Ok(page)
}

/// Every shot, in order.
pub const SHOTS: [&str; 4] = ["l1-fold", "l2-glyphs", "l3-keyboard", "l4-pad"];

/// Each shot's size.
pub fn size_of(_: &str) -> (u32, u32) {
    SIZE
}

/// A shot as PNG bytes.
pub fn png(name: &str, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    Image::new(size_of(name), rgba)?.encode_png()
}

/// The sheet's buttons, in rows.
pub fn sheet_buttons() -> Vec<Vec<Button>> {
    let k = Button::Key;
    let p = |b| Button::Pad(PadSlot::Any, b);
    vec![
        vec![
            k(Key::Space),
            k(Key::Space),
            k(Key::KeyA),
            k(Key::ShiftLeft),
            k(Key::Escape),
            k(Key::Enter),
        ],
        vec![
            k(Key::ArrowLeft),
            k(Key::ArrowUp),
            k(Key::ArrowRight),
            k(Key::ArrowDown),
            k(Key::Digit1),
            k(Key::Tab),
        ],
        vec![
            p(PadButton::South),
            p(PadButton::East),
            p(PadButton::West),
            p(PadButton::North),
            p(PadButton::DPadUp),
            p(PadButton::DPadLeft),
        ],
        vec![
            p(PadButton::LeftShoulder),
            p(PadButton::RightShoulder),
            p(PadButton::LeftTrigger),
            p(PadButton::RightTrigger),
            p(PadButton::Start),
            p(PadButton::Select),
        ],
    ]
}

/// Every shot ([`SHOTS`]), each passed to `each` as `(name, rgba)`; `notice` gets what each shows.
pub async fn shots(
    gpu: &Gpu,
    mut each: impl FnMut(String, Vec<u8>) -> Result<(), String>,
    mut notice: impl FnMut(String),
) -> Result<(), String> {
    notice(format!("tier {:?}", gpu.tier()));
    let registry = registry();
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    renderer.load_atlas(gpu, &atlas(&registry)?)?;
    renderer.add_shape(gpu, BOARD_MESH, board_shape())?;
    let bindings = map();

    // l1: three pages a third, two thirds and all the way unfolded.
    let mut scene = new_scene();
    board(&mut scene);
    let mut shown = Vec::new();
    for (i, share) in [1.0 / 3.0, 2.0 / 3.0, 1.0].into_iter().enumerate() {
        let mut page = page_at(
            &mut scene,
            &registry,
            (270, 202),
            (170.0 + 310.0 * i as f64, 400.0),
            FOLD_TIME * share,
        )?;
        if let Some(shape) = page.show_button(
            &mut scene,
            button_for(
                &bindings,
                Act::Jump,
                engine_platform::input::Device::Keyboard,
            ),
            &registry,
            sizes,
            MeshId(KEY_MESH.0 + 10 + i as u32),
        ) {
            renderer.add_shape(gpu, MeshId(KEY_MESH.0 + 10 + i as u32), shape)?;
        }
        shown.push(format!("{:.3}", page.openness()));
    }
    notice(format!("fold: openness {}", shown.join(", ")));
    each("l1-fold".into(), draw(gpu, &mut renderer, &scene).await?)?;

    // l2: the engine's glyphs, 56 tall; the first Space the game's own picture.
    let mut scene = new_scene();
    board(&mut scene);
    let mut id = SHEET_MESH;
    let mut caps = Vec::new();
    for (row, buttons) in sheet_buttons().iter().enumerate() {
        for (col, &button) in buttons.iter().enumerate() {
            let at = (100.0 + col as f64 * 150.0, 100.0 + row as f64 * 110.0);
            let game_space = row == 0 && col == 0;
            if game_space {
                let name = glyph_name(button).expect("a key");
                let handle = registry.get(&name).map_err(|e| e.to_string())?;
                let (tw, th) = sizes(&name).expect("sized");
                scene.add(
                    Pass::Screen,
                    None,
                    5,
                    Visual::Sprite(engine_render::scene::Sprite {
                        texture: TextureId(handle.id()),
                        source: engine_render::scene::Rect {
                            x: 0.0,
                            y: 0.0,
                            width: tw,
                            height: th,
                        },
                        // 40 tall, so its width keeps to its column.
                        size: (40.0 * tw / th, 40.0),
                        anchor: (0.5, 0.5),
                        tint: Color::WHITE,
                    }),
                    Transform::at(at.0, at.1),
                );
                caps.push(format!("{name} (the game's picture)"));
                continue;
            }
            let (shape, (w, _)) = fallback(button, 56.0).ok_or("a glyph")?;
            renderer.add_shape(gpu, MeshId(id), shape)?;
            scene.add(
                Pass::Screen,
                None,
                5,
                Visual::Mesh {
                    mesh: MeshId(id),
                    tint: Color::WHITE,
                },
                Transform::at(at.0, at.1),
            );
            id += 1;
            caps.push(format!(
                "{} {w:.0} wide",
                glyph_name(button).expect("a key or pad button")
            ));
        }
    }
    notice(format!("glyphs: {}", caps.join("; ")));
    each("l2-glyphs".into(), draw(gpu, &mut renderer, &scene).await?)?;

    // l3 and l4: one page, the device changing from the keyboard to the pad.
    let mut input = map();
    for (name, pad) in [("l3-keyboard", false), ("l4-pad", true)] {
        let mut scene = new_scene();
        board(&mut scene);
        let mut page = page_at(&mut scene, &registry, (420, 315), (480.0, 470.0), FOLD_TIME)?;
        if pad {
            input.handle(InputEvent::PadButtonDown {
                pad: 0,
                button: PadButton::East,
            });
        }
        let frame = input.take_step();
        let mesh_of = |d: engine_platform::input::Device| match d {
            engine_platform::input::Device::Gamepad => PAD_MESH,
            _ => KEY_MESH,
        };
        if let Some(shape) = page.follow(
            &mut scene,
            frame.last_device(),
            |d| button_for(&bindings, Act::Jump, d),
            &registry,
            sizes,
            mesh_of,
        ) {
            let device = frame
                .last_device()
                .unwrap_or(engine_platform::input::Device::Keyboard);
            renderer.add_shape(gpu, mesh_of(device), shape)?;
        }
        notice(format!(
            "{name}: last device {:?}, glyph {}",
            frame.last_device(),
            page.button().and_then(glyph_name).unwrap_or_default()
        ));
        each(name.into(), draw(gpu, &mut renderer, &scene).await?)?;
    }
    Ok(())
}
