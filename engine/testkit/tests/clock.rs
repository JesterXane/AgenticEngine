//! The fake clock.

use engine_platform::timing::Clock;
use engine_testkit::clock::FakeClock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn it_reads_what_the_test_sets() {
    let clock = FakeClock::new(5);
    assert_eq!(clock.now_ns(), 5);
    clock.advance(10);
    assert_eq!(clock.now_ns(), 15);
    clock.set(3);
    assert_eq!(clock.now_ns(), 3, "tests may move it backward");
}

#[test]
fn clones_share_one_time() {
    // The test keeps one handle and gives the other to the code under test.
    let clock = FakeClock::new(0);
    let given = clock.clone();
    clock.advance(7);
    assert_eq!(given.now_ns(), 7);
}

#[test]
fn advancing_saturates() {
    let clock = FakeClock::new(u64::MAX - 1);
    clock.advance(10);
    assert_eq!(clock.now_ns(), u64::MAX);
}

#[test]
fn the_fake_wall_clock_reads_what_the_test_sets_and_clones_share_it() {
    use engine_platform::timing::WallClock;
    use engine_testkit::clock::FakeWallClock;
    let clock = FakeWallClock::new(1_000);
    let given = clock.clone();
    clock.advance_ms(500);
    assert_eq!(given.unix_ms(), 1_500);
    clock.set_ms(10);
    assert_eq!(given.unix_ms(), 10, "a player can set their clock back");
    clock.set_ms(u64::MAX - 1);
    clock.advance_ms(5);
    assert_eq!(clock.unix_ms(), u64::MAX);
}
