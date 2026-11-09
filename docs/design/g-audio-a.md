# M3 Audio, part A: design questions

**Status: Open.** Written Nov 9, 2026, for track G wave 1 (`docs/design/game-modules-plan.md`, M3; `ROADMAP.md`, 3d part A). Every question below is for the owner. Nothing here is built, and nothing is decided until the answers are recorded in `DECISIONS.md` (`CLAUDE.md` rule 2).

Labels: **Opened** means I read the cited page. **Search only** means a search tool summarised it and I did not open it. **Not confirmed** means I found no source. **My judgment** marks my own ideas.

## 1. What exists and what is decided

### What exists

- **No audio code.** Sounds leave the simulation as events in an `Outbox`, which the host drains after each frame. It keeps the latest 64, Meat Grinder's queue size (`engine/core/src/events.rs`, module doc and `DEFAULT_CAP`). The sample game only logs them (`examples/sample-game/src/host.rs`, `step`).
- **No recording audio sink.** The render stand-in is `RecordingBackend`, which keeps every submitted frame (`engine/testkit/src/render.rs`). The audio sink would be its counterpart.
- **Deterministic math.** `engine-core` calls the `libm` crate, pinned at `=0.2.16`, because Rust's own `sin` and `powf` "differ between native and WebAssembly builds (measured)" (`engine/core/src/math.rs`, module doc; `engine/core/Cargo.toml`).
- **Web build.** It targets `wasm32-unknown-unknown` with `+simd128` (`.cargo/config.toml`) and wasm-bindgen 0.2.130. `cargo xtask` runs the Safari 26 gate on the final `.wasm` (`xtask/src/web.rs`, `xtask/src/safari.rs`). `package-itch` writes a stored zip of the look test for itch.io (`xtask/src/web.rs`, `package_itch`).
- **Window host.** `engine-host` owns winit, gilrs, the canvas and focus. On the web, focus loss arrives as winit `Occluded`, which includes `visibilitychange` (`docs/spec/host.md`, "Focus"). `Game::focus_changed` exists. There is no audio hook.
- **Meat Grinder's reference** (read only; `docs/source-map.md`, "Audio"):
    - Buses, unlock and silent failure are in M `src/audio.js:83-135`. The `AudioContext` is made on the first input and resumed on every `keydown` and `pointerdown` (`src/main.js:41-44`). If construction throws, audio stays off for good.
    - Buses are master, sfx, music and hum (`audio.js`, `build`).
    - Its tests use a fake `AudioContext` that records nodes and parameter events (`tests/audio.test.js:12-42`).
    - Neither branch sets `navigator.audioSession`. I grepped both for it; the iPhone audio session is still a Meat Grinder open item (`ROADMAP.md`, Phase 0).

### Decided constraints

| Constraint | Source |
| --- | --- |
| Own DSP graph, not FMOD. "One look at the Kira crate comes first, and any dependency needs approval" | `DECISIONS.md`, Nov 4, "Audio (14)" |
| Part A covers the mixer, buses, a sidechained compressor, snapshots, the recording sink, a native output and a web AudioWorklet path, with "research prototype 10 first" | `ROADMAP.md`, 3d |
| Prototype 10: a cpal callback natively and an AudioWorklet on the web, driving one synth voice, with the recording sink in both | `docs/research/aaa-2d-features.md`, line 1261 |
| New crate `engine-audio` | `ROADMAP.md`, 3d; game-modules plan, M3 |
| General module: a second game of another genre can use it unchanged, with settings passed in | game-modules plan, "The boundary"; `SPEC.md`, principle 3 |
| Degrade, never crash: "no audio" gets a fallback and a test | `SPEC.md`, principle 6 |
| Tests use a recording audio sink. Replays are reproducible per build; native and Wasm may differ, and shared goldens stay until they diverge | `CLAUDE.md` rule 5 |
| Web threads were not chosen. `+simd128` is on | `DECISIONS.md`, Nov 4, "Web build (11, 25)" |
| Web floor is iOS 26 Safari; Android Chrome. Hosting is itch.io, embedded in an iframe | `SPEC.md`, "Targets"; `DECISIONS.md`, Nov 2, "itch.io packaging" |
| The game (harvest-1621) has music and sound effects and no voices. Parts C and E come in wave 2 | `DECISIONS.md`, 2026-11-09; game-modules plan |
| Checklist trait 29: "a sink test that a bus duck reaches its target gain within its attack time" | `docs/research/aaa-2d-features.md`, line 574 |

## 2. Open questions

