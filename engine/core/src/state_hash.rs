//! Portable state fingerprints, for replay goldens and desync checks.
//!
//! Rust's `std::hash::Hash` is documented as not portable across platforms (for example
//! `usize` is 4 bytes on wasm32 and 8 on x64), so state is encoded by [`StateHash`] instead:
//! - integers: fixed width, little-endian, two's complement;
//! - `bool`: one byte, 0 or 1;
//! - floats: their bit pattern, except that every NaN encodes as the canonical quiet NaN
//!   (`0x7fc00000` / `0x7ff8000000000000`), since NaN payload bits can differ between native
//!   code and WebAssembly. `0.0` and `-0.0` stay distinct;
//! - arrays: their elements, with no length (it is part of the type);
//! - slices and `Vec`: the length as a `u64`, then the elements;
//! - tuples: their fields in order.
//!
//! There is deliberately no implementation for `usize` or `isize`: write them as `u64` or
//! `i64`. The bytes are hashed with XXH3-64.

use crate::rng::Pcg32;
use crate::xxh3::xxh3_64;

/// Collects encoded state, then hashes it.
#[derive(Clone, Debug, Default)]
pub struct StateHasher {
    bytes: Vec<u8>,
}

impl StateHasher {
    pub fn new() -> Self {
        StateHasher { bytes: Vec::new() }
    }

    /// Appends raw bytes, with no length.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// The XXH3-64 hash of everything written so far.
    pub fn finish(&self) -> u64 {
        xxh3_64(&self.bytes)
    }
}

/// A value that can be fingerprinted the same way on every platform.
pub trait StateHash {
    fn hash_state(&self, hasher: &mut StateHasher);
}

/// The fingerprint of one value.
pub fn state_hash<T: StateHash + ?Sized>(value: &T) -> u64 {
    let mut hasher = StateHasher::new();
    value.hash_state(&mut hasher);
    hasher.finish()
}

macro_rules! little_endian {
    ($($t:ty),*) => {$(
        impl StateHash for $t {
            fn hash_state(&self, hasher: &mut StateHasher) {
                hasher.write_bytes(&self.to_le_bytes());
            }
        }
    )*};
}
little_endian!(u8, u16, u32, u64, i8, i16, i32, i64);

impl StateHash for bool {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

impl StateHash for f32 {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let bits = if self.is_nan() {
            0x7fc0_0000
        } else {
            self.to_bits()
        };
        bits.hash_state(hasher);
    }
}

impl StateHash for f64 {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let bits = if self.is_nan() {
            0x7ff8_0000_0000_0000
        } else {
            self.to_bits()
        };
        bits.hash_state(hasher);
    }
}

impl<T: StateHash, const N: usize> StateHash for [T; N] {
    fn hash_state(&self, hasher: &mut StateHasher) {
        for item in self {
            item.hash_state(hasher);
        }
    }
}

impl<T: StateHash> StateHash for [T] {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.len() as u64).hash_state(hasher);
        for item in self {
            item.hash_state(hasher);
        }
    }
}

impl<T: StateHash> StateHash for Vec<T> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.as_slice().hash_state(hasher);
    }
}

impl<A: StateHash, B: StateHash> StateHash for (A, B) {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
        self.1.hash_state(hasher);
    }
}

impl<A: StateHash, B: StateHash, C: StateHash> StateHash for (A, B, C) {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
        self.1.hash_state(hasher);
        self.2.hash_state(hasher);
    }
}

impl StateHash for Pcg32 {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let (state, inc) = self.to_parts();
        state.hash_state(hasher);
        inc.hash_state(hasher);
    }
}
