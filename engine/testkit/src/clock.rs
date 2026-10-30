//! A clock that tests move by hand.

use engine_platform::timing::Clock;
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
