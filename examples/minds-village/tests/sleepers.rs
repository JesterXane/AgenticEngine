//! Routines build 4: how a sleeper is shown (`DECISIONS.md`, Nov 18, "How a sleeper is shown:
//! Hidden in its house"). On the map a villager who sleeps at home goes into its house and isn't
//! drawn until it wakes; one sleeping in the open is drawn lying down. In the plan view a
//! sleeper's dot is dimmed. The mind panel says it is sleeping.

use engine_platform::input::ActionMap;
use engine_render::backend::RenderBackend;
use engine_render::scene::Scene;
use engine_testkit::render::{RecordingBackend, describe};
use minds_village::show::{Action, Control, DOTS_LAYER, Showcase};
use minds_village::sim::{Sleeping, Village};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn drawn(scene: &Scene) -> Vec<String> {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (1920.0, 1080.0)));
    describe(&backend.frames.pop().unwrap())
}

fn steps(showcase: &mut Showcase, count: u32) {
    for _ in 0..count {
        let frame = ActionMap::<Action>::new().take_step();
        showcase.step(&frame);
    }
}

/// Fifty game minutes in, fast-forwarded: the middle of the first night, when nearly everyone
/// sleeps (measured Nov 18: all 50 at 50 game minutes in the plan's village, 46 on the maps).
fn first_night(mut showcase: Showcase) -> Showcase {
    showcase.act(Control::Speed);
    showcase.act(Control::Speed);
    assert_eq!(showcase.village().speed(), 120);
    // Two game seconds a step at 120 times.
    steps(&mut showcase, 3000 / 2);
    showcase.sync();
    showcase
}

fn sleeping(village: &Village) -> Vec<(usize, Sleeping)> {
    village
        .villagers()
        .iter()
        .enumerate()
        .filter_map(|(at, villager)| village.sleeping(villager.entity).map(|how| (at, how)))
        .collect()
}

/// In the plan view each sleeper's dot is dimmed, and nobody else's is: nobody fears anything
/// yet, so the only dots not in their own colours are the sleepers'.
#[test]
fn a_sleepers_dot_is_dimmed() {
    let showcase = first_night(Showcase::new(1));
    assert!(showcase.status().contains("0 of 50 fear the mill"));
    let asleep = sleeping(showcase.village()).len();
    assert!(asleep >= 25, "{asleep}");
    let prefix = format!("world layer {DOTS_LAYER}: sprite ");
    let tinted = drawn(showcase.scene())
        .iter()
        .filter(|line| line.starts_with(&prefix) && line.contains(" tint ("))
        .count();
    assert_eq!(tinted, asleep);
}

/// On the map a villager asleep in its house is not drawn; one asleep in the open is drawn,
/// lying down; nobody awake is drawn lying.
#[test]
fn on_the_map_sleepers_are_hidden_in_their_houses_or_lie_in_the_open() {
    let showcase = first_night(Showcase::on_maps(1));
    let village = showcase.village();
    let asleep = sleeping(village);
    assert!(asleep.len() >= 25, "{}", asleep.len());
    let view = showcase.map_view().unwrap();
    let shown: Vec<usize> = view.figures_shown().iter().map(|(at, _)| *at).collect();
    let lying = view.lying_shown();
    let mut in_the_open = 0;
    for &(at, how) in &asleep {
        let name = &village.villagers()[at].name;
        match how {
            Sleeping::InItsHouse => assert!(!shown.contains(&at), "{name} is drawn in bed"),
            Sleeping::InTheOpen => {
                in_the_open += 1;
                assert!(lying.contains(&at), "{name} sleeps out standing up");
            }
        }
    }
    // Of the four with no home, Grace and Walter sleep out by now; Giles and Ralph stay up past
    // dawn (measured Nov 18, once villagers could eat and rest on the maps).
    assert!(in_the_open >= 2, "{in_the_open}");
    for at in lying {
        assert!(
            asleep.iter().any(|&(sleeper, _)| sleeper == at),
            "{} lies down awake",
            village.villagers()[at].name
        );
    }
}

/// The mind panel says a sleeper is sleeping, and where.
#[test]
fn the_panel_says_a_sleeper_is_sleeping() {
    let mut showcase = first_night(Showcase::on_maps(1));
    let village = showcase.village();
    let (at, how) = *sleeping(village)
        .iter()
        .find(|(_, how)| *how == Sleeping::InItsHouse)
        .expect("someone asleep at home");
    let name = village.villagers()[at].name.clone();
    let house = match village
        .world()
        .get::<engine_minds::homes::Home>(village.villagers()[at].entity)
        .unwrap()
        .0
    {
        Some(house) => house,
        None => panic!("{name} has no house"),
    };
    let world = village.world();
    let number = world
        .get::<engine_minds::known::WorldNumber>(house)
        .unwrap()
        .0;
    let house_name = world
        .resource::<engine_minds::known::EntityNumbers>()
        .unwrap()
        .name(number)
        .unwrap()
        .to_owned();
    assert_eq!(how, Sleeping::InItsHouse);
    assert!(showcase.open_named(&name));
    // The panel fills in on the next step.
    steps(&mut showcase, 1);
    let texts = showcase.sync();
    let doing = texts
        .set
        .iter()
        .map(|(_, spec)| spec.string.clone())
        .find(|string| string.starts_with("doing"))
        .expect("a doing line");
    assert!(
        doing.starts_with(&format!("doing: sleeping in {house_name}")),
        "{doing}"
    );
}
