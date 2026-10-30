//! Seeded random numbers.
//!
//! [`Pcg32`] is PCG32 (64-bit LCG state, XSH-RR output, selectable stream), ported from
//! pcg-c (https://github.com/imneme/pcg-c), `include/pcg_variants.h` and `src/pcg-advance-64.c`.
//! Copyright 2014-2019 Melissa O'Neill and the PCG Project contributors; used under the MIT
//! license, one of that project's two license options (Apache-2.0 OR MIT).
//!
//! Only integer operations with wrapping semantics, so every platform and WebAssembly give the
//! same sequence for the same seed.

use crate::hash::{pack, to_unit_f64};

const MULTIPLIER: u64 = 6364136223846793005;

/// A PCG32 generator: 2^64 period per stream, 2^63 streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcg32 {
    state: u64,
    inc: u64,
}

impl Pcg32 {
    /// Seeds a generator (`pcg32_srandom_r`). Generators with different `stream` values never
    /// produce overlapping sequences.
    pub fn new(seed: u64, stream: u64) -> Self {
        let mut rng = Pcg32 {
            state: 0,
            inc: (stream << 1) | 1,
        };
        rng.step();
        rng.state = rng.state.wrapping_add(seed);
        rng.step();
        rng
    }

    /// Rebuilds a generator from [`Pcg32::to_parts`]. The increment must be odd; its lowest
    /// bit is forced on.
    pub fn from_parts(state: u64, inc: u64) -> Self {
        Pcg32 {
            state,
            inc: inc | 1,
        }
    }

    /// The generator's full state, for saves and snapshots.
    pub fn to_parts(&self) -> (u64, u64) {
        (self.state, self.inc)
    }

    /// The next 32-bit output (`pcg32_random_r`).
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.step();
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        xorshifted.rotate_right((old >> 59) as u32)
    }

    /// A uniform value in `0..bound`, without modulo bias (`pcg32_boundedrand_r`).
    /// `bound` must be at least 1.
    pub fn below(&mut self, bound: u32) -> u32 {
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let r = self.next_u32();
            if r >= threshold {
                return r % bound;
            }
        }
    }

    /// A uniform value in `[0, 1)` with full f64 resolution, as Rust's `rand` and NumPy build
    /// it: 53 bits from two outputs (the first is the low half) times 2^-53. Exact.
    pub fn next_f64(&mut self) -> f64 {
        let lo = self.next_u32();
        let hi = self.next_u32();
        to_unit_f64(pack(lo, hi))
    }

    /// A uniform value in `[0, 1)` from one output: its top 24 bits times 2^-24. Exact.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / (1u32 << 24) as f32)
    }

    /// A uniform value in `[a, b)`; see [`unit_to_range`]. Needs `a < b`, both finite.
    pub fn range_f64(&mut self, a: f64, b: f64) -> f64 {
        unit_to_range(a, b, self.next_f64())
    }

    /// Jumps `delta` steps in O(log delta) (`pcg32_advance_r`). Steps are modulo 2^64, so
    /// `delta.wrapping_neg()` goes back `delta` steps.
    pub fn advance(&mut self, mut delta: u64) {
        let (mut cur_mult, mut cur_plus) = (MULTIPLIER, self.inc);
        let (mut acc_mult, mut acc_plus) = (1u64, 0u64);
        while delta > 0 {
            if delta & 1 == 1 {
                acc_mult = acc_mult.wrapping_mul(cur_mult);
                acc_plus = acc_plus.wrapping_mul(cur_mult).wrapping_add(cur_plus);
            }
            cur_plus = cur_mult.wrapping_add(1).wrapping_mul(cur_plus);
            cur_mult = cur_mult.wrapping_mul(cur_mult);
            delta /= 2;
        }
        self.state = acc_mult.wrapping_mul(self.state).wrapping_add(acc_plus);
    }

    fn step(&mut self) {
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.inc);
    }
}

/// `u` in `[0, 1)` scaled to `[a, b)`. `a + (b - a) * u` can round up to exactly `b` (Rust's
/// `rand` documents that `b` "is not guaranteed" to be excluded); this returns the largest f64
/// below `b` instead. Needs `a < b`, both finite.
pub fn unit_to_range(a: f64, b: f64, u: f64) -> f64 {
    debug_assert!(a < b, "empty range {a}..{b}");
    let r = a + (b - a) * u;
    if r < b { r } else { b.next_down() }
}
