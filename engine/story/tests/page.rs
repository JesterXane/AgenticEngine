//! Track L step 1, the page as data (`DECISIONS.md`, 2026-11-19, "Track L step 1, the page as
//! data"): a page file read with every problem named; a page built in the screen pass from its card
//! picture and a figure the game registers, playing the page's clip; folded up over 0.25 s by the
//! game's call and folded back.

use engine_assets::{Registry, RegistryBuilder, Texture};
use engine_core::bone_clip::BoneClip;
use engine_cutout::figure::{Figure, View, ViewClip};
use engine_cutout::{PartArt, Rig, RigFile};
use engine_render::image::Image;
use engine_render::scene::{Scene, Visual};
use engine_story::{FOLD_TIME, Figures, Page, PageDoc};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PAGE: &str = r#"
[page]
name = "page/double-jump"
card = "page/paper"
size = [480, 360]

[figure]
name = "wanderer"
clip = "hop"
at = [0.5, 0.78]
scale = 0.35

[glyph]
action = "jump"
at = [0.5, 0.92]
size = 56
"#;

#[test]
fn a_page_reads_every_key() {
    let p = PageDoc::read(PAGE).unwrap();
    assert_eq!(p.name.as_str(), "page/double-jump");
    assert_eq!(p.card.as_str(), "page/paper");
    assert_eq!(p.size, (480.0, 360.0));
    assert_eq!(
        (p.figure.name.as_str(), p.figure.clip.as_str()),
        ("wanderer", "hop")
    );
    assert_eq!((p.figure.at, p.figure.scale), ((0.5, 0.78), 0.35));
    assert_eq!(p.glyph.action, "jump");
    assert_eq!((p.glyph.at, p.glyph.size), ((0.5, 0.92), 56.0));
}

#[test]
fn every_problem_is_named() {
    let err = |text: String, want: &[&str]| {
        let e = PageDoc::read(&text).unwrap_err();
        for w in want {
            assert!(e.contains(w), "{w} in {e}");
        }
    };
    err(PAGE.replace("clip = \"hop\"\n", ""), &["[figure]", "clip"]);
    err(
        PAGE.replace("size = 56", "size = 56\ncolour = \"red\""),
        &["line 17", "colour"],
    );
    err(
        PAGE.replace("\"page/paper\"", "\"Paper\""),
        &["line 4", "Paper"],
    );
    err(
        PAGE.replace("at = [0.5, 0.78]", "at = [0.5]"),
        &["line 10", "at"],
    );
    err(format!("{PAGE}\n[sound]\nname = \"x\"\n"), &["[sound]"]);
    err(PAGE.replace("[glyph]", "[glyf]"), &["[glyf]"]);
}

// ---- A page built from a small rig (engine-cutout's test beast). ----

fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    Image::new((w, h), rgba.repeat((w * h) as usize))
        .unwrap()
        .encode_png()
        .unwrap()
}

fn art(id: &str, crop: (u32, u32, u32, u32, u32)) -> PartArt {
    let (x, y, w, h, s) = crop;
    let log = format!(
        "format = 1\nasset = \"a\"\n\n[[event]]\nkind = \"cut\"\nactor = \"tool\"\ncrop = [{x}, {y}, {w}, {h}]\nscale = {s}\n"
    );
    PartArt::new(
        id,
        png(32, 32, [90, 120, 60, 255]),
        png(64, 64, [255; 4]),
        log,
    )
}

const BODY: &str = r#"format = 1
id = "beast"
master = "masters/c/beast-1.png"
master_sha256 = "x"
class = "c"

[[part]]
id = "head"
parent = "body"
pivot = [12, 3]
outline = [[0, 0], [1, 0], [1, 1]]

[[part]]
id = "body"
pivot = [6, 8]
outline = [[0, 0], [1, 0], [1, 1]]
"#;

