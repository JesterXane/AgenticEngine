//! XXH3-64, written from xxHash's specification, version 0.2.0
//! (https://github.com/Cyan4973/xxHash/blob/dev/doc/xxhash_spec.md). The specification is
//! Copyright (c) Yann Collet; its default secret is reproduced below as it permits.
//!
//! Integer operations only, so every platform and WebAssembly give the same digest. This code
//! uses no SIMD, so it runs on WebAssembly engines without it (iOS Safari before 16.4).

const PRIME32_1: u64 = 0x9E37_79B1;
const PRIME32_2: u64 = 0x85EB_CA77;
const PRIME32_3: u64 = 0xC2B2_AE3D;
const PRIME64_1: u64 = 0x9E37_79B1_85EB_CA87;
const PRIME64_2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const PRIME64_3: u64 = 0x1656_67B1_9E37_79F9;
const PRIME64_4: u64 = 0x85EB_CA77_C2B2_AE63;
const PRIME64_5: u64 = 0x27D4_EB2F_1656_67C5;
const PRIME_MX1: u64 = 0x1656_6791_9E37_79F9;
const PRIME_MX2: u64 = 0x9FB2_1C65_1E98_DF25;

const STRIPE_LEN: usize = 64;

#[rustfmt::skip]
const DEFAULT_SECRET: [u8; 192] = [
    0xb8, 0xfe, 0x6c, 0x39, 0x23, 0xa4, 0x4b, 0xbe, 0x7c, 0x01, 0x81, 0x2c, 0xf7, 0x21, 0xad, 0x1c,
    0xde, 0xd4, 0x6d, 0xe9, 0x83, 0x90, 0x97, 0xdb, 0x72, 0x40, 0xa4, 0xa4, 0xb7, 0xb3, 0x67, 0x1f,
    0xcb, 0x79, 0xe6, 0x4e, 0xcc, 0xc0, 0xe5, 0x78, 0x82, 0x5a, 0xd0, 0x7d, 0xcc, 0xff, 0x72, 0x21,
    0xb8, 0x08, 0x46, 0x74, 0xf7, 0x43, 0x24, 0x8e, 0xe0, 0x35, 0x90, 0xe6, 0x81, 0x3a, 0x26, 0x4c,
    0x3c, 0x28, 0x52, 0xbb, 0x91, 0xc3, 0x00, 0xcb, 0x88, 0xd0, 0x65, 0x8b, 0x1b, 0x53, 0x2e, 0xa3,
    0x71, 0x64, 0x48, 0x97, 0xa2, 0x0d, 0xf9, 0x4e, 0x38, 0x19, 0xef, 0x46, 0xa9, 0xde, 0xac, 0xd8,
    0xa8, 0xfa, 0x76, 0x3f, 0xe3, 0x9c, 0x34, 0x3f, 0xf9, 0xdc, 0xbb, 0xc7, 0xc7, 0x0b, 0x4f, 0x1d,
    0x8a, 0x51, 0xe0, 0x4b, 0xcd, 0xb4, 0x59, 0x31, 0xc8, 0x9f, 0x7e, 0xc9, 0xd9, 0x78, 0x73, 0x64,
    0xea, 0xc5, 0xac, 0x83, 0x34, 0xd3, 0xeb, 0xc3, 0xc5, 0x81, 0xa0, 0xff, 0xfa, 0x13, 0x63, 0xeb,
    0x17, 0x0d, 0xdd, 0x51, 0xb7, 0xf0, 0xda, 0x49, 0xd3, 0x16, 0x55, 0x26, 0x29, 0xd4, 0x68, 0x9e,
    0x2b, 0x16, 0xbe, 0x58, 0x7d, 0x47, 0xa1, 0xfc, 0x8f, 0xf8, 0xb8, 0xd1, 0x7a, 0xd0, 0x31, 0xce,
    0x45, 0xcb, 0x3a, 0x8f, 0x95, 0x16, 0x04, 0x28, 0xaf, 0xd7, 0xfb, 0xca, 0xbb, 0x4b, 0x40, 0x7e,
];

