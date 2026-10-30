# Language fit for an AI-agent-built, TDD, deterministic 2D/2.5D engine (Steam + web): engineering criteria

Research date: 2026-10-30. Candidates: C++, Rust, C#/.NET, Zig, Odin, C, Haxe, Go, Swift, JavaScript, TypeScript, GDScript (Godot).
Every finding below comes from a page I opened. Search-result summaries are not counted as sources. Items marked "(judgment)" are my own inference.

## 1. How well do AI coding agents write each language? (benchmarks, and evidence on static type checking)

### Takeaway
No benchmark covers all twelve candidates. Across the benchmarks that exist, the language ranking is unstable. Rust comes out best on SWE-bench Multilingual (agentic, real repos) but mid-to-low on AutoCodeBench (function-level). JS/TS are the weakest on Multi-SWE-bench. C# scores very high on AutoCodeBench. Static type checking has measurable but modest benefits for agents, mostly when the codebase is already well typed. Zig, Odin, Haxe and GDScript are absent from every benchmark I found.

### Cited Findings
**SWE-bench Multilingual** (300 real GitHub issue-resolution tasks, 42 repos, 9 languages: C, C++, Go, Java, JS, TS, PHP, Ruby, Rust) — [swebench.com/multilingual](https://www.swebench.com/multilingual.html)
- Per-language resolve rates (Appendix B, one reference agent/model run, which groups C/C++ and JS/TS): C/C++ 28.57% (12/42), Go 30.95% (13/42), JS/TS 34.88% (15/43), Ruby 43.18%, PHP 48.84%, Java 53.49%, Rust 58.14% (25/43); total 42.67% — [swebench.com/multilingual](https://www.swebench.com/multilingual.html)
- The author writes that Rust had "the highest resolution rate and C/C++ the lowest". Task difficulty, estimated by gold-patch lines changed, does not explain the gap: Rust patches are larger on average — [swebench.com/multilingual](https://www.swebench.com/multilingual.html)
- Task split: C 30 tasks, C++ 12 tasks — [swebench.com/multilingual](https://www.swebench.com/multilingual.html)

**Multi-SWE-bench** (arXiv 2504.02605v1, 3 Apr 2025; 1,632 instances across Java, TS, JS, Go, Rust, C, C++; agents: Agentless, SWE-agent, OpenHands) — [arXiv abstract](https://arxiv.org/abs/2504.02605)
- Claude-3.7-Sonnet + MopenHands resolved rates: Java 21.88%, TS 2.23%, JS 5.06%, Go 7.48%, Rust 15.90%, C 8.59%, C++ 14.73%. With MagentLess: Java 14.06, TS 3.57, JS 1.97, Go 5.84, Rust 5.44, C 2.34, C++ 3.10 — [Multi-SWE-bench paper, Table 4](https://arxiv.org/html/2504.02605)
- Authors: "TS and JS consistently yield the lowest resolved rates", which they attribute to event-driven, asynchronous paradigms. Go and Rust are inconsistent across models but generally beat TS/JS. C/C++ vary widely, which they link to manual memory management and complex build pipelines — [Multi-SWE-bench paper](https://arxiv.org/html/2504.02605)

**AutoCodeBench** (Tencent Hunyuan, arXiv 2508.09101; 3,920 function-level problems, 20 languages; ICLR 2026 poster) — [arXiv HTML](https://arxiv.org/html/2508.09101v1)
- Pass@1, Claude Opus 4 (reasoning): C# 74.9, Kotlin 72.5, Swift 50.0, TypeScript 47.2, C++ 44.1, Python 40.3, Rust 38.7, JavaScript 38.6, Go 37.2 — [AutoCodeBench Table 4](https://arxiv.org/html/2508.09101v1)
- Same table, o3-high: C# 68.3, Swift 59.0, TS 47.2, C++ 47.3, Rust 42.2, JS 40.8, Go 22.0 — [AutoCodeBench Table 4](https://arxiv.org/html/2508.09101v1)
- TS beats JS for every model listed. Examples: Opus 4 47.2 vs 38.6, GPT-4.1 46.2 vs 34.8, DeepSeek-V3 43.7 vs 31.5 — [AutoCodeBench Table 4](https://arxiv.org/html/2508.09101v1)
- For low-resource languages the gap between model families widens (45.3 to 62.0), while popular languages cluster tightly (50.4 to 53.8) — [AutoCodeBench](https://arxiv.org/html/2508.09101v1)

**Aider polyglot** (225 Exercism exercises; C++, Go, Java, JS, Python, Rust; page last updated 20 Nov 2025; top score gpt-5 high 88.0%). The page has **no per-language breakdown** — [aider.chat leaderboards](https://aider.chat/docs/leaderboards/)

**MultiPL-E** (2022; HumanEval/MBPP translated to 18 more languages): "Codex matches or even exceeds its performance on Python for several other languages" — [arXiv 2208.08227](https://arxiv.org/abs/2208.08227) (old: models from 2022)

**Static types and compiler feedback**
- Type-constrained decoding (Mündler et al., arXiv 2504.09246, Apr/May 2025; DOI 10.1145/3729274, implemented for TypeScript). LLMs "frequently generate code with typing errors". Constraining generation with the type system "reduces compilation errors by more than half" and "significantly increases functional correctness" across synthesis, translation and repair — [arXiv 2504.09246](https://arxiv.org/abs/2504.09246)
- Meta / Pyrefly experiment (blog 9 Jun 2026, PyCon US 2026 talk, Conner Nilsen). The agent ran a type checker after each edit and saw the results. On well-typed codebases (MetaSWEBench, Pyre, Claude Opus) success rose from about 80% to 84%, with fewer steps and faster completion. On low-type-coverage SWE-bench Verified (Sonnet 4.5, GPT-5.3) there was no meaningful effect: type errors distracted agents into fixing unrelated issues. Per-edit checks worked better than a single end-of-task check. Claude reacted to every error, including noise — [pyrefly.org blog](https://pyrefly.org/blog/type-checking-agentic-workflows/)
- RustAssistant (Microsoft, arXiv 2308.05177, Aug 2023) iterates an LLM against the Rust compiler and reaches "roughly 74%" peak accuracy fixing real-world compilation errors from popular open-source Rust repos — [arXiv 2308.05177](https://arxiv.org/abs/2308.05177)

### Inferences
- (judgment) On agentic, repo-level work, which is closest to "agents build an engine", Rust is consistently at or near the top (SWE-bench Multilingual #1; Multi-SWE-bench #2 of 7 with MopenHands). C/C++ are bottom or variable. JS/TS are bottom on Multi-SWE-bench. On function-level problems Rust is mid-to-low and C# and Swift are high. The two kinds of benchmark measure different things. A strict-TDD engine is closer to the repo-level kind.
- (judgment) TS > JS holds on every model in AutoCodeBench, and the type-constrained decoding paper points the same way. Together with the Pyrefly finding that type feedback helps most when the codebase is *already well typed*, this suggests a greenfield engine written strict-typed from day one (TS strict, Rust, C#) gets the benefit, while a loosely typed codebase does not.
- (judgment) Zig, Odin, Haxe and GDScript have far less public code. The AutoCodeBench finding that low-resource languages produce wider, less predictable model-to-model gaps is a risk signal for them. Zig's still-changing std/API (see section 3) adds the risk of agents writing code against stale API versions (not measured anywhere I found).

### Gaps
- No benchmark I found reports results for Zig, Odin, Haxe or GDScript. C# and Swift appear only in AutoCodeBench (function level), not in any agentic repo-level benchmark I opened.
- SWE-bench Multilingual reports one reference run, and I could not confirm which model/agent or the date from the page text I read. The current multilingual leaderboard per language was not checked.
- A widely repeated claim that "94% of compilation errors in LLM TypeScript are type errors" (attributed to arXiv 2504.09246): **not confirmed**. The abstract I opened does not state it, and the HTML/PDF full text would not load.
- No controlled TS-vs-JS *agentic* (multi-step, tool-using) study found.

## 2. Cross-platform deterministic simulation: per-language float guarantees and how shipped games did lockstep

### Takeaway
Basic IEEE 754 `+ - * / sqrt` with round-to-nearest-even are deterministic everywhere the compiler leaves them alone. Determinism breaks in three places: (a) FMA contraction, which is on by default in Clang and in GCC's non-ISO mode, and allowed by the Go spec; (b) transcendental functions (sin/cos/exp/pow), which every language studied here leaves platform-defined; (c) NaN bit patterns. WebAssembly is the most tightly specified target. Shipped engines (Box2D v3, Rapier) get cross-platform determinism by disabling FMA, using their own trig, and testing across x64/ARM.

### Cited Findings
**C/C++ compilers**
- GCC: "-ffp-contract=fast enables floating-point expression contraction such as forming of fused multiply-add". "The default is -ffp-contract=off for C in a standards compliant mode (-std=c11 or similar), -ffp-contract=fast otherwise" — [GCC Optimize Options](https://gcc.gnu.org/onlinedocs/gcc/Optimize-Options.html)
- Clang: the default `-ffp-model=precise` "Disables optimizations that are not value-safe on floating-point data, although FP contraction (FMA) is enabled (-ffp-contract=on)". `on` = fusion within a statement, the default for non-CUDA/HIP — [Clang Users Manual](https://clang.llvm.org/docs/UsersManual.html)
- Gaffer on Games (Glenn Fiedler, **24 Feb 2010**): cross-machine float determinism is possible with the same compiler, architecture and settings. Naive C/C++ is not expected to match across compilers, architectures, or debug vs release. Sources he quotes disagree on x87 vs SSE. Transcendental x87 functions can differ between AMD and Intel — [Gaffer on Games](https://gafferongames.com/post/floating_point_determinism/)
- Shipped-game reports in the same 2010 article: Gas Powered Games (Supreme Commander) had no AMD/Intel determinism problems across more than 1M customers; they set FPU precision and rounding at startup and asserted it every tick. MotoGP replays broke between Xbox and PC, between debug and release, and after a compiler update. Battlezone 2 wrapped trig in non-optimized calls to keep AMD and Intel consistent. External DLLs and Windows API calls can change FPU control state — [Gaffer on Games](https://gafferongames.com/post/floating_point_determinism/)

**Box2D v3** (Erin Catto, 27 Aug 2024): avoids fast-math. Disables FMA via `-ffp-contract=off` on Clang/GCC. Uses its own approximate `atan2f`, because the std version differed across platforms, and its own `sinf`/`cosf`. `sqrtf` is already deterministic. Verified on x64 and ARM with MSVC, GCC and Clang, including Apple M2 vs AMD Ryzen. No noticeable performance cost, so fixed point was unnecessary — [box2d.org determinism](https://box2d.org/posts/2024/08/determinism/)

**Rust**
- Primitive `+ - * /` are rounded with roundTiesToEven per IEEE 754-2008 — [Rust f32 docs](https://doc.rust-lang.org/std/primitive.f32.html)
- NaN: "Rust does not currently guarantee that the bit patterns of NaN are preserved over arithmetic operations, and they are not guaranteed to be portable or even fully deterministic!" The result sign is non-deterministic. On x86, x86_64, aarch64 and riscv64 there are no extra target-specific NaN payloads — [Rust f32 docs](https://doc.rust-lang.org/std/primitive.f32.html)
- Transcendentals (`powf`, `exp`, `ln`, `sin`, `cos`, `tan`...): "The precision of this function is non-deterministic. This means it varies by platform, Rust version, and can even differ within the same execution from one invocation to the next." They currently delegate to libc — [Rust f32 docs](https://doc.rust-lang.org/std/primitive.f32.html)
- `sqrt` and `mul_add` are guaranteed correctly rounded. `floor`/`ceil`/`round`/`trunc` "always return the precise result". `algebraic_*` ops are explicitly non-deterministic — [Rust f32 docs](https://doc.rust-lang.org/std/primitive.f32.html)
- (The docs page I read is std 1.99.1. They do not say Rust auto-contracts `a*b+c` into FMA, and FMA is only offered as explicit `mul_add`. I did not find an explicit "no contraction" statement in the portion read: **not confirmed**.)

**Rapier (Rust physics)**: locally deterministic by default (same machine, Rapier version and rustc). Cross-platform determinism requires the `enhanced-determinism` feature (incompatible with `simd8`), an IEEE 754-2008-compliant target ("most modern mainstream processors and WASM targets"), identical insertion order, and nalgebra's `ComplexField::sin` etc. instead of `f32::sin`. With `parallel` enabled, results match the sequential solver and do not depend on thread count — [Rapier determinism docs](https://rapier.rs/docs/user_guides/rust/determinism/)

**C#/.NET**
- `float`/`double` conform to IEEE 754 binary32/binary64 — [C# floating-point types](https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/builtin-types/floating-point-numeric-types)
- C# spec: "Floating-point operations may be performed with higher precision than the result type of the operation. To force a value of a floating-point type to the exact precision of its type, an explicit cast ... can be used" — [C# language spec, Types](https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/language-specification/types)
- `Math.Sin`: "This method calls into the underlying C runtime, and the exact result or valid input range may differ between different operating systems or architectures" — [Math.Sin docs](https://learn.microsoft.com/en-us/dotnet/api/system.math.sin)

**Go**: "An implementation may combine multiple floating-point operations into a single fused operation, possibly across statements, and produce a result that differs from the value obtained by executing and rounding the instructions individually. An explicit floating-point type conversion rounds to the precision of the target type, preventing fusion". So `r = x*y + z` may become FMA, while `r = float64(x*y) + z` may not — [Go spec, Floating-point operators](https://go.dev/ref/spec#Floating_point_operators)

**WebAssembly**: "All operators use round-to-nearest ties-to-even". NaN results have a non-deterministic sign and payload. The spec defines a "deterministic profile" in which "only positive canonical NaN outputs are produced". It defines an IEEE `fma` operator (single rounding) — [Wasm spec, numerics](https://webassembly.github.io/spec/core/exec/numerics.html)

**JavaScript**: "Many Math functions have a precision that's implementation-dependent. This means that different browsers can give a different result. Even the same JavaScript engine on a different OS or architecture can give different results!" — [MDN Math](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Math)

**Godot (GDScript)**: "While Jolt itself offers deterministic simulations, Godot Jolt is not able to make such guarantees". Jolt was built into Godot as an engine module from 4.4, and the extension is in maintenance mode — [godot-jolt README](https://github.com/godot-jolt/godot-jolt)

**Factorio** (deterministic lockstep, FFF #55, **10 Oct 2014**): a fast heuristic CRC every tick, compared across all peers, catches desyncs; desynced players auto-reconnect and redownload the map. For debugging they ran a full game-state CRC every tick and an automatic save-load-check every tick, and diffed saves with human-readable tags. The bugs found were logic bugs (splitter/underground-belt item blocking), not float issues — [Factorio FFF #55](https://factorio.com/blog/post/fff-55)

### Inferences
- (judgment) Per-language determinism risk, from what the specs allow by default:
  - **Wasm**: tightest. Only NaN bits vary, and those are removable via the deterministic profile.
  - **Rust**: basic ops IEEE, explicit-only FMA (not confirmed as a guarantee), transcendentals platform-defined.
  - **C/C++**: FMA contraction on by default in Clang and GCC (non-ISO), so it must be turned off with `-ffp-contract=off`; libm trig differs.
  - **Go**: FMA fusion allowed by spec, even across statements. You must wrap products in explicit `float64(...)` conversions, which agents would routinely forget.
  - **C#**: the spec permits higher-precision intermediates, and `Math.Sin` uses the C runtime.
  - **JS**: arithmetic is IEEE doubles, but `Math.*` is implementation-defined.
  - **Godot**: no guarantee.
- (judgment) Every language needs the same recipe: forbid platform `sin/cos/atan2/exp/pow` in sim code, ship your own (or fixed point), disable contraction, and run a cross-platform hash test in CI. A TDD harness can enforce this mechanically with golden-hash replay tests. Factorio's per-tick CRC is a good model for the runtime side.
- (judgment) For a JS/TS-to-web engine, the sim's basic arithmetic is already IEEE double everywhere. The only gap is `Math.*`, which a small hand-written trig module closes (Box2D's approach). Compiling a Rust/C/Zig sim to Wasm inherits Wasm's strong numeric rules on the web, but the native Steam build still depends on native compiler flags.

### Gaps
- No official .NET/RyuJIT statement on whether the JIT contracts `a*b+c` into FMA on x64 vs ARM64 (not confirmed).
- I did not open Zig, Odin, Swift or Haxe float-semantics docs (e.g., Zig `@setFloatMode`, Odin, Swift `-Ounchecked`): **not confirmed** for those languages.
- No current (post-2014) official Factorio statement on float strictness. Forum claims (fixed point for some things, strict float settings for others) were seen only in search snippets and are **not confirmed**.
- Fixed-point libraries (e.g., FixedMathSharp for .NET) appeared only in search snippets: not confirmed.
- StarCraft lockstep details: not researched (no page opened).

## 3. Headless test speed, incremental compile times, hot reload

### Takeaway
Rust's incremental rebuild time is its most-cited weakness, per its own 2025 survey. Zig's self-hosted x86 backend gives about 5x faster debug builds, but incremental compilation is still experimental. Mature hot reload exists for .NET (Hot Reload), C++ (Live++, VS Hot Reload) and Rust (Subsecond, since Sept 2025, including Bevy and Wasm). Odin gets hot reload through the usual DLL-reload pattern. JS/TS needs no compile step at all. Under the repo's current no-build-step rule, TypeScript would also need a build step (judgment; tsc or a type-stripping runner).

### Cited Findings
**Rust compile times** (Rust Compiler Performance Survey 2025, published 10 Sep 2025; more than 3,700 responses) — [Rust blog](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results)
- Average build-performance satisfaction 6/10. About 45% of respondents who stopped using Rust cited long compile times as at least one reason.
- Waiting for incremental rebuilds after small changes was the most common complaint. 55% wait more than 10 s for a rebuild of their most-frustrating project. Rebuild time depends more on project size than on dependency count. Bottlenecks: unnecessary rebuilds of dependent workspace crates, slow linking, uncached proc-macro expansion.
- Mitigations: alternative linkers (mold/LLD) were the most common no-code-change fix. LLD becomes the default on x86_64-linux-gnu. The Cranelift backend and parallel frontend are goals, not done. Splitting crates and cutting dependencies were the most effective.

**Zig 0.15.1**: the self-hosted x86_64 backend is the Debug default (except NetBSD, OpenBSD and **Windows**, which still use LLVM). It gives "around a 5x decrease compared to LLVM in most cases" and passes 1984/2008 behavior tests vs 1977 for LLVM. Incremental compilation (`-fincremental`) is still experimental, with known miscompilation bugs, and is "stable enough to be used reliably in combination with `-fno-emit-bin`" (i.e., for fast compile-error feedback). The aarch64 backend is "not currently usable in any real use case" — [Zig 0.15.1 release notes](https://ziglang.org/download/0.15.1/release-notes.html)

**Rust hot reload: Subsecond** (Dioxus 0.7, 8 Sep 2025): hot-patching works on web (Wasm), macOS/Linux/Windows desktop, and iOS/Android. Bevy has integrated Subsecond with the `dx` CLI. It does not migrate state when struct fields change — [Dioxus 0.7 blog](https://dioxuslabs.com/blog/release-070)

**.NET Hot Reload** (Visual Studio docs, updated 2026): works for most .NET apps under the debugger. Without the debugger it needs .NET 6+. Debug configuration only. Not supported with trimming or ReadyToRun, or for F#. Unsupported ("rude") edits trigger a rebuild/restart prompt. The same VS feature hot-reloads native C++ under the debugger with `/ZI` and `/INCREMENTAL` — [VS Hot Reload docs](https://learn.microsoft.com/en-us/visualstudio/debugger/hot-reload)

**Odin**: Karl Zylinski's Odin + Raylib template compiles gameplay into `game.dll`, which the running exe reloads while keeping the `Game_Memory` struct. Platforms: Windows, macOS, Linux and web; the web build uses Emscripten with no hot reload. Zlib license — [odin-raylib-hot-reload-game-template](https://github.com/karl-zylinski/odin-raylib-hot-reload-game-template)

**Live++ (C/C++)**: the official site did not resolve (liveplusplus.com DNS failure), and the JetBrains post returned 403. Details **not confirmed** from a primary page.

### Inferences
- (judgment) For an agent-driven TDD loop (edit → run affected tests → repeat many times per task), wall-clock compile latency multiplies with agent turn count. JS (zero compile, `node --test`), then C#/Go/Odin/Zig-with-x86-backend, are structurally faster per iteration than Rust and C++. Rust's 10 s+ incremental rebuilds (55% of surveyed users) would dominate a tight agent loop unless the sim is split into small crates.
- (judgment) Zig's fast backend excludes Windows, which is the user's dev OS (win32), so the 5x speedup would not apply there today.

### Gaps
- No apples-to-apples incremental-compile benchmark across Rust/C++/Zig/Odin/C#/Go was found.
- Go, Swift, Haxe and C# compile-speed figures were not researched from primary pages. Odin compile speed: not confirmed.
- Test-runner specifics (cargo test/nextest, dotnet test, zig test, odin test, go test) were not opened: not confirmed.

## 4. Audio synthesis libraries per language, and web support

### Takeaway
The web path is always Web Audio (AudioWorklet, Baseline since April 2021). miniaudio (C, public domain/MIT-0) has an Emscripten/Web Audio backend and basic waveform/noise generators, and is usable from C, C++, Zig and Odin. Rust has cpal (with Wasm and AudioWorklet backends), FunDSP (rich synthesis graph) and Kira (game audio, limited Wasm). FMOD has an official HTML5/Wasm build per its docs, but I could not open its page.

### Cited Findings
- **miniaudio** (C, single source file): backends include WASAPI, Core Audio, ALSA, PulseAudio, AAudio, and Web Audio for Emscripten. Has a node graph for mixing/effects and "basic generation of waveforms and noise". Public domain or MIT No Attribution — [miniaudio GitHub](https://github.com/mackron/miniaudio)
- **cpal** (Rust): WASAPI/ASIO, CoreAudio, ALSA/JACK/PipeWire/PulseAudio, and AAudio backends. A Web Audio backend serves `wasm32-unknown-unknown` and `wasm32-unknown-emscripten` and needs the `wasm-bindgen` feature. An optional `audioworklet` backend offers lower latency but requires nightly Rust, `-Zbuild-std` with atomics, and cross-origin isolation headers for SharedArrayBuffer. Apache-2.0 — [cpal GitHub](https://github.com/RustAudio/cpal)
- **FunDSP** (Rust): sine, saw, square, triangle, pulse, and PolyBLEP/DSF oscillators; white/pink/brown noise; many filters including a Moog ladder; graph operators (`>>`, `|`, `&`, `^`) where "Connectivity errors are detected during compilation"; `no_std` capable; real-time `Net`/`Sequencer`. MIT/Apache-2.0. The README does not mention Wasm — [FunDSP GitHub](https://github.com/SamiPerttu/fundsp)
- **Kira** (Rust): tweens, mixer/effects, clock system, spatial audio. Wasm is supported with limits: static sounds can't load from files, and streaming sounds are unsupported because they need threads. Mostly tested on Windows. MIT/Apache-2.0 — [Kira GitHub](https://github.com/tesselode/kira)
- **Web Audio AudioWorklet**: custom processing runs on the Web Audio thread at low latency. Baseline widely available since April 2021. Requires a secure context — [MDN AudioWorklet](https://developer.mozilla.org/en-US/docs/Web/API/AudioWorklet)

### Inferences
- (judgment) For procedural/synthesized sound, the whole stack is "a DSP graph that fills float buffers". A pure-logic DSP module (any language) plus a thin output backend (AudioWorklet on web, miniaudio/cpal natively) is the testable architecture, in line with the repo's fake-AudioContext test rule.
- (judgment) For JS/TS, Web Audio is native in browsers. Desktop Steam builds via Electron/NW.js would get the same Web Audio (not researched here).

### Gaps
- FMOD HTML5/Wasm page (fmod.com/docs/2.02 and 2.03) returned empty content: FMOD web support and limits are **not confirmed** from a primary page. Wwise web support: only community/search snippets, **not confirmed**.
- C#/.NET audio (NAudio, FMOD for C#), Go, Swift, Haxe and Odin audio libraries: not researched, not confirmed.
- Godot's built-in AudioStreamGenerator: not researched.

## 5. Memory safety and crash rates as they affect a shipped game

### Takeaway
The strongest data come from browsers and operating systems, not games. In C/C++ codebases about 70% of serious security bugs are memory-unsafety bugs. Android's Rust code shows about 1000x lower memory-safety vulnerability density and about 4x fewer rollbacks than its C++. I found no published per-language crash-rate data for shipped games.

### Cited Findings
- Chromium: "Around 70% of our high severity security bugs are memory unsafety problems (that is, mistakes with C/C++ pointers)", based on 912 high/critical bugs since 2015 — [Chromium memory safety](https://www.chromium.org/Home/chromium-security/memory-safety/)
- Android (Jeff Vander Stoep, 13 Nov 2025): memory-safety vulnerabilities fell below 20% of total for the first time in 2025. Rust shows about a 1000x reduction in memory-safety vulnerability density (about 0.2 per MLOC vs close to 1,000 per MLOC historically for C/C++). The Rust rollback rate for medium/large changes is "~4x lower than C++". Rust changes spend about 25% less time in code review — [Google blog, Rust in Android](https://blog.google/security/rust-in-android-move-fast-fix-things/)

### Inferences
- (judgment) For a game, the relevant cost is crash and heisenbug rate, not exploitability. Android's rollback-rate metric, about 4x lower for Rust, is the closest available proxy for "changes that broke things", and it bears directly on agent-written code where nobody reviews every line.
- (judgment) Managed/GC languages (C#, Go, JS/TS, Haxe-on-JS, GDScript, Swift with ARC) remove most memory-unsafety crash classes as well. C, C++, Zig and Odin leave them in. Zig's and Odin's bounds checks in debug/safe builds reduce, but do not eliminate, the risk (Zig/Odin safety modes not opened: not confirmed).

### Gaps
- No published crash-rate data per engine language for shipped games (e.g., Steam/Backtrace/Sentry aggregate stats) found.
- Zig ReleaseSafe and Odin bounds-check semantics: not opened, not confirmed.