/// The beast with a "stand" clip and a "hop" clip, playing `clip`.
fn beast(clip: &str) -> Result<Figure, String> {
    let rig = Rig::read(
        "beast",
        (6.0, 15.0),
        900,
        vec![RigFile::new(
            BODY,
            vec![art("body", (2, 3, 8, 7, 2)), art("head", (10, 0, 5, 5, 1))],
        )],
    )?;
    let head = |keys: &[(f64, f64)]| BoneClip {
        tracks: vec![rig.turns("head", keys)],
    };
    let clips = vec![
        ViewClip::looping("stand", 1.0, head(&[(0.0, 0.0), (1.0, 0.1)])),
        ViewClip::looping("hop", 0.5, head(&[(0.0, 0.0), (0.5, 0.4)])),
    ];
    Figure::new(vec![View { rig, clips }], clip)
}

fn registry() -> Registry<Texture> {
    let mut b = RegistryBuilder::new();
    b.add("page/paper", "test").unwrap();
    b.finish_at(1)
}

fn sizes(name: &str) -> Option<(f64, f64)> {
    (name == "page/paper").then_some((120.0, 90.0))
}

fn figures() -> Figures {
    let mut f = Figures::new();
    f.add("wanderer", beast);
    f
}

/// The page built bottom-centre at (960, 900) on layer 10.
fn built() -> (Page, Scene) {
    let mut scene = Scene::new();
    let page = Page::build(
        &PageDoc::read(PAGE).unwrap(),
        &mut scene,
        &registry(),
        sizes,
        &figures(),
        (960.0, 900.0),
        10,
    )
    .unwrap();
    (page, scene)
}

fn step(page: &mut Page, scene: &mut Scene, dt: f64) {
    scene.begin_step();
    page.step(scene, dt);
}

/// The card as drawn: its y scale and where its node stands, or None when not drawn.
fn card(scene: &Scene) -> Option<(f64, (f64, f64))> {
    scene
        .frame(1.0, (1920.0, 1080.0))
        .screen
        .items
        .iter()
        .find_map(|item| match item.visual {
            Visual::Sprite(s) if s.texture.0 == 1 => {
                let m = item.transform.m;
                assert_eq!(s.size, (480.0, 360.0), "the card at its size");
                assert_eq!(s.anchor, (0.5, 1.0), "hinged at its bottom edge");
                Some((m[3], (m[4], m[5])))
            }
            _ => None,
        })
}

fn screen_items(scene: &Scene) -> usize {
    scene.frame(1.0, (1920.0, 1080.0)).screen.items.len()
}

#[test]
fn a_page_starts_folded_and_unfolds_over_a_quarter_second() {
    let (mut page, mut scene) = built();
    step(&mut page, &mut scene, 1.0 / 60.0);
    assert_eq!(card(&scene), None, "folded, nothing is drawn");
    assert_eq!(screen_items(&scene), 0);
    page.open();
    step(&mut page, &mut scene, FOLD_TIME / 2.0);
    let (half, at) = card(&scene).unwrap();
    assert!((half - 0.5).abs() < 1e-9, "eased halfway: {half}");
    assert_eq!(at, (960.0, 900.0));
    step(&mut page, &mut scene, FOLD_TIME / 2.0);
    assert_eq!(card(&scene).unwrap().0, 1.0, "open");
    assert!(page.is_open());
    // The figure's parts draw with the card.
    assert!(screen_items(&scene) > 1, "the figure is drawn");
    // Eased: a quarter of the way in is less than a quarter open.
    page.close();
    step(&mut page, &mut scene, FOLD_TIME / 4.0);
    let (three_quarters, _) = card(&scene).unwrap();
    assert!(
        three_quarters > 0.75 && three_quarters < 1.0,
        "{three_quarters}"
    );
    step(&mut page, &mut scene, FOLD_TIME);
    assert_eq!(card(&scene), None, "folded away");
}

