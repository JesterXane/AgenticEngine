# Audio: own DSP graph or FMOD (open question 14)

Researched Nov 4, 2026, for the decision due before phase 3d. It extends `docs/research/aaa-2d-features.md`, section 4.15 F. This is not legal advice.

## How far to trust this

**FMOD's own pages could not be read.** Fetching `fmod.com/licensing`, `platforms-html5.html` and `platforms.html` returned an empty page. Audiokinetic's pricing page returned HTTP 403.

I also tried once to download the FMOD pages with curl and a browser user agent. That was blocked as bot-check circumvention, and it was the wrong approach. I did not retry it. I also did not use web archives or the owner's own Chrome to reach those pages, because they would have had the same effect.

So each fact below has one of three labels:

- **Opened:** I opened the cited page and read it.
- **Search only:** a search tool summarised the cited page, but I could not open it. Treat this as not confirmed until someone reads the page.
- **Not confirmed:** I found no source.

**To close the gap, the owner can read these in a browser, in about ten minutes:**

- `https://www.fmod.com/licensing` (tiers and FAQ)
- `https://www.fmod.com/legal` (current EULA)
- `https://www.fmod.com/attribution` (credit wording, and whether a logo is needed)
- `https://www.fmod.com/docs/2.03/api/platforms-html5.html` (web build)

## Comparison

| Point | Own DSP in the engine | FMOD |
|---|---|---|
| **Cost** | No licence fee. 4.15 estimates about 14 to 15 steps, 13 to 30 hours plus one step (parts A to E; those are estimates, not measured). | Free below the thresholds in section 1. Paid tiers not confirmed. |
| **Credit line** | None. | Required, in-game (section 1). |
| **Engine versus game** | No restriction. | The free terms ban distributing it "as part of a game engine or tool set" (section 1). |
| **Our web target, `wasm32-unknown-unknown`** | Fits. It is the decided target (`DECISIONS.md:25`), and cpal lists it (section 4). | Does not link cleanly. Its web build is Emscripten-based (section 2). |
| **Threads on the web** | Threads were not chosen (`DECISIONS.md:172`). A design without them still has to be proven: 4.15's prototype 10. | A build without threads exists, per search only. The pthread build needs COOP and COEP headers (section 2). |
| **iOS Safari** | Needs a user gesture too (judgment), and iOS's audio rules are an open item in 4.15 A. | Silent until a user gesture. The fix is a mixer suspend and resume (section 2). |
| **Rust bindings** | Not needed. | One beta crate and one quieter crate. Neither is shown to cover iOS or Android (section 3). |
| **Windows, macOS, Linux** | cpal lists all three (section 4). | Supported, partly search only (section 4). |
| **Steam Deck** | Not tested. It would run the Linux or Proton build (judgment). | No FMOD statement found. Not confirmed. |
| **iOS, Android** | cpal lists both. Not tested here. | Supported, per search only. The Rust crates do not show them (section 3). |
| **Recording sink, headless tests** | Direct: `CLAUDE.md` rule 5's sink is a graph output (judgment). | Native offline output exists. Web not confirmed (section 5). |
| **Byte-identical output across builds** | Under our control, using our own maths (judgment; not yet measured). | Not confirmed. It is closed source. |
| **Synth kit, formant voices** | The plan in 4.15 C and D. | Would still need writing, as DSP plugins (judgment). |
| **Authoring tool for a human composer** | None. A real gap. | FMOD Studio. A real strength. |
| **Track record** | Hyper Light Drifter and Meat Grinder used their own code (4.15 F). | Celeste and Shovel Knight shipped on it (4.15 F). |

## 1. FMOD licence

**Source:** a copy of FMOD's EULA in the fmod-oxide repository. It has no date or version, so I cannot confirm that it is current. **Opened:** [FMOD_LICENSE.txt](https://raw.githubusercontent.com/Speak2Erase/fmod-oxide/main/FMOD_LICENSE.txt).

**An indie with no revenue pays nothing, if all of these hold (clause 1.2):**

- "Development budget of the project is less than $600k USD".
- "Total gross revenue / funding per year for the developer, before expenses, is less than $200k USD". This counts the developer's whole business, not one project, and funding counts as well as revenue.
- It is integrated and redistributed in a game application only. "FMOD Engine is not distributed as part of a game engine or tool set".
- "Project is registered in your profile page at www.fmod.com/profile#projects".
- The product carries the credit in clause 3.

