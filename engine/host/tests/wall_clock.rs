//! The host's wall clock (track G, M14: when a slot was saved).

use engine_host::HostWallClock;
use engine_platform::timing::WallClock;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// 2026-11-01 00:00 UTC in Unix milliseconds; this test was written after it.
const WRITTEN_AFTER: u64 = 1_793_491_200_000;

#[test]
fn the_host_wall_clock_reads_unix_milliseconds_now() {
    let now = HostWallClock.unix_ms();
    assert!(now > WRITTEN_AFTER, "{now} should be after Nov 1, 2026");
    assert!(
        now < WRITTEN_AFTER * 2,
        "{now} looks like microseconds, not milliseconds"
    );
}