/// XXH3-64 of `input` with the default seed (0) and secret.
pub fn xxh3_64(input: &[u8]) -> u64 {
    xxh3_64_with_seed(input, 0)
}

/// XXH3-64 of `input` with `seed` and the default secret.
pub fn xxh3_64_with_seed(input: &[u8], seed: u64) -> u64 {
    let secret = &DEFAULT_SECRET;
    match input.len() {
        0..=16 => small(input, secret, seed),
        17..=128 => medium_17_128(input, secret, seed),
        129..=240 => medium_129_240(input, secret, seed),
        _ if seed == 0 => large(input, secret),
        _ => large(input, &derive_secret(seed)),
    }
}

fn read32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn read64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// The 128-bit product of `a` and `b`, its two halves xored together.
fn mul128_fold64(a: u64, b: u64) -> u64 {
    let product = (a as u128) * (b as u128);
    (product as u64) ^ ((product >> 64) as u64)
}

fn avalanche(mut x: u64) -> u64 {
    x ^= x >> 37;
    x = x.wrapping_mul(PRIME_MX1);
    x ^ (x >> 32)
}

fn avalanche_xxh64(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(PRIME64_2);
    x ^= x >> 29;
    x = x.wrapping_mul(PRIME64_3);
    x ^ (x >> 32)
}

fn small(input: &[u8], secret: &[u8], seed: u64) -> u64 {
    let len = input.len();
    match len {
        0 => avalanche_xxh64(seed ^ read64(secret, 56) ^ read64(secret, 64)),
        1..=3 => {
            let combined = (input[len - 1] as u32)
                | ((len as u32) << 8)
                | ((input[0] as u32) << 16)
                | ((input[len >> 1] as u32) << 24);
            let secret_words = (read32(secret, 0) ^ read32(secret, 4)) as u64;
            avalanche_xxh64(secret_words.wrapping_add(seed) ^ combined as u64)
        }
        4..=8 => {
            let first = read32(input, 0) as u64;
            let last = read32(input, len - 4) as u64;
            let modified_seed = seed ^ (((seed as u32).swap_bytes() as u64) << 32);
            let secret_words = read64(secret, 8) ^ read64(secret, 16);
            let combined = last | (first << 32);
            let mut value = secret_words.wrapping_sub(modified_seed) ^ combined;
            value ^= value.rotate_left(49) ^ value.rotate_left(24);
            value = value.wrapping_mul(PRIME_MX2);
            value ^= (value >> 35).wrapping_add(len as u64);
            value = value.wrapping_mul(PRIME_MX2);
            value ^ (value >> 28)
        }
        _ => {
            let low =
                (read64(secret, 24) ^ read64(secret, 32)).wrapping_add(seed) ^ read64(input, 0);
            let high = (read64(secret, 40) ^ read64(secret, 48)).wrapping_sub(seed)
                ^ read64(input, len - 8);
            let value = (len as u64)
                .wrapping_add(low.swap_bytes())
                .wrapping_add(high)
                .wrapping_add(mul128_fold64(low, high));
            avalanche(value)
        }
    }
}

/// Mixes 16 bytes of data with 16 bytes of secret at `secret_at`.
fn mix_step(data: &[u8], secret: &[u8], secret_at: usize, seed: u64) -> u64 {
    mul128_fold64(
        read64(data, 0) ^ read64(secret, secret_at).wrapping_add(seed),
        read64(data, 8) ^ read64(secret, secret_at + 8).wrapping_sub(seed),
    )
}

fn medium_17_128(input: &[u8], secret: &[u8], seed: u64) -> u64 {
    let len = input.len();
    let mut acc = (len as u64).wrapping_mul(PRIME64_1);
    let rounds = ((len - 1) >> 5) + 1;
    for i in (0..rounds).rev() {
        let start = i * 16;
        let end = len - i * 16 - 16;
        acc = acc.wrapping_add(mix_step(&input[start..], secret, i * 32, seed));
        acc = acc.wrapping_add(mix_step(&input[end..], secret, i * 32 + 16, seed));
    }
    avalanche(acc)
}

