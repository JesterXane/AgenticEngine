//! Living Minds Phase 0 step 15: the overlay. Which NPC is open and whose feelings the heatmap
//! shows decide what the panel says and how the map is tinted.

#[path = "../../ui/tests/common/mod.rs"]
mod common;

use common::*;
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::data::WorldSchema;
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::inspect::{INSPECTOR_SET, VillageFeelings, inspect, survey_place_feelings};
use engine_minds::known::{EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::start::StartState;
use engine_minds_overlay::heat::{Heatmap, RegionRects};
use engine_minds_overlay::panel::{MindPanel, PanelLook};
use engine_minds_overlay::{HeatOf, MindOverlay};
use engine_render::backend::RenderBackend;
use engine_render::color::Color;
use engine_render::scene::{Rect as WorldRect, Scene, TextureId};
use engine_testkit::render::{RecordingBackend, describe};
use engine_ui::{ScreenSpec, SpriteStyle, Ui};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const FORD: RegionId = RegionId(2);

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "ford" } ],
            "links": [],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#).unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "villager": ["ada", "bo"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// A villager who knows the regions given and has these feelings about them.
fn villager(world: &mut World, name: &str, feelings: &[(RegionId, f32)]) -> Entity {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    let mut places = PlaceFeelings::default();
    for &(region, feeling) in feelings {
        known.learn(numbers.of_region(region).unwrap());
        places.set(region, feeling, geography().at(0.0));
    }
    world.spawn((
        Whereabouts(MARKET),
        WorldNumber(numbers.named(name).unwrap()),
        known,
        places,
    ))
}

/// Ada fears the mill and is fond of the market. Bo fears the mill less and has been to the ford.
/// The village's survey has run.
fn village() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(VillageFeelings::default());
    let ada = villager(&mut world, "ada", &[(MARKET, 0.5), (MILL, -0.8)]);
    let bo = villager(&mut world, "bo", &[(MILL, -0.4), (FORD, 0.2)]);
    let mut schedule = Schedule::new();
    schedule.add(survey_place_feelings.in_set(INSPECTOR_SET));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    (world, ada, bo)
}

fn rects() -> RegionRects {
    let mut rects = RegionRects::default();
    for (index, region) in [MARKET, MILL, FORD].into_iter().enumerate() {
        rects.set(
            region,
            WorldRect {
                x: index as f64 * 100.0,
                y: 0.0,
                width: 80.0,
                height: 60.0,
            },
        );
    }
    rects
}

fn swatch() -> SpriteStyle {
    SpriteStyle {
        texture: TextureId(7),
        source: WorldRect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        tint: Color::WHITE,
    }
}

/// A UI with one open screen, and an overlay whose panel is on it.
fn overlay() -> (Ui, MindOverlay) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let panel = MindPanel::new(
        &mut ui,
        root,
        PanelLook {
            background: panel_look(),
            offset: (10.0, 10.0),
            width: 200.0,
            padding: 6.0,
            spacing: 2.0,
        },
    );
    ui.open(screen);
    (ui, MindOverlay::new(panel, Heatmap::new(swatch(), 50)))
}

fn close_to(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

/// The feeling shown for a region, if any.
fn shown(overlay: &MindOverlay, world: &World, region: RegionId) -> Option<f32> {
    overlay
        .feelings(world)
        .into_iter()
        .find(|(listed, _, _)| *listed == region)
        .map(|(_, _, feeling)| feeling)
}

fn drawn(ui: &mut Ui, scene: &mut Scene) -> Vec<String> {
    let fonts = fonts();
    step(ui, &mut map(), &fonts, &[]);
    ui.sync(scene, &fonts);
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (320.0, 180.0)));
    describe(&backend.frames.pop().unwrap())
}

// --- whose feelings ---

