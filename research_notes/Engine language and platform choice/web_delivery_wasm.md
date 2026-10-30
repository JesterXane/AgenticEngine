# Web delivery of 2D/2.5D games: WebAssembly toolchains vs JS/TS engines (as of 2026-10-30)

Scope: shipping the same game to itch.io HTML5 and Steam, minimum browser iOS Safari 15.0. Every bullet in "Cited Findings" comes from a page opened during this research (2026-10-30). Items marked **Judgment** are my own inference. Items marked **not confirmed** could not be verified from an opened page.

Key version anchors for iOS Safari 15.0, used throughout (all from MDN browser-compat-data or webassembly.org features.json, opened 2026-10-30):
- WebGL2: Safari 15. SharedArrayBuffer: 15.2. COEP header: 15.2. COEP `credentialless`: not supported in any Safari version.
- Wasm bulk memory, reference types, BigInt integration, non-trapping float-to-int: 15. Wasm threads/atomics: 14.1. Wasm exception handling (legacy): 15.2. Wasm SIMD: 16.4.
- AudioWorklet: 14.1. OffscreenCanvas: 16.4 (2D context); WebGL/WebGL2 in OffscreenCanvas: 17. WebGPU: 26.

---

## 1. WebAssembly toolchains (Emscripten, Rust, Zig/Odin, .NET/Blazor, Haxe/Heaps): what runs on iOS Safari 15.0?

### Takeaway
Emscripten's default output still targets Safari 15.0 (MIN_SAFARI_VERSION default 150000), so a plain C/C++ (or Zig-via-Emscripten) build runs on iOS 15.0. The features that break 15.0/15.1 are threads (SharedArrayBuffer needs 15.2 plus COOP/COEP), native Wasm exceptions (15.2), and SIMD (16.4). .NET WebAssembly turns SIMD and exception handling on by default, so it needs flags to reach 15.x. The Rust wasm-bindgen toolchain survived the 2025 rustwasm org shutdown: it moved to a new org, and wasm-pack moved to a personal maintainer.

