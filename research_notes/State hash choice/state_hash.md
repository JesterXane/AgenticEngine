# 64-bit hash for simulation-state fingerprints in golden replay tests

Research date: 2026-10-30. Question: which 64-bit non-cryptographic hash should fingerprint simulation state (a few bytes to a few MB) so that committed golden values match natively (x64, later ARM) and on `wasm32-unknown-unknown` running on iOS Safari 15.0, which has no Wasm SIMD.
Every finding below comes from a page or file I opened. Items marked "(judgment)" are my own inference. "(measured)" means I ran it in the scratch project described in section 4.

## 1. Summary table

| Hash | Spec + vectors | Output stability | Quality (SMHasher / SMHasher3) | Rust crate (version, date, license) | Wasm SIMD in default build? | Native GB/s at 1 MB (measured) | Wasm GB/s at 1 MB, Node 22 (measured) | Native == Wasm (measured) |
|---|---|---|---|---|---|---|---|---|
| FNV-1a 64 | IETF draft-eastlake-fnv-35 (code + 4 vectors) | fixed by the draft | SMHasher: "fails all tests"; SMHasher3: fails 230/235 | none needed (own code, 8 lines) | no | 1.0 | 1.0 | yes |
| XXH64 | xxhash_spec.md v0.2.0 + 8,322 vectors in sanity_test_vectors.h | "outputs remain stable across xxHash releases" | SMHasher: pass; SMHasher3: fails 9/250 | xxhash-rust 0.8.19 (2026-09-28, BSL-1.0); twox-hash 2.1.5 (2026-10-04, MIT) | no | 15.9 / 16.5 | 15.1 / 16.6 | yes |
| XXH3-64 | same spec + 8,322 vectors | "stable" since v0.8.0 (release notes) | SMHasher: pass with notes (DiffDist, BIC); SMHasher3: fails 27/250 | xxhash-rust 0.8.19; twox-hash 2.1.5 | no (only with `+simd128`) | 29.0 (SSE2) / 56.6 (AVX2) | 15.5 / 13.9 | yes |
| rapidhash v3 | no spec document; C header is the reference; no published vectors found | the crate guarantees `rapidhash_v*` output is stable (changing it needs a major version); the algorithm has had v1, v2 and v3 with different outputs | SMHasher: pass; SMHasher3: pass | rapidhash 4.5.1 (2026-07-03, MIT OR Apache-2.0) | no | 38.4 | 5.8 | yes |
| wyhash final3 | no spec; test_vector.cpp has inputs but no expected outputs | several "final" versions exist (crate = final3, C repo = final 4.3); `mum32bit` feature changes output | SMHasher: pass; SMHasher3: fails 15/250 | wyhash 0.6.0 (2025-05-23, MIT OR Apache-2.0) | no | 32.0 | 5.7 | yes |
| komihash v5 | README vectors (44 checked, both seeds) | README says vectors are for "the current version"; versions 3, 4 and 5 exist | SMHasher: pass; SMHasher3: pass | komihash 0.5.0 (2026-08-21, MIT, 5 GitHub stars) | no | 28.7 | 5.6 | yes |
| HighwayHash-64 | google/highwayhash; 65 vectors in highwayhash_test.cc | "frozen, i.e. unchanging forever" | SMHasher: pass; SMHasher3: pass | highway 1.3.0 (2025-01-11, MIT) | no (only with `+simd128`) | 2.4 (portable path) | 1.6 | yes |

Vector checks (measured, same results natively and in Wasm): FNV 4/4; XXH64 8,322/8,322 in both crates; XXH3-64 8,322/8,322 in both crates; komihash 44/44; HighwayHash 65/65. Rapidhash: the only value I found (crate README CLI example `echo "example" | rapidhash --v3` = 8543579700415218186) matches **v1**, not v3 (v3 gives 14171553513653464504). So the README example is wrong, and no v3 vector was verified. Wyhash: no vectors to check against.

## 2. Specs, vectors, stability, quality (cited)

