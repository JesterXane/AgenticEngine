//! The feature grid: each 3b feature off (left) and on (right), each side its own 320×180 frame
//! with its own layer groups and whole-frame settings, composed under a title row into one
//! 1920×1080 image (`DECISIONS.md`, "Host render hook"): three pairs a row, five rows.

use crate::*;
use engine_render::gpu::Target;
use engine_render::packed::PageFormat;
use engine_render::scene::TextId;

/// A tile, the title row, and the grid.
pub const TILE: (u32, u32) = (320, 180);
pub const HEADER: (u32, u32) = (1920, 180);
pub const PAIRS_PER_ROW: usize = 3;

const GRID_TITLE: MeshId = MeshId(210);
const TITLE_PLAIN: MeshId = MeshId(211);
const TITLE_STACKED: MeshId = MeshId(212);
const LABEL_TEXT: u32 = 300;
const PAIR_DIVIDER: MeshId = MeshId(213);
const ROW_DIVIDER: MeshId = MeshId(214);
const TILE_DIVIDER: MeshId = MeshId(215);
const HEADER_TEXT: TextId = TextId(299);
const CLEAR: Color = Color {
    r: 0.012,
    g: 0.010,
    b: 0.022,
    a: 1.0,
};

/// One side of a panel: what it draws and how the renderer is set for it.
pub struct Side {
    pub scene: Scene,
    pub groups: Vec<LayerGroup>,
    pub overdraw: bool,
}

/// A feature's panel: its name, its two labels, and how to build each side at a time.
pub struct Panel {
    pub name: &'static str,
    pub labels: [&'static str; 2],
    pub build: fn(on: bool, time: f64) -> Side,
}

/// The grid's panels, in order (left to right, top to bottom).
pub const PANELS: [Panel; 15] = [
    Panel {
        name: "layer blur",
        labels: ["Layer blur: off", "on"],
        build: blur,
    },
    Panel {
        name: "fog",
        labels: ["Fog: off", "on"],
        build: fog,
    },
    Panel {
        name: "lights",
        labels: ["Point + spot light: off", "on"],
        build: lights,
    },
    Panel {
        name: "shape lights and rays",
        labels: ["Shape lights + ray: off", "on"],
        build: shape_lights,
    },
    Panel {
        name: "six-way maps",
        labels: ["Six-way light maps: off", "on"],
        build: six_way,
    },
    Panel {
        name: "bloom",
        labels: ["Bloom: off", "on"],
        build: bloom,
    },
    Panel {
        name: "final pass",
        labels: ["Tone map, LUT, vignette: off", "on"],
        build: final_pass,
    },
    Panel {
        name: "heat haze",
        labels: ["Heat haze: off", "on"],
        build: heat_haze,
    },
    Panel {
        name: "sway",
        labels: ["Sway: t = 0 s", "t = 0.55 s"],
        build: sway,
    },
    Panel {
        name: "motion blur",
        labels: ["Motion blur: still", "panning (not on WebGL2)"],
        build: motion_blur,
    },
    Panel {
        name: "pen",
        labels: ["Hand-drawn pen: off", "on"],
        build: pen,
    },
    Panel {
        name: "pen boil",
        labels: ["Pen boil: t = 0 s", "t = 0.125 s"],
        build: pen_boil,
    },
    Panel {
        name: "letters",
        labels: ["Cut-paper letters", "with poster stack"],
        build: letters,
    },
    Panel {
        name: "compression",
        labels: ["Uncompressed: 4 bytes a texel", "packed"],
        build: compression,
    },
    Panel {
        name: "overdraw view",
        labels: [
            "Overdraw view: off (on: black 0 layers, blue 1,
green 4, yellow 8, red 16, blended between)",
            "",
        ],
        build: overdraw,
    },
];

/// A label's text id.
pub fn label_id(panel: usize, side: usize) -> TextId {
    TextId(LABEL_TEXT + 2 * panel as u32 + side as u32)
}

