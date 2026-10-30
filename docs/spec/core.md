# Core (`engine/core`, crate `engine-core`)

Layer 2 of the architecture in `SPEC.md`: fat-struct world, system scheduler, event queues, timelines and tweens, scene stack, camera, deterministic math. Only the random generator exists so far.

## Random numbers (`rng`)

**Decided** (Oct 30): PCG32, XSH-RR output, 64-bit state plus a stream selector ([pcg-random.org](https://www.pcg-random.org/download.html)). Research and speed numbers are in `docs/research.md`, "Seeded random generators".

- `Pcg32::new(seed, stream)` matches pcg-c's `pcg32_srandom_r`; different streams never overlap.
- `next_u32`, `below(bound)` (unbiased, `pcg32_boundedrand_r`) and `advance(delta)` (jump in O(log delta); `delta.wrapping_neg()` goes back) match pcg-c.
- `to_parts` and `from_parts` save and restore the full state.
- Integer operations only, so native and WebAssembly builds give the same sequence.

Tests: `engine/core/tests/pcg32.rs` reruns pcg-c's `check-pcg32` harness and compares all five rounds with its published expected output (`tests/fixtures/check-pcg32.out`).

**Open:** floating-point helpers (for example a value in [0, 1)).

## State hashing (`state_hash`, `xxh3`)

**Decided** (Oct 30): state fingerprints use the engine's own `StateHash` trait, hashed with XXH3-64 written from xxHash's spec (`DECISIONS.md`; research in `research_notes/State hash choice/`).

- **Encoding:**
    - Integers: fixed-width little-endian.
    - `bool`: one byte.
    - Floats: by bit pattern, with every NaN canonicalized; `0.0` and `-0.0` stay distinct.
    - Arrays: no length prefix. Slices and `Vec`: a `u64` length first.
    - Tuples: fields in order.
    - `usize` and `isize`: no implementation; write them as `u64` or `i64`.
- **`StateHasher`:** collects the bytes, then hashes them in one pass. `state_hash(&value)` is the shortcut. `Pcg32` implements `StateHash` (state, then increment).
- **XXH3 API:** `xxh3_64` and `xxh3_64_with_seed`, integer-only with no SIMD.

Tests:
- `tests/xxh3.rs` checks all 8,322 XXH3-64 entries of xxHash's sanity vectors (`tests/fixtures/xxh3-64-sanity.txt`, BSD 2-Clause notice included).
- `tests/state_hash.rs` checks the encoding byte for byte.
