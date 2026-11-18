//! The walkable village, map build 8: the showcase on the map (`DECISIONS.md`, Nov 16, "map
//! build 8, the village on the map": "Map by default, plan on a key"; "the map view": the panel
//! and the buttons over the map's right side; Nov 16, "map build 6, the player": keys, click to
//! walk, a click on a villager opens its mind, E at a door). Checked through the scene and the
//! village, with no window.

use engine_minds::player::PlayerControl;
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use engine_platform::input::{ActionMap, Button, InputEvent, Key, MouseButton, PointerKind};
use engine_render::scene::Scene;
use minds_village::map_view::{FIGURES_LAYER, GROUND_LAYER, ZOOM, to_screen, to_world};
use minds_village::plan::{FIGURE, VIEWPORT};
use minds_village::show::{Action, Control, ROADS_LAYER, Showcase, bind_map_keys, textures};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn count_on(scene: &Scene, layer: i32) -> usize {
    scene
        .frame(1.0, VIEWPORT)
        .world
        .items
        .iter()
        .filter(|item| item.layer == layer)
        .count()
}

/// The keys bound as the window binds them.
fn keys() -> ActionMap<Action> {
    let mut map = ActionMap::new();
    bind_map_keys(&mut map);
    map
}

fn step_with(showcase: &mut Showcase, map: &mut ActionMap<Action>) {
    let frame = map.take_step();
    showcase.step(&frame);
}

fn opened() -> Showcase {
    let mut showcase = Showcase::on_maps(1);
    let mut map = keys();
    step_with(&mut showcase, &mut map);
    showcase.sync();
    showcase
}

fn press(map: &mut ActionMap<Action>, key: Key) {
    map.handle(InputEvent::KeyDown { key, repeat: false });
}

fn release(map: &mut ActionMap<Action>, key: Key) {
    map.handle(InputEvent::KeyUp { key });
}

fn click(map: &mut ActionMap<Action>, (x, y): (f64, f64)) {
    for event in [
        InputEvent::PointerMoved {
            id: 0,
            kind: PointerKind::Mouse,
            x,
            y,
        },
        InputEvent::PointerDown {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x,
            y,
        },
        InputEvent::PointerUp {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x,
            y,
        },
    ] {
        map.handle(event);
    }
}

fn player(showcase: &Showcase) -> Standing {
    let village = showcase.village();
    *village.world().get::<Standing>(village.player()).unwrap()
}

/// The showcase on the maps opens on the map, close in on the player, with the plan hidden.
#[test]
fn the_showcase_opens_on_the_map() {
    let showcase = opened();
    assert!(showcase.showing_map());
    assert!(count_on(showcase.scene(), GROUND_LAYER) > 0);
    assert!(count_on(showcase.scene(), FIGURES_LAYER) > 0);
    assert_eq!(
        count_on(showcase.scene(), ROADS_LAYER),
        0,
        "the plan is hidden"
    );
    assert_eq!(showcase.scene().frame(1.0, VIEWPORT).view.zoom, ZOOM);
}

