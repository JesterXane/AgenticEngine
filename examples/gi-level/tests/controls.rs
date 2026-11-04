//! The window's controls: the arrow keys pan within the level's reach, and G turns GI off and on.

use engine_host::Game;
use engine_platform::input::{ActionMap, InputEvent, Key};
use gi_level::REACH;
use gi_level::host::{Action, GiLevel};

fn ready() -> (GiLevel, ActionMap<Action>) {
    let level = GiLevel::new();
    let mut map = ActionMap::new();
    level.bind(&mut map);
    (level, map)
}

fn down(map: &mut ActionMap<Action>, key: Key) {
    map.handle(InputEvent::KeyDown { key, repeat: false });
}

fn up(map: &mut ActionMap<Action>, key: Key) {
    map.handle(InputEvent::KeyUp { key });
}

fn step(level: &mut GiLevel, map: &mut ActionMap<Action>) {
    let frame = map.take_step();
    level.step(&frame);
}

#[test]
fn g_turns_gi_off_and_on() {
    let (mut level, mut map) = ready();
    assert!(level.gi_on());
    for expected in [false, true] {
        down(&mut map, Key::KeyG);
        step(&mut level, &mut map);
        up(&mut map, Key::KeyG);
        step(&mut level, &mut map);
        assert_eq!(level.gi_on(), expected);
    }
}

#[test]
fn the_arrow_keys_pan_and_stop_at_the_levels_reach() {
    let (mut level, mut map) = ready();
    let start = level.center();
    down(&mut map, Key::ArrowRight);
    step(&mut level, &mut map);
    assert!(level.center().0 > start.0);
    for _ in 0..1000 {
        step(&mut level, &mut map);
    }
    assert_eq!(level.center().0, REACH);
    up(&mut map, Key::ArrowRight);
    down(&mut map, Key::ArrowLeft);
    for _ in 0..1000 {
        step(&mut level, &mut map);
    }
    assert_eq!(level.center().0, -REACH);
    up(&mut map, Key::ArrowLeft);
    down(&mut map, Key::ArrowDown);
    for _ in 0..1000 {
        step(&mut level, &mut map);
    }
    assert_eq!(level.center().1, 90.0);
}