/// Registers the grid's labels, its titles, and the compression panel's format (the format
/// this device takes for packed pages).
pub fn load_labels(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let format = PageFormat::choose(gpu.device.features(), false);
    for (i, panel) in PANELS.iter().enumerate() {
        for (side, text) in panel.labels.iter().enumerate() {
            let text = if panel.name == "compression" && side == 1 {
                match format {
                    PageFormat::Astc => "Packed ASTC 4x4: 1 byte a texel,
looks the same"
                        .to_string(),
                    PageFormat::Etc2 => "Packed ETC2: 1 byte a texel,
looks the same"
                        .to_string(),
                    PageFormat::Bc7 => "Packed BC7: 1 byte a texel,
looks the same"
                        .to_string(),
                    PageFormat::Png => "Packed: PNG only on this device".to_string(),
                }
            } else {
                text.to_string()
            };
            renderer.set_text(label_id(i, side), label(&text, 13.0))?;
        }
    }
    let header = "Each pair: the feature off or before (left), on or after (right). Rendered live by AgenticEngine.";
    let mut header = label(header, 18.0);
    header.anchor = (0.5, 0.0);
    renderer.set_text(HEADER_TEXT, header)?;
    // Thin dividers marking each pair and row.
    let grey = Paint::Solid(srgb(96, 92, 112));
    let bar = |w: f32, h: f32| Shape {
        parts: vec![Part::fill(Path::rect(0.0, 0.0, w, h), grey.clone())],
        pen: None,
    };
    renderer.add_shape(gpu, PAIR_DIVIDER, bar(3.0, TILE.1 as f32))?;
    renderer.add_shape(gpu, ROW_DIVIDER, bar(TILE.0 as f32, 2.0))?;
    let faint = Paint::Solid(srgb(60, 56, 74));
    let split = Shape {
        parts: vec![Part::fill(Path::rect(0.0, 0.0, 1.0, TILE.1 as f32), faint)],
        pen: None,
    };
    renderer.add_shape(gpu, TILE_DIVIDER, split)?;
    let cream = srgb(240, 226, 196);
    let shadow = Stack::new(5.0, srgb(18, 12, 20), srgb(150, 30, 34));
    let grid_title = fit_line("3B LOOK FEATURES", 60.0, 1200.0, &Lettering::DEFAULT);
    renderer.add_shape(gpu, GRID_TITLE, grid_title.to_shape(cream, Some(shadow)))?;
    let word = fit_line("CUT PAPER", 50.0, 280.0, &Lettering::DEFAULT);
    renderer.add_shape(gpu, TITLE_PLAIN, word.to_shape(cream, None))?;
    renderer.add_shape(gpu, TITLE_STACKED, word.to_shape(cream, Some(shadow)))?;
    Ok(())
}

/// A scene of a panel's tile: centred on the origin, plain settings (no tone mapping, so each
/// panel shows only its own feature), at `time`.
fn tile_scene(time: f64) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    scene.teleport_time(time);
    let plain = Finish {
        tone_map: false,
        dither: false,
        ..Finish::DEFAULT
    };
    scene.teleport_finish(plain).expect("a valid finish");
    scene
}

/// The tile's ground and arch (`rock` drawn as the arch), sky-free.
fn stage(scene: &mut Scene, rock: TextureId) {
    let white = Color::WHITE;
    let ground = sprite(GROUND, GROUND_TEXELS, 0.8, (0.5, 0.0), white);
    scene.add(Pass::World, None, 0, ground, Transform::at(0.0, 40.0));
    let arch = sprite(rock, ROCK_TEXELS, 0.55, (0.5, 1.0), white);
    scene.add(
        Pass::World,
        None,
        ARCH_LAYER,
        arch,
        Transform::at(40.0, 68.0),
    );
}

fn side(scene: Scene, groups: Vec<LayerGroup>) -> Side {
    Side {
        scene,
        groups,
        overdraw: false,
    }
}

fn far_group(blur: f64) -> Vec<LayerGroup> {
    let mut far = LayerGroup::new(-200..=-100);
    far.blur = blur;
    far.bloom = 0.0;
    vec![far]
}

fn hills(scene: &mut Scene) {
    let hills = sprite(HILLS, HILLS_TEXELS, 0.9, (0.5, 0.0), Color::WHITE);
    scene.add(
        Pass::World,
        None,
        FAR_LAYER,
        hills,
        Transform::at(0.0, -70.0),
    );
}

fn blur(on: bool, time: f64) -> Side {
    let mut scene = tile_scene(time);
    hills(&mut scene);
    stage(&mut scene, ROCK);
    side(scene, far_group(if on { 12.0 } else { 0.0 }))
}

