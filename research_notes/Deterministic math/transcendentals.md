# Deterministic transcendentals for native and WebAssembly

Research notes, 2026-10-30. Question: how should the engine compute sin, cos, tan, atan2, asin, acos, exp, ln, pow and sqrt so results are bit-identical natively (Windows/Linux x64, macOS ARM later) and in `wasm32-unknown-unknown` (iOS Safari 15.0, no Wasm SIMD)? Nothing here is decided. Lines marked **Judgment** are my opinion, not sourced fact.

## 1. Rust and WebAssembly float semantics (sourced)

| Fact | Source (opened) |
| --- | --- |
| `+ - * /` on f32/f64 round per IEEE 754-2008 roundTiesToEven. | std docs, `f32` primitive page, 1.99.1 local copy (`~/.rustup/toolchains/1.99.1-x86_64-pc-windows-msvc/share/doc/rust/html/std/primitive.f32.html`; online https://doc.rust-lang.org/std/primitive.f32.html) |
| `f32::sqrt` / `f64::sqrt`: "guaranteed to be the rounded infinite-precision result. It is specified by IEEE 754 as squareRoot and guaranteed not to change." `mul_add` is likewise IEEE fusedMultiplyAdd. | same page, plus `primitive.f64.html` |
| `sin`, `cos`, `tan`, `asin`, `acos`, `atan2`, `exp`, `ln`, `powf`, `powi` etc.: "Unspecified precision. The precision of this function is non-deterministic. This means it varies by platform, Rust version, and can even differ within the same execution from one invocation to the next." | same page |
| NaN bit patterns from arithmetic are non-deterministic (sign, payload); on wasm32 any payload is possible if an input NaN is not the preferred quiet NaN. | same page, "NaN bit patterns" and target table |
| `algebraic_*` methods opt in to reassociation/contraction and are non-deterministic. | same page, "Algebraic operators" |
| RFC 3514: `+ - * / % abs copysign mul_add sqrt` and float `as` casts "produce results that exactly match IEEE 754-2008 (... roundTiesToEven ... without abruptUnderflow/flush-to-zero)". It states strict IEEE "precludes ... turning `a*b + c` into FMA operations", and that such transformations need explicit opt-in. So rustc does not contract `a*b+c` into an FMA without `mul_add`. | https://raw.githubusercontent.com/rust-lang/rfcs/master/text/3514-float-semantics.md |
| Rust reference: f32/f64 are IEEE 754-2008 binary32/binary64. The reference pages I searched have no contraction statement; the RFC is the normative text I found. | reference `types/numeric.html` (local 1.99.1 copy; https://doc.rust-lang.org/reference/types/numeric.html) |
| x87: the i686 targets are still **tier 1** (`i686-pc-windows-msvc`, `i686-unknown-linux-gnu`, "Pentium 4" = SSE2). Footnote: "floating-point return values are passed via an x87 register, so NaN payload bits can be lost. Functions with the default Rust ABI are not affected." Only i586 (no SSE2) targets have non-IEEE rounding. x86_64, aarch64 are "fully compliant" per RFC 3514. None of the engine's targets is i686/i586. | rustc book `platform-support.html` (local 1.99.1 copy; https://doc.rust-lang.org/rustc/platform-support.html); RFC 3514 "Target-specific problems" |
| Wasm spec: "Floating-point arithmetic follows the IEEE 754 standard", always round-to-nearest ties-to-even, no directed rounding, non-stop mode; NaN payload propagation "permitted but not required" (NaN outputs are non-deterministic). `fsqrt`, `fadd`, `fmul`, `fdiv` are defined as exactly rounded. Wasm has no sin/exp instructions. | https://webassembly.github.io/spec/core/exec/numerics.html |
| Measured: `a*b+c` written with plain operators compiles to `vmulsd` + `vaddsd` (no `vfmadd`) even with `-C target-cpu=native` on a CPU with FMA and AVX2; whole crate had 0 `vfmadd`. | scratch bench, `cargo rustc --release -- --emit asm` |

## 2. Where std's math comes from

- On `wasm32-unknown-unknown`, `std` sin/cos/exp/pow come from `compiler-builtins`, which compiles the libm crate's source (`#[path = "../../../libm/src/math/mod.rs"]`) and exports `sin`, `cos`, `atan2`, ... for targets that are not unix, not Windows and not Wasm with a known OS. Source: https://raw.githubusercontent.com/rust-lang/compiler-builtins/main/compiler-builtins/src/math/mod.rs (the `partial_availability` module).
- On Windows MSVC, std uses the system CRT; on Linux, glibc (same file: "Do not supply for ... All unix targets", `cfg(not(windows))`).
- Measured (below): std on wasm produced exactly libm's outputs for all 20 tested functions over 1M inputs; std on Windows produced different outputs for every transcendental. So **std transcendentals are not native==wasm**.

## 3. Options

### a. `libm` crate (0.2.16)

- Pure Rust port of musl, whose code comes from FreeBSD msun / Sun fdlibm (file headers, e.g. `k_sin.rs`: "origin: FreeBSD /usr/src/lib/msun/src/k_sin.c"). License MIT (README "Usage is under the MIT license"). Repository is now `rust-lang/compiler-builtins` (Cargo.toml). 0.2.16 is the newest version in the crates.io index, published 2026-01-24 (https://index.crates.io/li/bm/libm); CHANGELOG dates 0.2.16 at 2025-12-07. No runtime dependencies.
- Arch-specific paths, from the crate source (`src/math/arch/mod.rs`, `arch/x86.rs`, `configure.rs`):
  - default feature `arch`: on x86 with SSE2 uses inline-asm `sqrtss`/`sqrtsd`, and `fma`/`fmaf` with runtime detection of FMA/FMA4 (else software). On aarch64+neon: hardware `fma`, `rint`, `sqrt`. All of these are correctly rounded IEEE ops, so results do not depend on which path runs.
  - on wasm32, hardware `sqrt`/`floor`/etc. are used only with the nightly-only `unstable-intrinsics` feature; otherwise software (correctly rounded) versions are used.
  - `force-soft-floats` disables both `arch` and intrinsics.
  - x87-only exp/floor/ceil paths apply only to i586 (no SSE).
  - Transcendentals (sin, cos, tan, asin, acos, atan2, exp, log, pow) have no `select_implementation` arch hook; only `cbrt` calls `fma` (correctly rounded either way).
- Measured: bit-identical native vs wasm for all 20 functions (table below), also identical with `-C target-cpu=native` and in a debug build.

### b. Box2D v3 approximations

- `b2ComputeCosSin`: unwind to [-pi, pi] in double via the 1.5·2^52 round trick, Bhaskara I rational approximations for cos and sin, then normalize the (c, s) pair with `sqrtf`. `b2Atan2`: minimax polynomial for atan on [0,1] (cites a Stack Overflow answer), then octant mapping. Source: https://raw.githubusercontent.com/erincatto/box2d/main/src/math_functions.c and `include/box2d/math_functions.h` (MIT). `b2UnwindAngle` comment: "This function doesn't work well with huge angles. So unwind your angles regularly" (validates |x| < 1e4).
- Box2D builds with `-ffp-contract=off` ("Contraction into FMA is the one value changing transform enabled by default"); top-level `CMakeLists.txt`.
- Blog (https://box2d.org/posts/2024/08/determinism/): sinf/cosf matched across tested compilers/CPUs "But I don't trust this result will hold"; "atan2f gives different answers on different platforms"; "sqrtf is deterministic". No max error is stated in the source or the blog (I found none).
- Measured max abs error (vs f64 reference): cos/sin 1.62e-3, atan2 2.77e-5 rad. Ported to Rust in the scratch bench (`src/box2d.rs`); bit-identical native vs wasm.

### c. Fixed-point

- `fixed` crate (1.31.0 in index; MIT OR Apache-2.0): README says "No trigonometric functions are provided ... No other transcendental functions", and points to the `cordic` crate (https://gitlab.com/tspiteri/fixed/-/raw/master/README.md).
- `cordic` 0.1.5, last published 2021-05-16 (https://index.crates.io/co/rd/cordic).
- Box2D's blog lists the costs: "likely be much slower, difficult to code, reduce the feasible world size, have overflow".
- Not measured.

### d. Hand-written minimax polynomials with range reduction

- A well-known example is fdlibm/musl itself, i.e. the libm crate source: `exp.rs` reduces "x = k*ln2 + r, |r| <= 0.5*ln2", with r held as hi−lo, then uses "a special Remez algorithm ... degree 5 ... error ... bounded by 2**-59". `rem_pio2.rs` subtracts pi/2 split into 33-bit pieces (`PIO2_1`, `PIO2_1T`, ...), which is Cody–Waite reduction. Everything is evaluated with plain IEEE mul/add, so it is deterministic wherever IEEE holds.
- Sollya (https://www.sollya.org/) is a tool "for safe floating-point code development" with "a fast Remez algorithm" for generating such polynomials.
- Muller, "Elementary Functions": not opened, so its content is not confirmed here.
- CORE-MATH (https://core-math.gitlabpages.inria.fr/) provides correctly rounded functions. Correct rounding makes results implementation-independent. The `core-math` crate 1.4.0 depends on `core-math-sys` (crates index), so it needs a C build. Not measured.

### e. Crates marketed as cross-platform deterministic

- Rapier: `enhanced-determinism = ["simba/libm_force", "parry2d/enhanced-determinism"]` (https://raw.githubusercontent.com/dimforge/rapier/master/crates/rapier2d/Cargo.toml). In simba, `libm_force = { package = "libm", version = "0.2.15" }` (https://raw.githubusercontent.com/dimforge/simba/master/Cargo.toml). parry2d's feature adds `glamx/libm` and `glamx/scalar-math`. So **Rapier's cross-platform determinism rests on the libm crate plus IEEE basic ops**.
- Rapier guide (https://rapier.rs/docs/user_guides/rust/determinism): requires `enhanced-determinism` (not combinable with `simd8`), IEEE 754-2008 platforms "including ... WASM targets", and user code must call sin/cos through nalgebra's `ComplexField`/`RealField`, not `0.4.sin()`.

## 4. Measurements

**Setup:** scratch project `C:/Users/jgodowns/AppData/Local/Temp/claude/C--Users-jgodowns-Desktop-AgenticEngine/57f54b00-6c8e-4c24-9885-7d4fcdbf3eba/scratchpad/detmath-bench`, Rust 1.99.1, `libm = "=0.2.16"`, release with LTO and codegen-units=1. CPU: Intel Core Ultra 7 155H, Windows 11. Wasm runs in Node 22.15.1, loaded with plain `WebAssembly.instantiate`; there are no imports and no wasm-bindgen. Each case runs 1,000,000 inputs from splitmix64, mapped to a domain using IEEE ops only, and hashes the output bits (FNV-style).

**Domains:** trig [-100, 100]; asin/acos [-1, 1]; atan2 y, x in [-1000, 1000]; exp f32 [-87, 88], f64 [-708, 709]; ln 2^[-30, 30]; pow base 2^[-10, 10] with exponent [-8, 8]; sqrt [0, 1e6].

**Error references:** f32 functions are compared with the std f64 result (MSVC CRT) on all 1M inputs. f64 functions are compared with mpmath 1.3.0 at 128-bit precision on the first 20,000 inputs (pip into a scratch venv, not the repo). Speed is the best of 3 runs in ns per call, and includes about 2 to 4 ns of generation and hashing overhead (identity baseline: native 1.8 to 4.0, wasm 2.8 to 3.2).

| Function | libm native==wasm | libm f32 max ulp | libm f64 max ulp | libm f32 ns nat/wasm | libm f64 ns nat/wasm | std f64 native==wasm | std f64 max ulp (MSVC) | std f64 ns nat/wasm |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| sin | yes | 0.501 | 0.771 | 19.2 / 21.0 | 17.8 / 20.7 | **no** | 0.712 | 12.9 / 22.4 |
| cos | yes | 0.501 | 0.742 | 19.3 / 21.1 | 17.9 / 22.4 | **no** | 0.777 | 12.9 / 24.0 |
| tan | yes | 0.799 | 0.801 | 15.3 / 15.6 | 16.7 / 19.6 | **no** | 0.953 | 14.5 / 21.0 |
| asin | yes | 0.709 | 0.838 | 11.7 / 21.3 | 12.0 / 21.5 | **no** | 0.843 | 14.6 / 15.6 |
| acos | yes | 0.893 | 0.849 | 11.8 / 15.6 | 11.6 / 21.7 | **no** | 0.906 | 14.6 / 15.2 |
| atan2 | yes | 1.452 | 1.295 | 25.6 / 29.7 | 29.1 / 29.2 | **no** | 0.518 | 25.4 / 32.0 |
| exp | yes | 0.877 | 0.853 | 7.4 / 14.9 | 8.5 / 13.7 | **no** | 0.530 | 5.9 / 13.6 |
| ln | yes | 0.778 | 0.699 | 7.1 / 8.5 | 8.6 / 9.9 | **no** | 0.501 | 7.0 / 10.2 |
| pow | yes | 0.815 | 0.781 | 42.0 / 41.6 | 52.4 / 44.0 | **no** | 0.502 | 20.0 / 43.9 |
| sqrt | yes | 0.500 | 0.500 | 1.9 / 7.9 | 1.6 / 18.7 | yes | 0.500 | 1.6 / 2.5 |

- std f32 functions: also native≠wasm for all nine transcendentals; f32 sqrt matched.
- libm f64 vs MSVC f64 disagree on 0.9 % (acos) to 17.9 % (atan2) of inputs, always by at most 1 ulp.
- Box2D port: `b2ComputeCosSin` native==wasm yes, max abs error 1.62e-3, 20.3 / 22.2 ns (both outputs). `b2Atan2` native==wasm yes, max abs error 2.77e-5 rad (590 ulp), 12.0 / 20.7 ns.
- Same libm and Box2D hashes with `RUSTFLAGS=-C target-cpu=native` (FMA and AVX2 enabled) and in a debug (opt-level 0) build.
- `libm::sqrt` on wasm is software (18.7 ns), because hardware sqrt needs the nightly `unstable-intrinsics` feature. `f64::sqrt` (std, correctly rounded, lowers to the Wasm `f64.sqrt` instruction) gave the same bits at 2.5 ns. libm's asin/acos on wasm are slower than std's (21 vs 15 ns) with identical bits. This fits libm calling its software sqrt internally, but I did not confirm the cause.
- **SIMD check:** I removed the `target_features` section from the release `detmath.wasm` (Node script, other bytes unchanged), then ran `wasm-opt` 133 with `--mvp-features --enable-mutable-globals --enable-reference-types --enable-sign-ext --enable-nontrapping-float-to-int --enable-bulk-memory --enable-multivalue`. It is valid. The stripped binary ran in Node with identical hashes. Negative control: a `+simd128` build fails that check (libm's `rem_pio2` contains `v128.const`), so the check does detect SIMD.

## 5. f32 vs f64 for gameplay

- **Precision:** f32 has a 24-bit significand, so spacing at 500,000 is 2^(18−23) = 0.03125. f64 has a 53-bit significand, so spacing there is 2^(18−52) ≈ 5.8e-11. Godot's table (https://docs.godotengine.org/en/stable/tutorials/physics/large_world_coordinates.html) shows f32 steps of ~0.0313 above 262,144 and says integers are exact only up to 16,777,216. It also says large world coordinates are "usually not required for: 2D games".
- **Speed, measured** (semi-implicit Euler over SoA arrays of 2D bodies, ns per body-step):

  | Build | f32, 10k bodies | f64, 10k bodies | f32, 1M bodies | f64, 1M bodies |
  | --- | --- | --- | --- | --- |
  | native | 0.29 | 0.61 | 0.72 | 1.42 |
  | wasm, no SIMD | 1.05 | 1.12 | 1.26 | 1.61 |

  Native f32 is about 2× faster (autovectorized SSE2 holds 4 f32 or 2 f64 per register). In Wasm without SIMD, f32 and f64 are close when the data fits in cache, and f64 is about 1.3× slower when memory-bound. Native and wasm hashes matched for both.
- **Transcendentals:** libm f32 and f64 cost about the same (table above). libm's f32 kernels (`k_sinf` etc.) compute in f64 internally (source).
- **Memory:** 4 vs 8 bytes per scalar.
- **What others use:**
  - Box2D: `float`. A `BOX2D_DOUBLE_PRECISION` "Enable double precision for large worlds" option exists, default OFF (CMakeLists.txt), with a double `b2Pos` for world positions (math_functions.h).
  - Rapier: separate `rapier2d` and `rapier2d-f64` packages.
  - Godot: Vector2/3/4 are 32-bit by default and GDScript `float` is 64-bit. A double build is "large world coordinates", with a stated performance and memory penalty.

## 6. Judgment (labelled; not decided)

- **Judgment:** use the `libm` crate (pinned exact version) for all gameplay transcendentals and std `sqrt` for square roots. It was the only accurate option measured bit-identical native==wasm here, and it is what Rapier's determinism mode and std-on-wasm already use.
- **Judgment:** never call std `sin/cos/exp/powf/...` in simulation code; enforce it with a clippy `disallowed-methods` list plus a golden-hash test per function.
- **Judgment:** Box2D-style approximations only where speed matters more than accuracy (~1.6e-3 for cos/sin, ~2.8e-5 rad for atan2). Measured gains are modest: `b2ComputeCosSin` (both outputs) 20.3 / 22.2 ns vs `sinf`+`cosf` 38.5 / 42.1 ns (libm `sincosf` not measured), and `b2Atan2` 12.0 / 20.7 ns vs `atan2f` 25.6 / 29.7 ns.
- **Judgment:** pinning matters. A libm upgrade could change bits, because it is not correctly rounded (max 1.3 to 1.5 ulp on atan2). Treat a libm version bump like a golden-hash change. ARM remains unmeasured (open risk per DECISIONS.md).
- **Judgment:** f32 for gameplay state is reasonable for 2D at the coordinate ranges Godot recommends. f64 costs about 2× natively and about 1.1 to 1.3× in Wasm. The choice is open for the owner.