/// The three notes along the foot of the screen sit on a dark, see-through band under them, so
/// they read on any ground (map build 7's demo, "A dark band behind them"): it is drawn before
/// the notes and spans them, on the map and on the plan.
#[test]
fn the_notes_sit_on_a_dark_band() {
    use engine_render::scene::Visual;
    use minds_village::plan::MAP;
    use minds_village::show::NOTES_BAND_LAYER;
    let mut showcase = opened();
    for view in ["map", "plan"] {
        let frame = showcase.scene().frame(1.0, VIEWPORT);
        let notes: Vec<_> = frame
            .screen
            .items
            .iter()
            .filter(|item| matches!(item.visual, Visual::Text { .. }))
            .filter(|item| item.transform.apply((0.0, 0.0)).1 > 990.0)
            .collect();
        assert_eq!(notes.len(), 3, "{view}: the three notes");
        let bands: Vec<_> = frame
            .screen
            .items
            .iter()
            .filter(|item| item.layer == NOTES_BAND_LAYER)
            .filter(|item| item.transform.apply((0.0, 0.0)).1 > 900.0)
            .collect();
        assert_eq!(bands.len(), 1, "{view}: one band at the foot");
        let band = bands[0];
        let Visual::Sprite(sprite) = band.visual else {
            panic!("the band is a sprite");
        };
        let (x, y) = band.transform.apply((0.0, 0.0));
        let (width, height) = sprite.size;
        for note in &notes {
            assert!(note.layer > band.layer, "{view}: the notes over the band");
            let (nx, ny) = note.transform.apply((0.0, 0.0));
            assert!(
                nx > x && ny > y && ny + 20.0 < y + height,
                "{view}: a note at {nx}, {ny}"
            );
        }
        assert!(
            x < MAP.x && x + width >= MAP.x + MAP.width,
            "{view}: as wide as the notes"
        );
        assert!(y + height <= VIEWPORT.1, "{view}: on the screen");
        let tint = sprite.tint;
        assert!(
            tint.r < 0.1 && tint.g < 0.1 && tint.b < 0.1,
            "{view}: dark: {tint:?}"
        );
        assert!(
            (0.85..1.0).contains(&tint.a),
            "{view}: see-through, but dark enough for the notes over the inn's pale wall: {}",
            tint.a
        );
        if view == "map" {
            let mut map = keys();
            press(&mut map, Key::Tab);
            step_with(&mut showcase, &mut map);
            release(&mut map, Key::Tab);
        }
    }
    assert!(!showcase.showing_map(), "the second pass was the plan");
}

/// The title and the status at the top sit on dark bands too, each fitted round its own text (Nov
/// 18, "Dark bands, as the notes"): on the map the title and the one line of the clock, on the plan
/// its longer title and both status lines.
#[test]
fn the_title_and_the_status_sit_on_dark_bands() {
    use engine_render::scene::Visual;
    use minds_village::show::NOTES_BAND_LAYER;
    let mut showcase = opened();
    let mut title_widths = Vec::new();
    for view in ["map", "plan"] {
        let frame = showcase.scene().frame(1.0, VIEWPORT);
        let texts: Vec<(f64, f64)> = frame
            .screen
            .items
            .iter()
            .filter(|item| matches!(item.visual, Visual::Text { .. }))
            .map(|item| item.transform.apply((0.0, 0.0)))
            .filter(|&(_, y)| y < 60.0)
            // On the map the status's second line is empty (decided Nov 17, "Map's own notes").
            .filter(|&(_, y)| !(view == "map" && y == 36.0))
            .collect();
        let bands: Vec<((f64, f64), (f64, f64), engine_render::color::Color)> = frame
            .screen
            .items
            .iter()
            .filter(|item| item.layer == NOTES_BAND_LAYER)
            .filter(|item| item.transform.apply((0.0, 0.0)).1 < 900.0)
            .map(|item| {
                let Visual::Sprite(sprite) = item.visual else {
                    panic!("a band is a sprite");
                };
                (item.transform.apply((0.0, 0.0)), sprite.size, sprite.tint)
            })
            .collect();
        assert_eq!(
            bands.len(),
            2,
            "{view}: a band for the title and one for the status"
        );
        // Every text at the top starts inside a band, with room for a line under it.
        for &(tx, ty) in &texts {
            assert!(
                bands.iter().any(|&((x, y), (w, h), _)| {
                    tx > x && tx < x + w && ty > y && ty + 20.0 < y + h
                }),
                "{view}: the text at {tx}, {ty} is on a band"
            );
        }
        for &(_, (w, h), tint) in &bands {
            assert!(
                w > 100.0 && h > 20.0 && h < 90.0,
                "{view}: fitted: {w} by {h}"
            );
            assert!(tint.r < 0.1 && tint.g < 0.1 && tint.b < 0.1 && (0.5..1.0).contains(&tint.a));
        }
        let title = bands
            .iter()
            .find(|((x, _), _, _)| *x < 100.0)
            .expect("the title's band");
        title_widths.push(title.1.0);
        // The map's one status line, the clock and speed, is about 280 pixels: its band fits it
        // rather than the whole column (the review, Nov 18).
        if view == "map" {
            let status = bands
                .iter()
                .find(|((x, _), _, _)| *x > 1000.0)
                .expect("the status's band");
            assert!(
                status.1.0 < 400.0,
                "the clock's band fits it: {}",
                status.1.0
            );
        }
        if view == "map" {
            let mut map = keys();
            press(&mut map, Key::Tab);
            step_with(&mut showcase, &mut map);
            release(&mut map, Key::Tab);
            showcase.sync();
        }
    }
    assert!(
        title_widths[1] > title_widths[0] + 20.0,
        "the plan's longer title has a wider band: {title_widths:?}"
    );
}