fn fog(on: bool, time: f64) -> Side {
    let mut scene = tile_scene(time);
    hills(&mut scene);
    stage(&mut scene, ROCK);
    if on {
        let mut range = far_fog();
        range.near.heights = (-70.0, 60.0);
        range.far = range.near;
        scene.teleport_fog(vec![range]).expect("valid fog");
    }
    side(scene, far_group(0.0))
}

/// The stage in dim ambient light, for the lighting panels.
fn dim(time: f64, rock: TextureId) -> Scene {
    let mut scene = tile_scene(time);
    stage(&mut scene, rock);
    scene
        .teleport_lighting(vec![mid_ambient()])
        .expect("valid lighting");
    scene
}

fn lights(on: bool, time: f64) -> Side {
    let mut scene = dim(time, ROCK);
    if on {
        let mut torch = torch_light();
        torch.radius = 240.0;
        torch.core = 70.0;
        let flame = Visual::Light(Light::Point(torch));
        scene.add(Pass::World, None, 50, flame, Transform::at(-90.0, 0.0));
        let spot = Transform {
            translation: (150.0, -90.0),
            rotation: 2.3,
            scale: (1.0, 1.0),
        };
        let mut cone = spot_light();
        cone.radius = 300.0;
        cone.core = 140.0;
        scene.add(
            Pass::World,
            None,
            50,
            Visual::Light(Light::Point(cone)),
            spot,
        );
    }
    side(scene, Vec::new())
}

fn shape_lights(on: bool, time: f64) -> Side {
    let mut scene = dim(time, ROCK);
    if on {
        for (x, y, s) in [
            (0.0, -10.0, 150.0),
            (60.0, -40.0, 120.0),
            (20.0, 30.0, 110.0),
        ] {
            let source = sprite(
                EMBER,
                EMBER_TEXELS,
                0.35,
                (0.5, 0.5),
                Color::glow(5.0, 2.0, 0.6),
            );
            let node = scene.add(Pass::World, None, 55, source, Transform::at(x, y));
            scene.set_lit(node, 0.0);
            let ember = Sprite {
                texture: EMBER,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: EMBER_TEXELS.0,
                    height: EMBER_TEXELS.1,
                },
                size: (s, s),
                anchor: (0.5, 0.5),
                tint: Color::linear(2.2, 0.9, 0.3, 1.0),
            };
            let light = Visual::Light(Light::Sprite(ember));
            scene.add(Pass::World, None, 50, light, Transform::at(x, y));
        }
        let mut ray = light_ray();
        ray.length = 220.0;
        ray.widths = (20.0, 80.0);
        let at = Transform {
            translation: (150.0, -90.0),
            rotation: 2.3,
            scale: (1.0, 1.0),
        };
        scene.add(Pass::World, None, 60, Visual::Ray(ray), at);
    }
    side(scene, Vec::new())
}

fn six_way(on: bool, time: f64) -> Side {
    let mut scene = dim(time, if on { ROCK } else { ROCK_PLAIN });
    let mut light = torch_light();
    light.radius = 300.0;
    light.core = 90.0;
    light.height = 30.0;
    let lamp = Visual::Light(Light::Point(light));
    scene.add(Pass::World, None, 50, lamp, Transform::at(130.0, -20.0));
    side(scene, Vec::new())
}

/// A bright torch glow on the stage.
fn glowing(time: f64) -> Scene {
    let mut scene = tile_scene(time);
    stage(&mut scene, ROCK);
    let torch = sprite(TORCH, TORCH_TEXELS, 1.0, TORCH_HEAD, Color::WHITE);
    scene.add(
        Pass::World,
        None,
        TORCH_LAYER,
        torch,
        Transform::at(-90.0, 0.0),
    );
    let glow = sprite(
        EMBER,
        EMBER_TEXELS,
        0.45,
        (0.5, 0.5),
        Color::glow(14.0, 6.5, 2.2),
    );
    let node = scene.add(Pass::World, None, 50, glow, Transform::at(-90.0, 0.0));
    scene.set_lit(node, 0.0);
    scene
}

