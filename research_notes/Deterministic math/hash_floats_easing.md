# Stateless gameplay hash, uniform floats from PCG32, easing functions

Research date: 2026-10-30. Questions: (1) which stateless integer hash `hash(index, salt)` / `hash(x, y, seed)` should replace the `Math.sin`-based hash for per-instance variety, procedural placement and noise lattices; (2) how to turn PCG32 output into uniform `[0, 1)` f32/f64 and into ranges `[a, b)` deterministically; (3) which easing functions are standard, and which need transcendental functions.
Decided context, not revisited: Rust 1.99.1, PCG32 in `engine/core/src/rng.rs`, XXH3-64 for state fingerprints, results bit-identical natively and on `wasm32-unknown-unknown` (iOS Safari 15.0, no Wasm SIMD).
Every finding below comes from a page or file I opened. Items marked "(judgment)" are my own inference. "(measured)" means I ran it in the scratch project described in section 4. "Not confirmed" means I could not open a source for it.

## 1. Summary table: hashes

Bias = hash-prospector's avalanche metric (lower is better; a random permutation scores about 0.021 exactly). "1D latency" chains `x = h(x)`; "throughput" is a loop over independent indices; "2D" is a 2048 × 2048 grid with the 2D form. Times are ns per call, best of 5, Intel Core Ultra 7 155H; Wasm in Node 22.15.1 (V8), not Safari.

| Hash (1D form; 2D form) | Quality evidence | Native ns thr / lat / 2D (measured) | Wasm ns thr / lat / 2D (measured) | Native == Wasm (measured) | License |
|---|---|---|---|---|---|
| lowbias32 (nested: `h(x + h(y + h(seed)))`) | exact bias 0.17353 (Wellons; I reproduce it exactly) | 0.43 / 2.97 / 0.45 | 0.80 / 2.97 / 0.80 | yes | Unlicense (public domain) |
| triple32 (nested) | exact bias 0.020889, "indistinguishable from a perfect PRF" (Wellons; reproduced); 2025 note: a second-order test finds significant biases | 0.62 / 4.15 / 0.64 | 1.01 / 4.11 / 1.00 | yes | Unlicense |
| MurmurHash3 fmix32 (nested) | exact bias 0.264 (measured); Wellons: lowbias32 "beats" it "by a tiny margin" | 0.44 / 2.98 / 0.44 | 0.81 / 2.97 / 0.87 | yes | public domain |
| MurmurHash3_x86_32 (4-byte key, seed) | exact bias 0.0221 over the key (measured), 0.536 over the seed; JCGT: 11 BigCrush failures (1→1), 5 (multibyte 2→1) | 1.02 / 5.74 / 1.03 | 3.63 / 6.79 / 3.49 | yes | public domain |
| PCG hash (JCGT, nested) | exact bias **7.75** (measured; poor single-bit avalanche); JCGT: 30 BigCrush failures (1→1), 6 nested 2→1, 5 nested 3→1 | 0.80 / 3.30 / 0.79 | 0.91 / 3.23 / 0.93 | yes | paper code (no license stated; not confirmed) |
| pcg3d (x, y, seed) → .x | .x alone: exact bias **343** over x and over y (measured; many output bits barely react to single input-bit flips); JCGT: 1 BigCrush failure (3→3, all three outputs) | 0.79 / 4.17 / 0.81 | 1.52 / 4.11 / 1.51 | yes | as above |
| SquirrelNoise5 (2D: `x + 198491317·y`) | exact bias 0.0236 over x, 0.0232 over y in the 2D form, 0.0388 over the seed (measured); author: worst case bit 30 → bit 0 at 49.99% | 0.71 / 5.13 / 0.77 | 1.42 / 5.09 / 1.43 | yes | CC-BY-3.0 US |
| XXH32 on 4 / 8 bytes, seed | exact bias 0.0252 over x, 0.0257 over y (8-byte form), 0.238 over the seed (measured); JCGT simplified xxhash32: 22 failures (1→1), 11 (multibyte 2→1) | 0.80 / 4.74 / 1.11 | 2.33 / 5.15 / 3.85 | yes | BSD-2-Clause |
| fmix64 (pack x,y into u64) | est. 0.124 = noise floor at 2^26 samples (measured) | 0.82 / 2.53 / 0.98 | 0.93 / 2.51 / 0.98 | yes | public domain |
| SplitMix64 output mix (pack + seed·γ) | est. 0.122 = noise floor (measured); Wellons: no 64-bit function found better | 1.29 / 3.73 / 1.46 | 1.03 / 3.86 / 1.00 | yes | public domain (CC0-style dedication) |
| XXH3-64 on 8 bytes, seed | est. 0.123 = noise floor (measured) | 1.37 / 3.67 / 1.42 | 3.77 / 5.22 / 4.72 | yes | BSD-2-Clause |
| wyhash64(A, B) | est. 0.122 = noise floor (measured); author: wyhash passes SMHasher | 1.10 / 2.74 / 1.16 | 5.65 / 9.46 / 5.66 | yes | Unlicense |
| trig `frac(43757.5453·sin(dot(p, (12.9898, 78.233))))` (baseline) | JCGT: 140 of 160 BigCrush failures | 8.66 / 26.5 / 8.93 | 78.6 / 79.9 / 80.3 | **no** (digests differ) | n/a |