### M3-Q1. Does Kira replace any of the engine's own graph?

This is the "one look" the Nov 4 decision asked for. All facts below were **Opened**:

- **Version and licence:** Kira 0.12.6, released Oct 28, 2026, `MIT OR Apache-2.0` ([crates.io](https://crates.io/api/v1/crates/kira)).
- **Platforms:** it is "mainly meant for desktop platforms". On wasm, "Static sounds cannot be loaded from files" and "Streaming sounds are not supported because they make heavy use of threads" ([readme](https://raw.githubusercontent.com/tesselode/kira/main/readme.md)).
- **Clocks:** "Clocks are no longer sample accurate". Audio is processed in chunks, with a default internal buffer of 128 frames ([changelog](https://github.com/tesselode/kira/blob/main/changelog.md), 0.10).
- **Effects:** compressor, delay, distortion, EQ, filter, panning, reverb and volume. Neither the effect pages nor the track pages document a sidechain ([effect](https://docs.rs/kira/latest/kira/effect/index.html), [track](https://docs.rs/kira/latest/kira/track/index.html)).
- **Tracks and backends:** it has sub-tracks and send tracks, a `mock` backend "useful for testing and benchmarking", and custom `Sound` and `Effect` implementations ([backend](https://docs.rs/kira/latest/kira/backend/index.html), [kira](https://docs.rs/kira/latest/kira/)).
- **Web output:** its default backend is cpal, and on wasm32 it turns on cpal's `wasm-bindgen` feature ([Cargo.toml](https://raw.githubusercontent.com/tesselode/kira/main/crates/kira/Cargo.toml)). That is cpal's main-thread web host (M3-Q4, option a), not a worklet.
- **Dependencies:** atomic-arena, glam, mint, pastey, rtrb, triple_buffer and send_wrapper, with cpal and symphonia optional (same Cargo.toml).

| Option | Gains | Costs |
| --- | --- | --- |
| **(a) Kira is the mixer** | Mixer, tweens, sends and a compressor on day one | No documented sidechain, so a custom effect is needed, and reading another track's signal is not documented. Clocks are not sample accurate. Its web path is not a worklet. It brings about 8 new crates |
| **(b) Own graph; Kira read as a reference only** | One graph that runs on native, in the worklet and in the sink, with nothing hidden | We write the mixer, about 3 steps (4.15 A estimate) |
| **(c) Own graph, borrowing Kira's DSP pieces** | Less filter code | Kira's effects are built for its own track API, so they are not obviously separable (my judgment) |

**My recommendation: (b).** Any sidechain needs custom code under Kira anyway. Kira's web path is the very path M3-Q4 recommends against. And sample-accurate timing is what parts B and E build on.

### M3-Q2. Where do the graph and the outputs live?

| Option | What it means |
| --- | --- |
| **(a) One crate** | `engine-audio` holds the graph and both outputs, behind `cfg` |
| **(b) Split** | `engine-audio` is the pure graph: headless, with no cpal or web-sys. The outputs live in `engine-host`, and a small `engine-audio-worklet` crate exports the graph to the worklet |
| **(c) Split three ways** | Graph, `engine-audio-native` and `engine-audio-web` |

Option (b) mirrors how `engine-platform` stays headless while `engine-host` gets winit (`docs/spec/host.md`). The worklet module cannot use wasm-bindgen glue easily, because `TextDecoder` is reportedly missing from `AudioWorkletGlobalScope` (search only: [Web Audio issue 2499](https://www.github.com/WebAudio/web-audio-api/issues/2499) and Emscripten's `libwebaudio.js` note). That argues for keeping the graph free of web-sys.

**My recommendation: (b).**

### M3-Q3. Which native output?

What cpal offers (all **Opened**):

- **Version and licence:** 0.18.2, Aug 16, 2026, Apache-2.0 ([crates.io](https://crates.io/api/v1/crates/cpal)).
- **Backends:** WASAPI on Windows, CoreAudio on macOS and iOS, ALSA on Linux and AAudio on Android. JACK, PipeWire and PulseAudio are optional on Linux ([README](https://raw.githubusercontent.com/RustAudio/cpal/master/README.md)).
- **MSRV:** most backends need Rust 1.85 (same README). The workspace is on 1.99 (`Cargo.toml`).
- **Callback size:** "no guarantees can be made", and it "may vary between calls (especially on mobile platforms)" ([BufferSize](https://docs.rs/cpal/latest/cpal/enum.BufferSize.html)).

| Option | Trade-off |
| --- | --- |
| **(a) cpal, native targets only** | One crate covers every native target, phones included. ALSA on the Deck relies on PipeWire's ALSA layer, which is not confirmed |
| **(b) cpal, plus its optional PipeWire backend on Linux** | Talks to PipeWire directly. Needs PipeWire headers at build time (not confirmed) |
| **(c) Our own per-OS backends** | No dependency. Five platform APIs to write and keep up |

**My recommendation: (a),** pinned `=0.18.2` with default features, and (b) revisited only if the Deck misbehaves.

### M3-Q4. Which web output path?

Facts:

- **Worklets:** AudioWorklet is in Safari and iOS 14.1, Chrome 66 and Firefox 76 ([BCD AudioWorklet](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioWorklet.json)). `process()` runs on "the audio rendering thread" in 128-sample quanta, in secure contexts only ([Chrome blog](https://developer.chrome.com/blog/audio-worklet)).
- **Shared memory:** it needs a secure, cross-origin-isolated document ([MDN SharedArrayBuffer](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer)).
- **cpal's `audioworklet` backend:** it needs nightly, `-Zbuild-std` with atomics, and cross-origin headers ([cpal README](https://raw.githubusercontent.com/RustAudio/cpal/master/README.md)). It passes `wasm_bindgen::memory()` to the worklet and is available only when `crossOriginIsolated` is true ([audioworklet.rs](https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/audioworklet.rs)). wasm-bindgen's own worklet example also needs nightly and `+atomics` ([guide](https://wasm-bindgen.github.io/wasm-bindgen/examples/wasm-audio-worklet.html)).
- **itch.io:** its "SharedArrayBuffer support" option adds COOP and COEP headers. Safari does not support the headers used on the game page, so Safari needs a separate window, and other iframes on the page stop working (leafo, itch.io admin, Apr 2, 2022, with later updates: [itch.io forum](https://itch.io/t/2025776/experimental-sharedarraybuffer-support)). itch.io's HTML5 docs don't mention it ([itch.io docs](https://itch.io/docs/creators/html5)).
- **cpal's default web host:** it fills 2048-frame `AudioBuffer`s and chains `AudioBufferSourceNode`s, driven by `set_timeout` and `ended` events on the main thread ([webaudio.rs](https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/webaudio.rs)). That is about 43 ms per buffer at 48 kHz (arithmetic), so a longer main-thread stall leaves a gap.
- **Passing a compiled module:** Chrome's pattern compiles wasm on the main thread and transfers the module "via the AudioWorkletNode's constructor options". It also calls messaging "suboptimal for real-time audio processing" ([Chrome design pattern](https://developer.chrome.com/blog/audio-worklet-design-pattern)).
- **Safari and modules:** posting a `WebAssembly.Module` to a worklet failed in Safari. The bug was fixed by commit 256853@main on Nov 18, 2022 ([WebKit 220038](https://bugs.webkit.org/show_bug.cgi?id=220038)). The shipping Safari version is not confirmed.
- **Ports:** `AudioWorkletNode.port` is in Safari 14.1 ([BCD AudioWorkletNode](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioWorkletNode.json)).

| Option | Main-thread stalls | Needs threads, nightly or COOP/COEP | Engine graph on web | Cost |
| --- | --- | --- | --- | --- |
| **(a) cpal's default host (main-thread push)** | Gap past about one buffer | No | Yes | Cheapest |
| **(b) Shared-memory worklet** (cpal `audioworklet`) | Robust | Yes, all three. That reverses the Nov 4 "threads weren't chosen", and Safari on itch.io needs a pop-out window | Yes | Nightly toolchain, plus a second build mode |
| **(c) Second wasm instance in the worklet, no shared memory** | Robust: the worklet keeps rendering through stalls | No | Yes | A second small wasm artifact with raw `extern "C"` exports and no wasm-bindgen. Commands go over `port.postMessage`. Needs prototype 10 to prove it on iOS 26 |
| **(d) Browser mixes** (Godot 4.3 style, `reports/Phase 3 render audio asset stacks.md`) | Robust | No | No | Our compressor and snapshots don't run on the web |

**My recommendation: (c),** proven first by prototype 10 on a real iPhone with iOS 26, as the roadmap already orders. Keep (a) behind the same output trait as the fallback if (c) fails on a browser. The posted-module path in (c) relies on WebKit 220038 having shipped, which is not confirmed. If it hasn't, the fallback is to post the bytes and compile them inside the worklet, which is also not confirmed for Safari.

### M3-Q5. How do game commands reach the audio thread?

| Option | Native | Web |
| --- | --- | --- |
| **(a) Our own fixed-capacity SPSC queue of encoded commands** | std atomics, no allocation on the audio thread | The same bytes, posted as one transferable `ArrayBuffer` per frame |
| **(b) rtrb crate (as Kira uses)** | Proven ring buffer | Not usable across a non-shared worklet; the web would still need (a)'s encoding |
| **(c) A mutex around the graph** | Simple | Can block the audio callback (my judgment) |

**My recommendation: (a).** One byte encoding serves both targets and the recording sink, and a full queue drops new commands and counts them. Both are my design.

### M3-Q6. Sample rate, block size and channels

Facts:

- **Rate:** with no `sampleRate` option, a new context uses "the output device's preferred sample rate" ([MDN AudioContext()](https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/AudioContext)).
- **Rate mismatch:** distortion on iOS when the context rate differs from the hardware rate appears in WebKit 274507 (search only, per `reports/Phase 3 render audio asset stacks.md`). Not confirmed.
- **Block size:** the default render quantum is 128 frames. `renderSizeHint` exists ([Web Audio ED, Nov 6, 2026](https://webaudio.github.io/web-audio-api/)), but not in Safari ([BCD AudioContext](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioContext.json)).

| Option | Trade-off |
| --- | --- |
| **(a) Run at the device's rate; the graph renders fixed 128-frame blocks, adapted to any callback size** | No resampler in part A. All DSP takes the rate as a parameter. Goldens are recorded at a fixed test rate (48 kHz) |
| **(b) Fixed internal 48 kHz, resampled to the device** | One rate for all DSP. A resampler is needed now, along with its cost and artefacts |
| **(c) Request 48 kHz from the context and cpal, and fall back to (a)** | Usually one rate, but risks the iOS mismatch above |

Channels: stereo only, with mono sources panned, or N channels?

**My recommendation: (a), stereo only.**

### M3-Q7. Latency settings

- **Native:** `BufferSize::Default` "may be surprisingly large, leading to higher latency" ([BufferSize](https://docs.rs/cpal/latest/cpal/enum.BufferSize.html)).
- **Web:** `latencyHint` takes `interactive` (the default), `balanced` or `playback`, which the browser may ignore. `baseLatency` gives the result ([MDN AudioContext()](https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/AudioContext)). Safari has `outputLatency` only from 18.4 ([BCD](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioContext.json)).

| Option | Trade-off |
| --- | --- |
| **(a) Host defaults everywhere** | Nothing to tune. Native latency is unknown |
| **(b) A setting in the game's audio config, defaulting to `Fixed(256)` natively (falling back to `Default` if refused) and `interactive` on the web** | Tunable. The defaults are my judgment, to be measured |
| **(c) The same as (b), but defaulting to `Default` natively** | Safest on odd drivers |

**My recommendation: (b),** with the latency reported to the game and in the demo.

### M3-Q8. Mixer shape

| Option | Trade-off |
| --- | --- |
| **(a) A fixed bus tree** (master, music, sfx, ui, ambience) | Simple, but not general: the names come from one game |
| **(b) A bus tree the game declares as data, with named aux sends and a sidechain key on any compressor** | General by the boundary test. The build rejects cycles and orders the key buses first |
| **(c) A general node DAG**, firewheel-style (`reports/Phase 3 render audio asset stacks.md`) | Most flexible, and the most to build and test |

Each bus would have gain, mute, an ordered effect chain, and its sends.

**My recommendation: (b).** Bus names and layout come from the game (`SPEC.md`, principle 3).

### M3-Q9. The compressor

Godot documents a compressor that "can be sidechained by another sound source", and Unity documents ducking (both as quoted in `docs/research/aaa-2d-features.md`, line 799).

| Option | Trade-off |
| --- | --- |
| **(a) Feed-forward peak compressor** (threshold, ratio, soft knee, attack, release, makeup gain), keyed by its own bus or another | General. Testable against its static curve and time constants |
| **(b) The same as (a), plus an RMS detector and look-ahead** | Smoother, but adds latency and a delay line |
| **(c) A ducker only** (an envelope follower on the key drives the target's gain) | Smallest. Not a compressor, so it falls short of the roadmap's wording |

**My recommendation: (a).** Look-ahead can come later if a sink test shows pumping.

### M3-Q10. Snapshots

| Option | Trade-off |
| --- | --- |
| **(a) Named sets of bus and effect values the game defines; one target at a time, with a duration and curve; an interrupt starts from the current values** | Unity-like (Unity's mixer has snapshots, as quoted in `docs/research/aaa-2d-features.md`, line 799). Simple to test |
| **(b) Weighted blends of several snapshots** | More expressive, but harder to reason about |
| **(c) No snapshots; the game tweens parameters itself** | Smallest. Drops a roadmap item |

**My recommendation: (a).**

### M3-Q11. Gain units and click-free changes

| Option | Trade-off |
| --- | --- |
| **(a) dB in the API, linear inside; every change ramps per sample over a short time (5 ms default, a setting)** | Matches how mixes are set. No clicks |
| **(b) Linear amplitude in the API** | Matches Meat Grinder's `CONFIG.audio.volume` (`src/audio.js`, `build`). Awkward for mixing |
| **(c) Both, with a `Gain::db` / `Gain::linear` type** | Clear at the call site |

**My recommendation: (c),** with (a)'s ramp. The 5 ms is my judgment.

### M3-Q12. What can play in part A, and the voice limit

Part C brings the synth kit and file playback.

| Option | Trade-off |
| --- | --- |
| **(a) Test sources only:** a sine, seeded noise, and a PCM buffer the game hands in. A global voice cap set by the game (64 by default), stealing the quietest and then the oldest | Enough to exercise every bus and the compressor. No decoder yet |
| **(b) The same as (a), plus per-bus caps** | Finer control. More rules |
| **(c) Port Meat Grinder's synth primitives now** | Pulls part C forward |

**My recommendation: (a).** The cap and stealing rule are my judgment.

### M3-Q13. When does a command take effect?

| Option | Trade-off |
| --- | --- |
| **(a) At the start of the next block after it arrives** | Simplest. Placement jitters by a block plus frame jitter |
| **(b) Every command can carry a sample-frame time; untimed means as soon as possible** | Sample-accurate starts, and the sink can test exact placement. Part B's tick-to-audio anchor (`reports/Phase 3 render audio asset stacks.md`, "Sample-clock scheduling") builds on it |
| **(c) The same as (b), with the tick anchor in part A too** | More in A, and B gets smaller |

**My recommendation: (b).**

### M3-Q14. Unlocking audio on the web

Facts:

- **Gesture rule:** "Create or resume context from inside a user gesture". A context made outside one starts `suspended` ([MDN best practices](https://developer.mozilla.org/en-US/docs/Web/API/Web_Audio_API/Best_practices); [Chrome autoplay](https://developer.chrome.com/blog/autoplay)).
- **Which events count:** `keydown` (not Esc), `mousedown`, `pointerdown` when the pointer is a mouse, `pointerup` when it isn't, and `touchend`. Web Audio autoplay is gated by *sticky* activation ([MDN user activation](https://developer.mozilla.org/en-US/docs/Web/Security/User_activation)). The spec says the same ([Web Audio ED](https://webaudio.github.io/web-audio-api/)).
- **On phones:** itch.io's mobile pages use "Click to launch in fullscreen" ([itch.io docs](https://itch.io/docs/creators/html5)). Whether that click counts inside the game's iframe is not confirmed.
- **Through winit:** whether winit's web event loop calls our handler synchronously inside the DOM event (which `resume()` would need) is not confirmed.

| Option | Trade-off |
| --- | --- |
| **(a) Make the context and load the worklet at startup (suspended); the host adds its own listeners for those events on `window` and calls `resume()` until the state is `running`** | Ready at the first touch. Doesn't depend on winit's dispatch timing |
| **(b) Make the context on the first gesture** (Meat Grinder) | Proven in Meat Grinder. The worklet loads after the first touch, so the first sounds are late |
| **(c) The game shows a "tap to start" screen and the host unlocks on that tap** | Explicit. Every game needs the screen |

**My recommendation: (a),** with the state (`Locked`, `Running`, `Interrupted`, `Failed`) reported to the game, so a game can add (c)'s screen if it wants.

### M3-Q15. The iOS audio session and the silent switch

Facts:

- **Defaults:** an `AudioContext` contributes `ambient`, and `playback` sessions "should not mix with other playback audio" ([W3C Audio Session ED, Nov 13, 2024](https://w3c.github.io/audio-session/)).
- **The switch:** "By default the type is `ambient` and so audio will be muted if the phone is muted". "Since iOS 17, you can set the audio session type to 'playback'" (Jean-Yves Avenard, Sept 25, 2024, [WebKit 237322](https://bugs.webkit.org/show_bug.cgi?id=237322)).
- **Support:** MDN's data lists `AudioSession.type` in Safari 16.4 and not in Chrome ([BCD AudioSession](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioSession.json)). Both dates are below the iOS 26 floor.

| Option | With the silent switch on | The player's own music |
| --- | --- | --- |
| **(a) Leave it on `auto`** (effectively ambient) | Muted | Mixes with ours |
| **(b) Set `playback`** | Plays | Stops (per the spec's "should not mix") |
| **(c) A setting in the game's audio config, default `auto`** | The game chooses | The game chooses |

**My recommendation: (c).** The default is my judgment: it does what the browser does today, so the module adds no surprise. The owner may prefer `playback` for harvest-1621.

### M3-Q16. Focus, backgrounding, interruptions and failure

Facts:

- **Interrupted state:** the spec has an `interrupted` context state ([Web Audio ED](https://webaudio.github.io/web-audio-api/)).
- **iOS 26 bug:** in Home Screen web apps, `resume()` after backgrounding "never returns" (iOS 26.0 reports). One user says it was fixed in 26.2 beta 3; that is not an official confirmation ([WebKit 291892](https://bugs.webkit.org/show_bug.cgi?id=291892), status NEW).

| Option | Trade-off |
| --- | --- |
| **(a) On focus loss, ramp master to silence, then suspend the context or stream; on return, resume, retrying on the next gesture while it stays suspended or interrupted** | Saves battery and stays quiet in the background. Needs the retry path |
| **(b) Mute through a ramp only; never suspend** | Simpler. Keeps rendering silence in the background |
| **(c) Leave it to the game via `focus_changed`** | Most flexible. Every game repeats the work |

In every case, no device, no `AudioContext`, a failed worklet load or a failed cpal stream gives a silent null output and a `Failed` state, never a panic (`SPEC.md`, principle 6).

**My recommendation: (a),** with the failure rule above.

### M3-Q17. What the recording sink records, and how goldens stay stable

Facts:

- **Rust:** `f32::sin`, `exp` and `powf` have precision that "varies by platform, Rust version, and can even differ within the same execution" ([Rust f32](https://doc.rust-lang.org/std/primitive.f32.html)).
- **WebAssembly:** float results are deterministic except for NaNs, with round-to-nearest ties-to-even ([Wasm spec, numerics](https://webassembly.github.io/spec/core/exec/numerics.html)).
- **Audio is not gameplay state:** sounds leave through the `Outbox`, outside the state hash (`docs/research/audio-middleware.md`, section 5).

| Option | Trade-off |
| --- | --- |
| **(a) A command log only,** like `RecordingBackend` | Logic tests only. The compressor and ramps go untested at the sample level |
| **(b) Offline-rendered samples with golden hashes** | Catches every change, but a hash alone doesn't say what changed |
| **(c) Both: the command log, the rendered samples, a hash per target (shared until they diverge, per rule 5), and numeric checks** (gain reached within attack time, no step above a bound, peak level) | Readable failures and full coverage. Transcendentals in DSP use the pinned `libm`, as `engine-core` does, so hashes repeat run to run |

**My recommendation: (c).** Reusing `libm` in `engine-audio` is a new use of an approved crate, so I am asking (section 3).

### M3-Q18. How the web worklet path is tested headless

Facts:

- **Secure context:** `audioWorklet` lives on `BaseAudioContext` and needs a secure context ([MDN audioWorklet](https://developer.mozilla.org/en-US/docs/Web/API/BaseAudioContext/audioWorklet)).
- **Offline contexts:** `OfflineAudioContext` inherits from `BaseAudioContext`. That it has a working worklet in headless Chrome is my inference, not confirmed.
- **Gestures:** synthetic events are not trusted, and only trusted events grant activation ([MDN user activation](https://developer.mozilla.org/en-US/docs/Web/Security/User_activation)). So a browser test cannot unlock a real context by a fake tap. A Chrome autoplay flag would work around this; which flag is not confirmed.

| Option | Trade-off |
| --- | --- |
| **(a) Headless Chrome renders through the worklet in an `OfflineAudioContext`, and the hash is compared with the same graph rendered directly in a wasm test** | Proves that the worklet artefact and the command encoding match the graph. No real device |
| **(b) Only the graph is tested in wasm under Node; the worklet is checked by hand** | Cheapest. The worklet glue goes untested |
| **(c) A real `AudioContext` in headless Chrome with an autoplay flag** | Closer to real. Flag not confirmed |

The unlock and state logic is tested in all three, against a fake context, as Meat Grinder's tests do. Real iPhone and Android checks happen at the demo.

**My recommendation: (a).**

### M3-Q19. What the demo document shows

Rule 9 asks for real screenshots, native and web.

| Option | Trade-off |
| --- | --- |
| **(a) A new `examples/audio-test`:** buttons fire sounds on each bus; on-screen meters and gain-reduction bars are drawn by the engine; native and web screenshots; WAV files from the recording sink linked from the doc | Shows each feature working, both builds. Needs a WAV writer, which is my own short code with no dependency |
| **(b) Waveform images rendered from the sink only** | No app. Doesn't show the web path running |
| **(c) The same as (a), plus a phone recording from the iPhone 15 and Galaxy S24** | Shows the unlock and session behaviour on real phones. Needs the owner's devices |

**My recommendation: (c)** if the phones are at hand; otherwise (a), with the phone checks listed as not yet done.

## 3. New dependencies and build steps (each needs the owner's approval, rule 4)

| Item | Needed by | Notes |
| --- | --- | --- |
| `cpal = "=0.18.2"` (Apache-2.0) | Q3 (a) or (b); Q4 (a) or (b) | Native output, in `engine-host` under Q2 (b). Linux build-time packages (ALSA headers): not confirmed |
| cpal `pipewire` feature | Q3 (b) only | |
| cpal `audioworklet` feature, **nightly**, `-Zbuild-std`, `+atomics`, COOP/COEP hosting | Q4 (b) only | Reverses the Nov 4 "threads weren't chosen" |
| `kira = "=0.12.6"` (MIT OR Apache-2.0), with atomic-arena, glam, mint, pastey, rtrb, triple_buffer and send_wrapper | Q1 (a) only | |
| `libm = "=0.2.16"` in `engine-audio` | Q17 (c) | Already approved and pinned for `engine-core` |
| New `web-sys` features (AudioContext, AudioContextOptions, AudioWorklet, AudioWorkletNode, AudioWorkletNodeOptions, MessagePort, OfflineAudioContext, AudioSession if exposed) | Q4 (a) or (c) | Same pinned crate, new features. Whether web-sys 0.3.107 exposes `AudioSession` is not confirmed; if not, one `js_sys::Reflect::set` call does it |
| **Build step:** a second wasm artefact, `engine-audio-worklet`, built by `cargo xtask` without wasm-bindgen, plus a hand-written `worklet.js` processor, both put through the Safari 26 gate | Q4 (c) | A new build step and a new JavaScript file |
| New crate `engine-audio` (and `engine-audio-worklet`) in the workspace | All | `ROADMAP.md` names `engine-audio`. The worklet crate is new |

Nothing else is needed for part A. The decoder (Ogg or Opus) is part C.

## 4. Proposed steps (if the recommendations are taken)

Each step is one change. Each starts with failing tests, runs headless natively and as wasm in Node unless marked, and ends with `docs/spec/audio.md` updated. The step boundaries are my judgment.

| # | Step | Tests (written first) |
| --- | --- | --- |
| 0 | **Prototype 10** (throwaway, not merged): a cpal callback and a no-shared-memory worklet each play one sine voice, plus the iOS 26 unlock and session check on a real iPhone | None committed. The result and measurements go to the owner and decide Q4 |
| 1 | `engine-audio` skeleton: `AudioConfig` (buses as data, rate, block size), a graph that renders silence in 128-frame blocks, and the block adapter for any callback size. `RecordingSink` in `engine-testkit`, logging commands and rendered frames | The config rejects duplicate names and cycles. The adapter gives identical output for callback sizes 1, 127, 128, 441 and 4096. The sink records frames, and its hash is stable over two runs |
| 2 | Sources and voices: sine, seeded noise, PCM buffer; play and stop handles; timed commands; the voice cap and stealing | A sound starts on exactly the requested frame. Stop ramps out. The cap steals the quietest, then the oldest. A golden hash per target |
| 3 | Buses: gain in dB and linear, mute, pan, sends, smoothing ramps | Gain reached after the ramp. No sample step above a bound on a gain change. Send levels add up. A golden hash |
| 4 | Compressor with a sidechain key | Static curve against its formula at 5 levels. Attack and release reach 63% within tolerance. Music under an sfx key reaches its target gain within the attack time (trait 29) |
| 5 | Snapshots | Values reached at the duration. An interrupt midway starts from the current values. Unknown names are rejected |
| 6 | Command encoding and the SPSC queue; no allocation on the render path | Encode and decode round-trip for every command. A full queue drops and counts. A counting global allocator in a test shows zero allocations during `render` |
| 7 | Native output in `engine-host` (cpal), the null output, and the states | Unit: a failed stream gives a null output and `Failed`. Real device (native, `harness = false`, like `tests/window.rs`): a 1 s stream calls back, and its frame count matches the rate within tolerance |
| 8 | Web worklet: `engine-audio-worklet`, `worklet.js`, the xtask build and Safari gate, and host glue (context, module transfer, `postMessage` batches) | Headless Chrome: the `OfflineAudioContext` render through the worklet hashes the same as the direct wasm render (Q18 a). The Safari gate passes on the worklet wasm |
| 9 | Unlock, session type, focus and interruption on the web; focus on native | Against a fake context: `resume()` on each activation event until running; the session type set from config; focus loss ramps, then suspends; retry while interrupted; no context gives `Failed` |
| 10 | `examples/audio-test` and the demo document | Example tests as in `tests/demo.rs`. Rule 9's native and web screenshots, sink WAVs, and phone checks if available |

## Sources

Repo files: `CLAUDE.md`; `SPEC.md`; `DECISIONS.md` (Nov 4, "Older open questions answered"; 2026-11-09); `ROADMAP.md` (3d, track G); `docs/design/game-modules-plan.md`; `docs/research/audio-middleware.md`; `docs/research/aaa-2d-features.md` (4.15, lines 572-575, 799, 1261); `reports/Phase 3 render audio asset stacks.md` (audio section); `docs/source-map.md`; `docs/spec/host.md`; `docs/spec/platform.md`; `engine/core/src/events.rs`; `engine/core/src/math.rs`; `engine/core/Cargo.toml`; `engine/testkit/src/render.rs`; `.cargo/config.toml`; `xtask/src/web.rs`; Meat Grinder M `src/audio.js`, `src/main.js`, `tests/audio.test.js`.

Web pages (opened unless marked):
- Kira: https://crates.io/api/v1/crates/kira ; https://raw.githubusercontent.com/tesselode/kira/main/readme.md ; https://github.com/tesselode/kira/blob/main/changelog.md ; https://docs.rs/kira/latest/kira/ ; https://docs.rs/kira/latest/kira/effect/index.html ; https://docs.rs/kira/latest/kira/track/index.html ; https://docs.rs/kira/latest/kira/backend/index.html ; https://raw.githubusercontent.com/tesselode/kira/main/crates/kira/Cargo.toml
- cpal: https://crates.io/api/v1/crates/cpal ; https://raw.githubusercontent.com/RustAudio/cpal/master/README.md ; https://docs.rs/cpal/latest/cpal/ ; https://docs.rs/cpal/latest/cpal/enum.BufferSize.html ; https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/webaudio.rs ; https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/audioworklet.rs
- wasm-bindgen worklet example: https://wasm-bindgen.github.io/wasm-bindgen/examples/wasm-audio-worklet.html
- itch.io: https://itch.io/docs/creators/html5 ; https://itch.io/t/2025776/experimental-sharedarraybuffer-support
- Web Audio and worklets: https://webaudio.github.io/web-audio-api/ (Editor's Draft, Nov 6, 2026) ; https://developer.chrome.com/blog/audio-worklet ; https://developer.chrome.com/blog/audio-worklet-design-pattern ; https://developer.chrome.com/blog/autoplay ; https://developer.mozilla.org/en-US/docs/Web/API/Web_Audio_API/Best_practices ; https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/AudioContext ; https://developer.mozilla.org/en-US/docs/Web/API/BaseAudioContext/audioWorklet ; https://developer.mozilla.org/en-US/docs/Web/Security/User_activation ; https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer
- MDN compat data: https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioContext.json ; …/api/AudioWorklet.json ; …/api/AudioWorkletNode.json ; …/api/AudioWorkletGlobalScope.json ; …/api/BaseAudioContext.json ; …/api/AudioSession.json ; …/javascript/builtins/SharedArrayBuffer.json
- iOS and WebKit: https://w3c.github.io/audio-session/ (Editor's Draft, Nov 13, 2024) ; https://bugs.webkit.org/show_bug.cgi?id=237322 ; https://bugs.webkit.org/show_bug.cgi?id=291892 ; https://bugs.webkit.org/show_bug.cgi?id=220038
- Determinism: https://doc.rust-lang.org/std/primitive.f32.html ; https://webassembly.github.io/spec/core/exec/numerics.html
- Search only: https://www.github.com/WebAudio/web-audio-api/issues/2499 (TextDecoder in `AudioWorkletGlobalScope`); Emscripten `libwebaudio.js` note (via search results); WebKit 274507 (via `reports/Phase 3 render audio asset stacks.md`).