fn bloom(on: bool, time: f64) -> Side {
    let mut scene = glowing(time);
    if on {
        let mut bloom = diorama_bloom();
        bloom.strength = 1.0;
        bloom.threshold = 0.6;
        scene.teleport_bloom(bloom).expect("valid bloom");
    }
    side(scene, Vec::new())
}

fn final_pass(on: bool, time: f64) -> Side {
    let mut scene = glowing(time);
    hills(&mut scene);
    if on {
        scene
            .teleport_finish(diorama_finish())
            .expect("a valid finish");
    }
    side(scene, far_group(0.0))
}

fn heat_haze(on: bool, time: f64) -> Side {
    let mut scene = glowing(time);
    if on {
        // Rising from just above the flame over the arch's left leg, so the rock behind the hot
        // air visibly bends while the flame itself stays whole.
        let at = Transform::at(-125.0, -115.0);
        let haze = Distortion::Haze {
            size: (150.0, 100.0),
            strength: 4.0,
            scale: 7.0,
            speed: 22.0,
        };
        scene.add(Pass::World, None, 60, Visual::Distortion(haze), at);
    }
    side(scene, Vec::new())
}

fn sway(on: bool, _time: f64) -> Side {
    let mut scene = tile_scene(if on { 0.55 } else { 0.0 });
    stage(&mut scene, ROCK);
    for i in 0..7 {
        let x = -150.0 + 50.0 * i as f64;
        let tuft = sprite(GRASS, GRASS_TEXELS, 1.4, (0.5, 1.0), Color::WHITE);
        let node = scene.add(Pass::World, None, GRASS_LAYER, tuft, Transform::at(x, 56.0));
        let mut sway = grass_sway();
        sway.amplitude = 14.0;
        scene.set_sway(node, Some(sway)).expect("a valid sway");
    }
    side(scene, Vec::new())
}

fn motion_blur(on: bool, time: f64) -> Side {
    let mut scene = tile_scene(time);
    stage(&mut scene, ROCK);
    scene
        .teleport_motion_blur(MotionBlur::new(0.6))
        .expect("valid motion blur");
    // Panning: the camera comes from 14 units left over the step and ends where the still one
    // is, so only the motion differs (without motion blur, the halves match).
    let from = if on { -14.0 } else { 0.0 };
    scene.teleport_view(View {
        center: (from, 0.0),
        zoom: 1.0,
    });
    scene.begin_step();
    scene.set_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    side(scene, Vec::new())
}

/// `mesh` placed by `at`, over ground whose top is at `ground_y`.
fn mesh_scene(time: f64, mesh: MeshId, at: Transform, ground_y: f64) -> Scene {
    let mut scene = tile_scene(time);
    let ground = sprite(GROUND, GROUND_TEXELS, 0.8, (0.5, 0.0), Color::WHITE);
    scene.add(Pass::World, None, 0, ground, Transform::at(0.0, ground_y));
    let visual = Visual::Mesh {
        mesh,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 30, visual, at);
    scene
}

/// The pen panels' view: the cart at twice its size, its back wheel in the middle, both wheels on
/// the ground's rough lip (their bottom 32 units below the cart's origin, at twice that), tilted
/// a little to its slope as the scene lint measured it.
fn pen_closeup(time: f64, mesh: MeshId) -> Scene {
    let at = Transform {
        translation: (-70.0, 44.76 - 32.0 * 2.0),
        rotation: -0.0101,
        scale: (2.0, 2.0),
    };
    mesh_scene(time, mesh, at, 40.0)
}

fn pen(on: bool, time: f64) -> Side {
    let mesh = if on { CART } else { CART_EXACT };
    side(pen_closeup(time, mesh), Vec::new())
}

fn pen_boil(on: bool, _time: f64) -> Side {
    let time = if on { 0.125 } else { 0.0 };
    side(pen_closeup(time, CART), Vec::new())
}

fn letters(on: bool, time: f64) -> Side {
    let mut scene = tile_scene(time);
    let mesh = if on { TITLE_STACKED } else { TITLE_PLAIN };
    let visual = Visual::Mesh {
        mesh,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, visual, Transform::at(0.0, 10.0));
    side(scene, Vec::new())
}

fn compression(on: bool, time: f64) -> Side {
    let mut scene = tile_scene(time);
    let rock = if on { ROCK } else { ROCK_PLAIN };
    let arch = sprite(rock, ROCK_TEXELS, 1.2, (0.5, 0.5), Color::WHITE);
    scene.add(Pass::World, None, 0, arch, Transform::at(0.0, 30.0));
    side(scene, Vec::new())
}