Wasm timings are from the second of two runs; the first was within about 10%. Native 1D throughput loops are probably auto-vectorised by LLVM (SSE2), which Wasm without SIMD cannot do (judgment).

## 2. Hashes: sources and facts

**hash-prospector (Chris Wellons)**
- Metric: "The avalanche score is the number of output bits that remain "fixed" on average when a single input bit is flipped. Lower scores are better." Exact mode flips every input bit of every 32-bit input: `sqrt(mean over 32×32 (input bit, output bit) of ((flips − 2^31)/2^31)²) × 1000` (`exact_bias32` in prospector.c). "There is no exact, exhaustive test for 64-bit hash functions." — [README](https://github.com/skeeto/hash-prospector/blob/master/README.md), [prospector.c](https://github.com/skeeto/hash-prospector/blob/master/prospector.c)
- lowbias32 `[16 7feb352d 15 846ca68b 16]` "exact bias: 0.17353355999581582"; it "even beats the venerable MurmurHash3 32-bit finalizer by a tiny margin". TheIronBorn's `[16 21f0aaad 15 d35a2d97 15] = 0.10760229515479501` is listed as the best known 2-round parameters. triple32 "exact bias: 0.020888578919738908", "reach[es] the theoretical bias limit (bias = ~0.021)". `triple32inc` (x++ first) fixes `hash(0) = 0` — [README](https://github.com/skeeto/hash-prospector/blob/master/README.md)
- Blog: "statistically indistinguishable from a random permutation of all 32-bit integers. (Update 2025: Peter Schmidt-Nielsen has provided a second-order characteristic test that quickly identifies statistically significant biases in triple32.)"; for 64-bit: "The main function to beat is SplittableRandom / SplitMix64 … Both functions have about the same bias … nothing provably better." — [Prospecting for Hash Functions](https://nullprogram.com/blog/2018/07/31/)
- Issue #19 (TheIronBorn, 2022): parameters found with a metaheuristic and an exhaustive exact search nearby; a later comment reports a new best of 0.10704308166917044 — [issue 19](https://github.com/skeeto/hash-prospector/issues/19)
- License: "This is free and unencumbered software released into the public domain." — [UNLICENSE](https://github.com/skeeto/hash-prospector/blob/master/UNLICENSE)
- All of these are bijections on u32 (each step is invertible; README gives the inverses), so a 1D index never collides (judgment from the published inverses).

**MurmurHash3 (Austin Appleby)**
- `fmix32` is `h ^= h>>16; h *= 0x85ebca6b; h ^= h>>13; h *= 0xc2b2ae35; h ^= h>>16`; `fmix64` uses shifts 33 and constants 0xff51afd7ed558ccd, 0xc4ceb9fe1a85ec53. "MurmurHash3 was written by Austin Appleby, and is placed in the public domain. The author hereby disclaims copyright to this source code." — [MurmurHash3.cpp](https://github.com/aappleby/smhasher/blob/master/src/MurmurHash3.cpp)
- SMHasher verification value for MurmurHash3_x86_32 is 0xB0F57EE3 ([main.cpp](https://github.com/aappleby/smhasher/blob/master/src/main.cpp), procedure in [KeysetTest.cpp](https://github.com/aappleby/smhasher/blob/master/src/KeysetTest.cpp)). My byte-wise port reproduces it, and my 4-byte specialisation matches the port on 100,000 random (key, seed) pairs (measured).
- As a byte hash: rurban SMHasher lists Murmur3A with "UB, 1 bad seed, Moment Chi2 69" ([README](https://github.com/rurban/smhasher/blob/master/README.md)); SMHasher3 fails MurmurHash3-32 on 82 of 250 tests ([results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md)). Those suites test byte-string hashing, not a 4-byte integer finalizer (judgment).

**SplitMix64 (Vigna's splitmix64.c; Steele, Lea & Flood)**
- Output: `z = (x += 0x9e3779b97f4a7c15); z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9; z = (z ^ (z >> 27)) * 0x94d049bb133111eb; return z ^ (z >> 31);` "a very fast generator passing BigCrush"; "the output function is a bijection". Dedicated to the public domain ("To the extent possible under law…") — [splitmix64.c](https://prng.di.unimi.it/splitmix64.c)
- As a counter hash, `mix(seed + (i+1)·γ)` is exactly what splitmix64 returns on call i+1, so random access into a SplitMix stream is free (judgment from the code).

**PCG hash / "Hash Functions for GPU Rendering" (Jarzynski & Olano, JCGT 9(3), 2020)**
- Quality = number of the 160 TestU01 BigCrush tests failed, on inputs 0, 1, 2, … in sequence; multi-D inputs are Morton-ordered. — [paper](https://jcgt.org/published/0009/03/02/paper.pdf)
- Ways to take N inputs: linear combination `hash(aX + bY + cZ + d)` "greatly diminishes the quality of the hash … We only recommend this method when speed is the overriding concern"; nested `hash(X + hash(Y + hash(Z)))` "avoids the repetition and quality problems of the linear-combination method" at N times the cost; "pcg is a good default choice for an (N → 1) hash in terms of quality per speed". pcg3d / pcg4d "are a good default choice for multidimensional high-quality hash functions; xxhash32 would be a good default choice for (3 → 1)". Conclusion list (1 → 1): iqint1, pcg, xxhash32, pcg3d, pcg4d — [paper](https://jcgt.org/published/0009/03/02/paper.pdf)
- Supplement, Table 1 (BigCrush failures): PCG 1→1 = 30; PCG 2→1 linear = 146, nested = 6; 3→1 nested = 5; PCG2D = 35; PCG3D = 1; PCG4D = 0; MurmurHash3 1→1 = 11, 2→1 linear = 148, multibyte = 5, nested = 6; xxHash32 1→1 = 22, 2→1 linear = 147, multibyte = 11, nested = 13; Wang 1→1 = 135; Trig (2→1) = 140; LCG 1→1 = 147. Code: `pcg(v)`: `state = v*747796405u + 2891336453u; word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u; return (word >> 22u) ^ word;` Their `xxhash32` is a simplified XXH32 (no length term; input not multiplied by PRIME32_3), and their `murmur3` is the full 4-byte MurmurHash3, not fmix32 alone. — [supplement](https://jcgt.org/published/0009/03/02/supplementary.pdf)
- Every linear-combination variant in Table 1 fails 140–156 tests, whichever base hash is used (from the table).
- License of the paper's code: not stated in what I opened (not confirmed).

**SquirrelNoise5 (Squirrel Eiserloh)**
- Header text: "made available under the Creative Commons attribution 3.0 license (CC-BY-3.0 US): Attribution in source code comments (even closed-source/commercial code) is sufficient." "Version 5 avoids a noise repetition found in version 3 [used in the GDC 2017 talk "Noise-based RNG"] at extremely high position values caused by a lack of influence by some of the high input bits onto some of the low output bits." "I believe the worst-case here is in the amount of influence input position bit #30 has on output noise bit #0 (49.99%, vs. 50% ideal)." 2D/3D/4D: `SquirrelNoise5(x + PRIME1*y [+ PRIME2*z + PRIME3*t], seed)` with PRIME1 = 198491317, PRIME2 = 6542989, PRIME3 = 357239; "while results are not unique they should (hopefully) not seem locally predictable or repetitive." The `ZeroToOne` helpers multiply by 1/0xFFFFFFFF, so they can return exactly 1.0.
- I could not find an official copy from the author. I read two third-party copies whose constants agree: [Drakynfly/SquirrelUE SquirrelNoise5.hpp](https://github.com/Drakynfly/SquirrelUE/blob/main/Source/Squirrel/Private/SquirrelNoise5.hpp) and [miltoncandelero/squirrelnoise5-go cgo/SquirrelNoise5.h](https://github.com/miltoncandelero/squirrelnoise5-go/blob/main/cgo/SquirrelNoise5.h). No published test vectors were found.
- In C++, `IndexX + PRIME1 * IndexY` on `int` can overflow, which is undefined behaviour; a Rust port must use `wrapping_*` (judgment).

**xxHash: XXH32 and XXH3 on small inputs (Yann Collet)**
- XXH32 with input < 16 bytes: `acc = seed + PRIME32_5 + len`, then per 4-byte lane `acc = rotl(acc + lane*PRIME32_3, 17) * PRIME32_4`, then avalanche `>>15 *PRIME32_2 >>13 *PRIME32_3 >>16`. XXH3-64 for 4–8 bytes: combines the first and last 4 bytes with a seed-modified secret, then `xor rotl49 rotl24`, `*PRIME_MX2`, `xor (>>35 + len)`, `*PRIME_MX2`, `xor >>28` — [xxhash_spec.md](https://github.com/Cyan4973/xxHash/blob/dev/doc/xxhash_spec.md). My specialisations match xxhash-rust 0.8.19 on 100,000 random inputs each (measured).
- License: BSD 2-Clause — [LICENSE](https://github.com/Cyan4973/xxHash/blob/dev/LICENSE). SMHasher3 fails XXH-32 on 83 of 250 tests (byte-string use) — [results](https://gitlab.com/fwojcik/smhasher3/-/blob/main/results/README.md)

**wyhash (Wang Yi)**
- `wyhash64(A, B)`: `A ^= 0x2d358dccaa6c78a5; B ^= 0x8bb84b93962eacc9; _wymum(&A,&B); return _wymix(A^0x2d358dccaa6c78a5, B^0x8bb84b93962eacc9);` where `_wymum` is the 64×64→128 product. `WYHASH_32BIT_MUM 1` "produces different results", and `WYHASH_CONDOM 2` changes results too. "released into the public domain under The Unlicense". — [wyhash.h](https://github.com/wangyi-fudan/wyhash/blob/master/wyhash.h); README: "wyhash passed SMHasher, wyrand passed BigCrush, practrand" — [README](https://github.com/wangyi-fudan/wyhash/blob/master/README.md)
- In the Wasm build, `u128` multiplies compile to calls to `__multi3` (94 call sites in the test binary; measured with `wasm-opt --print`). That is the likely reason for its 5× Wasm slowdown (judgment).

**The sin-based hash is not deterministic across targets (measured).** The same Rust `f32::sin` trig hash gives a different digest natively (0x978e5133262b8623) and in Wasm (0x1ee4d4e64a223430). The Wasm binary calls a software `sinf` (32 call sites). Rust documents `sin`, `cos`, `exp`, `powi` etc. as "Unspecified precision … varies by platform, Rust version, and can even differ within the same execution" — [f64 docs](https://doc.rust-lang.org/std/primitive.f64.html). It is also 10–90× slower than the integer hashes (measured).

### Exact avalanche bias I measured (all 2^32 inputs; harness reproduces Wellons' published lowbias32 and triple32 values to every printed digit)

| Function (input varied) | Exact bias |
|---|---|
| lowbias32 | 0.17353355999581582 (published: 0.17353355999581582) |
| triple32 | 0.02088857891973891 (published: 0.020888578919738908) |
| TheIronBorn [16 21f0aaad 15 d35a2d97 15] | 0.10760229515479501 (published: 0.10760229515479501) |
| MurmurHash3 fmix32 | 0.26398543281818287 |
| MurmurHash3_x86_32, 4-byte key, seed 0 (key varied) | 0.02209918071449075 |
| MurmurHash3_x86_32, key 0 (seed varied) | 0.53581030773717686 |
| PCG hash (JCGT `pcg`) | 7.75118388484671161 |
| pcg3d(x, 0, 0).x | 342.99752713601338883 |
| pcg3d(0, y, 0).x | 342.79536192437956288 |
| SquirrelNoise5(x, seed 0) | 0.02356374150429263 |
| SquirrelNoise5 2D (0, y, seed 0), y varied, i.e. through `x + 198491317·y` | 0.02321292813800213 |
| SquirrelNoise5(0, seed) (seed varied) | 0.03877106709878591 |
| XXH32 of 4 bytes, seed 0 | 0.02518794151549224 |
| XXH32 of 8 bytes (0, y), seed 0, y varied | 0.02572258407816060 |
| XXH32 of 4 bytes 0, seed varied | 0.23785655225482230 |
| lowbias32 nested 2D (0, y, seed 0), y varied | 0.02168715742126162 |

- (judgment) Values near 0.021 are at the level of a random permutation, by Wellons' "theoretical bias limit (bias = ~0.021)". Single-function lowbias32 / fmix32 are measurably biased (0.17 / 0.26), but nesting two calls (the 2D probe) reaches 0.0217. The PCG hash (7.75) and pcg3d's single `.x` channel (343) avalanche far worse than the xorshift-multiply family, even though JCGT's BigCrush counts for PCG3D are excellent. BigCrush on sequential inputs and single-bit avalanche measure different things, so the two kinds of evidence do not contradict each other.
- This avalanche test cannot see the structural weakness of linear combination that JCGT measured (BigCrush 140–156 failures for every linear variant). The SquirrelNoise5 2D probe passes avalanche, but its `x + P·y` mapping still sends distinct (x, y) to the same index whenever x + P·y is equal mod 2^32 (judgment from the formula).

### Estimated avalanche bias for 64-bit functions (2^26 random inputs, prospector's `estimate_bias64` metric)

| Function | Estimated bias, n = 2^26 |
|---|---|
| fmix64 | 0.1239 |
| SplitMix64 output mix | 0.1221 |
| XXH3-64 of 8 bytes, seed 0 | 0.1227 |
| wyhash64(x, 0) | 0.1219 |
| wyhash64(0, x), seed slot varied | 0.1218 |

- Noise floor (derived): each bin's (count − n/2)/(n/2) has standard deviation 1/√n, so a perfect function scores about 1000/√n = 0.122 at n = 2^26. All five are at the floor, so this test cannot tell them apart. Each run took about 2 s.

## 3. Uniform floats from PCG32

**What the references do**
- PCG's author: "this library does not provide a direct facility to generate floating point random numbers. It turns out that generating random floating point values is surprisingly challenging. If you are happy to have a floating point value in the range [0,1) that has been rounded down to the nearest multiple of 1/2^32, you can use `double d = ldexp(pcg32_random_r(&myrng), -32);`" — [pcg-random.org, Using PCG-C](https://www.pcg-random.org/using-pcg-c.html), [Using PCG-C-Basic](https://www.pcg-random.org/using-pcg-c-basic.html)
- Rust `rand` 0.10.3, `StandardUniform` for f32/f64: "Multiply-based method; 24/53 random bits; [0, 1) interval. We use the most significant bits": `(u32 >> 8) as f32 * 2^-24` and `(u64 >> 11) as f64 * 2^-53` — [rand src/distr/float.rs](https://github.com/rust-random/rand/blob/master/src/distr/float.rs), version from [Cargo.toml](https://github.com/rust-random/rand/blob/master/Cargo.toml). For a 32-bit generator, `rand_pcg`'s `Lcg64Xsh32::next_u64` is `next_u64_via_u32`: first output = low half, second = high half — [rand_pcg pcg64.rs](https://github.com/rust-random/rngs/blob/master/rand_pcg/src/pcg64.rs), [rand_core utils.rs](https://github.com/rust-random/rand_core/blob/master/src/utils.rs). So an f64 uses all 32 bits of the second output and the top 21 of the first (derived).
- `OpenClosed01` adds 1 before scaling ("(0, 1]"); `Open01` uses the transmute method ("23 … 52 bits") — same file.
- NumPy: `next_float` = `(next_uint32 >> 8) * (1.0f / 16777216.0f)` ([distributions.c](https://github.com/numpy/numpy/blob/main/numpy/random/src/distributions/distributions.c)); `uint64_to_double` = `(rnd >> 11) * (1.0 / 9007199254740992.0)` ([_common.pxd](https://github.com/numpy/numpy/blob/main/numpy/random/_common.pxd)); legacy MT19937 `next_double` = `(a>>5 · 67108864.0 + b>>6) / 9007199254740992.0` from two 32-bit outputs ([mt19937.h](https://github.com/numpy/numpy/blob/main/numpy/random/src/mt19937/mt19937.h)).
- Vigna: `(x >> 11) * 0x1.0p-53` "guarantees that all dyadic rationals of the form k / 2^53 will be equally likely". The mantissa-fill alternative `(0x3FF << 52 | x >> 12) − 1.0` gives multiples of 2^-52: "you will be generating half the values you could actually generate … All doubles generated will have the lowest significand bit set to zero … my implementations now use the multiplicative version, everywhere." "taking a 64-bit random number and dividing it by 2^64 will not generate floats uniformly because the IEEE floating-point format uses round-to-even" — [prng.di.unimi.it](https://prng.di.unimi.it/)

**Pitfalls of dividing by 2^32 (and other wide integers)**
- Goualard (ICCS 2020): with k > p (p = significand precision), "the round-to-nearest-even rule will slightly favor results with a "0" as rightmost bit", and "x/2^k may round to 1 … software that divides a 32-bit random integer x by 2^32 to get a single precision float … as soon as x/2^32 is greater or equal to 1 − 2^-25, the fraction rounds to 1". With k ≤ p the division is exact, but values are multiples of 2^-k and the low significand bits are biased toward 0 for small values (Proposition 1, Fig. 4); division never produces subnormals. Survey: C++ `generate_canonical` "may return 1.0"; GSL multiplies a 32-bit integer by 2^-32; Java, Rust, Python and NumPy compute a 53-bit integer times 2^-53; Octave single precision `(x + 0.5)/2^32` "may return exactly 1.0" — [paper PDF](https://www.iccs-meeting.org/archive/iccs2020/papers/121380015.pdf) (DOI 10.1007/978-3-030-50417-5_2)
- Downey (2007): dividing a 31-bit integer into a float "can produce only about 2^26" of the 2^30 floats in [0, 1] ("about 7%"); his algorithm "can produce every representable floating-point value in a given range" — [downey07randfloat.pdf](https://allendowney.com/research/rand/downey07randfloat.pdf)
- Measured (exhaustive over all 2^32 inputs): `u as f32 * 2^-32` returns exactly 1.0 for 128 inputs (u ≥ 0xFFFFFF80, matching Goualard's 1 − 2^-25 bound), and 4,211,081,216 of the 2^32 inputs (98%) are rounded.

**Exactness, and so determinism**
- Rust: "Casting from an integer to float will produce the closest possible float … rounding is according to roundTiesToEven" — [Rust reference, operator expressions](https://doc.rust-lang.org/reference/expressions/operator-expr.html). Wasm: "Floating-point arithmetic follows the IEEE 754 standard … All operators use round-to-nearest ties-to-even"; NaN payload propagation "is permitted but not required" — [Wasm spec, numerics](https://webassembly.github.io/spec/core/exec/numerics.html)
- Exact (no rounding anywhere): f32 `(u>>8) as f32 * 2^-24` (24-bit integer fits, power-of-two scale); f64 `(v>>11) as f64 * 2^-53`; f64 `u32 as f64 * 2^-32` (PCG's suggestion); mantissa fill minus 1.0 (23 / 52 bits; the subtraction is exact). Measured on 1,000,000 PCG32 draws: each result times its scale gives back the integer exactly, and all are < 1; max f32 is 1 − 2^-24.
- Rounds: `u32 as f32 * 2^-32` (above); any `u64 as f64 * 2^-64`.
- Even rounded operations are deterministic, because both targets round IEEE basic operations the same way (spec quotes above). Native == Wasm digest over all of these constructions plus range maps, 1,000,000 draws + edge values: identical, 0xa96ae698da70be41 (measured). Exactness matters for the uniformity and the `< 1` guarantee, not for reproducibility (judgment).

**Ranges [a, b)**
- rand's `UniformFloat`: "It is not guaranteed that exclusive limits of a range are respected; i.e. when sampling the range `[a, b)` it is not guaranteed that `b` is never sampled." Its `new` builds `scale = (b − a) / (1 − ε)` and then decreases `scale` in a loop until `scale · (1 − ε) + a ≤ b`, so samples never exceed b; it notes that forcing strictly < b "may be very slow" for cases like `low = 0.99999999997819644, high = 1`. It uses mantissa fill: "23 bits of random digits for an f32 and 52 for an f64" — [rand src/distr/uniform_float.rs](https://github.com/rust-random/rand/blob/master/src/distr/uniform_float.rs)
- Measured: with the largest f32 sample u = 1 − 2^-24, `a + (b − a)·u` rounds to exactly b for 465,364 of 1,000,000 random f32 pairs (mixed magnitudes, e.g. a = −2609.2217, b = −2409.9097). With u = 1 − 2^-53 in f64 it happens for 7,938 of 1,000,000 pairs. Each pair hits b only when u is at the very top of the range (probability about 2^-24 per f32 draw), so this is rare per draw but real.
- rand's comment: "the order of multiplication and addition is important, because on some platforms (e.g. ARM) it will be optimized to a single (non-FMA) instruction." Whether rustc ever contracts `a*b + c` into an FMA: not confirmed from a source I opened. Core Wasm (no SIMD) has no FMA instruction in the spec I read (judgment from the numerics page).

## 4. Measurements

Scratch project: `C:/Users/jgodowns/AppData/Local/Temp/claude/C--Users-jgodowns-Desktop-AgenticEngine/57f54b00-6c8e-4c24-9885-7d4fcdbf3eba/scratchpad/gamehash-bench` (not in the repo). Rust 1.99.1 (copied rust-toolchain.toml); dependencies xxhash-rust =0.8.19 (reference only), wasm-bindgen =0.2.130 (for `performance.now`), wasm-bindgen-test =0.3.80 with the installed wasm-bindgen-test-runner 0.2.130 as the cargo runner. CPU: Intel Core Ultra 7 155H, Windows 11. Node v22.15.1.
- `src/lib.rs`: the hashes, the 1D/2D adapters (`with_candidates!` macro, so the timing loops are monomorphic and inlined), float constructions, a copy of the engine's PCG32.
- `tests/check.rs`: reference checks (SMHasher verification value; xxhash-rust); digests (65,536 indices × 5 seeds + edge values; 256 × 256 grid centred on 0, so negative coordinates are covered; full 64-bit outputs over 1,000,000 random inputs); float facts; timings. The same test file runs natively (`cargo test --release`) and in Wasm (`cargo test --release --target wasm32-unknown-unknown`). Expected digests were recorded from the native run, and the Wasm run asserts them. All 12 integer hashes and the 64-bit and float digests match; only the trig hash differs (allowed by the test, reported).
- `src/bin/bias.rs`: exact 32-bit and estimated 64-bit avalanche bias with prospector's formulas, multi-threaded, about 30–40 s per 32-bit function.
- Wasm binary: 0 SIMD instructions (grep of `wasm-opt --print` for v128/i32x4/i64x2/f32x4).
- Timing method: best of 5 runs per figure; N = 2^23 calls for 1D, 2^22 for 2D; seed passed through `black_box`, so seed pre-hashing (e.g. `lowbias32(seed)`) is hoisted out of the loop.

## 5. Easing functions

**Robert Penner's easing equations**
- Penner's page: "A collection of swappable functions that add flavor to motion", "Open Source under BSD and MIT Licenses" — [robertpenner.com/easing](http://robertpenner.com/easing/). Terms: "Open source under the MIT License and the 3-Clause BSD License", "Copyright © 2001 Robert Penner" — [terms of use](http://robertpenner.com/easing_terms_of_use.html)
- AS1 source "Easing Equations v1.5, May 1, 2003": types Linear, Quadratic, Cubic, Quartic, Quintic, Sinusoidal, Exponential, Circular, Elastic, Back, Bounce; signature `(t, b, c, d)` = time, start, change, duration; changelog "1.3 - tweaked the exponential easing functions to make endpoints exact" — [penner_easing_as1.txt](https://robertpenner.com/easing/penner_easing_as1.txt)
- easings.net's source is GPL-3.0 ([LICENSE](https://github.com/ai/easings.net/blob/master/LICENSE)). Its normalised one-argument versions are in [easingsFunctions.ts](https://github.com/ai/easings.net/blob/master/src/easings/easingsFunctions.ts). (judgment) Port from Penner's MIT/BSD code, not from easings.net.

**Which need transcendental functions** (read from Penner's AS1 file and easings.net's TS)

| Family | Operations | Needs engine-deterministic version of |
|---|---|---|
| Linear, Quad, Cubic, Quart, Quint | multiply/add only (easings.net writes `pow(1 − x, n)` with integer n) | nothing (write the powers as multiplies; Rust's `powi` has "unspecified precision") |
| Back | cubic polynomial with c1 = 1.70158 (c2 = c1·1.525 for in-out) | nothing |
| Bounce | piecewise quadratic (n1 = 7.5625, d1 = 2.75) | nothing |
| Circ | `sqrt(1 − t²)` | nothing: Rust `sqrt` "is guaranteed to be the rounded infinite-precision result … specified by IEEE 754 as squareRoot and guaranteed not to change" ([f64 docs](https://doc.rust-lang.org/std/primitive.f64.html)) |
| Sine | `sin`/`cos` of t·π/2 or t·π | sin, cos |
| Expo | `pow(2, 10(t − 1))` and `pow(2, −10t)` | exp2 |
| Elastic | `pow(2, ±10t) · sin(…)`; Penner's version also `asin` and `abs` when amplitude/period are passed | exp2, sin (asin for custom amplitude) |

- Penner's `easeInExpo` returns b exactly at t = 0 but c·2^-10 + b just after, so there is a step of about 0.1% of c at the start (derived from the formula).

**Smoothstep family and Bézier**
- GLSL `smoothstep`: `t = clamp((x − edge0)/(edge1 − edge0), 0, 1); return t*t*(3 − 2t);` "Results are undefined if edge0 ≥ edge1" — [Khronos reference page](https://registry.khronos.org/OpenGL-Refpages/gl4/html/smoothstep.xhtml)
- Perlin's Improved Noise fade (smootherstep): `t*t*t*(t*(t*6 − 15) + 10)` — [Java reference implementation, © 2002 Ken Perlin](https://mrl.cs.nyu.edu/~perlin/noise/)
- CSS `cubic-bezier`: P0 = (0, 0) and P3 = (1, 1) are fixed, and the x of P1 and P2 must be in [0, 1]. Output = the y for a given x, but "The evaluation of this curve is covered in many sources", so the spec defines no solving algorithm — [CSS Easing Functions Level 1](https://www.w3.org/TR/css-easing-1/). (judgment) Solving x(s) = t needs an iteration (Newton or bisection) using only + − × ÷. With a fixed iteration count and fixed operation order it is deterministic.
- Squirrel Eiserloh, GDC 2015 "Math for Game Programmers: Fast and Funky 1D Nonlinear Transformations" (Programming track, Tutorial) exists — [GDC Vault](https://gdcvault.com/play/1022142/Math-for-Game-Programmers-Fast). I could not open the slides, so its recommended function set (e.g. SmoothStart/SmoothStop names) is **not confirmed**.

## 6. Judgments (mine, not sourced)

- The 32-bit xorshift-multiply finalizers (lowbias32 / triple32) are the cheapest well-measured choice and as fast in Wasm as natively. Nested composition `h(x + h(y + h(seed)))` follows JCGT's evidence. Linear combination (SquirrelNoise5's `x + P·y`) is what JCGT measured as bad, whatever the base hash.
- JCGT's PCG hash and pcg3d have good BigCrush counts but poor single-bit avalanche in my measurement, so they suit sequential GPU-style indices better than arbitrary bit patterns used as keys.
- Packing (x, y) into a u64 and applying fmix64 / SplitMix64 is collision-free for 2 × 32-bit inputs, costs the same in Wasm, and needs no 128-bit multiply. wyhash and XXH3 lose 3–5× in Wasm.
- For floats, "top 24 bits × 2^-24" (f32) and "53 bits from two outputs × 2^-53" (f64) are exact and match rand and NumPy. For ranges, clamp or reject `b` explicitly, or document `[a, b]`.
- Easing: only Sine, Expo and Elastic need the engine's own deterministic sin/cos/exp2. Everything else, plus smoothstep/smootherstep and a fixed-iteration Bézier, is plain arithmetic.
