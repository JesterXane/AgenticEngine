//! Glue step 10, M6 flipbooks: `Animated`, `Clips`, `animate` and its fired messages, the scaled
//! step, and `show_frames` (`docs/design/g-ecs-glue.md`, section 5, "M6 animation"; section 10,
//! tests 4 and 10). `animate` is generic over the frame and event types, so this also checks that
//! `Phases::add` takes a generic system (the design's section 12, "Not confirmed").

use engine_core::animation::{Clip, ClipEvent, ClipFrame, ClipId, Fired, Mode, Player, Transition};
use engine_core::scaled_clock::ScaledClock;
use engine_core::state_hash::state_hash;
use engine_ecs::message::MessageReader;
use engine_ecs::schedule::{IntoSystem, Phase, Phases, ResMut};
use engine_ecs::world::World;
use engine_extract::{Drawn, Extraction, Placed};
use engine_glue::{
    Animated, Clips, FixedDt, Key, Keys, ScaledDt, advance_clock, animate, show_frames,
};
use engine_render::color::Color;
use engine_render::flipbook::FrameImage;
use engine_render::scene::{Pass, Scene, TextureId, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ev {
    Step,
    Gobble,
}

fn image(texture: u32) -> FrameImage {
    FrameImage {
        texture: TextureId(texture),
        texels: (16.0, 16.0),
        size: (16.0, 16.0),
        anchor: (0.5, 1.0),
    }
}

fn frame(texture: u32, duration: f64, events: Vec<Ev>) -> ClipFrame<FrameImage, Ev> {
    ClipFrame {
        image: image(texture),
        duration,
        events,
    }
}

fn clips() -> Vec<Clip<FrameImage, Ev>> {
    vec![
        Clip::new(
            vec![
                frame(1, 0.125, vec![Ev::Step]),
                frame(2, 0.125, vec![]),
                frame(3, 0.25, vec![Ev::Step]),
            ],
            Mode::Loop,
        ),
        Clip::new(
            vec![frame(7, 0.0625, vec![Ev::Gobble]), frame(8, 0.5, vec![])],
            Mode::Once,
        ),
    ]
}

#[derive(Default)]
struct Got(Vec<(Key, Fired<Ev>)>);

fn collect(mut fired: MessageReader<(Key, Fired<Ev>)>, mut got: ResMut<Got>) {
    got.0.extend(fired.read().cloned());
}

fn world(scaled: f64) -> World {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(FixedDt(DT));
    world.insert_resource(ScaledDt(scaled));
    world.insert_resource(Clips(clips()));
    world.insert_resource(Got::default());
    world
}

#[test]
fn animated_hashes_as_its_player() {
    let player = Player::new(ClipId(1));
    assert_eq!(state_hash(&Animated(player.clone())), state_hash(&player));
}

#[test]
fn animate_advances_every_player_by_the_scaled_step_and_sends_what_fired_in_key_order() {
    let table = clips();
    let mut world = world(DT * 0.5);
    let mut plain = Vec::new();
    // Keys high to low, so storage order is the reverse of key order.
    for (i, key) in [9u32, 4, 1].into_iter().enumerate() {
        let mut player = Player::new(ClipId((i % 2) as u32));
        player.set_speed(1.0 + i as f64);
        world.spawn((Key(key), Animated(player.clone())));
        plain.push((Key(key), player));
    }
    plain.sort_by_key(|p| p.0);
    let mut phases = Phases::new();
    // A generic system is named with its type parameters (`animate<FrameImage, Ev>`); a short
    // name makes it easy to order against.
    phases.add(Phase::Physics, animate::<FrameImage, Ev>.named("animate"));
    phases.add(Phase::Physics, collect.after("animate"));
    phases
        .build(&mut world)
        .expect("a generic system can be added and built");
    let mut fired = 0;
    for step in 0..80 {
        if step == 30 {
            // A switch partway, on both sides.
            let e = world.resource::<Keys>().unwrap().entity(Key(4)).unwrap();
            world
                .get_mut::<Animated>(e)
                .unwrap()
                .0
                .play(&table, ClipId(1), Transition::CUT);
            plain[1].1.play(&table, ClipId(1), Transition::CUT);
        }
        phases.run_step(&mut world);
        let mut expected = Vec::new();
        for (key, player) in &mut plain {
            for f in player.advance(&table, DT * 0.5) {
                expected.push((*key, f));
            }
        }
        let got = std::mem::take(&mut world.resource_mut::<Got>().unwrap().0);
        assert_eq!(got, expected, "step {step}");
        fired += got.len();
        for (key, player) in &plain {
            let e = world.resource::<Keys>().unwrap().entity(*key).unwrap();
            assert_eq!(
                world.get::<Animated>(e),
                Some(&Animated(player.clone())),
                "step {step}"
            );
        }
    }
    assert!(fired > 10, "events should fire: {fired}");
    let _ = ClipEvent::<Ev>::Looped;
}

#[test]
fn advance_clock_gives_the_scaled_step_through_a_hit_stop() {
    let mut world = world(0.0);
    let mut clock = ScaledClock::new();
    clock.hit_stop(0.05, 0.1);
    world.insert_resource(clock.clone());
    let mut phases = Phases::new();
    phases.add(Phase::Input, advance_clock);
    phases.build(&mut world).expect("build");
    for step in 0..10 {
        phases.run_step(&mut world);
        let expected = clock.advance(DT);
        assert_eq!(
            world.resource::<ScaledDt>(),
            Some(&ScaledDt(expected)),
            "step {step}"
        );
    }
    assert_eq!(
        world.resource::<ScaledClock>().unwrap().scaled(),
        clock.scaled()
    );
}

#[test]
fn show_frames_draws_the_frame_shown_and_restyles_only_when_it_changes() {
    let table = clips();
    let mut world = world(DT);
    let tint = Color::WHITE;
    let start = Player::new(ClipId(0));
    let e = world.spawn((
        Key(0),
        Animated(start.clone()),
        Drawn::new(
            Pass::World,
            1,
            Visual::Sprite(start.image(&table).sprite(tint)),
        ),
        Placed(Transform::at(10.0, 20.0)),
    ));
    let mut phases = Phases::new();
    phases.add(Phase::Physics, animate::<FrameImage, Ev>);
    phases.add(Phase::PostPhysics, show_frames::<Ev>);
    phases.build(&mut world).expect("build");
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    extraction.run(&mut world, &mut scene);
    let mut plain = start;
    let mut restyles = 0;
    for step in 0..64 {
        let before = plain.frame(&table);
        plain.advance(&table, DT);
        let changed = plain.frame(&table) != before;
        phases.run_step(&mut world);
        let done = extraction.run(&mut world, &mut scene);
        assert_eq!(done.restyled, usize::from(changed), "step {step}");
        restyles += done.restyled;
        let sprite = Visual::Sprite(plain.image(&table).sprite(tint));
        assert_eq!(world.get::<Drawn>(e).unwrap().visual, sprite, "step {step}");
        let frame = scene.frame(1.0, (320.0, 180.0));
        assert_eq!(frame.world.items.len(), 1);
        assert_eq!(frame.world.items[0].visual, sprite, "step {step}");
    }
    // A 0.5-second loop of three frames over a second: six frame changes.
    assert_eq!(restyles, 6);
}

#[test]
fn show_frames_keeps_the_sprites_tint() {
    let table = clips();
    let mut world = world(DT);
    let tint = Color {
        r: 0.5,
        g: 0.25,
        b: 1.0,
        a: 1.0,
    };
    let player = Player::new(ClipId(1));
    let e = world.spawn((
        Key(0),
        Animated(player.clone()),
        Drawn::new(Pass::World, 1, Visual::Sprite(image(99).sprite(tint))),
    ));
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, show_frames::<Ev>);
    phases.build(&mut world).expect("build");
    phases.run_step(&mut world);
    assert_eq!(
        world.get::<Drawn>(e).unwrap().visual,
        Visual::Sprite(player.image(&table).sprite(tint))
    );
}