#[test]
fn the_figure_is_the_games_playing_the_pages_clip() {
    let (mut page, mut scene) = built();
    page.open();
    step(&mut page, &mut scene, 0.1);
    assert_eq!(page.figure().clip().0, "hop");
    // A figure the game didn't register, or a clip it lacks, names the [figure] line.
    let build = |text: String| {
        Page::build(
            &PageDoc::read(&text).unwrap(),
            &mut Scene::new(),
            &registry(),
            sizes,
            &figures(),
            (0.0, 0.0),
            0,
        )
        .err()
        .unwrap()
    };
    let e = build(PAGE.replace("name = \"wanderer\"", "name = \"giant\""));
    assert!(e.contains("line 8") && e.contains("giant"), "{e}");
    let e = build(PAGE.replace("clip = \"hop\"", "clip = \"fly\""));
    assert!(e.contains("line 9") && e.contains("fly"), "{e}");
    // A card picture missing from the registry names its line and the near names.
    let e = build(PAGE.replace("\"page/paper\"", "\"page/papr\""));
    assert!(e.contains("line 4") && e.contains("page/paper"), "{e}");
}

// ---- Track L step 2: the page's glyph (`DECISIONS.md`, 2026-11-19, "Track L step 2, glyphs"). ----

use engine_platform::input::{Button, Key, PadButton, PadSlot};
use engine_render::scene::MeshId;

/// The registry with the game's picture for Space, but none for the pad.
fn with_space() -> Registry<Texture> {
    let mut b = RegistryBuilder::new();
    b.add("page/paper", "test").unwrap();
    b.add("glyph/keyboard/space", "test").unwrap();
    b.finish_at(1)
}

fn glyph_sizes(name: &str) -> Option<(f64, f64)> {
    match name {
        "page/paper" => Some((120.0, 90.0)),
        "glyph/keyboard/space" => Some((60.0, 20.0)),
        _ => None,
    }
}

/// The glyph as drawn: a sprite's texture and size, or a mesh's id; and where it stands.
fn glyph(scene: &Scene) -> Option<(String, (f64, f64))> {
    let space_id = with_space().get("glyph/keyboard/space").unwrap().id();
    scene
        .frame(1.0, (1920.0, 1080.0))
        .screen
        .items
        .iter()
        .find_map(|item| {
            let at = (item.transform.m[4], item.transform.m[5]);
            match item.visual {
                Visual::Sprite(s) if s.texture.0 == space_id => {
                    Some((format!("picture {:?} {:?}", s.size, s.anchor), at))
                }
                Visual::Mesh {
                    mesh: MeshId(77), ..
                } => Some(("shape".to_string(), at)),
                _ => None,
            }
        })
}

#[test]
fn the_page_shows_the_games_glyph_picture_or_the_engines_cap() {
    let mut scene = Scene::new();
    let registry = with_space();
    let mut page = Page::build(
        &PageDoc::read(PAGE).unwrap(),
        &mut scene,
        &registry,
        glyph_sizes,
        &figures(),
        (960.0, 900.0),
        10,
    )
    .unwrap();
    page.open();
    // The game's picture for Space: 56 tall at its aspect, centred at (0.5, 0.92) of the card.
    let shape = page.show_button(
        &mut scene,
        Some(Button::Key(Key::Space)),
        &registry,
        glyph_sizes,
        MeshId(77),
    );
    assert!(shape.is_none(), "a picture needs no shape");
    step(&mut page, &mut scene, FOLD_TIME);
    let (what, at) = glyph(&scene).unwrap();
    assert_eq!(what, "picture (168.0, 56.0) (0.5, 0.5)");
    assert!(
        (at.0 - 960.0).abs() < 1e-9 && (at.1 - (900.0 - 0.08 * 360.0)).abs() < 1e-9,
        "{at:?}"
    );
    assert_eq!(page.button(), Some(Button::Key(Key::Space)));
    // No picture for the pad's south button: the engine's cap, for the game to load as mesh 77.
    let south = Button::Pad(PadSlot::Any, PadButton::South);
    let shape = page.show_button(&mut scene, Some(south), &registry, glyph_sizes, MeshId(77));
    assert_eq!(
        shape,
        Some(engine_story::glyph::fallback(south, 56.0).unwrap().0)
    );
    step(&mut page, &mut scene, 1.0 / 60.0);
    assert_eq!(glyph(&scene).unwrap().0, "shape", "the picture is gone");
    // No button bound: no glyph.
    assert!(
        page.show_button(&mut scene, None, &registry, glyph_sizes, MeshId(77))
            .is_none()
    );
    step(&mut page, &mut scene, 1.0 / 60.0);
    assert_eq!(glyph(&scene), None);
}
