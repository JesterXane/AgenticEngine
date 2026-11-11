//! Spectacle presets (`DECISIONS.md`, "3c step 7, spectacle presets"): one call adds an
//! effect's nodes and hands back its kicks.

use engine_render::particles::{particle_in, plan};
use engine_render::scene::{Flash, Scene, Visual};
use engine_render::spectacle::{
    Explosion, Fire, Impact, Kick, Magic, Place, Spectacle, explosion, fire, impact, magic,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Every emitter the frame draws, with its ancestors, checks and plans; and how many particles
/// are live at `time`.
fn live(scene: &Scene, time: f64) -> usize {
    let mut scene = scene.clone();
    scene.teleport_time(time);
    let frame = scene.frame(1.0, (480.0, 270.0));
    let mut count = 0;
    for item in &frame.world.items {
        let Visual::Particles(e) = item.visual else {
            continue;
        };
        let chain: Vec<_> = std::iter::once(e)
            .chain(item.ancestors.iter().copied())
            .collect();
        for c in &chain {
            assert_eq!(c.check(), Ok(()), "{c:?}");
        }
        let levels = plan(&chain).expect("a planned chain");
        count += (0..levels[0].slots)
            .filter(|&s| particle_in(&chain, &levels, s, time).is_some())
            .count();
    }
    count
}

fn added(scene: &mut Scene, add: impl FnOnce(&mut Scene) -> Spectacle) -> Spectacle {
    let before = scene.len();
    let s = add(scene);
    assert_eq!(scene.len() - before, s.nodes.len(), "it hands back every node it adds");
    s
}

#[test]
fn an_explosion_goes_off_once_with_its_kicks() {
    let mut scene = Scene::new();
    let settings = Explosion::default();
    let s = added(&mut scene, |sc| {
        explosion(sc, Place::world((240.0, 135.0), 0), 10.0, &settings)
    });
    assert_eq!(s.kick.trauma, settings.trauma);
    assert_eq!(s.kick.hitstop, settings.hitstop);
    assert_eq!(s.kick.flash.amount, settings.flash);
    assert_eq!(s.kick.node_flash, None);
    let ends = s.ends.expect("a one-off ends");
    assert_eq!(live(&scene, 9.9), 0, "nothing before it goes off");
    assert!(live(&scene, 10.05) > settings.sparks as usize, "sparks and more just after");
    assert_eq!(live(&scene, ends + 0.01), 0, "nothing once it ends");
}

#[test]
fn a_hit_flashes_its_node_and_its_sparks_land_on_the_surface() {
    let mut scene = Scene::new();
    let s = added(&mut scene, |sc| {
        impact(sc, Place::world((100.0, 100.0), 0), 2.0, &Impact::default())
    });
    assert_eq!(s.kick.node_flash, Some(Flash::white(1.0)));
    assert_eq!(s.kick.flash, Kick::NONE.flash);
    assert!(live(&scene, 2.1) > 0);
    assert_eq!(live(&scene, s.ends.unwrap() + 0.01), 0);
}

#[test]
fn a_fire_and_an_orb_loop() {
    let mut scene = Scene::new();
    let f = added(&mut scene, |sc| {
        fire(sc, Place::world((50.0, 200.0), 0), &Fire::default())
    });
    let m = added(&mut scene, |sc| {
        magic(sc, Place::world((300.0, 100.0), 1), &Magic::default())
    });
    assert_eq!((f.ends, m.ends), (None, None));
    assert_eq!((f.kick, m.kick), (Kick::NONE, Kick::NONE));
    for t in [1.0, 100.0, 10_000.0] {
        assert!(live(&scene, t) > 0, "{t}");
    }
}

#[test]
fn presets_without_their_extras_add_fewer_nodes() {
    let mut scene = Scene::new();
    let plain = Explosion {
        smoke: false,
        floor: None,
        lights: 0,
        ..Explosion::default()
    };
    let full = explosion(&mut scene, Place::world((0.0, 0.0), 0), 0.0, &Explosion::default());
    let less = explosion(&mut scene, Place::world((0.0, 0.0), 0), 0.0, &plain);
    assert!(less.nodes.len() < full.nodes.len());
    let bare = Fire {
        embers: false,
        smoke: false,
        ..Fire::default()
    };
    assert_eq!(fire(&mut scene, Place::world((0.0, 0.0), 0), &bare).nodes.len(), 2);
    let quiet = Magic {
        sparkles: false,
        ..Magic::default()
    };
    assert_eq!(magic(&mut scene, Place::world((0.0, 0.0), 0), &quiet).nodes.len(), 2);
}