#[test]
fn a_new_overlay_has_nothing_open_and_shows_the_village() {
    let (world, _ada, _bo) = village();
    let (_ui, overlay) = overlay();
    assert_eq!(overlay.opened(), None);
    assert_eq!(overlay.heat(), HeatOf::Open);
    // Each mean is over Ada and Bo. Only one of them has a feeling about the market, and one
    // about the ford, and the other counts as 0 there (the owner's choice, Nov 13).
    assert!(close_to(shown(&overlay, &world, MILL).unwrap(), -0.6));
    assert!(close_to(shown(&overlay, &world, MARKET).unwrap(), 0.25));
    assert!(close_to(shown(&overlay, &world, FORD).unwrap(), 0.1));
}

#[test]
fn with_an_npc_open_the_heatmap_is_its_own_feelings() {
    let (world, ada, _bo) = village();
    let (_ui, mut overlay) = overlay();
    overlay.open(ada);
    assert_eq!(overlay.opened(), Some(ada));
    assert!(close_to(shown(&overlay, &world, MILL).unwrap(), -0.8));
    assert!(close_to(shown(&overlay, &world, MARKET).unwrap(), 0.5));
    assert_eq!(
        shown(&overlay, &world, FORD),
        None,
        "Ada has never heard of the ford"
    );
}

#[test]
fn the_heatmap_can_be_switched_to_the_village_with_an_npc_open() {
    let (world, ada, _bo) = village();
    let (_ui, mut overlay) = overlay();
    overlay.open(ada);
    overlay.set_heat(HeatOf::Village);
    assert!(close_to(shown(&overlay, &world, MILL).unwrap(), -0.6));
    assert!(shown(&overlay, &world, FORD).is_some());
    overlay.set_heat(HeatOf::Open);
    assert!(close_to(shown(&overlay, &world, MILL).unwrap(), -0.8));
    overlay.close();
    assert!(
        close_to(shown(&overlay, &world, MILL).unwrap(), -0.6),
        "back to the village"
    );
}

/// The village's mean comes from the survey. A game that hasn't scheduled it has no village
/// heatmap.
#[test]
fn without_the_survey_there_is_no_village_heatmap() {
    let (mut world, _ada, _bo) = village();
    world.remove_resource::<VillageFeelings>();
    let (_ui, overlay) = overlay();
    assert!(overlay.feelings(&world).is_empty());
}

// --- the panel's lines ---

/// With a map to tint, the panel is the open NPC's view and nothing else.
#[test]
fn with_a_map_the_panel_is_the_open_npcs_view() {
    let (mut world, ada, _bo) = village();
    world.insert_resource(rects());
    let (_ui, mut overlay) = overlay();
    assert!(
        overlay.lines(&world).is_empty(),
        "nothing open, and the map shows the village"
    );
    overlay.open(ada);
    assert_eq!(overlay.lines(&world), inspect(&world, ada).unwrap().lines());
    assert!(overlay.lines(&world)[0].starts_with("ada, in market"));
}

/// With no rectangles from the game there is no map, so the panel lists a bar a region.
#[test]
fn without_a_map_the_panel_lists_a_bar_for_each_feeling() {
    let (world, ada, _bo) = village();
    let (_ui, mut overlay) = overlay();
    assert_eq!(
        overlay.lines(&world),
        [
            "village feelings:",
            "  market +0.25 [..........|###.......]",
            "  mill -0.60 [....######|..........]",
            "  ford +0.10 [..........|#.........]",
        ]
    );

    overlay.open(ada);
    let lines = overlay.lines(&world);
    let view = inspect(&world, ada).unwrap().lines();
    assert_eq!(lines[..view.len()], view[..]);
    assert_eq!(
        lines[view.len()..],
        [
            "feelings of ada:",
            "  market +0.50 [..........|#####.....]",
            "  mill -0.80 [..########|..........]",
        ]
    );

    overlay.set_heat(HeatOf::Village);
    assert!(
        overlay
            .lines(&world)
            .contains(&"village feelings:".to_owned())
    );
}