**FNV-1a 64**
- draft-eastlake-fnv-35 (6 June 2025), section 8.3, `FNV64svalues`: "" → 0xcbf29ce484222325, "a" → 0xaf63dc4c8601ec8c, "foobar" → 0x85944171f73967e8, "Hello!\x01\xFF\xED" → 0xbd51ea7094ee6fa1. Latest revision is 35 per the datatracker API — [ietf.org/archive/id/draft-eastlake-fnv-35.txt](https://www.ietf.org/archive/id/draft-eastlake-fnv-35.txt), [datatracker API](https://datatracker.ietf.org/api/v1/doc/document/draft-eastlake-fnv/)
- SMHasher: `FNV1a` "bad seed, zeros, fails all tests"; `FNV64` "fails all tests" — [rurban/smhasher README](https://github.com/rurban/smhasher/blob/master/README.md)
- SMHasher3: FNV-1a-64 fails 230 of 235 tests, 0.25 bytes/cycle — [SMHasher3 results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md)

**XXH64 / XXH3-64**
- Format spec "xxHash fast digest algorithm", version 0.2.0 (29/06/23), covers XXH32, XXH64 and XXH3 — [doc/xxhash_spec.md](https://github.com/Cyan4973/xxHash/blob/dev/doc/xxhash_spec.md)
- "produces identical hashes on all platforms, including little- and big-endian systems. Once finalized, algorithm outputs remain stable across xxHash releases." and "XXH3, available since v0.8.0" — [xxHash README](https://github.com/Cyan4973/xxHash/blob/dev/README.md)
- v0.8.0 release notes: "Stable XXH3 … `XXH3` has finally reached `stable` status, for both its 64-bit and 128-bit variants." — [GitHub release v0.8.0](https://github.com/Cyan4973/xxHash/releases/tag/v0.8.0)
- Vectors: `XSUM_XXH64_testdata` and `XSUM_XXH3_testdata` each have 8,322 entries (lengths 0 to 4160, two seeds), computed over a buffer from `fillTestBuffer` (byteGen = 2654435761; byte = byteGen>>56; byteGen *= 11400714785074694797) — [tests/sanity_test_vectors.h](https://github.com/Cyan4973/xxHash/blob/dev/tests/sanity_test_vectors.h), [tests/sanity_test.c](https://github.com/Cyan4973/xxHash/blob/dev/tests/sanity_test.c)
- README: "All variants successfully complete … SMHasher" — [xxHash README](https://github.com/Cyan4973/xxHash/blob/dev/README.md). The rurban table lists xxHash64 with no issues and xxh3 with "DiffDist bit 7 w. 36 bits, BIC" — [rurban/smhasher](https://github.com/rurban/smhasher/blob/master/README.md)
- SMHasher3: XXH-64 fails 9/250; XXH3-64 fails 27/250 (the raw log shows FAIL in the BIC and Sparse keyset groups, among others) — [SMHasher3 results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md), [raw/XXH3-64.txt](https://gitlab.com/fwojcik/smhasher3/-/raw/main/results/raw/XXH3-64.txt)

**rapidhash**
- No spec document. The repo contains only `rapidhash.h`, `README.md`, `bench`, `collisions`, `old_version` and `secret.h` (GitHub contents API). The header says "rapidhash V3" and has compile-time modes `RAPIDHASH_FAST` / `RAPIDHASH_PROTECTED` and `COMPACT` / `UNROLLED` — [Nicoshev/rapidhash](https://github.com/Nicoshev/rapidhash), [rapidhash.h](https://github.com/Nicoshev/rapidhash/blob/master/rapidhash.h). Whether `PROTECTED` changes output: SMHasher3 lists `rapidhash` and `rapidhash.protected` as separate hashes, so yes (inference).
- README: "All functions pass all tests in both SMHasher and SMHasher3"; "They do not use machine-specific vectorized or cryptographic instruction sets." — [rapidhash README](https://github.com/Nicoshev/rapidhash/blob/master/README.md). The SMHasher3 passing list includes rapidhash and rust-rapidhash — [SMHasher3 results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md)
- Rust crate: "`rapidhash::v1`, `rapidhash::v2`, and `rapidhash::v3` … output … guaranteed to be stable between major crate versions"; "**Major**: … any changes to `rapidhash_v*` output"; `RapidHasher` / `fast` / `quality` "are not guaranteed to give a consistent hash output between platforms, compiler versions, or crate versions" — crate README (rapidhash 4.5.1, read from the downloaded crate source; same as [hoxxep/rapidhash](https://github.com/hoxxep/rapidhash))
- The crate's own tests compare against the C implementation through FFI (`compare_to_c!` in `src/v3/mod.rs`), but it ships no fixed vectors.

**wyhash**
- README: "wyhash has evolved into rapidhash!" Limitations: "not 64 bit collision resistant, but is about 62 bits". The header is `wyhash_final_version_4_3`, and `WYHASH_CONDOM` / `WYHASH_32BIT_MUM` macros change behaviour — [wangyi-fudan/wyhash README](https://github.com/wangyi-fudan/wyhash/blob/master/README.md), [wyhash.h](https://github.com/wangyi-fudan/wyhash/blob/master/wyhash.h)
- `test_vector.cpp` prints hashes of 7 strings, but no expected values are published in it — [test_vector.cpp](https://github.com/wangyi-fudan/wyhash/blob/master/test_vector.cpp)
- Rust crate `wyhash` 0.6.0: the root `wyhash()` is the old v1 algorithm; `wyhash::final3` is final3; final4 is not implemented. The `mum32bit` feature "produces different the results" — crate source `src/lib.rs`
- SMHasher3: wyhash fails 15/250 — [SMHasher3 results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md)

**komihash**
- "produces identical hashes on big- and little-endian systems"; "passes all SMHasher and SMHasher3 tests"; "Test vectors for the current version of `komihash`" (strings plus `bulk(n)` over bytes 0,1,2,…) — [avaneev/komihash README](https://github.com/avaneev/komihash/blob/main/README.md). Third-party vector files for komihash 4.3, 4.7, 5.0, 5.10 and 5.28 exist in hash4j, which suggests output changed across versions (not confirmed which ones) — [hash4j test resources](https://github.com/dynatrace-oss/hash4j/tree/main/src/test/resources)
- The Rust crate has 5 GitHub stars and about 11k downloads in total — crates.io API, GitHub API

**HighwayHash**
- "we have declared all (64/128/256 bit) variants of HighwayHash frozen, i.e. unchanging forever." — [google/highwayhash README](https://github.com/google/highwayhash/blob/master/README.md)
- Vectors: `kExpected64[65]`, key {0x0706050403020100, 0x0F0E0D0C0B0A0908, 0x1716151413121110, 0x1F1E1D1C1B1A1918}, input 00 01 02 … — [highwayhash_test.cc](https://github.com/google/highwayhash/blob/master/highwayhash/highwayhash_test.cc)
- SMHasher3: HighwayHash-64 passes, 2.90 bytes/cycle — [SMHasher3 results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md)

**Excluded (not portable or not stable)**
- std `Hash`/`Hasher`: "data fed by Hash to a Hasher should not be considered portable across platforms … should not be considered stable between compiler versions. This means tests shouldn't probe hard-coded hash values" — [std::hash::Hash, Portability](https://doc.rust-lang.org/std/hash/trait.Hash.html). `DefaultHasher`: "The internal algorithm is not specified, and so it and its hashes should not be relied upon over releases." — [DefaultHasher](https://doc.rust-lang.org/std/hash/struct.DefaultHasher.html). `SipHasher` is "Deprecated since 1.13.0" — [SipHasher](https://doc.rust-lang.org/std/hash/struct.SipHasher.html)
- foldhash: don't use it if "You expect foldhash to have a consistent output across versions or platforms, such as for persistent file formats" — [foldhash README](https://github.com/orlp/foldhash/blob/master/README.md)
- aHash: "does not have a fixed standard, different computers or computers on different versions of the code will observe different hash values … not intended for … applications which persist hashed values." — [aHash README](https://github.com/tkaitchuck/aHash/blob/master/README.md)
- gxhash: needs AES-NI/NEON+AES, "Other platforms are currently not supported (there is no fallback)", and "the hash may change between majors versions" — [gxhash README](https://github.com/ogxd/gxhash/blob/main/README.md). It won't build for wasm32 (inference from the platform list).
- rapidhash `RapidHasher` / `fast` / `quality`: not stable (see above). Only `rapidhash::v3::rapidhash_v3` qualifies.

## 3. Rust crates

Versions and dates come from the crates.io API (`/api/v1/crates/<name>`). Last push dates come from the GitHub API. The other facts come from reading the downloaded crate sources.

| Crate | Version / date | License | Last repo push | `unsafe` occurrences in src | `no_std` | SIMD selection | Wasm SIMD |
|---|---|---|---|---|---|---|---|
| xxhash-rust | 0.8.19 / 2026-09-28 | BSL-1.0 | 2026-09-28 | 34 | yes | **compile-time only** (SSE2 on x86_64 by default; AVX2 only with target-cpu) | `simd128` path only if `-Ctarget-feature=+simd128` ("Has to be enabled via rust flag", src/lib.rs) |
| twox-hash | 2.1.5 / 2026-10-04 | MIT | 2026-10-04 | 82 | yes (features `std`, `alloc`) | runtime AVX2/SSE2 detection **only with `std` feature**; NEON on aarch64 | no wasm SIMD code at all (scalar) |
| rapidhash | 4.5.1 / 2026-07-03 | MIT OR Apache-2.0 | 2026-07-20 | 33 | yes (`default = ["std"]`) | none (scalar). On wasm it uses `wide-arithmetic` only if that target feature is enabled | none |
| wyhash | 0.6.0 / 2025-05-23 | MIT OR Apache-2.0 | 2025-05-23 | 1 | yes | none | none |
| komihash | 0.5.0 / 2026-08-21 | MIT | 2026-08-21 | 22 | not declared (no `#![no_std]`) | none | none |
| highway | 1.3.0 / 2025-01-11 | MIT | 2025-07-25 | 216 | yes | AVX2/SSE4.1 selected by `cfg!` at compile time (with std: runtime) | `simd128` only if the target feature is enabled |

Endianness: XXH (spec and README), komihash (README) and FNV (draft section 2.3, "FNV Endianism") define little-endian reads, so output is identical on big-endian. The komihash crate reads with `read_unaligned().to_le()`. Big-endian is irrelevant for this project.

## 4. Measurements

Scratch project: `C:/Users/jgodowns/AppData/Local/Temp/claude/C--Users-jgodowns-Desktop-AgenticEngine/57f54b00-6c8e-4c24-9885-7d4fcdbf3eba/scratchpad/hash-bench` (Rust 1.99.1, copied rust-toolchain.toml; `src/lib.rs` holds the shared code, `src/main.rs` the native runner, `bench.mjs` the Node runner). CPU: Intel Core Ultra 7 155H, Windows 11. Node v22.15.1. Native release build uses default target features (no target-cpu). twox-hash built with `std`, so it dispatches to AVX2 at runtime. Each figure is the best of 7 runs of about 150 ms each, on the same input buffer every time.

Throughput GB/s, native release (second run; the first run was within about ±10%):

| impl | 64 B | 4 KB | 1 MB |
|---|---|---|---|
| fnv1a64 | 2.18 | 1.10 | 1.01 |
| xxh64 xxhash-rust | 7.07 | 15.95 | 15.85 |
| xxh64 twox-hash | 7.45 | 15.76 | 16.51 |
| xxh3-64 xxhash-rust (SSE2) | 12.59 | 30.25 | 29.00 |
| xxh3-64 twox-hash (AVX2 runtime) | 11.15 | 51.46 | 56.59 |
| rapidhash v3 | 10.66 | 33.92 | 38.36 |
| wyhash final3 | 9.91 | 30.34 | 32.03 |
| komihash v5 | 7.78 | 25.61 | 28.68 |
| highway (portable) | 0.55 | 2.31 | 2.42 |

Throughput GB/s, wasm32-unknown-unknown release (no SIMD) in Node 22 (V8). Safari/JavaScriptCore speed is not measured.

| impl | 64 B | 4 KB | 1 MB |
|---|---|---|---|
| fnv1a64 | 1.71 | 1.08 | 1.02 |
| xxh64 xxhash-rust | 6.59 | 16.21 | 15.12 |
| xxh64 twox-hash | 8.01 | 15.54 | 16.58 |
| xxh3-64 xxhash-rust | 4.15 | 14.73 | 15.51 |
| xxh3-64 twox-hash | 3.63 | 13.38 | 13.86 |
| rapidhash v3 | 3.60 | 5.74 | 5.76 |
| wyhash final3 | 3.19 | 5.64 | 5.65 |
| komihash v5 | 2.47 | 5.39 | 5.56 |
| highway | 0.44 | 1.56 | 1.57 |

(judgment) The rapidhash, wyhash and komihash families lose about 6× on Wasm because they depend on a 64×64→128-bit multiply, which core Wasm lacks. XXH64 uses only 64-bit multiplies, so it runs as fast on Wasm as natively. On this machine, scalar XXH3 on Wasm is about XXH64 speed.

For context: hashing a 77 KB pool takes about 5 µs with XXH64 or XXH3 on either target, and about 75 µs with FNV-1a (derived from the 1 MB rates).

**Native == Wasm (measured):** for every implementation I computed a digest over hashes of every prefix length 0..2048 plus lengths 4095, 4096, 4097, 64 KiB, 77 KiB, 1 MiB and 1 MiB+7, along with raw hashes at 0, 3, 64, 4096, 77 KiB and 1 MiB. The verify and digest sections of the native and Wasm runs are byte-identical (diff). A `+simd128` Wasm build also gives identical hashes, so xxhash-rust's and highway's SIMD paths agree with their scalar paths.

**Wasm SIMD check:**
- The default build contains 0 SIMD instructions (grep of `wasm-opt --print`). Its target_features section lists mutable-globals, nontrapping-float-to-int, bulk-memory, bulk-memory-opt, sign-ext, reference-types, multivalue and call-indirect-overlong (`wasm-opt --print-features`).
- **Caveat with the suggested check:** `wasm-opt <file> --mvp-features --enable-… -o NUL` also **passes on a `+simd128` build** (199 `i64x2.add`, 156 `v128.load`, …) because wasm-opt enables the features listed in the module's `target_features` section. A working check strips that section first:
  `wasm-opt in.wasm --all-features --strip-target-features -o stripped.wasm` then `wasm-opt stripped.wasm --mvp-features --enable-mutable-globals --enable-reference-types --enable-sign-ext --enable-nontrapping-float-to-int --enable-bulk-memory --enable-multivalue -o NUL`.
  With this, the SIMD build fails ("SIMD operations require SIMD [--enable-simd]", exit 1) and the default build passes (exit 0). (The wasm-opt behaviour is what I measured with v133; I did not find it documented, so the reason is not confirmed.)
- The default build also passes strict `--mvp-features --enable-mutable-globals` after stripping, so this particular module uses none of the post-MVP features.

## 5. Judgment (labelled)
- (judgment) **XXH3-64 or XXH64 via `xxhash-rust` or `twox-hash`**. Both are the only candidates with a formal spec, an explicit stability promise from the algorithm author, and thousands of official vectors, all of which pass on both targets. Both crates have no SIMD on wasm32 unless `+simd128` is set, and both were released in the last month.
- (judgment) Between them, XXH64 is about as fast as XXH3 on Wasm and has fewer SMHasher3 failures (9 vs 27). XXH3 is 2–3.5× faster natively. For equality fingerprints either is ample; both run at more than 10 GB/s, so the hashing cost is negligible.
- (judgment) Rapidhash, wyhash and komihash have no author-published vectors (or vectors tied to a moving version) and are about 3× slower than XXH on Wasm. HighwayHash is frozen and vetted but slow without SIMD. FNV-1a is spec-fixed and dependency-free but about 15× slower and statistically weak.
- (judgment) Whatever is chosen, the project's own test should pin the official vectors (e.g. a subset of sanity_test_vectors.h) and use the strip-then-validate wasm-opt check.
