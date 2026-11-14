//! The cartoon puff preset (`DECISIONS.md`, 2026-11-13, "Track G, a cartoon puff preset in the
//! particles"): a round, bouncy cloud with a pop, for any game. Written first; not yet run (the
//! owner's rule: no tests run until the owner says so).

use engine_render::color::Color;
use engine_render::particles::{Emitter, Particle, ParticleArt, particle_in, plan};
use engine_render::scene::{Rect, Scene, TextureId, Visual};
use engine_render::spectacle::{Kick, Place, Puff, puff};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Its size in these tests, and where it goes off.
const SIZE: f64 = 60.0;
const NOW: f64 = 5.0;

/// Every emitter the frame draws, with its ancestors (each checked and planned), and the
/// particles live at `time` in the emitters' space, each with the emitter that draws it.
fn particles(scene: &Scene, time: f64) -> Vec<(Emitter, Particle)> {
    let mut scene = scene.clone();
    scene.teleport_time(time);
    let frame = scene.frame(1.0, (480.0, 270.0));
    let mut out = Vec::new();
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
        for s in 0..levels[0].slots {
            if let Some(p) = particle_in(&chain, &levels, s, time) {
                out.push((e, p));
            }
        }
    }
    out
}

/// Every emitter chain the frame draws: the drawn emitter, then its ancestors nearest first.
fn chains(scene: &Scene) -> Vec<Vec<Emitter>> {
    let frame = scene.frame(1.0, (480.0, 270.0));
    frame
        .world
        .items
        .iter()
        .filter_map(|item| match item.visual {
            Visual::Particles(e) => Some(
                std::iter::once(e)
                    .chain(item.ancestors.iter().copied())
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

/// Just the cloud: no pop, no sparkles.
fn cloud_only() -> Puff {
    Puff {
        size: SIZE,
        pop: false,
        sparkles: 0,
        ..Puff::default()
    }
}

fn add(settings: &Puff) -> (Scene, engine_render::spectacle::Spectacle) {
    let mut scene = Scene::new();
    let before = scene.len();
    let s = puff(&mut scene, Place::world((240.0, 135.0), 0), NOW, settings);
    assert_eq!(
        scene.len() - before,
        s.nodes.len(),
        "it hands back every node it adds"
    );
    (scene, s)
}

#[test]
fn a_puff_pops_once_with_no_kicks_and_is_gone_within_a_second() {
    let (scene, s) = add(&Puff::default());
    assert_eq!(s.kick, Kick::NONE, "no shake, no flash, no hitstop");
    let ends = s.ends.expect("a one-off ends");
    assert!(ends > NOW + 0.6 && ends <= NOW + 1.0, "{}", ends - NOW);
    assert!(
        particles(&scene, NOW - 0.01).is_empty(),
        "nothing before it"
    );
    assert!(
        !particles(&scene, NOW + 0.05).is_empty(),
        "a pop and blobs just after"
    );
    assert!(
        !particles(&scene, NOW + 0.5).is_empty(),
        "still a cloud at half a second"
    );
    assert!(
        particles(&scene, ends + 0.01).is_empty(),
        "nothing once it ends"
    );
}

#[test]
fn each_blob_swells_past_its_size_settles_back_then_shrinks_to_nothing() {
    let (scene, _) = add(&cloud_only());
    let blobs: Vec<_> = chains(&scene)
        .into_iter()
        .filter(|c| c.len() == 4)
        .collect();
    assert_eq!(blobs.len(), 2, "a back and a front layer, each four stages");
    for c in blobs {
        // Drawn emitter first: the shrink, under the hold, under the settle, under the swell.
        let (shrink, hold, settle, swell) = (c[0], c[1], c[2], c[3]);
        assert!(swell.size.0 < swell.size.1, "it swells");
        assert_eq!(
            settle.size.0, swell.size.1,
            "the settle starts where the swell ends"
        );
        assert!(settle.size.1 < settle.size.0, "and bounces back a little");
        assert!(settle.size.1 > 0.7 * settle.size.0, "only a little");
        assert_eq!(
            hold.size.0, settle.size.1,
            "the hold starts where it settled"
        );
        assert!(hold.size.1 <= hold.size.0, "and doesn't grow again");
        assert_eq!(shrink.size, (hold.size.1, 0.0), "then shrinks to nothing");
        for stage in [shrink, hold, settle] {
            let b = stage.burst.expect("a stage after the swell bursts from it");
            assert_eq!(b.count, 1, "one blob goes on as one");
            assert_eq!(b.inherit_velocity, 1.0, "carrying on as it was moving");
            assert_eq!((stage.drag, stage.gravity), (swell.drag, swell.gravity));
        }
    }
}

#[test]
fn the_cloud_grows_fast_then_shrinks_away() {
    let (scene, s) = add(&cloud_only());
    let ends = s.ends.unwrap();
    let biggest = |t: f64| {
        particles(&scene, t)
            .iter()
            .map(|(_, p)| p.size)
            .fold(0.0, f64::max)
    };
    let peak = (0..=35)
        .map(|i| biggest(NOW + i as f64 * 0.01))
        .fold(0.0, f64::max);
    assert!(peak > 0.3 * SIZE && peak < SIZE, "{peak}");
    assert!(biggest(NOW + 0.02) < 0.5 * peak, "it starts small");
    assert!(
        biggest(NOW + 0.5) < peak,
        "it is shrinking by half a second"
    );
    assert!(
        biggest(ends - 0.02) < 0.1 * peak,
        "almost nothing at its end"
    );
}

#[test]
fn the_cloud_billows_out_and_up() {
    let (scene, _) = add(&cloud_only());
    let live = particles(&scene, NOW + 0.4);
    assert!(!live.is_empty());
    let n = live.len() as f64;
    let mean_y = live.iter().map(|(_, p)| p.position.1).sum::<f64>() / n;
    assert!(mean_y < 0.0, "it rises (y down): {mean_y}");
    let widest = live
        .iter()
        .map(|(_, p)| p.position.0.abs())
        .fold(0.0, f64::max);
    assert!(widest > 0.15 * SIZE, "it spreads out: {widest}");
    assert!(widest < SIZE, "but stays one cloud: {widest}");
}

#[test]
fn its_cloud_and_pop_take_the_colours_given_and_default_to_cream_and_white() {
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    let (scene, _) = add(&Puff {
        light: red,
        shade: red,
        ..Puff::default()
    });
    for t in [0.02, 0.1, 0.25, 0.5, 0.8] {
        for (e, p) in particles(&scene, NOW + t) {
            if e.glow {
                continue; // the sparkles keep their own colour
            }
            assert_eq!((p.color.g, p.color.b), (0.0, 0.0), "{t}: {:?}", p.color);
        }
    }
    let (scene, _) = add(&Puff::default());
    let mut seen = 0;
    for t in [0.02, 0.1, 0.25, 0.5] {
        for (e, p) in particles(&scene, NOW + t) {
            let c = p.color;
            if e.glow || c.a <= 0.01 {
                continue;
            }
            seen += 1;
            let straight = [c.r / c.a, c.g / c.a, c.b / c.a];
            assert!(straight.iter().all(|&v| v >= 0.6), "pale: {straight:?}");
            assert!(
                straight[0] >= straight[2],
                "warm or white, not blue: {straight:?}"
            );
        }
    }
    assert!(seen > 0);
}

#[test]
fn the_same_seed_gives_the_same_puff_and_another_seed_another() {
    let (a, _) = add(&Puff::default());
    let (b, _) = add(&Puff::default());
    let (c, _) = add(&Puff {
        seed: Puff::default().seed ^ 0x55,
        ..Puff::default()
    });
    for t in [0.05, 0.3, 0.7] {
        let at = |s: &Scene| -> Vec<Particle> {
            particles(s, NOW + t).into_iter().map(|(_, p)| p).collect()
        };
        assert_eq!(at(&a), at(&b), "{t}");
        assert_ne!(at(&a), at(&c), "{t}");
    }
}

#[test]
fn without_its_pop_and_sparkles_it_adds_fewer_nodes() {
    let (_, full) = add(&Puff::default());
    let (_, bare) = add(&cloud_only());
    // A root, then four stages for each of its two layers.
    assert_eq!(bare.nodes.len(), 9);
    // And the pop's flash and ring, and the sparkles.
    assert_eq!(full.nodes.len(), 12);
}

#[test]
fn its_blobs_draw_the_art_given_and_are_soft_dots_by_default() {
    let (scene, _) = add(&Puff::default());
    for c in chains(&scene) {
        assert_eq!(c[0].art, ParticleArt::Dot, "soft dots by default");
    }
    let blob = ParticleArt::Sprite {
        texture: TextureId(7),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 64.0,
            height: 64.0,
        },
    };
    let (scene, _) = add(&Puff {
        art: blob,
        ..Puff::default()
    });
    let all = chains(&scene);
    let blobs: Vec<_> = all.iter().filter(|c| c.len() == 4).collect();
    assert_eq!(blobs.len(), 2);
    for c in &blobs {
        for stage in c.iter() {
            assert_eq!(stage.art, blob, "every stage of every blob draws it");
        }
    }
    // A blob's swell is drawn too, as a chain of one: leave it out.
    let swells: Vec<_> = blobs.iter().map(|c| c[3]).collect();
    let others: Vec<_> = all
        .iter()
        .filter(|c| c.len() == 1 && !swells.contains(&c[0]))
        .collect();
    assert_eq!(
        others.len(),
        3,
        "the pop's flash and ring, and the sparkles"
    );
    for c in others {
        assert_eq!(c[0].art, ParticleArt::Dot, "the pop and sparkles stay dots");
    }
}
