# Audio engine options for AgenticEngine (open question 14: own DSP or FMOD)

Research date: 2026-10-30. Targets: native Steam (Windows, macOS, Linux/Steam Deck) and wasm32-unknown-unknown via wasm-bindgen in browsers back to iOS Safari 15.0. Roadmap needs: buses/mixer, synth primitives, formant voices, positional sound, held loops, look-ahead sequencer, adaptive music, file playback. The simulation is deterministic and fixed-step, and sounds leave it as events.

Method note: fmod.com is a client-rendered app, so WebFetch got an empty shell. FMOD licensing text was read from the site's own `bundle.js`, which holds the licensing page and EULA text. FMOD docs were read from the CDN that the docs viewer loads (`d1s9dnlmdewoh1.cloudfront.net`). The human-facing URLs are cited next to them. Crate versions and dates come from the crates.io API (`/api/v1/crates/<name>` and `/versions`), queried 2026-10-30. Repo activity comes from the GitHub REST API, queried the same day.

---

## 1. FMOD and Wwise: version, licensing, platforms (incl. Web), Rust bindings

### Takeaway
FMOD is the realistic middleware option. The current version is 2.03.15 (22 Sep 2026). It is free for a developer with under $200k yearly revenue and a budget under $600k; otherwise it costs $2k, $6k or $18k per game, all platforms included, and the FMOD logo is required. Its web build is **Emscripten-only**, though: the C libraries are Emscripten `.a` files, or a self-contained JS+WASM module. The only Rust binding with HTML5 support says `wasm32-unknown-unknown` + wasm-bindgen "doesn't work without patches". Wwise costs more (charged per platform) and its Web platform is an unpublished technical preview. Its only Rust binding has not been updated since 2022.

### Cited Findings

**FMOD: version and platforms**
- Latest FMOD Engine release: **2.03.15, "Studio API minor release (build 168126)", dated 22/9/26**. Earlier: 2.03.14 on 02/06/26, 2.03.13 on 02/04/26 and 2.03.12 on 15/01/26. The manual footer reads "FMOD Engine User Manual 2.03.15 (2026-09-21)" — [FMOD revision history (CDN copy of fmod.com/docs/2.03/api/welcome-revision-history.html)](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/welcome-revision-history.html)
- The platform legend lists Win, Mac, Linux, iOS, Android, HTML5 ("JavaScript WebAssembly"), UWP, Xbox One, GameCore, PS4, PS5, Switch and Switch 2 — [FMOD revision history](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/welcome-revision-history.html)
- 2.03.15 includes an HTML5 fix that adds `streamingscheduledelay` and `encryptionkey` support to the Studio API on HTML5 — [FMOD revision history](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/welcome-revision-history.html)
- **Linux:** built with LLVM/Clang 10. It needs ALSA 0.9.0rc4 or newer, defaults to PulseAudio if present, and supports x86, x86_64, armv7 with NEON, and arm64. The libraries are `libfmod.so` and `libfmodstudio.so`. On an i7-10510U running Ubuntu 20.10, 64 real channels of Vorbis cost about 15.4% CPU, against 2.65% for PCM — [FMOD Linux platform page (CDN copy of fmod.com/docs/2.03/api/platforms-linux.html)](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-linux.html). Steam Deck is not named on the page. Steam Deck runs Linux x86_64, so it should fall under that row. Steam Deck support is not confirmed by FMOD itself.

**FMOD: HTML5 / Web**
- "FMOD is compiled using **Emscripten 3.1.67**." Minimum browsers: **Firefox 79, Safari 14.1.0, Chrome 85** — [FMOD HTML5 platform page (CDN copy of fmod.com/docs/2.03/api/platforms-html5.html)](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-html5.html)
- Library formats: "WASM" (`fmod.js` + `fmod.wasm`, `fmodstudio.js` + `.wasm`) for JS/HTML projects, and "**W32 – Native libraries to link with other emscripten based source**" (`fmod.a`, `fmodstudio.a`, …) for C/C++ — [FMOD HTML5](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-html5.html)
- Output path: "Browsers that support AudioWorkletNode will automatically use FMOD_OUTPUTTYPE_AUDIOWORKLET … non blocking/background audio mixing." Otherwise it falls back to ScriptProcessorNode. The standard (non-pthread) build has no threads. pthread ('P') builds need SharedArrayBuffer and cross-origin isolation — [FMOD HTML5](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-html5.html)
- **Web build limitations:** only the `.FSB` container is supported (Vorbis, FADPCM or PCM inside). WAV, OGG, MP3, FLAC, MIDI and tracker formats are removed. Some DSPs are removed, and resampling is linear only. There is no Live Update and no profiler connection, because the web has no sockets. `System::loadPlugin` is unsupported. The default buffer of 4×1024 may stutter on some devices, so FMOD suggests `setDSPBufferSize(2048, 2)` — [FMOD HTML5](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-html5.html)