/// A game that shows the feelings some other way, as the walkable village's map does with its
/// place washes, can leave the bars out: the panel is then the open NPC's view and nothing else,
/// as with a map to tint.
#[test]
fn a_game_can_leave_the_bars_out() {
    let (world, ada, _bo) = village();
    let (_ui, mut overlay) = overlay();
    assert!(overlay.lists_bars());
    overlay.set_bars(false);
    assert!(!overlay.lists_bars());
    assert!(overlay.lines(&world).is_empty());
    overlay.open(ada);
    assert_eq!(overlay.lines(&world), inspect(&world, ada).unwrap().lines());
    overlay.set_bars(true);
    assert!(overlay.lines(&world).len() > inspect(&world, ada).unwrap().lines().len());
}

// --- on screen ---

#[test]
fn updating_draws_the_heatmap_in_the_world_and_the_panel_on_the_screen() {
    let (mut world, ada, _bo) = village();
    world.insert_resource(rects());
    let (mut ui, mut overlay) = overlay();
    let mut scene = Scene::new();

    // Nothing open: the village's three regions on the map, and no panel.
    overlay.update(&world, &mut ui, &mut scene);
    let lines = drawn(&mut ui, &mut scene);
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("world layer 50: sprite"))
            .count(),
        3
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("screen")),
        "{lines:#?}"
    );

    // Ada open: her two regions on the map, and her view on the panel.
    overlay.open(ada);
    overlay.update(&world, &mut ui, &mut scene);
    let lines = drawn(&mut ui, &mut scene);
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("world layer 50: sprite"))
            .count(),
        2
    );
    let texts = lines.iter().filter(|line| line.contains(": text ")).count();
    assert_eq!(texts, inspect(&world, ada).unwrap().lines().len());
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("screen") && line.contains(": sprite "))
            .count(),
        9
    );
}

#[test]
fn without_a_map_updating_draws_only_the_panel() {
    let (world, ada, _bo) = village();
    let (mut ui, mut overlay) = overlay();
    let mut scene = Scene::new();
    overlay.open(ada);
    overlay.update(&world, &mut ui, &mut scene);
    let lines = drawn(&mut ui, &mut scene);
    assert!(
        !lines.iter().any(|line| line.starts_with("world")),
        "{lines:#?}"
    );
    assert_eq!(
        lines.iter().filter(|line| line.contains(": text ")).count(),
        overlay.lines(&world).len()
    );
}

/// Taking the rectangles away takes the heatmap off the map.
#[test]
fn the_heatmap_goes_when_the_rectangles_do() {
    let (mut world, _ada, _bo) = village();
    world.insert_resource(rects());
    let (mut ui, mut overlay) = overlay();
    let mut scene = Scene::new();
    overlay.update(&world, &mut ui, &mut scene);
    world.remove_resource::<RegionRects>();
    overlay.update(&world, &mut ui, &mut scene);
    let lines = drawn(&mut ui, &mut scene);
    assert!(
        !lines.iter().any(|line| line.starts_with("world")),
        "{lines:#?}"
    );
}

#[test]
fn an_open_npc_that_is_gone_is_closed() {
    let (mut world, ada, _bo) = village();
    world.insert_resource(rects());
    let (mut ui, mut overlay) = overlay();
    let mut scene = Scene::new();
    overlay.open(ada);
    overlay.update(&world, &mut ui, &mut scene);
    world.despawn(ada);
    overlay.update(&world, &mut ui, &mut scene);
    assert_eq!(overlay.opened(), None);
    let lines = drawn(&mut ui, &mut scene);
    assert!(
        !lines.iter().any(|line| line.starts_with("screen")),
        "{lines:#?}"
    );
}

/// A game whose panel has to fit a screen asks for the short form of a view (Living Minds
/// Phase 1 step 2d, build 10).
#[test]
fn a_brief_overlay_shows_the_short_form() {
    let (mut world, ada, _bo) = village();
    // With a map to tint, so the panel is the view and nothing else.
    world.insert_resource(rects());
    let (_ui, mut overlay) = overlay();
    assert!(!overlay.is_brief());
    overlay.open(ada);
    overlay.set_brief(true);
    assert!(overlay.is_brief());
    let view = inspect(&world, ada).unwrap();
    assert_eq!(overlay.lines(&world), view.brief());
    overlay.set_brief(false);
    assert_eq!(overlay.lines(&world), view.lines());
}