/// The map stops at the buttons (Nov 18, "Map stops at the buttons"): an opaque dark column covers the
/// screen from the open area's edge to the right, the whole height, under the buttons, the panel and
/// the status, so nothing on the map shows behind them.
#[test]
fn a_dark_column_stands_behind_the_buttons() {
    use engine_render::scene::Visual;
    use minds_village::show::{COLUMN_LAYER, NOTES_BAND_LAYER};
    let showcase = opened();
    let frame = showcase.scene().frame(1.0, VIEWPORT);
    let columns: Vec<_> = frame
        .screen
        .items
        .iter()
        .filter(|item| item.layer == COLUMN_LAYER)
        .collect();
    assert_eq!(columns.len(), 1);
    let Visual::Sprite(sprite) = columns[0].visual else {
        panic!("the column is a sprite");
    };
    let (x, y) = columns[0].transform.apply((0.0, 0.0));
    assert_eq!(
        (x, y),
        (1340.0, 0.0),
        "from the open area's edge, at the top"
    );
    assert_eq!(
        sprite.size,
        (VIEWPORT.0 - 1340.0, VIEWPORT.1),
        "to the right, the whole height"
    );
    let tint = sprite.tint;
    assert!(
        tint.r < 0.1 && tint.g < 0.1 && tint.b < 0.1 && tint.a == 1.0,
        "{tint:?}"
    );
    assert!(
        COLUMN_LAYER < NOTES_BAND_LAYER,
        "under the bands and the text"
    );
}

/// Tab shows the plan of the whole village, with its roads, places and dots, and Tab again the
/// map.
#[test]
fn tab_switches_between_the_map_and_the_plan() {
    let mut showcase = opened();
    let mut map = keys();
    press(&mut map, Key::Tab);
    step_with(&mut showcase, &mut map);
    release(&mut map, Key::Tab);
    assert!(!showcase.showing_map());
    assert_eq!(count_on(showcase.scene(), ROADS_LAYER), 14);
    assert_eq!(count_on(showcase.scene(), GROUND_LAYER), 0);
    assert_eq!(count_on(showcase.scene(), FIGURES_LAYER), 0);
    let view = showcase.scene().frame(1.0, VIEWPORT).view;
    assert_eq!(view.zoom, 1.0);
    assert_eq!(view.center, (VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0));
    step_with(&mut showcase, &mut map);
    press(&mut map, Key::Tab);
    step_with(&mut showcase, &mut map);
    assert!(showcase.showing_map());
    assert!(count_on(showcase.scene(), GROUND_LAYER) > 0);
    assert_eq!(count_on(showcase.scene(), ROADS_LAYER), 0);
}

/// The arrow keys and WASD walk the player: right walks it east, facing east; letting go stops
/// it.
#[test]
fn the_keys_walk_the_player() {
    for key in [Key::ArrowRight, Key::KeyD] {
        let mut showcase = opened();
        let mut map = keys();
        let start = player(&showcase).at();
        press(&mut map, key);
        for _ in 0..30 {
            step_with(&mut showcase, &mut map);
        }
        release(&mut map, key);
        let walked = player(&showcase);
        assert!(
            walked.at().0 > start.0 + 0.5,
            "{key:?}: {:?} from {start:?}",
            walked.at()
        );
        assert!((walked.at().1 - start.1).abs() < 1.0e-3, "{key:?}");
        assert_eq!(walked.facing(), (1.0, 0.0), "{key:?}");
        step_with(&mut showcase, &mut map);
        let stopped = player(&showcase).at();
        step_with(&mut showcase, &mut map);
        assert_eq!(player(&showcase).at(), stopped, "{key:?}");
    }
}