fn medium_129_240(input: &[u8], secret: &[u8], seed: u64) -> u64 {
    let len = input.len();
    let mut acc = (len as u64).wrapping_mul(PRIME64_1);
    let chunks = len >> 4;
    for i in 0..8 {
        acc = acc.wrapping_add(mix_step(&input[i * 16..], secret, i * 16, seed));
    }
    acc = avalanche(acc);
    for i in 8..chunks {
        acc = acc.wrapping_add(mix_step(&input[i * 16..], secret, (i - 8) * 16 + 3, seed));
    }
    acc = acc.wrapping_add(mix_step(&input[len - 16..], secret, 119, seed));
    avalanche(acc)
}

fn accumulate(acc: &mut [u64; 8], stripe: &[u8], secret: &[u8], secret_at: usize) {
    for i in 0..8 {
        let data = read64(stripe, i * 8);
        let value = data ^ read64(secret, secret_at + i * 8);
        acc[i ^ 1] = acc[i ^ 1].wrapping_add(data);
        acc[i] = acc[i].wrapping_add((value & 0xFFFF_FFFF).wrapping_mul(value >> 32));
    }
}

fn scramble(acc: &mut [u64; 8], secret: &[u8]) {
    let at = secret.len() - STRIPE_LEN;
    for (i, lane) in acc.iter_mut().enumerate() {
        *lane ^= *lane >> 47;
        *lane ^= read64(secret, at + i * 8);
        *lane = lane.wrapping_mul(PRIME32_1);
    }
}

fn large(input: &[u8], secret: &[u8]) -> u64 {
    let len = input.len();
    let mut acc = [
        PRIME32_3, PRIME64_1, PRIME64_2, PRIME64_3, PRIME64_4, PRIME32_2, PRIME64_5, PRIME32_1,
    ];
    let stripes_per_block = (secret.len() - STRIPE_LEN) / 8;
    let block_len = STRIPE_LEN * stripes_per_block;
    let blocks = (len - 1) / block_len;
    for block in input.chunks_exact(block_len).take(blocks) {
        for (n, stripe) in block.as_chunks::<STRIPE_LEN>().0.iter().enumerate() {
            accumulate(&mut acc, stripe, secret, n * 8);
        }
        scramble(&mut acc, secret);
    }

    let last_block = &input[blocks * block_len..];
    let full_stripes = (last_block.len() - 1) / STRIPE_LEN;
    for n in 0..full_stripes {
        accumulate(&mut acc, &last_block[n * STRIPE_LEN..], secret, n * 8);
    }
    accumulate(
        &mut acc,
        &input[len - STRIPE_LEN..],
        secret,
        secret.len() - 71,
    );

    final_merge(&acc, (len as u64).wrapping_mul(PRIME64_1), secret, 11)
}

fn final_merge(acc: &[u64; 8], init: u64, secret: &[u8], secret_at: usize) -> u64 {
    let mut result = init;
    for i in 0..4 {
        result = result.wrapping_add(mul128_fold64(
            acc[i * 2] ^ read64(secret, secret_at + i * 16),
            acc[i * 2 + 1] ^ read64(secret, secret_at + i * 16 + 8),
        ));
    }
    avalanche(result)
}

/// The secret used for large inputs when a seed is given.
fn derive_secret(seed: u64) -> [u8; 192] {
    let mut derived = DEFAULT_SECRET;
    for i in 0..12 {
        let low = read64(&DEFAULT_SECRET, i * 16).wrapping_add(seed);
        let high = read64(&DEFAULT_SECRET, i * 16 + 8).wrapping_sub(seed);
        derived[i * 16..i * 16 + 8].copy_from_slice(&low.to_le_bytes());
        derived[i * 16 + 8..i * 16 + 16].copy_from_slice(&high.to_le_bytes());
    }
    derived
}
