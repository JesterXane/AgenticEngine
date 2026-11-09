# Research prototype 10: the audio worklet on a real iPhone

**Throwaway.** It decides the web output path for M3 audio part A (`DECISIONS.md`, 2026-11-09, "Track G, M3 audio part A"): a second small wasm module running inside an AudioWorklet, with no wasm-bindgen and no shared memory. If it fails on the iPhone, the decided fallback is cpal's main-thread web output. The production worklet path and its xtask build step wait for this result.

What it runs: the real `engine-audio` graph (a 440 Hz sine at -12 dB on a bus), built for `wasm32-unknown-unknown` with raw `extern "C"` exports and no imports. The page makes the `AudioContext` at startup (suspended), compiles the wasm on the main thread, posts the compiled module to the worklet, and resumes the context from its own gesture listeners. `?mode=bytes` posts the bytes instead and compiles them inside the worklet, in case posting a module fails on Safari (WebKit bug 220038 was fixed in Nov 2022; whether that fix has shipped is not confirmed).

## Build (Windows, PowerShell, from this folder)

```powershell
cargo build --release --lib --target wasm32-unknown-unknown --target-dir ..\..\target\p10
Copy-Item ..\..\target\p10\wasm32-unknown-unknown\release\p10_audio_worklet.wasm www\
# The hash the phone should show, for the sample rate the page reports (usually 48000):
cargo run --release --bin reference --target-dir ..\..\target\p10 -- 48000
Compress-Archive -Path www\* -DestinationPath p10-audio-worklet.zip -Force
```

## Try it on the desktop first (optional)

Serve `www\` on localhost, which counts as a secure context: for example `python -m http.server 8000 --directory www`, then open `http://localhost:8000` in Chrome and click the page. The log should say `worklet ready: true ... via module`, and the tone should play.

## Run it on the iPhone 15

AudioWorklet needs HTTPS, so use itch.io, which is also where the game ships (inside its iframe):

1. On itch.io, create a new project: Kind of project **HTML**, upload `p10-audio-worklet.zip`, tick **This file will be played in the browser**, and leave visibility at **Draft** (or Restricted).
2. Open the project page on the iPhone 15 in Safari (logged in to itch.io, or through the draft's secret link). Add `?mode=bytes` only for check 1's fallback; itch.io may not pass a query string into the frame, in which case note that and skip it.
3. Work through the checks below and note each result. A screenshot of the page after each check helps: the log at the bottom keeps the timeline.

| # | Check | Result |
| --- | --- | --- |
| 0 | iOS version (Settings, General, About) | |
| 1 | The log shows `worklet ready: true ... via module` (if not, the error line, and whether `?mode=bytes` works) | |
| 2 | The first tap inside the game frame starts the tone; which `resume (...)` line resolved it | |
| 3 | Did itch.io's own "launch" tap (if shown) unlock audio by itself, before any tap inside the frame? | |
| 4 | Silent switch **on**, session `auto`: tone muted? Then pick `playback`: tone audible? | |
| 5 | Music playing in another app, then pick `playback`: does the other app stop? | |
| 6 | **Stall the main thread 500 ms** while the tone plays: any gap or click? | |
| 7 | Lock the phone for 10 s and unlock: does the tone come back? Any `has not answered after 2 s` line? | |
| 8 | An interruption (a Siri request, an alarm or a call): does the state show `interrupted`, and does a tap bring it back? | |
| 9 | The hash on the page, and the sample rate; compare with `reference` run at that rate | |
| 10 | Base latency and output latency shown | |
| 11 | The 220, 440 and 880 Hz buttons change the tone without a click | |

The same steps on the Galaxy S24 in Chrome are useful but not required for the decision.

## What the result decides

- Checks 1, 2, 6 and 7 pass: build the worklet path (part A's step 8) as designed, posting the compiled module, or the bytes if only `?mode=bytes` worked.
- The worklet can't run the module on iOS 26 Safari: the fallback, cpal's main-thread web output.
- Checks 3 to 5, 8 and 10 feed the unlock, session and latency settings, which are already decided as settings; the results go in the demo document.

## The native half

Prototype 10 also asks for a cpal callback natively. That is `engine/host/tests/audio_device.rs`: it plays a quiet tone for 1 s on the default device and checks the frame count against the rate (`cargo test -p engine-host --test audio_device`, when the owner says to run tests).