/// A click on a villager anywhere in view opens its mind in the panel over the map's right side.
#[test]
fn a_click_on_a_villager_opens_its_mind() {
    let mut showcase = opened();
    let mut map = keys();
    // The first villager, stood three cells west of the player, on the market's open ground.
    let start = player(&showcase).at();
    let entity = showcase.village().villagers()[0].entity;
    showcase
        .village_mut()
        .world_mut()
        .get_mut::<Standing>(entity)
        .unwrap()
        .stand((start.0 - 3.0, start.1));
    step_with(&mut showcase, &mut map);
    let view = showcase.map_view().unwrap().view();
    // Clicked on its figure's middle, where it is drawn now.
    let (at, feet) = showcase
        .map_view()
        .unwrap()
        .figures_shown()
        .into_iter()
        .find(|(at, _)| *at == 0)
        .expect("the first villager in view");
    let (x, y) = to_screen(view, (feet.0, feet.1 - FIGURE.1 / 2.0));
    assert!(
        (100.0..1300.0).contains(&x) && (100.0..1000.0).contains(&y),
        "{x}, {y}"
    );
    click(&mut map, to_screen(view, (feet.0, feet.1 - FIGURE.1 / 2.0)));
    step_with(&mut showcase, &mut map);
    let name = showcase.village().villagers()[at].name.clone();
    assert_eq!(showcase.opened(), Some(name.as_str()));
    showcase.sync();
    assert!(showcase.panel_bottom().is_some(), "the panel is open");
    // The player didn't set off for the spot.
    let control = showcase
        .village()
        .world()
        .get::<PlayerControl>(showcase.village().player())
        .unwrap();
    assert!(!control.walking_to_click());
}

/// A click on open ground walks the player there by the shortest way.
#[test]
fn a_click_on_the_ground_walks_the_player_there() {
    let mut showcase = opened();
    let mut map = keys();
    let start = player(&showcase).at();
    let view = showcase.map_view().unwrap().view();
    let tile = f64::from(showcase.village().maps()[0].1.tile());
    // Two cells west of the player, on its row: open market ground.
    let target = ((f64::from(start.0) - 2.0) * tile, f64::from(start.1) * tile);
    click(&mut map, to_screen(view, target));
    for _ in 0..90 {
        step_with(&mut showcase, &mut map);
    }
    let at = player(&showcase).at();
    let cell = (
        (target.0 / tile).floor() as f32,
        (target.1 / tile).floor() as f32,
    );
    assert_eq!((at.0.floor(), at.1.floor()), cell, "{at:?}");
    assert_eq!(showcase.opened(), None);
}

/// A click on a button presses the button and doesn't walk the player.
#[test]
fn a_click_on_a_button_does_not_walk_the_player() {
    let mut showcase = opened();
    let mut map = keys();
    let start = player(&showcase).at();
    click(&mut map, showcase.button_centre(Control::Wolf));
    step_with(&mut showcase, &mut map);
    for _ in 0..30 {
        step_with(&mut showcase, &mut map);
    }
    assert_eq!(showcase.village().attacks(), 1);
    assert_eq!(player(&showcase).at(), start);
}

/// E beside a door opens or shuts it.
#[test]
fn e_at_a_door_opens_or_shuts_it() {
    let mut showcase = opened();
    let mut map = keys();
    let village_map = showcase.village().maps()[0].1.clone();
    let house = village_map
        .things()
        .iter()
        .find(|thing| thing.kind == "house")
        .unwrap();
    let (x, y) = house.door_cell().unwrap();
    let entity = showcase.village().player();
    showcase
        .village_mut()
        .world_mut()
        .get_mut::<Standing>(entity)
        .unwrap()
        .stand((x as f32 + 0.5, y as f32 + 0.5));
    let open = |showcase: &Showcase| {
        let census = showcase.village().world().resource::<Census>().unwrap();
        census.ground_of(0).unwrap().door_open(&house.name)
    };
    let before = open(&showcase).expect("a door");
    press(&mut map, Key::KeyE);
    step_with(&mut showcase, &mut map);
    release(&mut map, Key::KeyE);
    assert_eq!(open(&showcase), Some(!before));
}

