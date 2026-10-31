# Low-level audio output for a Rust engine: native (Windows/macOS/Linux/Steam Deck) and web (wasm32-unknown-unknown, iOS Safari 15+)

Research date: 2026-10-30. Every cited line comes from a page or file opened during this session. Lines marked "Inference" or "Judgment" are the researcher's own reasoning. "Not confirmed" means no opened source backed it.

## 1. cpal: version, backends, the wasm backend, Steam Deck/PipeWire

### Takeaway
cpal 0.18.2 (2026-08-16) is current. Its default wasm backend does **not** use AudioWorklet. Output is a double-buffered chain of `AudioBufferSourceNode`s scheduled on `AudioContext.currentTime`, with 2048-frame buffers by default and refills driven from the main thread. Input and duplex use `ScriptProcessorNode`. Its optional `audioworklet` backend needs nightly Rust, `+atomics`, `-Zbuild-std` and cross-origin isolation (SharedArrayBuffer), so it is ruled out under the "no SharedArrayBuffer" constraint. On Linux, cpal 0.18.0 added native PipeWire and PulseAudio hosts. ALSA is still the default host.

### Cited Findings
- **Version and date:** cpal 0.18.2, released 2026-08-16T18:02Z, is the newest. Earlier releases: 0.18.1 (2026-06-07), 0.18.0 (2026-06-06), 0.17.3 (2026-02-18) and 0.17.2 (2026-02-08, yanked). — [crates.io API: cpal](https://crates.io/api/v1/crates/cpal); same dates in [cpal CHANGELOG](https://raw.githubusercontent.com/RustAudio/cpal/master/CHANGELOG.md)
- **Hosts per OS (README, master):**

  | OS | Default host | Optional feature-gated hosts |
  |---|---|---|
  | Windows | WASAPI | ASIO, JACK |
  | macOS | CoreAudio | JACK |
  | Linux | ALSA | JACK, PipeWire, PulseAudio |
  | BSD | ALSA | JACK, PipeWire, PulseAudio |
  | iOS, tvOS, visionOS | CoreAudio | none listed |
  | Android | AAudio | none listed |
  | WebAssembly | "Web Audio API" | "Audio Worklet" |

  — [cpal README](https://raw.githubusercontent.com/RustAudio/cpal/master/README.md)
- **wasm features:** the `wasm-bindgen` feature "Enables the Web Audio API backend for wasm32-unknown-emscripten and wasm32-unknown-unknown" and is "required for any WebAssembly audio support". The `audioworklet` feature is an "Audio Worklet backend for lower-latency web audio than the default Web Audio API, running audio on a dedicated thread". It requires `RUSTFLAGS="-C target-feature=+atomics,+bulk-memory,+mutable-globals"`, "Cross-Origin headers for SharedArrayBuffer", "-Zbuild-std with atomics support" and nightly Rust. MSRV for wasm32-unknown-unknown is 1.85. — [cpal README](https://raw.githubusercontent.com/RustAudio/cpal/master/README.md)
- **How the default WebAudio output works (source read directly, `src/host/webaudio.rs` on master, late Oct 2026):**
  - It creates "two workers, e.g. a front and back buffer". Each refills a reused `AudioBuffer` via `copyToChannel`, then creates a new `AudioBufferSourceNode` per buffer, connects it to `destination`, and calls `start(time_at_start_of_buffer)`. An `"ended"` event listener drives the next fill.
  - `DEFAULT_BUFFER_SIZE = 2048` frames, and the only sample format is F32.
  - The first buffer is scheduled at `now + baseLatency + one buffer duration`.
  - The initial kicks are staggered via `setTimeout`, with `INITIAL_TIMEOUT_MS = 4`.
  - It reads `outputLatency` on every callback for timestamps.

  — [cpal src/host/webaudio.rs](https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/webaudio.rs)
- **Input and duplex use ScriptProcessorNode:** in the same file, "One `ScriptProcessorNode` renders both directions from a single `onaudioprocess` event". Buffer sizes are limited to the power-of-two range 256–16384 that ScriptProcessorNode accepts. — [cpal src/host/webaudio.rs](https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/webaudio.rs)
- **Recent WebAudio changelog items:**
  - 0.18.0: "WebAudio timestamps now include base and output latency", the "initial scheduling offset scales with buffer duration", AudioWorklet `BufferSize::Fixed` sets `renderSizeHint`, and the Emscripten host was removed in favor of WebAudio.
  - 0.18.2: fixed stale output after a partial buffer, and fixed unsound `Send + Sync` on `Stream` under `+atomics`.
  - Unreleased: input and duplex for WebAudio and AudioWorklet.

  — [cpal CHANGELOG](https://raw.githubusercontent.com/RustAudio/cpal/master/CHANGELOG.md)
- **The audioworklet host:** it checks `window.crossOriginIsolated`, loads `worklet.js` via `audioWorklet.addModule()`, and passes `wasm_bindgen::memory()` to the worklet, so the worklet shares the wasm memory. That design depends on threads and shared memory. — [cpal src/host/audioworklet.rs](https://raw.githubusercontent.com/RustAudio/cpal/master/src/host/audioworklet.rs)
- **PipeWire and PulseAudio hosts:** 0.18.0 added a PipeWire host for Linux/BSD and a PulseAudio host. 0.18.2 fixed "streams starting audio before play()" and "rtkit burst-limit errors", and PulseAudio `NoData` is no longer reported as an xrun. Unreleased: PipeWire sets `node.rate` so `default.clock.allowed-rates` works. — [cpal CHANGELOG](https://raw.githubusercontent.com/RustAudio/cpal/master/CHANGELOG.md)
- **WASAPI and CoreAudio items:**
  - 0.18.0, WASAPI: default streams reroute when the system default device changes and report `DeviceChanged`. Timestamps include pipeline latency.
  - Unreleased, WASAPI: the MMCSS leak is fixed, and the minimum Windows version becomes 10.
  - 0.18.0, CoreAudio: timestamps include device latency and safety offset.
  - 0.18.2, CoreAudio: xruns are reported as `ErrorKind::Xrun`.
  - 0.18.0, all backends: "Output buffers are now zero-filled before the callback runs across all backends."

  — [cpal CHANGELOG](https://raw.githubusercontent.com/RustAudio/cpal/master/CHANGELOG.md)
- **Related crates (crates.io, latest stable and date):**

  | Crate | Version | Date | Description |
  |---|---|---|---|
  | rodio | 0.23.0 | 2026-10-11 | |
  | kira | 0.12.6 | 2026-10-28 | "Expressive audio library for games" |
  | oddio | 0.7.4 | 2023-10-15 | |
  | web-audio-api | 1.7.0 | 2026-08-08 | "A pure Rust implementation of the Web Audio API, for use in non-browser contexts" |

  — crates.io API: [rodio](https://crates.io/api/v1/crates/rodio), [kira](https://crates.io/api/v1/crates/kira), [oddio](https://crates.io/api/v1/crates/oddio), [web-audio-api](https://crates.io/api/v1/crates/web-audio-api)

### Inferences
- Inference: cpal's default web backend refills on main-thread `ended` events. Audio therefore keeps playing through main-thread stalls only for as long as about one queued buffer lasts: 2048 frames is about 42.7 ms at 48 kHz, plus whatever buffer is playing. A long frame, GC pause or tab throttling longer than that produces gaps. Godot reports the same failure class for single-threaded web audio (see §2).
- Inference: the `web-audio-api` crate is a native reimplementation of the API, not a browser binding. It is useful for testing a Web-Audio-shaped design natively, not for output in the browser.
- Judgment: cpal's default WebAudio backend works under the project's constraints (no SharedArrayBuffer, wasm-bindgen 0.2.130). It is effectively a main-thread "push PCM blocks" path, with latency set by the buffer size you choose.

### Gaps
- No Steam Deck-specific note in cpal docs. The README section does not say whether PipeWire or ALSA (via pipewire-alsa) is preferable on SteamOS. Not confirmed.
- No published glitch or latency measurements for cpal's WebAudio backend.
- The cpal wasm wiki guide was not opened.

## 2. Web Audio from Rust/wasm: AudioWorklet, SharedArrayBuffer, hosting, and SharedArrayBuffer-free alternatives

### Takeaway
AudioWorklet itself is available on every target browser: Safari 14.1, iOS Safari 14.5, Chrome 66, Firefox 76. The hard part is running Rust inside it.

- **Sharing wasm memory with the worklet** (cpal `audioworklet`, the wasm-bindgen example) needs atomics, nightly, build-std and cross-origin isolation (COOP/COEP). SharedArrayBuffer only arrived in Safari 15.2, so iOS 15.0–15.1 cannot do it at all.
- **Without SharedArrayBuffer**, the options are:
  - a separate wasm instance inside the worklet, fed via `MessagePort`;
  - main-thread `AudioBufferSourceNode` scheduling, which is what cpal's default host does;
  - Godot's approach: hand static sounds to Web Audio as decoded samples, so the browser mixes them on its own audio thread.

### Cited Findings
- **AudioWorklet support:** Safari 14.1, iOS Safari 14.5, Chrome 66, Firefox 76. Safari 14 and iOS 14.4 are listed as unsupported. — [caniuse: AudioWorklet](https://caniuse.com/mdn-api_audioworklet)
- **MDN compat data** agrees: `AudioWorkletNode` and `BaseAudioContext.audioWorklet` arrived in Chrome 66, Firefox 76 and Safari 14.1 (iOS mirrors desktop). — [MDN browser-compat-data AudioWorkletNode.json](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioWorkletNode.json), [BaseAudioContext.json](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/BaseAudioContext.json)
- **Render quantum and thread:** AudioWorklet `process()` runs on "the audio rendering thread (AudioWorkletGlobalScope)" in 128-frame render quanta. — [Chrome blog: Audio Worklet is now available by default (2017-12-14)](https://developer.chrome.com/blog/audio-worklet)
- **ScriptProcessorNode problems:** "ScriptProcessorNode is deprecated from the specification and replaced with AudioWorklet". Its event handling is asynchronous and its code runs on the main thread, so it causes jank and glitches. AudioWorklet is "enabled by default for Chrome 66 or later". — [Chrome blog: Audio Worklet (2017-12-14)](https://developer.chrome.com/blog/audio-worklet)
- **Wasm in the worklet (Chrome design-pattern article, dated 2018):** two loading patterns.
  - Load glue code via `addModule()` with synchronous compilation.
  - Compile on the main thread and transfer the module through the AudioWorkletNode constructor. Compiling mid-render "can cause glitches in the stream."
  - The article also says: "WebAssembly code only works on the memory allocated within a dedicated WASM heap", so audio must be copied between the heap and the render arrays.
  - It calls MessagePort messaging "suboptimal for real-time audio processing because of repetitive memory allocation and messaging latency".
  - Its SharedArrayBuffer pattern uses a Worker producer, an AudioWorklet sink and an Atomics-coordinated ring buffer. The worklet does not wait for the Worker, so under load "the audio stream might suffer from duplicate or drop out".

  — [Chrome blog: Audio worklet design pattern (2018-06-18)](https://developer.chrome.com/blog/audio-worklet-design-pattern)
- **wasm-bindgen's AudioWorklet example:** "this requires a nightly Rust toolchain", needs the standard library rebuilt with `-C target-feature=+atomics`, and "requires HTTP headers to be set like in" the parallel-raytrace example. It "should work in the latest Chrome, Firefox and Safari versions". — [wasm-bindgen guide: wasm-audio-worklet](https://wasm-bindgen.github.io/wasm-bindgen/examples/wasm-audio-worklet.html)
- **TextEncoder/TextDecoder in the worklet:** wasm-bindgen PR #4703, "Fix TextDe/Encoder detection for audio worklets", says: "We do still want to be able to call TextDe/Encoder APIs from the main thread while spawning audio worklets. To that end we just detect if atomics is enabled in the first place before adding the detection code." It was opened 2025-10-01 and closed 2025-10-11. Whether it merged, and in which release, is not confirmed. — [wasm-bindgen PR #4703](https://github.com/wasm-bindgen/wasm-bindgen/pull/4703)
- **Missing TextDecoder/TextEncoder:** two community sources say AudioWorkletGlobalScope lacks TextDecoder/TextEncoder, which wasm-bindgen glue uses, and they polyfill them. — [record-player worklet-text-codec-polyfill.js (docs.rs source)](https://docs.rs/crate/record-player/0.1.0/source/app/src/worklet-text-codec-polyfill.js); [trunk issue #92](https://github.com/trunk-rs/trunk/issues/92). These are secondhand: the pages were not opened directly. Not confirmed beyond search snippets.
- **SharedArrayBuffer support:** Safari and iOS Safari support it from **15.2** (disabled by default in 10.1/10.3–15.1). Chrome supports it from 68 and Firefox from 79. — [caniuse: SharedArrayBuffer](https://caniuse.com/sharedarraybuffer)
  - Inference: iOS Safari 15.0 and 15.1 cannot run any SharedArrayBuffer design at all, whatever the headers.
- **Godot 4.3 (blog, 2024-05-15) on SharedArrayBuffer and hosting:**
  - Godot 4 "went all-in with using threads with SharedArrayBuffers". Browsers "require websites to be cross-origin isolated", "at the cost of having the capacity to make remote calls to other websites", and "we underestimated the difficulty of configuring cross-origin isolated websites".
  - On third-party portals "the game authors may not even be able to set the required headers".
  - itch.io has an experimental option that relies on a feature Safari and Firefox for Android don't support.
  - Godot added a Service Worker header-injection workaround (the PWA "Ensure Cross-Origin Isolation Headers" option).

  — [Godot: Web Export in 4.3 (2024-05-15)](https://godotengine.org/article/progress-report-web-export-in-4-3/)
- **Godot 4.3 on single-threaded web audio:**
  - "The single-threaded build introduced garbles in the audio of games". "Audio rendering is tied with the frame rate": when the frame rate drops, the buffer is not filled.
  - The fix "reinstate[s] sample playback": static streams (WAV, Ogg Vorbis, MP3) are registered as samples and played through Web Audio node chains, so the browser mixes them.

  — [Godot: Web Export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)
- **itch.io:** an itch.io community thread from 2021-10-25 asks for the two cross-origin isolation headers. The visible posts have no staff answer. A third-party page says itch.io's embed setting "SharedArrayBuffer support" sets the headers automatically. — [itch.io thread](https://itch.io/t/1719746/implementation-of-sharedarraybuffer); [cinevva COOP/COEP checker (third party)](https://app.cinevva.com/tools/cross-origin-isolation-checker). Not confirmed from itch.io's own docs.
- **CrazyGames and Poki:** a community post (Lemmy) reports a threaded Godot 4 game running on CrazyGames. No official CrazyGames doc was found. Nothing found for Poki. — [lemmy post](https://lemmy.blehiscool.com/post/69567/332204) (search snippet only). Not confirmed.
- **Headers:** COOP `same-origin` plus COEP `require-corp` makes a page cross-origin isolated. COEP `credentialless` is suggested when embedding third-party resources. — [cinevva checker (third party)](https://app.cinevva.com/tools/cross-origin-isolation-checker) (search snippet). Not confirmed from MDN in this session.
- **MessagePort can transfer modules:** "MessagePort supports transferable, which lets you transfer data storage or a WASM module over the thread boundary." — [Chrome blog: Audio Worklet](https://developer.chrome.com/blog/audio-worklet)

### Inferences
- Inference: without SharedArrayBuffer there are three viable web output designs.
  - **(a) Main-thread push.** Rust mixes on the main thread and schedules `AudioBufferSourceNode`s at `currentTime`-based times, as cpal's default host does. This is simple and works on Safari 14.1+, but it glitches whenever the main thread stalls longer than the queued audio. It trades latency for robustness through buffer size.
  - **(b) Mixer inside the worklet.** A second, separate wasm instance (no shared memory) runs in AudioWorkletGlobalScope, receives commands and decoded PCM via `postMessage`, and mixes on the audio thread. This is robust to main-thread stalls. Costs:
    - duplicated sample memory, since PCM must be transferred into the worklet's heap;
    - command latency equal to message latency;
    - the TextDecoder/glue issues above;
    - a separately built worklet binary.
  - **(c) Godot-style "browser mixes".** Decode samples into `AudioBuffer`s and trigger one `AudioBufferSourceNode` per voice with gain and pan nodes. Mixing then happens in the browser's audio thread with no Rust in the audio path. This is the most stall-proof option, but the engine's own mixer, effects and determinism would not apply on the web.
- Judgment: (b) gives the best quality without cross-origin isolation, and (a) is the cheapest to build. A decision is needed; this note does not make it.

### Gaps
- itch.io's, Poki's and CrazyGames' official stances on COOP/COEP were not confirmed from first-party docs.
- No source opened on whether WebAssembly compiles synchronously inside AudioWorkletGlobalScope on Safari 15 (for example, `new WebAssembly.Module` size limits). Not confirmed.
- Not confirmed whether COEP `credentialless` works in Safari.

## 3. iOS Safari 15+: unlock, silent switch, audioSession, sample rate, backgrounding, limits, formats

### Takeaway
On iOS:

- **Unlock:** an AudioContext stays suspended until `resume()` is called from a user action.
- **Silent switch:** Web Audio defaults to the "ambient" audio session, so it is muted by the hardware silent switch while `<audio>` is not.
- **The fix:** `navigator.audioSession.type = "playback"`, which exists from Safari 16.4 per MDN compat data; WebKit staff describe it as an iOS 17 fix. Safari 15.x–16.3 needs the "play a silent `<audio>` loop" hack.
- **Sample rate:** there is a long tail of distortion bugs when the context rate differs from the hardware rate.
- **Backgrounding:** contexts enter a non-standard `"interrupted"` state and sometimes fail to come back.
- **Formats:** Ogg Vorbis and Opus-in-Ogg arrived only in Safari 18.4.

### Cited Findings
- **Unlock rule:** for Safari 14.1, MDN compat data notes: "New audio contexts are suspended until the `resume()` method is called via user action, such as the `click` event." Unprefixed `AudioContext` dates from Safari 14.1, with the `sampleRate` and `latencyHint` options. — [MDN BCD AudioContext.json](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioContext.json)
- **General autoplay rule:** calling `start()` "outside the context of handling a user input event is subject to autoplay rules". `navigator.getAutoplayPolicy("audiocontext")` can query the policy. — [MDN Autoplay guide](https://developer.mozilla.org/en-US/docs/Web/Media/Guides/Autoplay)
- **Chrome:**
  - Chrome has applied autoplay restrictions to Web Audio since Chrome 71. A context created before a gesture starts "suspended", and `resume()` must be called after a gesture. The page recommends `"click"` because user-activation events are not defined consistently across browsers.
  - The Media Engagement Index can allow autoplay with sound on desktop only.

  — [Chrome blog: Autoplay policy](https://developer.chrome.com/blog/autoplay)
- **Silent switch (WebKit bug 237322, filed 2022-03-01, iOS 15/Safari 15):**
  - The bug title is "webaudio api is muted when the iOS ringer is muted". `<audio>` and `<video>` stay audible.
  - Jean-Yves Avenard (Apple, 2024-09-25): the default audio session type is `ambient`, so audio mutes with the silent switch. Since iOS 17, setting `navigator.audioSession.type = "playback"` keeps audio playing.
  - The workaround for older versions is a looping silent `<audio>` element. Its drawback is that lock-screen media controls appear.
  - Status: RESOLVED, CONFIGURATION CHANGED.

  — [WebKit bug 237322](https://bugs.webkit.org/show_bug.cgi?id=237322)
- **`navigator.audioSession` / `AudioSession.type` support:** **Safari 16.4** (iOS mirrors desktop). Not in Chrome. Firefox: preview only. `AudioSession.state` is not shipped in Safari. — [MDN BCD AudioSession.json](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioSession.json)
  - The bug comment frames the fix as iOS 17, while the compat data says 16.4. This conflicts; treat 16.4–16.x behavior as not confirmed.
- **`AudioSession.type` values:** `"auto"`, `"playback"`, `"transient"`, `"transient-solo"`, `"ambient"`, `"play-and-record"`. The feature is marked experimental and is not Baseline. — [MDN AudioSession](https://developer.mozilla.org/en-US/docs/Web/API/AudioSession)
- **Later silent-switch reports (search snippets, not opened):**
  - WebKit bug 264473: `<audio>` is silent with audioSession `"transient"`/`"transient-solo"` on iOS 17.
  - A commenter reports silence with the switch on in iOS 18.

  — [WebKit bug 264473](https://bugs.webkit.org/show_bug.cgi?id=264473). Not confirmed.
- **Sample-rate quirks (WebKit Bugzilla, via search results; bug pages not opened individually):**
  - [Bug 154538](https://bugs.webkit.org/show_bug.cgi?id=154538) (2016): the context rate switched from 44100 to 48000 and audio distorted.
  - [Bug 219201](https://bugs.webkit.org/show_bug.cgi?id=219201) (2020): poor quality with a non-default `sampleRate`; the fix landed and was reverted.
  - [Bug 274507](https://bugs.webkit.org/show_bug.cgi?id=274507) (iPadOS 17.5): a 44.1 kHz context plus AudioWorklet distorts.
  - [Bug 258864](https://bugs.webkit.org/show_bug.cgi?id=258864) (2023): switching to Bluetooth gave the wrong speed.

  Treat these as reported, not confirmed by reading.
- **Backgrounding (search results, WebKit Bugzilla):**
  - iOS contexts enter a non-standard `"interrupted"` state after switching away from Safari. WebKit staff agreed it "is not a standard state".
  - Contexts sometimes report `"running"` while `currentTime` stops advancing. The suggested workaround is suspend+resume on `visibilitychange`, which does not always work.
  - [Bug 263627](https://bugs.webkit.org/show_bug.cgi?id=263627): "[iOS] AudioContext is not consistently resumed when page is brought to foreground".
  - A 2025 report says Web Audio is lost in an iOS 26 PWA.

  — [WebKit bug 276016](https://bugs.webkit.org/show_bug.cgi?id=276016), [bug 291892](https://bugs.webkit.org/show_bug.cgi?id=291892), [bug 263627](https://bugs.webkit.org/show_bug.cgi?id=263627). From search snippets; not confirmed by reading.
- **Format support (caniuse, `<audio>` element):**
  - Ogg Vorbis: iOS Safari "Not supported" for 3.2–17.3, partial 17.4–18.3, supported 18.4+. Desktop Safari: partial 14.1–18.3, supported 18.4+.
  - Opus: iOS partial 11–18.3, supported 18.4+. Desktop Safari is partial through 27.x.
  - caniuse says: "Support refers to this format's use in the audio element, not other conditions." That means `decodeAudioData` support is not covered.

  — [caniuse: Ogg Vorbis](https://caniuse.com/ogg-vorbis), [caniuse: Opus](https://caniuse.com/opus)
- **Safari 18.4 release post:** it adds "Ogg container support for both Opus and Vorbis audio" (on specific OS versions). It says nothing about `decodeAudioData`. — [WebKit: Features in Safari 18.4](https://webkit.org/blog/16574/webkit-features-in-safari-18-4/)
- **`decodeAudioData`:** present since Safari 6. — [MDN BCD BaseAudioContext.json](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/BaseAudioContext.json)
- **Safari memory reloads:** Safari can reload pages for memory use, showing "this webpage is using significant memory". — [Godot: Web Export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)

### Inferences
- Inference: for an iOS 15.0 floor, the engine cannot rely on `decodeAudioData` for Ogg Vorbis or Opus. Decoding in Rust/wasm, or shipping AAC/MP3 for the browser decoder, is required. caniuse shows no Ogg Vorbis on iOS before 17.4.
- Inference: the unlock flow must call `resume()` (and ideally start a silent buffer) synchronously inside a click, touch or key handler. Do not do it after an `await`.
- Inference: handling `visibilitychange` (suspend/resume) and the non-standard `"interrupted"` state needs to be part of the design on iOS.
- Judgment: create the AudioContext without forcing `sampleRate`. Use whatever rate the device reports and resample in Rust. Most of the WebKit distortion bugs involve a context rate that differs from the hardware rate.

### Gaps
- **Maximum simultaneous `AudioBufferSourceNode`s and memory limits on iOS:** no source found. Not confirmed. Decoded PCM size is F32, so 1 minute of stereo at 48 kHz is about 23 MB. That is arithmetic, not a sourced limit.
- **Whether Safari 15's `decodeAudioData` decodes Opus in CAF or WebM, or Vorbis:** not confirmed.
- **iOS default hardware sample rate (48 k vs 44.1 k):** not confirmed from Apple docs.
- **Exact unlock events on iOS 15** (`touchend` vs `touchstart` vs `click`): not confirmed from WebKit docs.

## 4. Typical output latency per platform

### Takeaway
- **Windows** shared mode defaults to 10 ms engine buffers. `IAudioClient3` can go to 128 frames (2.66 ms at 48 kHz) on the inbox HDAudio driver.
- **PipeWire** defaults to a 1024-frame quantum at 48 kHz (21.3 ms), with min 32 and max 8192. Clients may ask for less.
- **Web Audio** exposes `baseLatency` (Safari 14.1+) but `outputLatency` only from Safari 18.4 and Chrome 102.
- **No sourced numbers** were found for CoreAudio defaults or for SteamOS's shipped PipeWire config.

### Cited Findings
- **Windows engine and default buffer:**
  - Before Windows 10, engine latency was "~12 ms for applications that use floating point data and ~6 ms for applications that use integer data". In Windows 10 and later it is "1.3 ms for all applications".
  - "by default all applications in Windows 10 and later will use 10-ms buffers".
  - "The inbox HDAudio driver has been updated to support buffer sizes between 128 samples (2.66ms@48kHz) and 480 samples (10ms@48kHz)."
  - `IAudioClient3` (`GetSharedModeEnginePeriod`, `InitializeSharedAudioStream`) enables small shared-mode periods, and small buffers need updated drivers.
  - If one app requests small buffers, "all applications that use the same endpoint and mode will automatically switch to that small buffer size". `AUDCLNT_E_ENGINE_PERIODICITY_LOCKED` is returned if the engine already runs at another period.
  - Exclusive mode bypasses the engine but locks other apps out of the endpoint.
  - Microsoft recommends the Real-Time Work Queue API, or MMCSS "Audio"/"Pro Audio" tagging, for audio threads.
  - Low latency raises power use.
  - Page dated 2024-12-13, updated 2025-03-26.

  — [Microsoft Learn: Low Latency Audio](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/low-latency-audio)
- **Windows community measurements (search snippets):** about 2.67 ms at 48 kHz via IAudioClient3 (JUCE issue). Cubeb disabled IAudioClient3 for capture because of glitches. — [JUCE issue #560](https://github.com/juce-framework/JUCE/issues/560), [PortAudio issue #385](https://github.com/PortAudio/portaudio/issues/385). Not opened; not confirmed.
- **PipeWire defaults:** `default.clock.rate = 48000`, `default.clock.quantum = 1024`, `default.clock.min-quantum = 32`, `default.clock.max-quantum = 8192`, `default.clock.allowed-rates = [ ]`. The quantum is the "Default quantum used when no client specifies one". — [PipeWire docs: pipewire.conf(5)](https://docs.pipewire.org/page_man_pipewire_conf_5.html)
- **Linux crackling under game load (community, not official):** small quantums can underrun. The common fix is raising `default.clock.min-quantum` (for example to 512) or `PULSE_LATENCY_MSEC`. No source confirms SteamOS's shipped values. — [CachyOS forum](https://discuss.cachyos.org/t/crackling-audio-in-steam-games/5459/5), [Arch BBS](https://bbs.archlinux.org/viewtopic.php?id=295765) (search snippets). Not confirmed.
- **cpal timestamps:** CoreAudio timestamps "include device latency and safety offset". WASAPI "Timestamps include pipeline latency". — [cpal CHANGELOG](https://raw.githubusercontent.com/RustAudio/cpal/master/CHANGELOG.md)
- **Web Audio latency properties:**

  | Property | Chrome | Firefox | Safari / iOS |
  |---|---|---|---|
  | `baseLatency` | 58 | 70 | 14.1 |
  | `outputLatency` | 102 | 70 | **18.4** |
  | `getOutputTimestamp()` | 57 | 70 | 14.1 |
  | `latencyHint` constructor option | 58 | not supported | 14.1 |
  | `renderSizeHint` | 153 | — | — |
  | `setSinkId` | 110 | — | — |

  Before Chrome 66, each tab was limited to 6 AudioContexts. — [MDN BCD AudioContext.json](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioContext.json)
- **`outputLatency` definition:** it estimates the time from handing a buffer to the host audio subsystem until the first sample reaches the output device, and it "varies by platform and hardware". — [MDN AudioContext.outputLatency](https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/outputLatency)

### Inferences
- Inference: on iOS 15–18.3, total latency cannot be read from the API (`outputLatency` is missing). Audio/visual sync code must treat it as unknown, or use `getOutputTimestamp()`, which Safari has had since 14.1.
- Inference: a cpal output with the default 2048-frame web buffer adds at least about 43 ms (one buffer of lead) plus `baseLatency` before the first sample. Native defaults are about 10 ms on Windows and about 21 ms on default PipeWire.

### Gaps
- **CoreAudio default IO buffer size and typical macOS latency:** no Apple doc opened. Not confirmed.
- **SteamOS's shipped PipeWire `quantum`/`min-quantum`**, and whether Steam Deck games go through pipewire-pulse or pipewire-alsa: not confirmed. No Valve source was found.
- **Measured `baseLatency`/`outputLatency` values on Chrome and Safari** (for example `"interactive"` hint values): no source found.
- **WASAPI exclusive-mode minimum period numbers:** the Microsoft page gives no specific value.

## 5. Audio file formats and decoding in Rust for both targets

### Takeaway
- **symphonia 0.6.1** (2026-08-13) is the actively maintained pure-Rust decoder.
- **lewton** (Vorbis) is stale at 0.10.2 (2021).
- **Opus** has a new pure-Rust `opus-decoder` (0.1.1, 2026-03) and libopus bindings `opus` (0.4.0, 2026-08).
- **The browser's `decodeAudioData`** is not a portable path for Ogg on iOS before 18.4. Decoding in Rust gives identical behavior on both targets.

### Cited Findings
- **Rust decoder crates (crates.io, latest stable and date):**

  | Crate | Version | Date | Description |
  |---|---|---|---|
  | symphonia | 0.6.1 | 2026-08-13 | "Pure Rust media container and audio decoding library" |
  | lewton | 0.10.2 | 2021-01-20 | "Pure Rust vorbis decoder" |
  | ogg | 0.9.2 | 2025-01-12 | "Ogg container decoder and encoder written in pure Rust" |
  | opus-decoder | 0.1.1 | 2026-03-12 | "Pure-Rust Opus decoder — RFC 8251 conformant, no unsafe, no FFI" |
  | opus | 0.4.0 | 2026-08-23 | "Safe Rust bindings for libopus" |
  | audiopus | 0.2.0 | 2021-04-22 | libopus binding |
  | magnum-opus | 0.3.2 | 2020-06-06 | libopus bindings |

  — crates.io API: [symphonia](https://crates.io/api/v1/crates/symphonia), [lewton](https://crates.io/api/v1/crates/lewton), [ogg](https://crates.io/api/v1/crates/ogg), [opus-decoder](https://crates.io/api/v1/crates/opus-decoder), [opus](https://crates.io/api/v1/crates/opus), [audiopus](https://crates.io/api/v1/crates/audiopus), [magnum-opus](https://crates.io/api/v1/crates/magnum-opus)
- **Browser formats:** Ogg Vorbis and Opus in Ogg are fully supported in Safari only from 18.4. — [caniuse: Ogg Vorbis](https://caniuse.com/ogg-vorbis), [caniuse: Opus](https://caniuse.com/opus), [WebKit Safari 18.4](https://webkit.org/blog/16574/webkit-features-in-safari-18-4/)
- **Godot's web sample path** accepts WAV, Ogg Vorbis and MP3 static streams. — [Godot: Web Export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)

### Inferences
- Inference: `libopus` bindings (`opus`, `audiopus`) need a C toolchain. On wasm32-unknown-unknown that would be a new build step, which needs approval under CLAUDE.md rule 4. Pure-Rust options (symphonia for Vorbis/MP3/FLAC/WAV, `opus-decoder` for Opus) avoid this.
- Judgment: Ogg Vorbis decoded in Rust is the lowest-risk single format across all targets, including iOS 15. Opus gives better quality per byte, but its pure-Rust decoder is young (0.1.x).
- Inference: symphonia is the obvious candidate for multi-format decoding.

### Gaps
- **symphonia's codec list per feature flag:** the docs were not opened, so whether 0.6 includes Opus is not confirmed.
- **wasm binary size of symphonia vs lewton:** not measured or sourced.
- **Vorbis vs Opus bitrate/quality comparisons:** no source opened this session.
- **`opus-decoder` maturity** (users, fuzzing): not confirmed beyond the crate description.
