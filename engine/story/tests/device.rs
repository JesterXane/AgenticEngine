//! Track L step 3, device changes (`DECISIONS.md`, 2026-11-19, "Track L step 3, device changes"):
//! the page's glyph follows the input's last device, keyboard or pad, at once; the mouse, a pen or
//! touch keep the last glyph; before any input the keyboard's shows. Track L's done-when: the
//! tutorial page shows the right glyph when the device changes.

use engine_assets::{Registry, RegistryBuilder, Texture};
use engine_core::bone_clip::BoneClip;
use engine_cutout::figure::{Figure, View, ViewClip};
use engine_cutout::{PartArt, Rig, RigFile};
use engine_platform::input::{
    ActionMap, Button, Device, InputEvent, Key, MouseButton, PadButton, PadSlot, PointerKind,
};
use engine_render::image::Image;
use engine_render::scene::{MeshId, Scene, Visual};
use engine_story::glyph::{button_for, fallback};
use engine_story::{Figures, Page, PageDoc};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PAGE: &str = r#"
[page]
name = "page/jump"
card = "page/paper"
size = [480, 360]

[figure]
name = "beast"
clip = "stand"
at = [0.5, 0.78]
scale = 0.35

[glyph]
action = "jump"
at = [0.5, 0.92]
size = 56
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Act {
    Jump,
}

fn png() -> Vec<u8> {
    Image::new((8, 8), [255u8; 4].repeat(64))
        .unwrap()
        .encode_png()
        .unwrap()
}

const BODY: &str = r#"format = 1
id = "beast"
master = "m.png"
master_sha256 = "x"
class = "c"

[[part]]
id = "body"
pivot = [4, 4]
outline = [[0, 0], [1, 0], [1, 1]]
"#;

fn beast(clip: &str) -> Result<Figure, String> {
    let log = "format = 1\nasset = \"a\"\n\n[[event]]\nkind = \"cut\"\nactor = \"tool\"\ncrop = [0, 0, 8, 8]\nscale = 1\n";
    let rig = Rig::read(
        "beast",
        (4.0, 8.0),
        900,
        vec![RigFile::new(
            BODY,
            vec![PartArt::new("body", png(), png(), log)],
        )],
    )?;
    let still = BoneClip {
        tracks: vec![rig.turns("body", &[(0.0, 0.0), (1.0, 0.0)])],
    };
    Figure::new(
        vec![View {
            rig,
            clips: vec![ViewClip::looping("stand", 1.0, still)],
        }],
        clip,
    )
}

/// The game has a picture for Space; none for the pad's south button.
fn registry() -> Registry<Texture> {
    let mut b = RegistryBuilder::new();
    b.add("page/paper", "test").unwrap();
    b.add("glyph/keyboard/space", "test").unwrap();
    b.finish_at(1)
}

fn sizes(name: &str) -> Option<(f64, f64)> {
    match name {
        "page/paper" => Some((120.0, 90.0)),
        "glyph/keyboard/space" => Some((60.0, 20.0)),
        _ => None,
    }
}

#[test]
fn the_page_shows_the_right_glyph_when_the_device_changes() {
    let mut map: ActionMap<Act> = ActionMap::new();
    map.bind_button(Act::Jump, Button::Key(Key::Space));
    map.bind_button(Act::Jump, Button::Pad(PadSlot::Any, PadButton::South));
    let mut figures = Figures::new();
    figures.add("beast", beast);
    let mut scene = Scene::new();
    let textures = registry();
    let mut page = Page::build(
        &PageDoc::read(PAGE).unwrap(),
        &mut scene,
        &textures,
        sizes,
        &figures,
        (960.0, 900.0),
        10,
    )
    .unwrap();
    let mesh_of = |device: Device| match device {
        Device::Gamepad => MeshId(78),
        _ => MeshId(77),
    };
    let space = Some(Button::Key(Key::Space));
    let south = Button::Pad(PadSlot::Any, PadButton::South);
    let follow = |page: &mut Page, scene: &mut Scene, map: &mut ActionMap<Act>| {
        let frame = map.take_step();
        page.follow(
            scene,
            frame.last_device(),
            |device| button_for(map, Act::Jump, device),
            &textures,
            sizes,
            mesh_of,
        )
    };

    // Before any input: the keyboard's glyph, the game's picture (no shape to load).
    assert_eq!(follow(&mut page, &mut scene, &mut map), None);
    assert_eq!(page.button(), space);
    // The pad is used: at once, the pad's glyph, the engine's cap for the game to load.
    map.handle(InputEvent::PadButtonDown {
        pad: 0,
        button: PadButton::East,
    });
    let shape = follow(&mut page, &mut scene, &mut map);
    assert_eq!(page.button(), Some(south));
    assert_eq!(shape, Some(fallback(south, 56.0).unwrap().0));
    // Drawn as the pad's own mesh, so a game can load each device's shape once, at load.
    page.open();
    scene.begin_step();
    page.step(&mut scene, 1.0);
    let meshes: Vec<MeshId> = scene
        .frame(1.0, (1920.0, 1080.0))
        .screen
        .items
        .iter()
        .filter_map(|i| match i.visual {
            Visual::Mesh { mesh, .. } => Some(mesh),
            _ => None,
        })
        .collect();
    assert_eq!(meshes, [MeshId(78)]);
    // Nothing new: no change, nothing to load again.
    assert_eq!(follow(&mut page, &mut scene, &mut map), None);
    assert_eq!(page.button(), Some(south));
    // The mouse moved and clicked: the pad's glyph stays.
    map.handle(InputEvent::PointerMoved {
        id: 1,
        kind: PointerKind::Mouse,
        x: 10.0,
        y: 10.0,
    });
    map.handle(InputEvent::PointerDown {
        id: 1,
        kind: PointerKind::Mouse,
        button: MouseButton::Left,
        x: 10.0,
        y: 10.0,
    });
    follow(&mut page, &mut scene, &mut map);
    assert_eq!(page.button(), Some(south));
    // A key: back to the keyboard's glyph.
    map.handle(InputEvent::KeyDown {
        key: Key::KeyQ,
        repeat: false,
    });
    assert_eq!(follow(&mut page, &mut scene, &mut map), None);
    assert_eq!(page.button(), space);
}