**FMOD: licensing** (text read from the fmod.com site bundle on 2026-10-30; the human URL is https://www.fmod.com/licensing)
- Tiers on the licensing page: **Indie, "Free or $2,000/title"**, "Available for budgets under $600k. Free when company revenue <$200k." **Basic, "$6,000/title"**, for budgets between $600k and $1.8M. **Premium, "$18,000/title"**, for budgets over $1.8M. Table rows: "Fee (per game)". Distribution rights "Lifetime". Features "All". **Platforms "All"**. **FMOD Logo "Required"** on every tier. A logo waiver costs $6,000 at Basic and $12,000 at Premium and is not offered at Indie. Email support lasts 1 year at Basic and 2 years at Premium — [FMOD licensing page (rendered from https://www.fmod.com/bundle.js)](https://www.fmod.com/licensing)
- Note on the page: "Free Indie License available for developers with less than $200k revenue per year, on a small (under $600k) development budget." The project must be registered in the user's FMOD profile — [FMOD licensing](https://www.fmod.com/licensing)
- EULA terms for limited commercial use: "Development budget of the project is less than $600k USD"; "Total gross revenue / funding per year for the developer, before expenses, is less than $200k USD"; "**FMOD Engine is integrated and redistributed in a game application (Product) only**"; "not distributed as part of a Product with the intent to be commercially exploited by another business"; "Project is registered…"; "Product includes attribution in accordance with Clause 3" — [FMOD EULA (fmod.com/legal, read from site bundle)](https://www.fmod.com/legal)
- Third-party pages disagree on FMOD's thresholds. Some quote older figures, such as a $500k budget and a $500/yr Indie fee — [Game Developer](https://www.gamedeveloper.com/audio/small-developers-and-creators-can-now-use-fmod-studio-for-free), [MCV/Develop](https://mcvuk.com/development-news/audio-middleware-fmod-studio-goes-free-for-indies/). The first-party numbers above take precedence.

**FMOD: Rust bindings**
- **libfmod** (lebedec): latest **2.222.6, released 2024-10-15**, wrapping FMOD **2.02.22**. Its README lists only the 2.222 line as "active". There is no binding for FMOD 2.03. Users must supply the FMOD libraries themselves — [crates.io API](https://crates.io/api/v1/crates/libfmod), [libfmod README](https://github.com/lebedec/libfmod)
- **fmod-oxide** (melody-rs): latest stable **0.2.2**; crates.io metadata last updated 2026-07-14. The README says "Currently in BETA", supports FMOD "> 2.0.2.28 and > 2.0.3.07", and covers Windows, Linux, macOS and HTML5. "Most of the real world testing … comes from one source (me) and only on a Linux system." On web: "**Currently only `wasm32-unknown-emscripten` works well. `wasm32-unknown-unknown` also works in some capacity but you have to essentially reimplement parts of libc and emscripten. Unfortunately `wasm-bindgen` doesn't work without patches right now**." It also needs nightly `-Zwasm-c-abi=spec` until rust-lang/rust#138762 closes — [fmod-oxide README](https://github.com/melody-rs/fmod-oxide), [crates.io API](https://crates.io/api/v1/crates/fmod-oxide). The release date of 0.2.2 itself is not confirmed.
- The godot-rust book notes that targets built with Emscripten need Rust code built for `wasm32-unknown-emscripten`, and that "`wasm32-unknown-unknown` will not work" there — [godot-rust gdnative-book PR](https://github.com/godot-rust/gdnative-book/pull/71/files) (seen in search snippet only; context is Godot, not FMOD)

**Wwise**
- Official pricing, international region, read 2026-10-30: "All licensing is provided on a per title basis." "A Wwise license is required for **each platform** used for your title." **Indie**: budget up to $250K, free. **Pro**: budget up to $2M, **$8,000 first platform, $4,000 each extra**. **Premium**: no cap, **$25,000 first platform, $17,000 each extra**. **Platinum**: $45,000 first platform, $23,000 each extra. A DLC licence costs $2,000 (Pro) or $6,000 (Premium) for 12 months. Royalty-based and GaaS licences also exist — [Audiokinetic: Wwise for Games pricing](https://www.audiokinetic.com/en/wwise/pricing/for-games/)
- Third-party listings still show older figures: Pro at $7,000 and Premium at $22,000 — [Zoftwarehub](https://zoftwarehub.com/en-bh/products/wwise/pricing). The first-party page above takes precedence.
- Audiokinetic blog on the free tier: the key "lasts until your Greenlight/Pre-Production milestone, then check[s] … that the planned budget hasn't grown" — [Audiokinetic blog, licensing philosophy](https://www.audiokinetic.com/en/community/blog/wwise-licensing-and-pricing-philosophy/) (seen via search snippet)
- **Wwise on the web:** a community project, last pushed 2023-08-09, says: "Wwise's Web Platform is still behind a technical preview, so the necessary SDK files are not immediately accessible", and access must be requested from Audiokinetic licensing. It builds with Emscripten SDK 3.1.7. Its author recommends Wwise 2022.1.3, because "the included Integration Demo … is currently *not* functioning in versions of Wwise newer than 2022.1.3" — [wwise.js README](https://github.com/msub2/wwise.js). The Wwise Godot integration's web export uses the single-threaded `Emscripten_st` libraries — [wwise-godot-integration wiki](https://github.com/alessandrofama/wwise-godot-integration/wiki/Web%E2%80%90specific-information) (seen via search snippet). Audiokinetic's supported-platforms page returned HTTP 403 to the fetcher, so whether Web is generally available in 2025.1 or later is **not confirmed**.
- **Wwise Rust bindings:** `rrise` is at **0.2.3, last updated 2022-11-17**, and is "in no way affiliated to Audiokinetic". It describes itself as early-stage — [crates.io API](https://crates.io/api/v1/crates/rrise), [rrise on GitHub](https://www.github.com/dtaralla/rrise)

### Inferences
- *Judgment:* FMOD on our web target has a toolchain mismatch. The wasm32-unknown-unknown + wasm-bindgen build cannot statically link FMOD's Emscripten `.a` libraries without patches (per fmod-oxide's author). The plausible workaround is to load FMOD's self-contained `fmodstudio.js` + `.wasm` as a second module next to our Rust module, and call it through hand-written `wasm-bindgen` JS externs. That means a separate JS bridge, a separate memory space, and copying data across the boundary for every call. No Rust crate provides this bridge. The workaround is my design idea; no one has confirmed it works.
- *Judgment:* FMOD's web build is a lesser product: FSB banks only, no Live Update, no plugins. It would give us one authoring workflow (FMOD Studio banks) on both targets, but no web-native file playback.
- *Judgment:* at our scale the cost is zero (free Indie) until revenue reaches $200k/yr. After that it is $2,000 per game while the budget stays under $600k. The logo requirement applies on every tier unless waived. The EULA clause "integrated and redistributed in a game application (Product) only" means AgenticEngine cannot ship FMOD inside the engine for others. Each game must register its own FMOD licence.
- *Judgment:* Wwise does not fit. It is priced per platform, its web support is a preview, and its Rust binding has been abandoned since 2022.
- FMOD's minimum Safari is 14.1, which is below our iOS Safari 15.0 floor, so browser support is not the blocker. The toolchain is.

### Gaps
- No first-party statement that FMOD supports Steam Deck. It is inferred from Linux x86_64 support.
- Whether Wwise Web is generally available in Wwise 2025.1 or later: the official platform page was blocked (403).
- No public example found of FMOD's JS/WASM build being driven from a wasm-bindgen Rust app.

---

## 2. Rust audio engines: version, maintenance, features, wasm support, users

### Takeaway
Three crates are actively maintained and game-oriented: **kira** (mature, high-level), **firewheel** (an audio-graph engine slated to become Bevy's default) and **fundsp** (a DSP and synthesis library with a sample-accurate Sequencer, no I/O). **cpal** underneath all of them supports wasm32-unknown-unknown via Web Audio, with an optional AudioWorklet backend. **rodio** is popular but is criticised for breaking real-time audio rules. **oddio** and **glicol** are dormant. **web-audio-api** is a native (non-browser) reimplementation of the browser API.

### Cited Findings

**Version and activity table** (crates.io API and GitHub API, queried 2026-10-30)

| Crate | Latest version (release date) | Repo last push | Stars | Licence | Notes |
|---|---|---|---|---|---|
| kira | 0.12.6 (2026-10-28) | 2026-10-28 | 1,075 | MIT/Apache | ~1.10M downloads, 252k recent |
| firewheel | 0.14.0 (2026-09-05) | 2026-09-05 | 320 | MIT/Apache | 0.12→0.14 between Jul and Sep 2026 |
| fundsp | 0.23.0 (2026-01-07) | 2026-03-03 | 1,230 | MIT/Apache | 0.20 (2024-10) → 0.21/0.22/0.23 (Jan 2026) |
| rodio | 0.23.0 (2026-10-11) | 2026-10-11 | 2,501 | MIT/Apache | 13.4M downloads, 173 open issues |
| cpal | 0.18.2 (2026-08-16) | 2026-10-28 | 4,002 | Apache-2.0 | 26.6M downloads |
| web-audio-api | 1.7.0 (2026-08-08) | 2026-10-12 | 389 | MIT | |
| oddio | 0.7.4 (2023-10-15) | 2023-10-15 | 166 | MIT/Apache | dormant 3 years |
| glicol | 0.13.5 (2024-04-23) | 2025-04-06 | 3,014 | MIT | live-coding language |
| bevy_kira_audio | 0.27.1 (2026-10-13) | — | — | — | |
| bevy_seedling (Firewheel for Bevy) | 0.8.0 (2026-08-09) | 2026-08-09 | 168 | MIT/Apache | |
| knyst | 0.5.1 (2024-11-25) | — | — | — | dormant |

Sources: crates.io API pages, e.g. [kira](https://crates.io/api/v1/crates/kira/versions), [firewheel](https://crates.io/api/v1/crates/firewheel/versions), [fundsp](https://crates.io/api/v1/crates/fundsp/versions), [rodio](https://crates.io/api/v1/crates/rodio/versions), [cpal](https://crates.io/api/v1/crates/cpal/versions), [web-audio-api](https://crates.io/api/v1/crates/web-audio-api/versions), [oddio](https://crates.io/api/v1/crates/oddio/versions), [glicol](https://crates.io/api/v1/crates/glicol/versions), [bevy_seedling](https://crates.io/api/v1/crates/bevy_seedling/versions), [knyst](https://crates.io/api/v1/crates/knyst); GitHub API, e.g. [tesselode/kira](https://api.github.com/repos/tesselode/kira). Licence entries "MIT/Apache" are taken from README dual-licence statements or repo metadata.

**kira** (tesselode)
- "A backend-agnostic library to create expressive audio for games. It provides tweens …, a flexible mixer for applying effects to audio, a clock system for precisely timing audio events, and spatial audio support." Mixer sub-tracks take effects (the example uses a filter). Sound sources are `StaticSoundData` and `StreamingSoundData`. Symphonia decodes common formats. cpal is the default backend, and the backend is swappable — [kira README](https://github.com/tesselode/kira/blob/main/readme.md), [docs.rs kira 0.12.6](https://docs.rs/kira/latest/kira/)
- **Wasm:** "Kira is mainly meant for desktop platforms. … Kira can also be used in wasm environments with the following limitations: Static sounds cannot be loaded from files; **Streaming sounds are not supported because they make heavy use of threads**" — [kira README](https://github.com/tesselode/kira/blob/main/readme.md)
- **Clock accuracy (important):** since v0.10 (2025-01-01), Kira processes audio in chunks: "Modulators are no longer sample accurate … **Clocks are no longer sample accurate.** … the default internal buffer size of 128 frames sounds almost exactly the same as sample-accurate clocks. You can adjust the internal buffer size … I have some ideas for how sample-accurate clocks could be implemented …" — [kira changelog](https://github.com/tesselode/kira/blob/main/changelog.md)
- Recent cadence: 0.11.0 (2025-11-04), 0.12.0 (2026-02-18; cpal 0.17), 0.12.2 (2026-07-16; cpal 0.18.1, symphonia 0.6, `cpal-realtime` feature), 0.12.6 (2026-10-27; streaming decode-thread fix). Most changes are maintenance and dependency bumps, credited to community contributors — [kira changelog](https://github.com/tesselode/kira/blob/main/changelog.md)
- Users: `bevy_kira_audio` 0.27.1 integrates Kira into Bevy and "supports web builds". It has channels with tweens and effects per sound and per channel. "There is limited spatial audio support. Currently, only the volume … and panning can be automatically changed based on emitter and receiver positions." — [bevy_kira_audio README](https://github.com/NiklasEi/bevy_kira_audio). No shipped Steam game using Kira was confirmed in this research.

**firewheel** (BillyDM)
- "An open source audio graph engine for games … can be used as-is, or … as a base for other higher-level audio engines." It runs on any stream backend, with included backends for Windows, Mac, Linux, Android, iOS and WebAssembly. It supports any DAG audio graph, has a custom node API, an ECS-friendly parameter API, silence optimisations, Symphonium file loading, and stream fault tolerance (it survives an unplugged headphone). It "Properly respects realtime constraints (no mutexes!)" and is `no_std` compatible — [firewheel README](https://github.com/BillyDM/firewheel)
- "Firewheel is currently **planned to be upstreamed into the Bevy game engine where it will become the default audio engine**." The core stays usable without Bevy, apart from the light `bevy_platform` dependency — [firewheel README](https://github.com/BillyDM/firewheel). Search found no confirmation that the merge into Bevy main has happened; Bevy's `bevy_audio` was still on rodio as of commits from spring 2026 — [Bevy commit mirror](https://git.adamlamers.com/PublicArchive/bevy/commits/branch/create-pull-request/patch/crates/bevy_audio) (search snippet)
- Built-in nodes (repo `crates/firewheel-nodes/src`): sampler, spatial_basic, volume_pan, svf filter, fast_filters, freeverb, convolution, noise_generator, peak_meter, mix, delay_compensation — [firewheel-nodes source dir](https://github.com/BillyDM/firewheel/tree/main/crates/firewheel-nodes/src)
- **Clocks and scheduling:** "There are three clocks …: the seconds clock, the sample clock, and the musical clock." The seconds clock "is read from the OS's native audio API where possible … and it correctly accounts for any output underflows". Events are scheduled with `EventDelay::DelayUntilSeconds(clock_now() + delay)`. The musical clock counts beats since a `MusicalTransport` started. `update()` "flushes any events … as a group … ensures that events that are expected to happen on the same process cycle don't happen on different process cycles." The design doc lists "Sequencing support for the sampler node" and "Doppler stretching" as done, and HRTF spatialisation as not done — [firewheel DESIGN_DOC](https://github.com/BillyDM/firewheel/blob/main/DESIGN_DOC.md)
- **Wasm design:** no C or system library dependencies, no file I/O ("Game engines themselves should be in charge of loading assets"), no spawning of threads, no blocking. Disk streaming via `creek` is marked not done and is disabled on wasm — [firewheel DESIGN_DOC](https://github.com/BillyDM/firewheel/blob/main/DESIGN_DOC.md)

**fundsp** (SamiPerttu)
- An audio DSP and synthesis library with an inline graph notation. It can compute "analytic frequency responses for any linear network". Listed uses include "Audio processing and synthesis for games". It supports `no_std` (file I/O excluded). Samples are `f32`, with SIMD via `wide` `f32x8`. It provides oscillators (bandlimited wavetable saw, square, triangle, organ, hammond, …), reverb (`reverb_stereo`), and a `Net` that splits into a frontend and a "real-time safe backend" — [fundsp README](https://github.com/SamiPerttu/fundsp/blob/master/README.md)
- **Sequencer:** "The `Sequencer` component mixes together nodes dynamically. **It can start and stop rendering nodes with sample accuracy.**" `push(start, end, Fade, fade_in, fade_out, node)` takes absolute times. `ReplayMode::All` replays events after `reset`. The frontend/backend split makes it usable as a dynamic mixer, and "the number of commits in flight is limited to 256" — [fundsp README](https://github.com/SamiPerttu/fundsp/blob/master/README.md)
- No audio-output backend is included; the README examples use cpal. The README states no specific wasm32 support, but `no_std` support suggests it compiles there (not confirmed by a wasm example).

**cpal** (backend layer)
- Platforms: Windows WASAPI (optional ASIO and JACK), macOS CoreAudio, Linux ALSA (optional JACK, PipeWire, PulseAudio), iOS, Android AAudio. On **WebAssembly**, the default is "Web Audio API" and "Audio Worklet" is optional — [cpal README (HEAD)](https://github.com/RustAudio/cpal)
- WASM rows: `wasm32-unknown-unknown` needs MSRV 1.85. The **`audioworklet` backend requires nightly**, plus "`-Zbuild-std` with atomics support", `RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+mutable-globals"`, and "Cross-Origin headers for SharedArrayBuffer" — [cpal README](https://github.com/RustAudio/cpal)
- The README's minimum-OS table lists CoreAudio on macOS as "macOS 14.2" (14.6+ for loopback recording) — [cpal README (HEAD)](https://github.com/RustAudio/cpal). This is HEAD, not necessarily the 0.18.2 release. A macOS 14.2 floor for playback is not confirmed; if true, it matters for Steam macOS reach.
- The default webaudio backend (source at HEAD) renders each buffer in a JS callback on the main thread. It schedules `AudioBufferSourceNode`s with `start_with_when(time_at_start_of_buffer)` and uses ScriptProcessorNode for input/duplex — [cpal src/host/webaudio.rs](https://github.com/RustAudio/cpal/blob/master/src/host/webaudio.rs) (my reading of the source)

**rodio**
- 0.23.0 was released 2026-10-11 and is the most downloaded crate here. The Bevy audio working group wrote that rodio "does not follow the rules of audio programming, which restricts the performance ceiling … and can cause glitches when the audio engine and/or the whole host system is under load" — [Bevy audio v2 HackMD](https://hackmd.io/@solarliner/bevy-audio-v2) (seen via search snippet)

**oddio**
- Lightweight, "Sans I/O", "wait-free", with "**3D**: Spatialization with doppler effects and propagation delay available out of the box" — [oddio README](https://github.com/Ralith/oddio). Last release and last push were both 2023-10-15 — [crates.io API](https://crates.io/api/v1/crates/oddio/versions)

**glicol**
- A live-coding language with a Rust engine (`glicol_synth`) that offers "sample-accurate audio synthesis". The browser port uses "WebAssembly, AudioWorklet and SharedArrayBuffer" — [glicol README](https://github.com/chaosprint/glicol). Last crate release 2024-04-23, last push 2025-04-06.

**web-audio-api** (orottier)
- "A pure Rust implementation of the Web Audio API, **for use in non-browser contexts**", running on cpal (or experimentally cubeb). It is used for Node bindings and runs the WPT Web Audio test suite — [web-audio-api-rs README](https://github.com/orottier/web-audio-api-rs)

**Browser facts relevant to iOS Safari 15.0**
- AudioWorklet and AudioWorkletNode: Safari **14.1**; iOS Safari mirrors desktop Safari — [MDN browser-compat-data AudioWorkletNode.json](https://github.com/mdn/browser-compat-data/blob/main/api/AudioWorkletNode.json)
- SharedArrayBuffer: Safari **15.2** (Chrome 68, Firefox 79) — [MDN browser-compat-data SharedArrayBuffer.json](https://github.com/mdn/browser-compat-data/blob/main/javascript/builtins/SharedArrayBuffer.json)

### Inferences
- *Judgment:* iOS Safari 15.0 and 15.1 have AudioWorklet but **not** SharedArrayBuffer. So cpal's `audioworklet` backend (wasm threads + SAB + COOP/COEP) cannot be the only web path for our floor. The fallback is cpal's main-thread Web Audio backend, which glitches when the main thread stalls, or a custom AudioWorklet with message-passing and no SAB. A custom worklet would be our own design work.
- *Judgment:* Kira already covers several roadmap items: mixer and tracks, effects, tweens, clocks for beat-timed starts, spatial tracks, and file and streaming playback on native. Its web story is weak: no streaming on wasm, and loading from bytes only. Its clocks are quantised to the internal buffer (128 frames by default, about 2.7 ms at 48 kHz). It has no synth primitives or formant voices; those would be custom `Sound` implementations.
- *Judgment:* Firewheel's design (DAG graph, custom nodes, sample-clock and seconds-clock event scheduling, ECS-friendly parameter diffing, no threads or file I/O on wasm) is the closest off-the-shelf match to "own DSP on top of a backend". Its future is tied to Bevy, though. The README admits "feature creep", and the API changed through 0.12 to 0.14 in two months. Expect churn.
- *Judgment:* fundsp is the strongest synthesis toolkit (oscillators, filters, reverb, a sample-accurate Sequencer, `no_std`). It suits synth primitives and formant voices as nodes inside our own graph or inside Firewheel or Kira. It is not a game mixer by itself.
- *Judgment:* oddio (dormant) and glicol (a language, dormant) should not be adopted. Their designs are useful references: oddio's propagation delay and doppler, glicol's AudioWorklet port.

### Gaps
- No primary list of shipped Steam games using Kira, Firewheel or fundsp was found. The Tiny Glade search turned up no audio-library attribution.
- Whether cpal 0.18.2 (not HEAD) really requires macOS 14.2 for CoreAudio playback.
- Whether Firewheel's wasm backend uses cpal's AudioWorklet or its main-thread Web Audio backend, and how Firewheel behaves on Safari 15.0. Not confirmed.
- Whether Kira's `send_wrapper` dependency means its wasm path is single-threaded only. Not confirmed.

---

## 3. Sample-accurate, look-ahead scheduling from a fixed-step deterministic sim

### Takeaway
The standard technique keeps two clocks: a jittery game/JS clock that wakes often, and a steady audio clock. Events are scheduled a fixed look-ahead into the future on the audio clock. Web Audio's reference article suggests about 100 ms look-ahead with 25 ms wakeups. fundsp's Sequencer (absolute times, sample-accurate) and Firewheel's sample and seconds clocks (`DelayUntilSeconds`) support this directly. Kira's clock is quantised to its 128-frame chunk.

### Cited Findings
- "A tale of two clocks" (Chris Wilson, web.dev, updated 2013-01-09): the audio clock (`AudioContext.currentTime`) is precise and keeps running when the main thread stalls. A timer wakes regularly and schedules every note whose time falls within `currentTime + scheduleAheadTime`. "A good place to start is probably **100ms of 'lookahead' time, with intervals set to 25ms**." The trade-off: longer look-ahead is more resilient, but real-time changes take that long to be heard — [web.dev: A tale of two clocks](https://web.dev/articles/audio-scheduling)
- Firewheel: scheduled events use the seconds clock, read from the OS audio API and corrected for underruns, or the sample clock ("very accurate, but it does not correctly account for any output underflows"). The musical clock is a user-controlled transport, and events are flushed per `update()` as a group so that co-timed events land in the same process cycle — [firewheel DESIGN_DOC](https://github.com/BillyDM/firewheel/blob/main/DESIGN_DOC.md)
- fundsp `Sequencer`: absolute start and end times, sample-accurate start and stop, edits through a committed frontend, and `ReplayMode::All` to replay after reset — [fundsp README](https://github.com/SamiPerttu/fundsp/blob/master/README.md)
- Kira: `StartTime::{Immediate, Delayed(Duration), ClockTime(ClockTime)}`. `ClockSpeed` is set as seconds per tick, ticks per second or ticks per minute. `ClockTime { clock, ticks, fraction }`, and tweens can also start on clock ticks — [docs.rs kira::clock](https://docs.rs/kira/latest/kira/clock/index.html), [docs.rs kira::StartTime](https://docs.rs/kira/latest/kira/enum.StartTime.html). Since 0.10, clocks are accurate only to the internal buffer (default 128 frames) — [kira changelog](https://github.com/tesselode/kira/blob/main/changelog.md)
- FMOD exposes a scheduling delay setting on HTML5 Studio (`FMOD_STUDIO_ADVANCEDSETTINGS::streamingscheduledelay`, added in 2.03.15) — [FMOD revision history](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/welcome-revision-history.html). The general sample-accurate scheduling APIs in FMOD (DSP clock, `setDelay`) were not opened in this research and are **not confirmed** here.

### Inferences (all are my design ideas, not sourced)
- The sim emits `SoundEvent { tick, … }`. The audio front end keeps an anchor: `audio_time(tick) = anchor_audio_time + (tick − anchor_tick) × dt + lookahead`. The anchor is set once at start and on resync (pause, hitch, device change), never every frame. That keeps events evenly spaced in audio time even when frame delivery jitters. The look-ahead must exceed worst-case frame jitter plus buffer size. Start at about 50–100 ms on web and less natively, consistent with web.dev's 100 ms guidance.
- Because the sim is deterministic, the event stream is a pure function of inputs. Audio output becomes a deterministic function of (event stream, sample rate) only if scheduling uses the **sample** clock and the DSP is deterministic (seeded noise, no wall-clock reads). That makes an offline "render N seconds to a buffer" test possible against a recording sink, and it fits the existing replay and golden-hash rules. fundsp's offline rendering and `ReplayMode` suit this. Firewheel's "no backend" mode (plug the processor into your own stream) would also allow it.
- Musical look-ahead (sequencer, adaptive music) should run on the audio side against a musical transport, scheduled a bar or beat ahead. It should not be driven by sim ticks. The sim only sends intents such as "intensity = 3" or "stinger at next bar", and the music layer quantises them to the next boundary.
- Held loops: start them as events carrying a handle id from the sim, and stop or modify them with later events. Per CLAUDE.md, the handle mapping must stay deterministic and keyed by sim ids, not by audio-thread state.

### Gaps
- No measured latency or jitter figures for cpal's web backends (main-thread vs. AudioWorklet) on Safari 15.x.
- FMOD's own sample-accurate scheduling primitives were not read in this session.

---

## 4. Judgment: own DSP on a backend vs. adopting kira/fundsp/firewheel vs. middleware (small team, AI agents writing code)

### Takeaway (judgment)
Middleware (FMOD) gives a mature authoring tool and adaptive-music runtime. It costs us the web toolchain, because it is Emscripten-only and a wasm-bindgen Rust module cannot statically link it. It also adds a closed binary that cannot run in the headless, deterministic, golden-hash test regime. The better fit is **own mixer and voice layer on top of cpal**, taking DSP building blocks from **fundsp** (synthesis, filters, reverb, sample-accurate sequencing) or porting them as the source map dictates, with **Firewheel** studied as the reference architecture or adopted as the graph if its API settles. Kira is the lowest-effort way to get playing sounds fast. Its non-sample-accurate clocks, missing synth layer and wasm limits mean we would outgrow it on this roadmap. This is a decision for the user: question 14 is Open.

### Cited Findings (facts that drive the judgment)
- FMOD web = Emscripten 3.1.67, with `.a` libraries for linking "with other emscripten based source" or self-contained JS+WASM — [FMOD HTML5](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-html5.html). The Rust binding author says wasm-bindgen "doesn't work without patches" — [fmod-oxide README](https://github.com/melody-rs/fmod-oxide)
- FMOD web build: FSB only, no Live Update or profiler, no plugin loading — [FMOD HTML5](https://d1s9dnlmdewoh1.cloudfront.net/2.03/api/platforms-html5.html)
- FMOD is free under $200k/yr revenue and $600k budget, logo required; otherwise $2k, $6k or $18k per game, all platforms — [FMOD licensing](https://www.fmod.com/licensing)
- Wwise: from $8k plus $4k per extra platform above a $250k budget; web is a technical preview; Rust binding last updated 2022 — [Audiokinetic pricing](https://www.audiokinetic.com/en/wwise/pricing/for-games/), [wwise.js](https://github.com/msub2/wwise.js), [crates.io rrise](https://crates.io/api/v1/crates/rrise)
- Kira: clocks not sample accurate since 0.10; on wasm, no streaming and no loading from files — [kira changelog](https://github.com/tesselode/kira/blob/main/changelog.md), [kira README](https://github.com/tesselode/kira/blob/main/readme.md)
- Firewheel: DAG graph, custom nodes, three clocks, wasm constraints designed in, slated to become Bevy's default — [firewheel README](https://github.com/BillyDM/firewheel), [DESIGN_DOC](https://github.com/BillyDM/firewheel/blob/main/DESIGN_DOC.md)
- fundsp: sample-accurate Sequencer, `no_std`, real-time-safe backend split, rich oscillators and filters — [fundsp README](https://github.com/SamiPerttu/fundsp/blob/master/README.md)
- cpal: wasm32-unknown-unknown via Web Audio on stable; AudioWorklet on nightly + atomics + SAB — [cpal README](https://github.com/RustAudio/cpal). SAB arrives in Safari only at 15.2 — [MDN BCD](https://github.com/mdn/browser-compat-data/blob/main/javascript/builtins/SharedArrayBuffer.json)

### Inferences (judgments, labelled)
- **Option A: FMOD (Core and Studio).** *For:* mature mixer, DSP, 3D and adaptive music. FMOD Studio is a real authoring tool for a sound designer. Free at our size. *Against:* (1) the web path needs a hand-written JS bridge to a second wasm module, or a move of the whole web build to Emscripten, which conflicts with the chosen wasm-bindgen toolchain. (2) It is a closed binary, so it cannot be inspected or unit-tested at the DSP level, and its output is not part of our determinism or replay hashes. (3) Rust bindings are beta (fmod-oxide) or a version behind (libfmod targets 2.02.22). (4) Synth primitives and formant voices would still be custom DSP plugins, and `loadPlugin` is unsupported on web. (5) The logo is required, and the licence rules out redistributing FMOD inside the engine. *Judgment:* poor fit for a code-first, test-first engine where agents write the code. Good fit only if a human sound designer will author in FMOD Studio.
- **Option B: adopt Kira as the engine.** *For:* fastest route to mixer, tracks, tweens, spatial and file playback; actively maintained; idiomatic Rust; good docs. *Against:* clocks quantised to 128 frames; no synth layer; weak wasm (no streaming); spatial is volume and pan only (as described for bevy_kira_audio). *Judgment:* a fine stopgap, but the roadmap's look-ahead sequencer and formant voices push past it.
- **Option C: adopt Firewheel as the graph, with fundsp nodes for synthesis.** *For:* the architecture matches the roadmap (graph, buses, sample-clock scheduling, a musical transport, wasm-aware design, Bevy-backed future). Custom nodes are the extension point for formant voices. *Against:* fast-moving pre-1.0 API, a dependency on `bevy_platform`, and an uncertain future as it is upstreamed into Bevy.
- **Option D: own mixer, voices and scheduler on cpal, using fundsp (or ported DSP) for synthesis.** *For:* full control of determinism (sample-clock scheduling, seeded noise, offline render for golden hashes); headless testability as CLAUDE.md requires; one code path native and web; small, auditable surface that agents can test-drive. *Against:* we own a mixer, spatialisation, streaming decode, resampling and the web worklet bridge, which is real work and real risk (glitches, denormals, real-time-safety bugs). Agents writing real-time audio code need strong tests: allocation checks such as Kira's `assert_no_alloc` pattern, and offline render comparisons.
- *Overall judgment:* D, or C as a fallback, fits this project's rules best: deterministic sim, golden hashes, headless tests, wasm-bindgen, agent-written code. Keep FMOD as an option only if a dedicated sound designer joins. The web floor of iOS Safari 15.0 (no SAB) is the hardest technical constraint whichever option is chosen. It needs its own decision: main-thread Web Audio vs. AudioWorklet without SAB vs. raising the floor to 15.2.

### Gaps
- No first-hand reports of shipped commercial games on Kira or Firewheel to gauge production readiness.
- The cost and effort of a non-SAB AudioWorklet bridge from wasm-bindgen Rust is not measured or sourced.
- Whether MeatGrinder (the reference repo) already has DSP or audio modules worth porting was not checked here; see `docs/source-map.md`.
