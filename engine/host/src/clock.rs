//! The host's real clock: `Instant` natively, `performance.now()` in the browser (`Instant`
//! is a stub on `wasm32-unknown-unknown`).

use engine_platform::timing::Clock;

#[cfg(not(target_arch = "wasm32"))]
pub struct HostClock {
    start: std::time::Instant,
}

#[cfg(not(target_arch = "wasm32"))]
impl HostClock {
    pub fn new() -> Self {
        HostClock {
            start: std::time::Instant::now(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Clock for HostClock {
    fn now_ns(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

#[cfg(target_arch = "wasm32")]
pub struct HostClock {
    performance: Option<web_sys::Performance>,
}

#[cfg(target_arch = "wasm32")]
impl HostClock {
    pub fn new() -> Self {
        HostClock {
            performance: web_sys::window().and_then(|w| w.performance()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Clock for HostClock {
    /// Milliseconds since the page started, in nanoseconds; 0 without a `performance` object.
    fn now_ns(&self) -> u64 {
        self.performance
            .as_ref()
            .map_or(0, |p| (p.now() * 1e6).max(0.0) as u64)
    }
}

impl Default for HostClock {
    fn default() -> Self {
        Self::new()
    }
}