/// The keys the map binds: the arrows and WASD to walk, E for a door, Tab for the plan; Enter,
/// Space and Escape for the buttons as before.
#[test]
fn the_map_binds_its_keys() {
    let mut map = keys();
    for (key, action) in [
        (Key::ArrowUp, Action::WalkUp),
        (Key::KeyW, Action::WalkUp),
        (Key::ArrowDown, Action::WalkDown),
        (Key::KeyS, Action::WalkDown),
        (Key::ArrowLeft, Action::WalkLeft),
        (Key::KeyA, Action::WalkLeft),
        (Key::ArrowRight, Action::WalkRight),
        (Key::KeyD, Action::WalkRight),
        (Key::KeyE, Action::Door),
        (Key::Tab, Action::Plan),
        (Key::Enter, Action::Confirm),
        (Key::Escape, Action::Back),
    ] {
        press(&mut map, key);
        let frame = map.take_step();
        assert!(frame.held(action), "{key:?}");
        release(&mut map, key);
        let _ = map.take_step();
    }
    let _ = Button::Key(Key::Tab);
}

/// The screen and the world agree: a point taken to the screen and back is where it was.
#[test]
fn a_point_goes_to_the_screen_and_back() {
    let showcase = opened();
    let view = showcase.map_view().unwrap().view();
    for point in [(100.0, 200.0), (4100.5, 2900.25)] {
        let back = to_world(view, to_screen(view, point));
        assert!((back.0 - point.0).abs() < 1.0e-9 && (back.1 - point.1).abs() < 1.0e-9);
    }
    // The view's middle is the screen's.
    assert_eq!(
        to_screen(view, view.center),
        (VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0)
    );
}

/// The textures loaded for the showcase hold the traveller's and the villagers' pixel sheets, the
/// shadow and every plain colour.
#[test]
fn the_textures_hold_the_traveller_and_the_plain_colours() {
    let textures = textures().unwrap();
    let ids: Vec<u32> = textures.iter().map(|(id, _)| id.0).collect();
    assert!(ids.contains(&minds_village::map_view::TRAVELLER_TEXTURE));
    assert!(ids.contains(&minds_village::map_view::VILLAGERS_TEXTURE));
    assert!(ids.contains(&minds_village::map_view::FIGURE_SHADOW_TEXTURE));
    for (id, _) in minds_village::map_view::swatch_images() {
        assert!(ids.contains(&id.0), "{id:?}");
    }
    let sheet = textures
        .iter()
        .find(|(id, _)| id.0 == minds_village::map_view::TRAVELLER_TEXTURE)
        .unwrap();
    assert_eq!(
        sheet.1.rgba(),
        minds_village::figures::to_pixels(
            &minds_village::figures::draw_traveller(minds_village::show::traveller_seed()),
            &minds_village::figures::figure_palette().unwrap()
        )
        .rgba(),
        "the traveller reduced to pixels (map build 7)"
    );
}

// --- the script's hand on the map (map build 8, the stills: "A new script on the map") ---

/// The script walks the player as a click would: `walk_to` a cell, and the steps that follow
/// bring it there.
#[test]
fn the_script_walks_the_player_as_a_click_does() {
    let mut showcase = opened();
    let start = player(&showcase).at();
    let cell = (start.0 as u32 - 2, start.1 as u32);
    showcase.walk_to(cell);
    for _ in 0..90 {
        showcase.step_alone();
    }
    let at = player(&showcase).at();
    assert_eq!((at.0.floor() as u32, at.1.floor() as u32), cell, "{at:?}");
}

/// The script presses E as the key does: beside a door, it opens or shuts it.
#[test]
fn the_script_presses_e_as_the_key_does() {
    let mut showcase = opened();
    let village_map = showcase.village().maps()[0].1.clone();
    let house = village_map
        .things()
        .iter()
        .find(|thing| thing.kind == "house")
        .unwrap();
    let (x, y) = house.door_cell().unwrap();
    let entity = showcase.village().player();
    showcase
        .village_mut()
        .world_mut()
        .get_mut::<Standing>(entity)
        .unwrap()
        .stand((x as f32 + 0.5, y as f32 + 0.5));
    let open = |showcase: &Showcase| {
        let census = showcase.village().world().resource::<Census>().unwrap();
        census.ground_of(0).unwrap().door_open(&house.name)
    };
    let before = open(&showcase).expect("a door");
    showcase.press_door();
    showcase.step_alone();
    assert_eq!(open(&showcase), Some(!before));
    showcase.press_door();
    showcase.step_alone();
    assert_eq!(open(&showcase), Some(before));
}

