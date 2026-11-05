# Threaded WebAssembly for the ECS

Research for ECS Phase 1 step 8 (`DECISIONS.md`, "ECS on the web"), by a research agent on Nov 4, 2026, from pages it opened. It reports what the sources say and recommends nothing. A decision these force goes to the owner at step 8.

## Findings

1. **Build: nightly plus build-std is still required.**
    - `build-std` is listed as unstable: https://doc.rust-lang.org/cargo/reference/unstable.html#build-std. Tracking issue #77839 is open and says there is no dedicated atomics target: https://github.com/rust-lang/rust/issues/77839.
    - Flags, from wasm-bindgen's example build script (https://raw.githubusercontent.com/wasm-bindgen/wasm-bindgen/main/examples/raytrace-parallel/package.json): `-Zbuild-std=std,panic_abort -Ctarget-feature=+atomics -Clink-args=--shared-memory --max-memory=1073741824 --import-memory --export=__heap_base --export=__wasm_init_tls --export=__tls_size --export=__tls_align --export=__tls_base`.
    - The linker flags became explicit in https://github.com/rust-lang/rust/pull/147225. The wasm-bindgen guide page omits them, so it is stale.
    - `+bulk-memory` and `+mutable-globals` are on by default, and `std::thread::spawn` panics: https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html.
    - Workers come from JavaScript. The main thread posts its memory to them, `__wbindgen_thread_destroy` frees stack and TLS, and the target must be `web` or `no-modules`: https://wasm-bindgen.github.io/wasm-bindgen/examples/raytrace.html.
    - `wasm32-wasip1-threads` assumes a WASI host: https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip1-threads.html.
2. **Pages that aren't cross-origin isolated: the binary loads, but memory can't be shared, so there are no workers.**
    - `WebAssembly.Memory` still yields a shared instance, but `postMessage` throws (MDN): https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/SharedArrayBuffer.
    - The agent's own local probe (Chrome 156 and Firefox, headless, with a hand-made module) agreed: the module instantiated un-isolated and `postMessage` threw `DataCloneError`. With headers, a worker received the memory.
    - Two builds are a convention, not forced in those browsers. wasm-bindgen-rayon advises two builds plus feature detection: https://docs.rs/wasm-bindgen-rayon/latest/wasm_bindgen_rayon/.
    - Detection: `crossOriginIsolated` (MDN above), or https://raw.githubusercontent.com/GoogleChromeLabs/wasm-feature-detect/main/src/detectors/threads/index.js.
3. **Headers and blocking.**
    - COOP `same-origin`; COEP `require-corp` or `credentialless`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Cross-Origin-Embedder-Policy.
    - Safari has supported `require-corp` since 15.2: https://webkit.org/blog/12140/new-webkit-features-in-safari-15-2/. `credentialless` is unsupported on Safari and iOS through 27.2: https://caniuse.com/mdn-http_headers_cross-origin-embedder-policy_credentialless.
    - `Atomics.wait` throws on the main thread: https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Atomics/wait. `waitAsync` works there but doesn't block: https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Atomics/waitAsync.
    - Wasm on the main thread "can't do so much as acquire a mutex", and busy workers can't receive JavaScript events (the wasm-bindgen page above). Emscripten busy-waits on the main thread, which can freeze the tab, and new workers need an event-loop yield or a pre-created pool: https://emscripten.org/docs/porting/pthreads.html.
4. **itch.io: yes, with a "SharedArrayBuffer support" checkbox** under Embed Options > Frame Options: https://itch.io/t/2025776/sharedarraybuffer-enabled.
    - From a staff post in that thread: CDN files get `require-corp`, HTML files get COOP, and the game page gets `credentialless`.
    - Limits, same thread: other iframes on the page break, and Safari needs a popup because it lacks the headers itch uses (a reply about three years old).
    - The docs page omits the setting. It gives ZIP limits of 1,000 files, 500 MB extracted and 200 MB per file: https://itch.io/docs/creators/html5.
5. **wgpu: with atomics, wgpu types are not `Send` or `Sync`.**
    - The fragile feature applies only without atomics: https://docs.rs/wgpu/latest/wgpu/ (30.0.1) and https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-types/src/send_sync.rs.
    - A maintainer: "no way to send webgpu objects (or webgl objects) across threads" (2023): https://github.com/gfx-rs/wgpu/issues/2652.
    - GPU access works from the main thread or a dedicated worker: https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu/src/backend/webgpu.rs.
    - Bevy wraps handles in SendWrapper, which panics off the wgpu thread: https://docs.rs/crate/bevy_render/latest/source/src/renderer/wgpu_wrapper.rs.
    - Both specs accept shared views: https://www.w3.org/TR/webgpu/ and https://registry.khronos.org/webgl/specs/latest/2.0/.
    - No issue was found reporting failures from the canvas-owning thread.
6. **Memory.**
    - Shared memories must declare a maximum, which may be reserved up front. Allocation failure throws `RangeError`: https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/Memory/Memory.
    - The example's 1 GiB maximum is only a flag, set with `--max-memory`.
    - iOS 16.4 failed with a 2 GiB shared maximum (the bug is still NEW): https://bugs.webkit.org/show_bug.cgi?id=255103. 256 MB worked on iOS in 2022: https://github.com/godotengine/godot/issues/70621.
    - Safari 27.2 on macOS showed no dependence on the maximum, and iOS was not measured: https://github.com/aletheia-works/formicarium/pull/237.
    - Spawned thread stacks default to 2 MB: https://raw.githubusercontent.com/wasm-bindgen/wasm-bindgen/main/CHANGELOG.md.
    - Emscripten calls pthreads plus memory growth "especially tricky" (page above).

## Not confirmed

- Any stable route in Rust 1.99.1 (none found), and whether `nightly-2026-11-01` builds this.
- Whether the build-std RFC was accepted; the roadmap page returned 404.
- Safari 26 behavior: un-isolated shared instantiation, and `require-corp` tested on 26 specifically.
- Whether wasm-bindgen's generated glue runs a shared-memory binary un-isolated. The probe used a hand-made module.
- Whether itch's Safari popup yields isolation, and whether it works on iOS.
- wgpu with atomics end-to-end on Safari 26.
- The largest shared maximum iOS 26 accepts, and how it relates to this engine's 300 MB figure.
