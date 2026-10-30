//! Stateless gameplay hashes: the same inputs give the same value on every target.
//!
//! [`mix`] is SplitMix64's output function (Sebastiano Vigna, https://prng.di.unimi.it/
//! splitmix64.c, public domain). Several inputs are combined in the nested form that
//! Jarzynski and Olano found far stronger than a linear combination ("Hash Functions for GPU
//! Rendering", JCGT 2020): each input is added to the hash of the rest, then mixed. Two u32
//! values pack into one u64 without collisions, so `hash2` needs one mix after the seed's.
//!
//! For signed grid coordinates, cast with `as u32` (two's complement keeps them distinct).

/// SplitMix64's finalizer: a bijection on u64 that spreads every input bit.
pub fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// `x` in the low 32 bits, `y` in the high 32 bits.
pub fn pack(x: u32, y: u32) -> u64 {
    (x as u64) | ((y as u64) << 32)
}

/// Hash of one index under `seed`.
pub fn hash1(i: u64, seed: u64) -> u64 {
    mix(i.wrapping_add(mix(seed)))
}

/// Hash of a 2D point under `seed`.
pub fn hash2(x: u32, y: u32, seed: u64) -> u64 {
    mix(pack(x, y).wrapping_add(mix(seed)))
}

/// Hash of a 3D point under `seed`: `z` nests around [`hash2`].
pub fn hash3(x: u32, y: u32, z: u32, seed: u64) -> u64 {
    mix((z as u64).wrapping_add(hash2(x, y, seed)))
}

/// The high 32 bits of a hash.
pub fn to_u32(h: u64) -> u32 {
    (h >> 32) as u32
}

/// A hash as a value in `[0, 1)`: its top 53 bits times 2^-53, which is exact.
pub fn to_unit_f64(h: u64) -> f64 {
    (h >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
}