/// The script presses Tab as the key does: the plan shows, and again the map.
#[test]
fn the_script_presses_tab_as_the_key_does() {
    let mut showcase = opened();
    assert!(showcase.showing_map());
    showcase.press_plan();
    showcase.step_alone();
    assert!(!showcase.showing_map());
    showcase.press_plan();
    showcase.step_alone();
    assert!(showcase.showing_map());
}

/// On the map the place washes show the feelings, so an open villager's panel lists no bars for
/// them (mine, not asked), and every villager's panel ends on the screen. The map village has
/// more feelings than the plan's (warmth and privacy), and with the bars a full mind's panel ran
/// off the bottom of the first map stills.
#[test]
fn on_the_map_an_open_villagers_panel_ends_on_the_screen() {
    let mut showcase = opened();
    showcase.act(Control::Speed);
    // Five game minutes at eight times speed.
    for _ in 0..2_250 {
        showcase.step_alone();
    }
    let names: Vec<String> = showcase
        .village()
        .villagers()
        .iter()
        .map(|villager| villager.name.clone())
        .collect();
    for name in &names {
        assert!(showcase.open_named(name));
        showcase.step_alone();
        showcase.step_alone();
        let bottom = showcase.panel_bottom().expect("someone is open");
        assert!(bottom <= 1080.0, "{name}'s panel ends at {bottom}");
    }
    showcase.act(Control::Close);
    showcase.step_alone();
    showcase.step_alone();
    assert_eq!(showcase.panel_bottom(), None, "no panel with nobody open");
}

/// On the map the screen has its own words (decided Nov 17, "Map's own notes"): a title for the
/// walkable village, the clock and speed alone, and notes on the keys and on what the map's marks
/// mean; the plan view keeps its own.
#[test]
fn the_map_has_its_own_words_and_the_plan_keeps_its() {
    let mut showcase = opened();
    assert!(showcase.showing_map());
    assert_eq!(showcase.title(), "The walkable village: Living Minds");
    let [clock, rest] = showcase.status_lines();
    assert!(clock.contains("game time, speed"), "{clock}");
    assert!(rest.is_empty(), "{rest}");
    let notes = showcase.notes().join(" ");
    for words in [
        "WASD",
        "a click",
        "E opens or shuts",
        "Tab shows the plan",
        "fear the mill",
        "red a quarrel",
        "A wash",
        "pale ring",
        "heard",
    ] {
        assert!(notes.contains(words), "{words}: {notes}");
    }
    assert!(!notes.contains("Arrived"), "{notes}");
    showcase.press_plan();
    showcase.step_alone();
    assert_eq!(showcase.title(), "Fear at the mill: Living Minds, Phase 0");
    assert!(showcase.status_lines()[1].contains("fear the mill"));
    assert!(showcase.notes()[1].starts_with("Arrived"));
}

/// The map's pixel art is sampled nearest, so its pixels stay whole blocks at 4x (Nov 18, "Nearest
/// for pixel art"; the engine's `Sampling::Nearest`): the showcase loads two atlases, the painted
/// art (the plan's pictures and figures, the ring, the buttons' sheet) sampled linear and the map's
/// tiles, roofs, walls, furniture, figures and plain colours sampled nearest; every texture is in
/// exactly one.
#[test]
fn the_map_art_is_sampled_nearest() {
    use engine_render::atlas::Sampling;
    use minds_village::map_view::{
        figure_images, ground_tile_images, roof_images, swatch_images, thing_images, wall_images,
    };
    use minds_village::show::{atlases, is_pixel_art};
    let (painted, pixel) = atlases().unwrap();
    assert_eq!(painted.sampling(), Sampling::Linear);
    assert_eq!(pixel.sampling(), Sampling::Nearest);
    let map_art: Vec<u32> = figure_images()
        .unwrap()
        .into_iter()
        .chain(ground_tile_images())
        .chain(roof_images())
        .chain(wall_images())
        .chain(thing_images())
        .chain(swatch_images())
        .map(|(id, _)| id.0)
        .collect();
    for (id, _) in textures().unwrap() {
        assert_eq!(
            is_pixel_art(id),
            map_art.contains(&id.0),
            "texture {}: in the pixel art's atlas only if it is the map's art",
            id.0
        );
    }
}