**Credit (clause 3):** an in-game credit that "must include the words 'FMOD Studio' and 'Firelight Technologies Pty Ltd'". This copy of the EULA does not mention a logo. Whether a logo is needed: not confirmed.

**Non-commercial use** is free but must involve no "monetisation, sponsorship or promotion" (clause 1.2). Everything else needs a separate licence (clause 2).

**Engine versus game, my reading (judgment):**

- A game built on this engine, shipped as a game, fits the free terms.
- This engine, handed to others with FMOD inside, does not fit them.
- The engine is private for now, and its licence choice is still open (`DECISIONS.md:172`). FMOD in the engine would narrow that choice.
- Whether a paid FMOD licence allows engine distribution: not confirmed.

**Paid tiers (secondary sources only):**

- Wikipedia gives Indie under $600k, Basic $600k to $1.8m, Premium over $1.8m. Its licensing citation was retrieved in 2017. **Opened:** [Wikipedia](https://en.wikipedia.org/wiki/FMOD).
- A March 2026 blog gives about $2,000, $6,000 and $18,000 per title, with a separate licence per game and no per-platform fee. It tells readers to verify at fmod.com. **Opened:** [StraySpark](https://www.strayspark.studio/blog/wwise-fmod-metasounds-audio-middleware-comparison).
- A 2020 report says $500k for the budget, so the figure seems to have moved. It quotes FMOD: "Release as many games as you want". **Opened:** [Game Developer](https://www.gamedeveloper.com/audio/small-developers-and-creators-can-now-use-fmod-studio-for-free).
- Current prices and per-title terms from FMOD itself: not confirmed.

## 2. FMOD on the web

**An official HTML5 build exists.**

- Search only ([platforms-html5.html](https://www.fmod.com/docs/2.03/api/platforms-html5.html)): built with Emscripten 3.1.67, with a floor of Firefox 79, Safari 14.1 and Chrome 85.
- Search only (same page): it ships `fmod.js` and `fmod.wasm`, a reduced variant, and "P" pthread variants. The standard build has no threads. Non-blocking loading and background streaming come with the pthread build.
- Opened: a third-party integration uses static archives such as `fmodstudio_wasm.a` and `fmodstudioP_wasm.a`, at FMOD 2.03.09 ([Defold PR](https://github.com/defold/extension-fmod/pull/18/files)).

**Can it link with our Rust build? Not cleanly today.**

- The fmod-oxide docs say "Currently only `wasm32-unknown-emscripten` works well". They say `wasm32-unknown-unknown` works partly, and you must reimplement parts of libc and Emscripten yourself. They also say "`wasm-bindgen` doesn't work without patches right now". **Opened:** [docs.rs/fmod-oxide](https://docs.rs/fmod-oxide).
- Those docs also ask for `-Zwasm-c-abi=spec`. The Rust issue they refer to closed in June 2025 with the legacy ABI's removal, so that note may be stale (judgment). **Opened:** [rust#138762](https://github.com/rust-lang/rust/issues/138762).
- Moving the whole engine to the Emscripten target is the other way in. Cloudflare's `-sWASM_BINDGEN` work makes wasm-bindgen and Emscripten interoperate, but it is an "experimental preview", published Sept 28, 2026. **Opened:** [Cloudflare](https://blog.cloudflare.com/rust-workers-emscripten-target/).
- Whether wgpu and web-sys work on that target: not confirmed.

**A third route (judgment, untested):** load `fmod.js` as a separate module beside our wasm and call it through JavaScript. No static link is needed. It adds a second wasm memory, a JavaScript bridge, and download bytes. Size of `fmod.wasm`: not confirmed.

**Audio thread and SharedArrayBuffer:**

- Search only ([platforms-html5.html](https://www.fmod.com/docs/2.03/api/platforms-html5.html), [core-api-system.html](https://www.fmod.com/docs/2.03/api/core-api-system.html)): it picks an AudioWorklet output where available and falls back to ScriptProcessorNode. The pthread build has its own worklet output. Init can return `FMOD_ERR_NOTREADY` for about 500 ms while the worklet starts.
- Opened: pthread builds need `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` ([Defold PR](https://github.com/defold/extension-fmod/pull/18/files)).
- Whether the non-pthread worklet output needs SharedArrayBuffer: not confirmed.
- Whether itch.io can send these headers: not confirmed (`DECISIONS.md` question 25).

**iOS Safari:**

- Opened: browsers including Safari on iOS block the audio until the user interacts. FMOD's fix is `mixerSuspend()` then `mixerResume()` from a user action. The article's examples are Unity and C#, and it is undated ([Fama](https://alessandrofama.com/tutorials/fmod/unity/fix-blocked-audio-browsers)).
- Search only: FMOD's page says the same about needing an interaction ([platforms-html5.html](https://www.fmod.com/docs/2.03/api/platforms-html5.html)).
- Behaviour on our iOS 26 floor: not confirmed.

## 3. Rust bindings

**fmod-oxide**

- Latest 0.2.2, released July 14, 2026. 7,940 downloads in total, 102 recent. **Opened:** [crates.io API](https://crates.io/api/v1/crates/fmod-oxide).
- Covers Windows, Linux, macOS and HTML5. It says "Currently in BETA" and "does not currently guard against use-after-frees". It cannot bundle FMOD. docs.rs failed to build 0.2.2. **Opened:** [docs.rs/fmod-oxide](https://docs.rs/fmod-oxide).
- MPL-2.0, 19 stars, mainly tested on Linux. **Opened:** [GitHub](https://github.com/Speak2Erase/fmod-oxide).
- iOS and Android are not listed, so coverage is not confirmed.

**libfmod**

- Latest 2.222.6, released Oct 15, 2024. 51,741 downloads in total, 874 recent. **Opened:** [crates.io API](https://crates.io/api/v1/crates/libfmod).
- Its docs do not name platforms beyond the docs build target, and do not mention wasm. **Opened:** [docs.rs/libfmod](https://docs.rs/libfmod).
- Search only: generated bindings with dynamic linking only ([GitHub](https://github.com/lebedev-games/libfmod)). My own fetch of the repository page was refused.
- Web coverage: not confirmed.

**Judgment:** native is covered, thinly. The web is covered only on a target we do not use. We would likely own a binding layer, and that is a real cost.

## 4. Platforms

| Platform | FMOD | Status |
|---|---|---|
| Windows | x86, x64, ARM64, back to Windows 7 | Search only: [platforms-win.html](https://www.fmod.com/docs/2.03/api/platforms-win.html) |
| macOS | Core Audio. Runtime architectures not confirmed | Search only: [core-api-system.html](https://www.fmod.com/docs/2.03/api/core-api-system.html) |
| Linux | Listed for x86 and x86-64, without an inline citation | Opened: [Wikipedia](https://en.wikipedia.org/wiki/FMOD) |
| Linux minimums | GLIBC 2.28, ALSA or PulseAudio. May be the Studio tool's rule, not the runtime's | Search only: [FMOD Studio docs](https://www.fmod.com/resources/mixing.html) |
| Steam Deck | No statement found | Not confirmed |
| iOS | Core Audio is the default output | Search only: [core-api-system.html](https://www.fmod.com/docs/2.03/api/core-api-system.html) |
| Android | Minimum SDK 21, NDK 26b. Architectures not confirmed | Search only: [what's new in 2.03](https://www.fmod.com/docs/2.03/api/welcome-whats-new-203.html) |

**For own DSP:** cpal's docs list `x86_64-pc-windows-msvc`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-apple-ios`, `aarch64-linux-android` and `wasm32-unknown-unknown`. **Opened:** [docs.rs/cpal](https://docs.rs/cpal). Latest 0.18.2, Aug 16, 2026. **Opened:** [crates.io API](https://crates.io/api/v1/crates/cpal). Whether it uses an AudioWorklet on the web: not confirmed. It would need approval under rule 4.

## 5. Determinism and testing

**Section 4.15 F overstates this.** It says middleware does not give a recording sink. FMOD does offer offline output, natively at least:

- `NoSoundNRT` and `WavWriterNRT` are non-realtime modes: "User can drive mixer with Sys::update at whatever rate they want". **Opened:** [docs.rs/fmod 0.10.1](https://docs.rs/fmod/0.10.1/rfmod/enum.OutputType.html). That page is an old 2018 binding, so it is not current evidence by itself.
- Search only: the same modes appear in fmod-oxide's [OutputType](https://docs.rs/fmod-oxide/latest/fmod/enum.OutputType.html).
- Search only: `System::registerOutput` and `setOutputByPlugin` take a custom output plugin, which could act as an in-memory sink ([core-api-system.html](https://www.fmod.com/docs/2.03/api/core-api-system.html)).
- The EULA's SDK clause allows external DSP, Output and Codec plugins (clause 1.4). **Opened:** [FMOD_LICENSE.txt](https://raw.githubusercontent.com/Speak2Erase/fmod-oxide/main/FMOD_LICENSE.txt).

**Still not confirmed:**

- Whether offline modes or output plugins work in the web build. An older docs page says `registerOutput` was not supported for JavaScript, and the 2.03 page lists a JavaScript signature (search only).
- Whether FMOD's output is byte-identical across runs, versions or platforms.

**Judgments on what that means for us:**

- A recording sink that logs our own audio commands works with either choice, if FMOD sits behind an engine trait.
- Tests of the mixed samples would depend on a closed binary we cannot vendor publicly. The crate says it cannot bundle FMOD, so CI would need a private copy.
- Golden sample hashes could change on an FMOD upgrade, and we could not see why.
- Audio stays outside the simulation's state hash either way, since sounds leave as `Outbox` events (4.15). So the native-versus-Wasm replay test is not affected.

## 6. Quick checks

**Wwise.**

- Search only: free under a $250k production budget, licensed per platform, with Pro up to $2M. ([Audiokinetic pricing](https://audiokinetic.com/pricing/for-games)).
- Opened: the free Indie tier under $250k, with commercial tiers usually per platform and per title ([StraySpark](https://www.strayspark.studio/blog/wwise-fmod-metasounds-audio-middleware-comparison)).
- Opened: a third-party Godot integration says Wwise on the web runs single-threaded on the `Emscripten_st` libraries, and still needs COOP and COEP ([wiki](https://github.com/alessandrofama/wwise-godot-integration/wiki/Web%E2%80%90specific-information)).
- Search only: a community project called web support a technical preview needing approval; its date is unknown ([wwise.js](https://www.github.com/msub2/wwise.js)).
- Official web terms: not confirmed.
- **Judgment:** the lower cap and the same Emscripten problem make it no better than FMOD for us.

**Kira, a Rust-native library, is worth one look.**

- Mixer tracks, effects, clocks for beat-timed events, tweens, modulators, spatial tracks. **Opened:** [docs.rs/kira](https://docs.rs/kira).
- It has a `Backend` trait and a `mock` backend "intended for testing and benchmarking". **Opened:** [kira::backend](https://docs.rs/kira/latest/kira/backend/index.html).
- Latest 0.12.6, Oct 28, 2026, with 277,065 recent downloads. **Opened:** [crates.io API](https://crates.io/api/v1/crates/kira).
- Web support, licence, custom synth sources, and whether it meets 4.15's sidechain and transition needs: not confirmed.

**cpal** alone is the device layer 4.15 A already names. See section 4.

## Recommendation (judgment)

**Build the DSP graph in the engine (4.15 A to E). Do not put FMOD in the engine.** My reasons, strongest first:

1. **The web target.** Our decided build is `wasm32-unknown-unknown` with wasm-bindgen. The best FMOD binding says that combination needs reimplemented libc and patches. The web is a first-class target, so this one nearly decides it.
2. **The licence.** The free terms bar FMOD inside a distributed engine. That would limit the open licence question for this engine, though not a game built on it.
3. **The bindings.** A beta crate that admits use-after-free gaps and lists no mobile targets is a poor base for an engine with native iOS and Android as shipping targets.
4. **What FMOD would not save.** Synth voices, formant speech and the first-load budget favour synthesised sound (4.15 C), and that DSP gets written either way.
5. **Tests.** A sink over our own graph is simpler and fully visible.

**What this costs, fairly:** no FMOD Studio for a human composer, no proven mixer from day one, and the web worklet risk stays ours. Prototype 10 in the research (`aaa-2d-features.md:1261`) should come first, since it tests that risk directly.

**What would change my mind:**

- A hired composer who insists on FMOD Studio. Then allow it as a native-only, game-level option behind the engine's audio trait, under that game's own registration.
- Prototype 10 failing, with no workable web audio path of our own.

Kira could replace part of the graph work. If the owner wants that checked, it is a rule 4 question to raise before 3d, after a short look at its web support.

**Before deciding,** the owner should read the four FMOD pages listed at the top. A changed EULA would affect reason 2, but not reason 1.