fn overdraw(on: bool, time: f64) -> Side {
    let mut scene = tile_scene(time);
    hills(&mut scene);
    stage(&mut scene, ROCK);
    for i in 0..5 {
        let tuft = sprite(GRASS, GRASS_TEXELS, 1.2, (0.5, 1.0), Color::WHITE);
        scene.add(
            Pass::World,
            None,
            GRASS_LAYER,
            tuft,
            Transform::at(-120.0 + 60.0 * i as f64, 56.0),
        );
    }
    Side {
        scene,
        groups: far_group(0.0),
        overdraw: on,
    }
}

/// Adds a tile's label at its top left, a divider along its top, and down its left edge a pair
/// divider or a faint tile divider; none on the overdraw view's tile.
fn add_label(scene: &mut Scene, text: TextId, side: usize, overdraw: bool) {
    // The overdraw view's tile draws neither: it would count them and paint them in heat colours.
    if overdraw {
        return;
    }
    let visual = Visual::Text {
        text,
        tint: Color::WHITE,
    };
    scene.add(Pass::Screen, None, 100, visual, Transform::at(8.0, 6.0));
    let mesh = |mesh| Visual::Mesh {
        mesh,
        tint: Color::WHITE,
    };
    scene.add(
        Pass::Screen,
        None,
        101,
        mesh(ROW_DIVIDER),
        Transform::IDENTITY,
    );
    // A pair's tiles split by a faint line, pairs by a stronger one.
    let left = if side == 0 {
        PAIR_DIVIDER
    } else {
        TILE_DIVIDER
    };
    scene.add(Pass::Screen, None, 101, mesh(left), Transform::IDENTITY);
}

/// Where a panel's side goes in the grid: three pairs a row under the title row.
pub fn tile_origin(panel: usize, side: usize) -> (u32, u32) {
    let (row, pair) = (panel / PAIRS_PER_ROW, panel % PAIRS_PER_ROW);
    let x = (pair * 2 + side) as u32 * TILE.0;
    let y = HEADER.1 + row as u32 * TILE.1;
    (x, y)
}

/// The title row's scene.
fn header_scene() -> Scene {
    let mut scene = tile_scene(0.0);
    let title = Visual::Mesh {
        mesh: GRID_TITLE,
        tint: Color::WHITE,
    };
    scene.add(Pass::Screen, None, 0, title, Transform::at(960.0, 70.0));
    let words = Visual::Text {
        text: HEADER_TEXT,
        tint: Color::WHITE,
    };
    scene.add(Pass::Screen, None, 0, words, Transform::at(960.0, 140.0));
    scene
}

/// Renders the whole grid at `time` into `target` (1920×1080), each side its own frame copied
/// into place. Leaves the renderer without groups and with the overdraw view off.
pub fn render(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    time: f64,
) -> Result<(), String> {
    if target.size != SIZE {
        return Err(format!(
            "the grid renders at {SIZE:?}, not {:?}",
            target.size
        ));
    }
    let header = Target::new(gpu, HEADER);
    renderer.set_groups(Vec::new())?;
    renderer.set_overdraw_view(false);
    let size = (HEADER.0 as f64, HEADER.1 as f64);
    renderer.render(gpu, &header_scene().frame(1.0, size), size, &header, CLEAR);
    target.copy_from(gpu, &header, (0, 0))?;
    let tile = Target::new(gpu, TILE);
    let logical = (TILE.0 as f64, TILE.1 as f64);
    for (i, panel) in PANELS.iter().enumerate() {
        for s in 0..2 {
            let mut built = (panel.build)(s == 1, time);
            add_label(&mut built.scene, label_id(i, s), s, built.overdraw);
            renderer.set_groups(built.groups)?;
            renderer.set_overdraw_view(built.overdraw);
            let frame = built.scene.frame(1.0, logical);
            renderer.render(gpu, &frame, logical, &tile, CLEAR);
            target.copy_from(gpu, &tile, tile_origin(i, s))?;
        }
    }
    renderer.set_overdraw_view(false);
    renderer.set_groups(Vec::new())?;
    Ok(())
}
