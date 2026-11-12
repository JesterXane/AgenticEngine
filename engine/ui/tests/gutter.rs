//! The UI's sub-rectangles for the gutter lint (`DECISIONS.md`, 2026-11-12, "Track G, M2's demo:
//! bleed between packed pieces"): the theme, the touch controls' look and a built UI list every
//! source they draw from, so a game checks them against its atlas once at load with
//! `AtlasBuilder::gutter_lints` (`docs/spec/render.md`, "The gutter lint").

mod common;

use common::*;
use engine_platform::viewport::Insets;
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::image::Image;
use engine_render::scene::{Rect as Source, TextureId};
use engine_ui::{Length, NineSlice, ScreenSpec, Spec, SpriteStyle};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn source(x: f64, y: f64, width: f64, height: f64) -> Source {
    Source {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn the_touch_look_lists_each_piece_and_icon() {
    let mut look = touch_look();
    look.icons.push((JUMP, sprite(0, 3)));
    assert_eq!(
        look.sources(),
        [
            (ATLAS, cell(0, 0)),
            (ATLAS, cell(2, 2)),
            (ATLAS, cell(1, 0)),
            (ATLAS, cell(3, 0)),
            (ATLAS, cell(3, 2)),
            (ATLAS, cell(0, 3)),
        ]
    );
}

#[test]
fn the_theme_lists_every_nine_slice_and_sprite() {
    // Button normal, hover, pressed, disabled; toggle off, on; slider track, fill, knob; choice
    // left, right; focus ring.
    let expected = [
        cell(1, 0),
        cell(2, 0),
        cell(3, 0),
        cell(0, 1),
        cell(2, 1),
        cell(3, 1),
        cell(0, 2),
        cell(1, 2),
        cell(2, 2),
        cell(3, 2),
        cell(0, 3),
        cell(1, 1),
    ]
    .map(|cell| (ATLAS, cell));
    assert_eq!(theme().sources(), expected);
}

#[test]
fn a_ui_lists_its_theme_its_screens_backdrops_and_its_widgets_art() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec {
        backdrop: Some(dim()),
        ..ScreenSpec::default()
    });
    let panel = ui.add(
        ui.root(screen),
        Spec::panel(panel_look()).size(Length::Px(100.0), Length::Px(50.0)),
    );
    let icon = SpriteStyle {
        texture: TextureId(41),
        source: source(2.0, 3.0, 8.0, 8.0),
        tint: Color::WHITE,
    };
    ui.add(panel, Spec::image(icon, (8.0, 8.0)).hidden());
    let sources = ui.sources();
    for theme in theme().sources() {
        assert!(sources.contains(&theme), "{theme:?} from the theme");
    }
    // Hidden widgets count: they may show later.
    for drawn in [
        (ATLAS, cell(1, 3)),
        (ATLAS, cell(0, 0)),
        (TextureId(41), icon.source),
    ] {
        assert!(sources.contains(&drawn), "{drawn:?} in {sources:#?}");
    }
}

/// Two 16x16 cells edge to edge, red then blue, as the bleed the owner saw came from.
fn touching() -> Image {
    let mut rgba = Vec::new();
    for _y in 0..16 {
        for x in 0..32 {
            rgba.extend_from_slice(if x < 16 {
                &[200, 40, 40, 255]
            } else {
                &[40, 40, 200, 255]
            });
        }
    }
    Image::new((32, 16), rgba).unwrap()
}

#[test]
fn looks_over_touching_cells_are_named_at_load() {
    let art = TextureId(50);
    let red = SpriteStyle {
        texture: art,
        source: source(0.0, 0.0, 16.0, 16.0),
        tint: Color::WHITE,
    };
    let blue = SpriteStyle {
        source: source(16.0, 0.0, 16.0, 16.0),
        ..red
    };
    let mut look = touch_look();
    look.button = red;
    look.button_pressed = blue;
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(art, touching());
    let lints = atlas.gutter_lints(look.sources());
    assert_eq!(lints.len(), 2, "{lints:#?}");
    assert!(lints[0].contains("right"), "{}", lints[0]);
    assert!(lints[1].contains("left"), "{}", lints[1]);
    // A nine-slice is checked as its whole source, not its nine pieces, which are meant to meet.
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let whole = NineSlice {
        texture: art,
        source: source(0.0, 0.0, 32.0, 16.0),
        border: Insets::all(4.0),
        scale: 1.0,
        tint: Color::WHITE,
    };
    ui.add(ui.root(screen), Spec::panel(whole));
    let lints = atlas.gutter_lints(ui.sources());
    assert!(lints.is_empty(), "{lints:#?}");
}