### Cited Findings
**Wasm feature support by Safari version** (Chrome / Firefox / Safari), per [webassembly.org features.json](https://raw.githubusercontent.com/WebAssembly/website/main/features.json):
- threads 74 / 79 / **14.1**; SIMD 91 / 89 / **16.4**; relaxed SIMD 114 / 145 / behind a JSC flag only.
- exceptions (legacy) 95 / 100 / **15.2**; exceptions final (exnref) 137 / 131 / **18.4**.
- GC 119 / 120 / **18.2**; tail calls 112 / 121 / **18.2**; typed function references 119 / 120 / **18**.
- bulk memory 75 / 79 / **15**; reference types 96 / 79 / **15**; BigInt integration 85 / 78 / **15**; saturated float-to-int 75 / 64 / **15**.
- sign extensions 74 / 62 / **14.1**; multi-value 85 / 78 / **13.1**; extended-const 17.4.
- memory64: Safari behind a flag (Safari Technology Preview 251); JS string builtins 26.2; JSPI 27; multi-memory not listed for Safari.

**SharedArrayBuffer** (needed for Wasm threads): Safari 15.2, Chrome 68, Chrome Android 89, Firefox 79 — [MDN BCD SharedArrayBuffer](https://raw.githubusercontent.com/mdn/browser-compat-data/main/javascript/builtins/SharedArrayBuffer.json).

**Emscripten (C/C++)**
- `MIN_SAFARI_VERSION` defaults to 150000 (Safari 15.0), which is also the lowest supported value ("released on 2021-09-20"). The encoding is MMmmVV. Emscripten "is unable to produce code that would work in iOS 9.3.5 and older." — [Emscripten settings reference](https://emscripten.org/docs/tools_reference/settings_reference.html)
- Other defaults from the same page: `MAXIMUM_MEMORY` 2147483648 (2 GB); `ALLOW_MEMORY_GROWTH` false; `INITIAL_MEMORY` -1 (computed); `WASM_BIGINT` true (deprecated setting); `WASM_LEGACY_EXCEPTIONS` true; `DISABLE_EXCEPTION_CATCHING` 1; `SUPPORT_LONGJMP` true. — [Emscripten settings reference](https://emscripten.org/docs/tools_reference/settings_reference.html)
- Pthreads require SharedArrayBuffer and therefore COOP/COEP. Threaded and non-threaded builds are separate binaries chosen at build time (`-pthread`). — [Emscripten pthreads](https://emscripten.org/docs/porting/pthreads.html)
- `-sPTHREAD_POOL_SIZE` pre-creates workers, because `pthread_create()` cannot start a worker synchronously. — [Emscripten pthreads](https://emscripten.org/docs/porting/pthreads.html)
- `Atomics.wait` is not allowed on the main thread, so `pthread_join`, `usleep` and `pthread_mutex_lock` busy-wait there, and can deadlock with proxied work. `-sPROXY_TO_PTHREAD` moves `main()` to a worker. — [Emscripten pthreads](https://emscripten.org/docs/porting/pthreads.html)
- Combining pthreads with memory growth is described as "tricky": JS access to Wasm memory can be slow, and stale views can occur. `dlmalloc` has a global lock, and `mimalloc` scales better at a cost in size and memory. — [Emscripten pthreads](https://emscripten.org/docs/porting/pthreads.html)

**Rust (wasm32-unknown-unknown, wasm-bindgen, wasm-pack)**
- The Rust and WebAssembly Working Group was archived in 2024. A 2025-07-21 post announced that the rustwasm GitHub org would be archived in September 2025. — [Inside Rust blog, "Sunsetting the rustwasm GitHub org"](https://blog.rust-lang.org/inside-rust/2025/07/21/sunsetting-the-rustwasm-github-org/)
- wasm-bindgen moved to a new, neutral `wasm-bindgen` org with new maintainers ("a critical mass of new maintainers has already been reached"). Other repos (wasm-pack, gloo, twiggy, walrus, weedle) were to be archived in place or transferred to willing maintainers. No replacement projects are named, and the post recommends forking. — [Inside Rust blog](https://blog.rust-lang.org/inside-rust/2025/07/21/sunsetting-the-rustwasm-github-org/)
- A users.rust-lang.org thread (August 2025) quotes the announcement: "Neither wasm-bindgen, web-sys, wasm-pack nor gloo are going to be deprecated as part of the sunset." It links wasm-bindgen at github.com/wasm-bindgen/wasm-bindgen, with web-sys still inside that repo, and wasm-pack at github.com/drager/wasm-pack. — [Rust users forum, "Future of Rust WASM"](https://users.rust-lang.org/t/future-of-rust-wasm/133089)
- Bevy's own build instructions use `rustup target add wasm32-unknown-unknown`, `cargo install wasm-bindgen-cli` and `wasm-opt`, not wasm-pack. — [Bevy examples README](https://raw.githubusercontent.com/bevyengine/bevy/main/examples/README.md)

**Zig and Odin**
- sokol-zig builds for the web with `-Dtarget=wasm32-emscripten`. `zig build install-emsdk` installs a local Emscripten SDK into `./zig-pkg`. The Zig stdlib has "limited support" for wasm32-emscripten (`std.fs` calls will likely fail to compile). The sample enables WebGL2. Requires Zig 0.16.0 or later. — [sokol-zig README](https://github.com/floooh/sokol-zig)
- Odin's wasm targets are `freestanding`, `wasi`, `js` (Odin's own JS wrapper) and `orca`, on `wasm32` and `wasm64p32` (32-bit pointers, 64-bit int). `freestanding_wasm32` has no default allocator, while `js_wasm32` has a browser-API allocator. Maintainer gingerBill, 2025-05-20: "We are never going to support Emscripten." — [Odin forum, "So many different wasm build targets"](https://forum.odin-lang.org/t/so-many-different-wasm-build-targets/790)

**.NET / Blazor WebAssembly**
- The .NET WebAssembly build tools are based on Emscripten. Without AOT, apps run on an IL interpreter with partial JIT (the "Jiterpreter"). AOT-compiled apps are "about twice the size" of IL builds, because managed DLLs are still shipped for reflection metadata. — [Microsoft Learn, Blazor WebAssembly build tools and AOT](https://learn.microsoft.com/en-us/aspnet/core/blazor/webassembly-build-tools-and-aot) (page updated 2026-10-13, default moniker .NET 10)
- Wasm SIMD and exception handling are enabled by default. Disable them with `<WasmEnableSIMD>false</WasmEnableSIMD>` and `<WasmEnableExceptionHandling>false</WasmEnableExceptionHandling>`. Multithreading is "an experiment", off by default (`<WasmEnableThreads>`), requires COOP/COEP, and limits JS interop to the main thread. — [dotnet/runtime wasm features.md](https://raw.githubusercontent.com/dotnet/runtime/main/src/mono/wasm/features.md)
- The default maximum memory is 2,147,483,648 bytes, which iOS Safari "may refuse to grant". Lower it with `EmccMaximumHeapSize`. All iOS browsers use the Safari engine. — [dotnet/runtime wasm features.md](https://raw.githubusercontent.com/dotnet/runtime/main/src/mono/wasm/features.md); [Microsoft Learn, Blazor WebAssembly runtime performance](https://learn.microsoft.com/en-us/aspnet/core/blazor/performance/webassembly-runtime-performance)
- The `dotnet.wasm` runtime is "one of the largest parts" of the download. Runtime relinking (automatic on Release publish with wasm-tools) trims it, with "dramatic" gains when globalization is disabled. — [Microsoft Learn, runtime performance](https://learn.microsoft.com/en-us/aspnet/core/blazor/performance/webassembly-runtime-performance)

**Haxe / Heaps**
- Heaps renderer targets (2020-04-06 post): HashLink with DX11, HashLink with OpenGL/SDL2, HashLink/C for Switch (NVN), PS4 (GNM) and Xbox One, and **JavaScript with WebGL2**. The post says the JS target is "mainly used for tools"; no Shiro game is described as shipping in a browser. — [haxe.org, Shiro Games technology stack](https://haxe.org/blog/shirogames-stack/)

### Inferences
- **Judgment:** To support iOS 15.0–15.1, a Wasm build must be single-threaded, must not use native Wasm EH (use Emscripten's JS-based exceptions or no exceptions), and must not use SIMD. Builds that ship SIMD or `-fwasm-exceptions` need a second, fallback binary or a raised floor (15.2 for EH and threads, 16.4 for SIMD).
- **Judgment:** Wasm GC languages (Kotlin/Wasm, Dart, the Wasm-GC paths) need Safari 18.2, so they are ruled out for a 15.0 floor.
- **Judgment:** Rust on the web is still viable in 2026 (wasm-bindgen is actively maintained). wasm-pack is the weakest link, and Bevy's docs already avoid it.

### Gaps
- No opened page says whether Godot 4.x's official web templates use Wasm SIMD or native EH. That decides whether stock Godot 4 runs on iOS 15.0/15.1 (**not confirmed**).
- Whether drager/wasm-pack is actively released in 2026: a crates mirror snippet suggested 0.14.0 in January 2026, but no primary page was opened (**not confirmed**).
- No opened source covers .NET 10 Blazor minimum Safari version or FNA's web path.

---

## 2. Engine web exports as of 2026 (Unity, Godot, Defold, Bevy, Raylib/SDL3/Sokol, MonoGame/FNA)

### Takeaway
Unity 6 officially supports iOS Safari 15+ and Android Chrome. Its "WebAssembly 2023" mode, however, requires Safari 16.4, and that mode is being made mandatory in Unity 7.0. Unity's WebGPU path went from experimental (6.1) to reportedly supported but off by default (6.6). Godot 4.x's web export is single-threaded by default, WebGL2-only (Compatibility renderer) and GDScript-only (C# cannot export to web). It uses Web Audio "Sample" playback by default. Defold ships both threaded and non-threaded Wasm and auto-selects between them. Bevy is WebGL2 by default, with WebGPU experimental. MonoGame has no official web target; KNI is the community fork that has one.

### Cited Findings
**Unity (6.x)**
- Web requirements: a WebGL 2–capable browser, HTML5-compliant, and "64-bit and supports WebAssembly". Mobile support table: "iOS Safari 15 and newer" and "Chrome 58 and newer" on Android. "Apple Safari doesn't support WebGL 2 in versions before Safari 15." "Apple Safari doesn't support IndexedDB for content running in an iFrame." — [Unity 6.3 Manual, Web browser compatibility](https://docs.unity.com/en-us/engine/6000.3/manual/platform-specific/webgl/intro/browsercompatibility)
- Unity 6 (announced 2024-10-16): "Android and iOS browser support has arrived With Unity 6". Emscripten was updated to 3.1.38. "WebAssembly 2023" (SIMD, BigInt, native exceptions) supports up to a 4 GB heap. Mobile browsers have lower memory limits. WebGPU was then "not recommended for production". — [Unity Discussions, "Unity 6 updates for platforms"](https://discussions.unity.com/t/unity-6-updates-for-platforms/1529798)
- `PlayerSettings.WebGL.wasm2023` adds sign-ext, non-trapping fp-to-int, bulk memory, BigInt, WebAssembly.Table, native exceptions and SIMD. It "Requires Chrome ≥ 91 (May 2021), Firefox ≥ 89 (June 2021) or Safari ≥ 16.4 (March 2023)." When disabled, Unity targets Wasm MVP. — [Unity 6.2 Scripting API, PlayerSettings.WebGL.wasm2023](https://docs.unity3d.com/6000.2/Documentation/ScriptReference/PlayerSettings.WebGL-wasm2023.html). A search result snippet said the Unity 7.0 alpha page deprecates turning it off; I did not open that page (**not confirmed**).
- Threading: "Managed (C#) threads aren't supported due to the lack of a multithreaded garbage collection feature in WebAssembly." There is experimental "Native C/C++ Multithreading", which requires COOP same-origin, COEP require-corp and CORP cross-origin. The GC runs once per frame at frame end. The audio backend is Web Audio and "only supports the basic audio functionality". There is no `System.Net` socket support. — [Unity 6.3 Manual, Web technical limitations](https://docs.unity.com/en-us/engine/6000.3/manual/platform-specific/webgl/intro/technical-overview)
- WebGPU: public experimental access in Unity 6000.1 (announced 2024-12-19). Fully supported browsers then were Chrome/Edge on Windows, Chrome on macOS and Chrome on Android. — [Unity Discussions, "Public access to WebGPU (experimental) in Unity 6.1"](https://discussions.unity.com/t/public-access-to-webgpu-experimental-in-unity-6-1/1572462)
- WebGPU limits (Unity 6.6 manual): no async compute, dynamic resolution or cubemap arrays; no synchronous GPU readback (use `AsyncGPUReadback`); "some texture formats and other extensions aren't available on Safari or Firefox"; automatic fallback to WebGPU compatibility mode. This page does not state whether WebGPU is experimental. — [Unity 6.6 Manual, WebGPU limitations](https://docs.unity.com/en-us/engine/6000.6/manual/platform-specific/webgl/develop/graphics/web-gpu/limitations)
- That Unity 6.6 (2026-09) makes WebGPU "fully supported" but not default comes only from a secondary source (Cinevva) seen in search results, which I did not open (**not confirmed**).
- Empty-build sizes (Aras Pranckevičius, Unity 6.0.23, October 2024, Brotli):
  - Default 3D URP template: 10.7 MB (3.7 MB data, 6.9 MB code).
  - 2D Built-in template: 7.7 MB.
  - With stripping, exceptions off and shader stripping: 4.8 MB.
  - Without Input System and UI: 2.3 MB.
  - "Disk size with LTO": 2.0 MB (1.5 MB code).
  - From the comments: a new 2D built-in project at about 5 MB (October 2025), and Defold at about 817 KB with features excluded.
  — [aras-p gist](https://gist.github.com/aras-p/740c2d4f9977ce92b7de72b1394dd365)

**Godot 4.x** (docs page labeled Godot 4.7 stable)
- Requires WebAssembly and WebGL 2.0. Only the Compatibility renderer works; Forward+ and Mobile do not, and "WebGPU is not yet supported". Safari has WebGL 2.0 issues, so Chromium or Firefox is recommended. — [Godot docs, Exporting for the Web](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- Since 4.3, single-threaded export is the default and preferred option. It has broader compatibility with itch.io, Poki and CrazyGames and "works well on macOS and iOS". The cost is no threads and lower performance. A threaded build needs COOP/COEP, or the PWA service-worker option, otherwise "the project will not run". — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- "Godot 4 projects written in C# cannot currently be exported to the web" (the docs recommend Godot 3 for that). GDExtensions must be compiled for web and require cross-origin isolation. — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- Audio: the default since 4.3 is Sample playback via Web Audio (low latency, no threads needed). It has no AudioEffects, reverb/doppler or procedural audio, and positional audio "may be unreliable". Stream mode gives the full feature set at higher latency, "especially without threads". — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- Sample playback was reinstated because single-threaded audio is tied to frame rate: frame drops starve the buffer and garble audio. Only WAV, Ogg Vorbis and MP3 can be samples. Apple devices "had long-known problems" with Godot web exports that disappear in single-threaded builds. itch.io's option depends on `coep:credentialless`, which Safari and Firefox Android don't support. The 4.3 `.wasm` is about 40 MB uncompressed and about 5 MB Brotli. The Platformer 2D demo can make Safari reload with a "significant memory" warning. — [Godot blog, "Web export in 4.3" (2024-05-15)](https://godotengine.org/article/progress-report-web-export-in-4-3/)
- Other limits: Gzip cuts the Wasm to about a quarter of its size, and itch.io and GitLab Pages don't compress on the fly. Persistence relies on IndexedDB, which fails in private browsing. The browser pauses inactive tabs. Fullscreen and pointer lock must be requested inside input callbacks. — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html). itch.io's own docs say it auto-gzips uploaded wasm/js/pck files; see section 3.

**Defold**
- WebGL 2 is the default (`graphics.webgl_version_hint` can request WebGL 1). There are two engine variants, `wasm-web` and `wasm_pthread-web`. If both are bundled, the loader picks pthread when available and otherwise falls back. The default heap is 256 MB, configurable. No WebGPU is mentioned. — [Defold manual, HTML5](https://defold.com/manuals/html5/)
- Size guidance: Poki-style portals expect an initial download of "no larger than 5 MB", Facebook Instant up to about 20 MB, and playable ads 2–5 MB. Physics, GUI, particles, tilemaps and BasisU can be excluded via the App Manifest. — [Defold manual, Optimizing size](https://defold.com/manuals/optimization-size/)

**Bevy (Rust)**
- "Bevy support for WebGPU is being worked on, but is currently experimental". The `webgpu` feature overrides `webgl2`, and WebGPU builds won't run in browsers without WebGPU. — [Bevy examples README](https://raw.githubusercontent.com/bevyengine/bevy/main/examples/README.md)
- Sizes (small 3D project, July 2022):
  - Default profile: 8.5 MB with wasm-opt, 13.0 MB without.
  - opt-level "z" + fat LTO + codegen-units=1: 4.8 MB with wasm-opt.
  - "everything is single threaded, this can lead to stuttering when playing audio in browsers".
  - Audio needs a user gesture.
  — [Bevy examples README](https://raw.githubusercontent.com/bevyengine/bevy/main/examples/README.md)

**Raylib / SDL3 / Sokol via Emscripten**
- raylib web: `-DPLATFORM_WEB`, ES2 by default, or ES3 with `-s MAX_WEBGL_VERSION=2`. ASYNCIFY lets a blocking loop run at "a small performance penalty" but can stutter; the fixed wait is 16 ms in 5.5 and 12 ms in 5.6. The default heap is 16 MB, and `ALLOW_MEMORY_GROWTH` is marked "NOT RECOMMENDED". — [raylib wiki, Working for Web](https://github.com/raysan5/raylib/wiki/Working-for-Web-(HTML5))
- SDL3: use Emscripten 4.0.x. Use `emscripten_set_main_loop` or SDL main callbacks (requestAnimationFrame). Pthreads work, but rendering must stay on the main thread and threaded apps need COOP/COEP. Audio is discarded until a user gesture. The 2D renderer uses GLES2→WebGL, and ES3 is available via WebGL2. "Threaded builds on iOS browsers need `-s MAXIMUM_MEMORY=1gb` or the app may fail to start." — [SDL README-emscripten](https://raw.githubusercontent.com/libsdl-org/SDL/main/docs/README-emscripten.md)
- sokol: sokol_gfx targets GL3.3/GLES3/WebGL2, Metal, D3D11 and WebGPU (Vulkan experimental). sokol_audio on Emscripten uses WebAudio with ScriptProcessorNode. WebGL2 needs `-s USE_WEBGL2=1`. — [sokol README](https://github.com/floooh/sokol)

**MonoGame / KNI / FNA**
- MonoGame issue #8102 ("WebAssembly support", December 2023) was closed "not planned". A contributor said "a Web target is not in the immediate future for MonoGame 3.9" and pointed to KNI. — [MonoGame #8102](https://github.com/MonoGame/MonoGame/issues/8102)
- KNI lists "Web Browsers & WebXR (WebGL)" among its platforms, and the repo has a `Kni.Platform.Blazor.GL.sln`. — [KNI repo](https://github.com/kniEngine/kni)
- FNA web status: no opened source (**not confirmed**).

### Inferences
- **Judgment:** Unity's iOS Safari 15 floor applies to MVP-Wasm builds. If WebAssembly 2023 becomes mandatory (the 7.0 snippet is not confirmed), Unity's real floor rises to Safari 16.4.
- **Judgment:** For a 2D game with an iOS 15.0 floor, the export paths documented to reach it are: Godot single-threaded (subject to the SIMD/EH gap in section 1), Defold's non-threaded variant, Unity MVP, and Emscripten C/C++ (SDL3/sokol/raylib) without pthreads or SIMD.
- **Judgment:** Godot's lack of C# on web is a hard constraint if C# were the engine language.

### Gaps
- No official Unity 6.6 release note confirming WebGPU's "supported" status was opened.
- No Godot 4.5–4.7 web-size figure newer than the 4.3 numbers (about 40 MB raw, 5 MB Brotli).
- No current Bevy web size figures (the README's are from 2022).

---

## 3. Threads, cross-origin isolation, itch.io's SharedArrayBuffer option; SIMD/EH/GC per Safari version

### Takeaway
Wasm threads need SharedArrayBuffer, which needs COOP `same-origin` plus COEP `require-corp` or `credentialless`. Safari supports SAB and COEP only from 15.2, and has never supported `credentialless`. itch.io's opt-in "SharedArrayBuffer support" option moves the game to `html.itch.zone` and sets `credentialless` on the game page. Because Safari lacks that mode, itch.io must open the game in a popup for Safari. Embeds, third-party iframes and cross-origin requests also break. Engines have responded by making single-threaded the default (Godot) or shipping dual builds (Defold).

### Cited Findings
- COEP header: Chrome 83, Firefox 79, Safari 15.2 (iOS mirrors). `credentialless`: Chrome 96, Firefox 119, **Safari not supported**. — [MDN BCD, Cross-Origin-Embedder-Policy](https://raw.githubusercontent.com/mdn/browser-compat-data/main/http/headers/Cross-Origin-Embedder-Policy.json)
- Cross-origin isolation enables SharedArrayBuffer, `performance.measureUserAgentSpecificMemory()` and 5 µs timers (instead of 100 µs). Required headers are `COEP: require-corp` and `COOP: same-origin`; check `self.crossOriginIsolated`. With require-corp, every cross-origin resource needs CORP or CORS, iframes must opt in through the whole chain, and COOP severs `window.opener` links with popups. Desktop Chrome required isolation for SAB from Chrome 92. — [web.dev, "Making your website cross-origin isolated using COOP and COEP"](https://web.dev/articles/coop-coep) (last updated 2022-06-21)
- itch.io (leafo, 2022-04-02):
  - The opt-in "SharedArrayBuffer support" checkbox lives under Embed Options > Frame Options.
  - Games are served from a secondary CDN, `html.itch.zone`, so local-storage saves from the old domain are not expected to carry over.
  - Game HTML gets COOP same-origin, COEP require-corp and CORP cross-origin.
  - The itch.io game page gets COOP same-origin and COEP credentialless.
  - Side effects: cross-domain requests can fail and iframe embeds (e.g. YouTube in comments) don't work.
  - Later admin posts: Firefox no longer needs a popup, but "It's still required for Safari", because Safari does not implement the needed headers. Every iframe on the page must share the security headers.
  - A user reported that the Firefox origin-trial token expired 2023-12-31.
  — [itch.io forum, "Experimental SharedArrayBuffer support"](https://itch.io/t/2025776/experimental-sharedarraybuffer-support)
- itch.io's official HTML5 docs don't mention SharedArrayBuffer. They do state these limits:
  - ZIP only, max 1,000 files, 500 MB extracted total, 200 MB per file, 240-char paths.
  - The CDN auto-gzips uncompressed html/js/css/svg/wasm/wav/glb/pck, and `.br`/`.gz` files are detected.
  - A "Mobile Friendly" flag; on mobile, games always use click-to-launch fullscreen.
  - Absolute paths break because games run in a subdirectory.
  - HTML5 games can only take donations; to sell, the project must be "Downloadable".
  — [itch.io docs, Uploading HTML5 games](https://itch.io/docs/creators/html5)
- Godot's rationale for single-threaded default: isolation restricts calls to other sites, hurting monetization. itch.io's option relies on credentialless, which Safari and Firefox Android lack. Many portals don't let authors set headers. — [Godot blog, Web export in 4.3](https://godotengine.org/article/progress-report-web-export-in-4-3/)
- Godot offers a PWA service-worker workaround that simulates the headers. — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- Defold dual-build fallback (pthread or non-thread), chosen at load. — [Defold manual, HTML5](https://defold.com/manuals/html5/)
- Unity requires COOP, COEP and CORP for its experimental native multithreading. — [Unity technical limitations](https://docs.unity.com/en-us/engine/6000.3/manual/platform-specific/webgl/intro/technical-overview)
- SIMD (16.4), legacy EH (15.2), exnref EH (18.4), GC (18.2) and tail calls (18.2) on Safari: see section 1 — [features.json](https://raw.githubusercontent.com/WebAssembly/website/main/features.json)

### Inferences
- **Judgment:** On itch.io, a threaded Wasm build forces Safari users (all iOS browsers included) into a popup, breaks embedding and third-party content, and does nothing for iOS 15.0/15.1 at all. A design that must run on the iOS 15.0 floor should treat threads as an optional enhancement behind runtime detection (`crossOriginIsolated`) with a single-threaded fallback, as Defold and Godot do.
- **Judgment:** Engine logic that relies on a worker thread for audio mixing or asset decoding needs a main-thread fallback path.

### Gaps
- No primary itch.io statement for 2026 on whether the popup-for-Safari behavior still applies on iOS specifically; the forum only says "Safari".
- The 2023 origin-trial expiry issue was never confirmed resolved in the thread.

---

## 4. Download sizes, startup times, iOS Safari memory limits, audio unlock and latency, WebGL context loss

### Takeaway
Compressed engine payloads range from under 1 MB (Defold stripped) through about 2–5 MB (Unity stripped, Godot 4.3) to about 10.7 MB (Unity default URP). iOS Safari has no documented per-tab memory cap. In practice Wasm pages reliably get about 300 MB–1 GB, and the budget shrinks across reloads. iOS kills the tab outright instead of failing `memory.grow`, and reload loops happen without a `webglcontextlost` event. Audio needs a user gesture on every engine. iOS 16.4+ adds `navigator.audioSession`. Startup time numbers for shipped Wasm games were not found in any primary source.

### Cited Findings
**Sizes**
- Unity 6.0 empty build: 10.7 MB default 3D URP, 7.7 MB 2D built-in, down to 2.0 MB with aggressive stripping (Brotli). Defold stripped: about 817 KB (a comment in the same gist). — [aras-p gist](https://gist.github.com/aras-p/740c2d4f9977ce92b7de72b1394dd365)
- Unity's WebGPU forum thread: a user reported the Oasis demo shrinking from 449 MB to 59 MB. — [Unity Discussions, WebGPU 6.1](https://discussions.unity.com/t/public-access-to-webgpu-experimental-in-unity-6-1/1572462)
- Godot 4.3 `.wasm`: about 40 MB uncompressed, about 5 MB Brotli. — [Godot blog](https://godotengine.org/article/progress-report-web-export-in-4-3/)
- Bevy small 3D project (2022): 4.8–8.5 MB after wasm-opt. — [Bevy examples README](https://raw.githubusercontent.com/bevyengine/bevy/main/examples/README.md)
- Portal guidance: Poki initial download no larger than 5 MB. — [Defold, Optimizing size](https://defold.com/manuals/optimization-size/)

**Startup**
- Safari 26.0 (2025-09-15): WebAssembly "is first evaluated by our new in-place interpreter". Large modules launch faster and use less memory, with unchanged peak throughput. — [WebKit, "WebKit Features in Safari 26.0"](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)
- A wrong `.wasm` MIME type "can prevent some startup optimizations". Serve `application/wasm`. — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html); also [Defold HTML5](https://defold.com/manuals/html5/)

**iOS Safari memory**
- WebKit bug 269777 (2024-02-20), measured on iOS 17.0–17.3 devices with 4–6 GB RAM:
  - First visit allocated about 1 GB before exhaustion; after reloads about 300–500 MB, once only 28 MB.
  - A Redmi Note 10 on Chrome 121 reliably reached 4 GB.
  - The reporter called it a "showstopper" for Unity's 4 GB builds.
  - Resolved as a duplicate of bug 269937.
  — [WebKit bug 269777](https://bugs.webkit.org/show_bug.cgi?id=269777)
- Bug 269937 ("MegaBug: WASM memory, SAB and Gigacage fragmentation") was resolved as a duplicate of 272171 (Gigacage sentinel page). On 2024-05-15 a WebKit engineer said the Gigacage was enlarged for Wasm, and "Enable wasm fast-memory on iOS" (272232) is FIXED. No shipping Safari version was given. A related duplicate (268816) reports 1.88 GB offered on an 8 GB iPad. Comments note that large apps are "killed on iOS without warning" and that Emscripten's geometric growth can trigger watchdog kills. — [WebKit bug 269937](https://bugs.webkit.org/show_bug.cgi?id=269937)
- WebKit bug 300782 (2025-10-15, Safari/iOS 18, status NEW in March 2026): WebGL/texture-heavy pages are terminated under memory pressure and reloaded in a loop ending in "A problem repeatedly occurred". No OOM error reaches JS and no `webglcontextlost` fires first. A WebKit engineer said it "sounds like a bug". — [WebKit bug 300782](https://bugs.webkit.org/show_bug.cgi?id=300782)
- Mitigations documented by toolchains:
  - SDL3: `-s MAXIMUM_MEMORY=1gb` for threaded iOS builds. — [SDL README-emscripten](https://raw.githubusercontent.com/libsdl-org/SDL/main/docs/README-emscripten.md)
  - .NET: lower `EmccMaximumHeapSize` from its 2 GB default for iOS. — [dotnet features.md](https://raw.githubusercontent.com/dotnet/runtime/main/src/mono/wasm/features.md)
  - Defold: 256 MB default heap. — [Defold HTML5](https://defold.com/manuals/html5/)
  - Unity: "Mobile browsers have lower memory limits than desktop." — [Unity 6 platform updates](https://discussions.unity.com/t/unity-6-updates-for-platforms/1529798)

**Audio**
- Audible autoplay is blocked without user interaction. Web Audio `start()` outside a user-input handler is subject to the policy, and `navigator.getAutoplayPolicy("audiocontext")` reports it. — [MDN, Autoplay guide](https://developer.mozilla.org/en-US/docs/Web/Media/Guides/Autoplay)
- Per engine docs:
  - itch.io warns that disabling "Click to Play" may leave audio muted in some browsers. — [itch.io HTML5 docs](https://itch.io/docs/creators/html5)
  - SDL3 discards audio until a gesture. — [SDL README-emscripten](https://raw.githubusercontent.com/libsdl-org/SDL/main/docs/README-emscripten.md)
  - Godot and Bevy both require a user click or tap first. — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html); [Bevy README](https://raw.githubusercontent.com/bevyengine/bevy/main/examples/README.md)
- `AudioSession` / `AudioSession.type`: Safari and iOS 16.4, not in Chrome, Firefox preview only. Values: auto, playback, transient, transient-solo, ambient, play-and-record. — [MDN BCD AudioSession](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioSession.json); [MDN AudioSession.type](https://developer.mozilla.org/en-US/docs/Web/API/AudioSession/type)
- Latency: Godot Sample mode (Web Audio nodes) is "low latency without threads", while Stream mode has "higher latency, especially without threads". — [Godot docs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_for_web.html)
- Bevy single-threaded audio can stutter. — [Bevy README](https://raw.githubusercontent.com/bevyengine/bevy/main/examples/README.md)
- AudioWorklet is available from Safari 14.1. — [MDN BCD AudioWorklet](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioWorklet.json)
- sokol_audio still uses ScriptProcessorNode. — [sokol README](https://github.com/floooh/sokol)

**WebGL context loss**
- WebKit bug 261331 (2023-09-08): "WebGL: context lost." after backgrounding Safari or locking the device, on iPadOS 17 beta, iOS 16.7 and iOS 17.1 beta. It was fixed via 261313 ("[ANGLE] Don't lose Metal-backed contexts for non-fatal errors"), and testing on iOS 17.1 beta 2 was requested. — [WebKit bug 261331](https://bugs.webkit.org/show_bug.cgi?id=261331)
- Phaser 4 restores automatically after WebGL context loss (tab switch or app backgrounded). — [Phaser news, Phaser 4 renderer (2026-04-23)](https://phaser.io/news/2026/04/phaser-4-renderer-faster-cleaner-and-built-for-modern-games)

### Inferences
- **Judgment:** Size the engine's iOS memory budget well under 300–500 MB total (Wasm heap plus GPU textures), cap Wasm maximum memory explicitly instead of relying on growth to 2–4 GB, and expect reloads to give less memory than first visits.
- **Judgment:** Because iOS can kill the tab with no `webglcontextlost` or OOM signal, the engine should autosave frequently. It should also still implement full context-loss/restore handling for the cases where the event does fire.
- **Judgment:** For iOS 15.0 audio, plan on an `AudioContext` resumed inside the first tap handler, with `navigator.audioSession.type` set only when present (16.4+).

### Gaps
- No primary source gives startup-time measurements (time to first frame) for shipped Wasm or JS games.
- No primary source gives measured Web Audio output latency on iOS Safari.
- No primary source covers the iOS ring/silent switch muting Web Audio (MDN's page doesn't mention it; **not confirmed**).
- No Apple-documented per-tab memory limit exists in anything opened.
- Which Safari version shipped the 2024 Gigacage fix is unknown.

---

## 5. JS/TS-native engines (PixiJS v8, Phaser 4, Babylon.js, PlayCanvas, Three.js): renderers and shipped games

### Takeaway
JS engines are WebGL2-first with WebGPU as an option: PixiJS v8 WebGPU is "experimental", Three.js WebGPURenderer falls back to WebGL2, and Babylon has had WebGPU since 5.0. Phaser 4 (April 2026) rebuilt its renderer for WebGL2 with automatic context restore and deprecated Canvas. Commercial games built on custom or JS stacks have shipped on both web and Steam: shapez (JS, web plus Steam), CrossCode (JavaScript reused on consoles, web demo), and Vampire Survivors (Phaser until it moved to Unity in v1.6).

### Cited Findings
**Renderers**
- PixiJS v8 renderers:
  - WebGLRenderer is the default, "Recommended", "Well supported and stable".
  - WebGPURenderer is "Experimental", "feature complete" but with browser inconsistencies, so WebGL is recommended for production.
  - CanvasRenderer is "Coming-soon".
  — [PixiJS v8 guide, Renderers](https://pixijs.com/8.x/guides/components/renderers)
- PixiJS v8 launch (2024-03-05):
  - WebGPU backend added; "WebGPU does not automatically guarantee improved performance over WebGL".
  - Only the selected backend is loaded.
  - Bunnymark with 100k moving sprites: CPU about 50 ms (v7) to about 15 ms (v8); GPU about 9 ms to about 2 ms.
  — [PixiJS blog, v8 launches](https://pixijs.com/blog/pixi-v8-launches)
- Phaser 4 ("out now", 2026-04-23):
  - Ground-up WebGL renderer with a RenderNode architecture and full WebGL2 support.
  - Canvas is "deprecated", and the filters, lighting, SpriteGPULayer and TilemapGPULayer are WebGL-only.
  - Uses 4 vertices per quad instead of 6, and requests fewer texture units, which helps mobile.
  - Automatic context restore.
  - WebGPU is not mentioned.
  — [Phaser news, Phaser 4 renderer](https://phaser.io/news/2026/04/phaser-4-renderer-faster-cleaner-and-built-for-modern-games)
- Three.js `WebGPURenderer` "tries to use a WebGPU backend if the browser supports WebGPU. If not, WebGPURenderer falls backs to a WebGL 2 backend". `forceWebGL: true` forces WebGL 2. — [three.js docs, WebGPURenderer](https://threejs.org/docs/pages/WebGPURenderer.html)
- Babylon.js has had WebGPU since 5.0 (May 2022). Core shaders were rewritten in WGSL in 2024. WebGL and WebGPU are "maintained side by side for the foreseeable future". You opt in with `new WebGPUEngine(canvas)` + `await initAsync()`. — [Babylon.js docs, WebGPU support](https://doc.babylonjs.com/setup/support/webGPU)
- PlayCanvas: no primary source opened. Search snippets from secondary blogs said v2.x is WebGL2-first with WebGPU maturing (**not confirmed**).
- Safari 26.0 release notes say Babylon.js, Three.js, Unity, PlayCanvas and others "all work great in Safari 26.0" with WebGPU. — [WebKit, Safari 26.0 features](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)

**Shipped commercial games**
- shapez (shapez.io): open-source JavaScript (ES5) game on a custom engine derived from YORG.io 3, "Available on web & steam". The repo contains `electron`, `electron_gog` and `electron_wegame` directories. The author would use TypeScript if rewriting. The sequel, shapez 2, is on Steam. — [tobspr-games/shapez.io](https://github.com/tobspr-games/shapez.io)
- CrossCode (Radical Fish Games): Steam early access 2015, full release 2018-09-20, then Switch, PS4 and Xbox One in 2020. "The game's JavaScript code" was reused for console versions. A web demo from the 2015 crowdfunding campaign is still online. — [Wikipedia, CrossCode](https://en.wikipedia.org/wiki/CrossCode)
- Vampire Survivors: development began in 2020 with Phaser; Steam early access in December 2021. In March 2022 the developer planned a move to an "industry-standard" engine "to improve overall performance". The infobox lists Phaser for pre-1.6 and Unity from 1.6. It peaked above 70,000 concurrent Steam players in February 2022. — [Wikipedia, Vampire Survivors](https://en.wikipedia.org/wiki/Vampire_Survivors)
- Heaps (Haxe) games such as Northgard and Evoland ship natively via HashLink. Their JS/WebGL2 target is used mainly for tools. — [haxe.org Shiro stack](https://haxe.org/blog/shirogames-stack/)

**Browser support for renderer APIs**
- WebGL2: Safari 15, Chrome 56, Chrome Android 58, Firefox 51. — [MDN BCD WebGL2RenderingContext](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/WebGL2RenderingContext.json)
- WebGPU: Safari and iOS 26; Chrome 113–143 partial (ChromeOS/macOS/Windows), 144+ including Linux on Intel Gen12+; Chrome Android 121; Firefox 141 partial (Windows, Apple-silicon macOS); Firefox Android none. — [MDN BCD GPU](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/GPU.json)
- WebKit: WebGPU is "now shipping in Safari 26.0 for macOS, iOS, iPadOS, and visionOS" and "supersedes WebGL" on those platforms. — [WebKit, Safari 26.0](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)

### Inferences
- **Judgment:** For a Safari 15.0 floor, every engine's WebGL2 path is the one that matters. WebGPU (Safari 26+) is only an optional upgrade, so a renderer abstraction with WebGL2 as the baseline matches what PixiJS, Three.js, Babylon and Unity all do.
- **Judgment:** The shapez and CrossCode pattern of one JS codebase shipped to the web plus Electron or nw.js on Steam is a proven path. Vampire Survivors shows its risk: performance at scale pushed a top-selling title off Phaser.

### Gaps
- No primary source gives sales figures for JS-engine Steam games.
- No list of Pixi- or Phaser-based Steam games from an official showcase page was opened.
- PlayCanvas status is unconfirmed.
- Whether CrossCode's Steam build uses nw.js is not stated on the opened page (**not confirmed**).

---

## 6. Browser support table: WebGL2, WebGPU, OffscreenCanvas, AudioWorklet (and related)

### Takeaway
On iOS Safari 15.0 you get WebGL2, AudioWorklet, Wasm MVP plus bulk memory, reference types and BigInt, and single-threaded Wasm. You do not get SharedArrayBuffer (15.2), Wasm EH (15.2), SIMD (16.4), OffscreenCanvas (16.4 for 2D, 17 for WebGL), AudioSession (16.4), Wasm GC (18.2) or WebGPU (26).

### Cited Findings
| Feature | Safari / iOS Safari | Chrome | Firefox | Source |
|---|---|---|---|---|
| WebGL2 | 15 | 56 (Android 58) | 51 | [BCD WebGL2RenderingContext](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/WebGL2RenderingContext.json) |
| WebGPU (`GPU`) | 26 | 113 partial; 144 full desktop; Android 121 | 141 partial; Android no | [BCD GPU](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/GPU.json) |
| OffscreenCanvas | 16.4 (2d, bitmaprenderer); webgl/webgl2 contexts 17; webgpu 26 | 69 | 105 | [BCD OffscreenCanvas](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/OffscreenCanvas.json) |
| AudioWorklet | 14.1 | 66 | 76 | [BCD AudioWorklet](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioWorklet.json) |
| AudioSession | 16.4 | no | preview | [BCD AudioSession](https://raw.githubusercontent.com/mdn/browser-compat-data/main/api/AudioSession.json) |
| SharedArrayBuffer | 15.2 | 68 (Android 89) | 79 | [BCD SharedArrayBuffer](https://raw.githubusercontent.com/mdn/browser-compat-data/main/javascript/builtins/SharedArrayBuffer.json) |
| COEP / credentialless | 15.2 / never | 83 / 96 | 79 / 119 | [BCD COEP](https://raw.githubusercontent.com/mdn/browser-compat-data/main/http/headers/Cross-Origin-Embedder-Policy.json) |
| Wasm threads / SIMD / EH / GC | 14.1 / 16.4 / 15.2 / 18.2 | 74 / 91 / 95 / 119 | 79 / 89 / 100 / 120 | [features.json](https://raw.githubusercontent.com/WebAssembly/website/main/features.json) |

- iOS and iPadOS browsers all use the Safari engine, so Chrome on iOS gets Safari's feature set. — [dotnet/runtime features.md](https://raw.githubusercontent.com/dotnet/runtime/main/src/mono/wasm/features.md)

### Inferences
- **Judgment:** Rendering off the main thread (OffscreenCanvas plus WebGL in a worker) isn't possible below Safari 17, so a 15.0-floor engine must render on the main thread. SDL3 requires that anyway.
- **Judgment:** AudioWorklet (14.1) is usable at the 15.0 floor for a custom mixer. Without SharedArrayBuffer (below 15.2, or when not isolated), data must be passed to the worklet via `postMessage`/MessagePort rather than a shared ring buffer.

### Gaps
- iOS-specific Safari point releases (15.0 vs 15.1) are only resolved by BCD's "mirror" convention; no iOS-specific exceptions were checked.
- caniuse.com usage-share data for iOS 15.x in 2026 was not gathered.
