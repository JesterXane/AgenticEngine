//! Clocks that tests move by hand.

use engine_platform::timing::{Clock, WallClock};
use std::cell::Cell;
use std::rc::Rc;

/// A [`Clock`] reading whatever the test sets. Clones share one time, so a test keeps one
/// handle and gives another to the code under test.
#[derive(Clone, Debug, Default)]
pub struct FakeClock {
    now_ns: Rc<Cell<u64>>,
}

impl FakeClock {
    pub fn new(now_ns: u64) -> Self {
        FakeClock {
            now_ns: Rc::new(Cell::new(now_ns)),
        }
    }

    /// Moves the time forward by `ns`, saturating.
    pub fn advance(&self, ns: u64) {
        self.now_ns.set(self.now_ns.get().saturating_add(ns));
    }

    /// Sets the time, backward too.
    pub fn set(&self, now_ns: u64) {
        self.now_ns.set(now_ns);
    }
}

impl Clock for FakeClock {
    fn now_ns(&self) -> u64 {
        self.now_ns.get()
    }
}

/// A [`WallClock`] reading whatever Unix time the test sets, in milliseconds. Clones share
/// one time, like [`FakeClock`].
#[derive(Clone, Debug, Default)]
pub struct FakeWallClock {
    unix_ms: Rc<Cell<u64>>,
}

impl FakeWallClock {
    pub fn new(unix_ms: u64) -> Self {
        FakeWallClock {
            unix_ms: Rc::new(Cell::new(unix_ms)),
        }
    }

    /// Moves the time forward by `ms`, saturating.
    pub fn advance_ms(&self, ms: u64) {
        self.unix_ms.set(self.unix_ms.get().saturating_add(ms));
    }

    /// Sets the time, backward too, as a player changing their clock can.
    pub fn set_ms(&self, unix_ms: u64) {
        self.unix_ms.set(unix_ms);
    }
}

impl WallClock for FakeWallClock {
    fn unix_ms(&self) -> u64 {
        self.unix_ms.get()
    }
}

/// Milliseconds on a real monotonic clock, for timing tests (3d step 7's load budget): from
/// the first call natively, and `Date.now()` in wasm (a millisecond's resolution, enough for
/// budgets of tens of milliseconds). Only differences between two readings mean anything.
pub fn now_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now()
    }
}
