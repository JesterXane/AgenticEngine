# 2D rendering in Rust on wgpu (sprites, vector shapes, text) and iOS Safari WebGL2 budgets

Research date: 2026-10-30. Crate versions and dates come from the crates.io API (`https://crates.io/api/v1/crates/<name>`), queried 2026-10-30. "Judgment" marks the researcher's own reasoning. "Not confirmed" means no page I opened stated it.

Crate snapshot (latest version, publish date of that version), from crates.io API:
- wgpu 30.0.1 (2026-08-22); bevy / bevy_sprite 0.20.1 (2026-10-28); macroquad 0.4.16 (2026-07-30); ggez 0.10.0 (2026-06-03); good-web-game 0.6.1 (2024-05-24, about 234 recent downloads)
- lyon 1.0.19 (2026-03-08), lyon_tessellation 1.0.23 (2026-10-20); vello 0.11.0 (2026-10-02); vello_cpu 0.3.0 (2026-10-02); vello_gpu 0.3.0 (2026-10-02); vello_hybrid 0.2.0 (2026-08-07, last release under the old name); femtovg 0.28.0 (2026-10-27); tiny-skia 0.12.0 (2026-02-02); kurbo 0.13.1 (2026-05-13)
- glyphon 0.12.0 (2026-07-09); cosmic-text 0.19.0 (2026-04-22); parley 0.12.0 (2026-10-09); fontdue 0.9.5 (2026-10-19); ab_glyph 0.2.32 (2025-09-28); swash 0.2.10 (2026-07-17); skrifa 0.49.0 (2026-10-21); glyph_brush 0.7.12 (2025-02-21); wgpu_glyph 0.28.0 (2026-03-12); wgpu_text 30.0.1 (2026-09-23); rustybuzz 0.20.1 (2024-11-12); harfrust 0.15.0 (2026-10-22); harfbuzz_rs 3.0.1 (2026-10-21)
- fdsm (pure-Rust MSDF) 0.8.0 (2025-10-02); msdfgen (Rust bindings) 0.2.1 (2023-01-17, about 499 recent downloads); ktx2 0.5.0 (2026-04-19); basis-universal (Rust bindings) 0.3.1 (2023-11-02)

## Sprite batching on wgpu (instancing vs vertex batching, atlases/arrays, draw-call budgets; Bevy, macroquad, ggez, numbers)

### Takeaway
Two patterns dominate. Bevy uses **instanced quads**: one per-instance vertex buffer entry per sprite (80 bytes), batched by matching pipeline, bind group and texture. macroquad uses **CPU vertex batching**: 4 vertices per quad go into one dynamic buffer, and the batch breaks on any texture, pipeline, uniform, clip or capacity change. Both run on WebGL2. On WebGL2, wgpu exposes **no storage buffers and no compute**, and uniform bindings are only guaranteed at 16 KiB. Per-instance data must therefore come from vertex buffers or small uniform arrays, not storage buffers. I found no authoritative published numbers for sprites per frame on mobile WebGL2.

### Cited Findings
- Bevy 0.12 changed sprites from four vertices per sprite to an **instance-rate vertex buffer**. Per-instance data is an affine transform, color, and UV offset/scale. Sprites with different tints can share a batch. Per-sprite data fell from **144 to 80 bytes**, for "up to 40%" better performance. — [Bevy 0.12 release notes](https://bevy.org/news/bevy-0-12/)
- Bevy 0.12 automatic batching needs matching pipeline, bind group and vertex/index buffers. On an M1 Max at 1080p, its "2D Mesh Bevymark" drew 160,000 textured quads in 160 material groups as **160 instanced draw calls**, a "200% increase in frame rate (3x)". The notes say the gains apply on all platforms, WebGL2 included. — [Bevy 0.12 release notes](https://bevy.org/news/bevy-0-12/)
- Bevy notes that "WebGL2 supports only uniform buffers, with a guaranteed minimum of 16kB per binding" and no storage buffers. Storage buffers guarantee 128 MB. Bevy's `GpuArrayBuffer` picks storage buffers or uniform buffers at runtime. One 16 kB binding holds about 113 instances of a 144-byte `MeshUniform`. — [Bevy 0.12 release notes](https://bevy.org/news/bevy-0-12/)
- wgpu `Limits::downlevel_webgl2_defaults()` is documented as "guaranteed to be compatible with GLES-3.0 and WebGL2". It sets `max_storage_buffers_per_shader_stage: 0`, `max_storage_textures_per_shader_stage: 0`, `max_storage_buffer_binding_size: 0`, and every compute limit to 0. It also sets `max_uniform_buffers_per_shader_stage: 11`, `max_vertex_buffer_array_stride: 255`, and `max_inter_stage_shader_variables: 15`, and inherits `max_texture_dimension_2d: 2048` and `max_uniform_buffer_binding_size: 16 KiB`. The `DownlevelFlags::COMPUTE_SHADERS` doc says "WebGL2, and GLES3.0 devices do not support compute". — [wgpu-types limits.rs on docs.rs](https://docs.rs/wgpu-types/latest/src/wgpu_types/limits.rs.html)
  - Note: 2048 is only the guaranteed floor. Real iOS devices report much larger textures (see the iOS section).
- macroquad (`quad_gl.rs`) batches on the CPU. It extends `batch_vertex_buffer` with vertices and offsets the u16 indices. Each draw call is uploaded with `buffer_update` and drawn with `ctx.draw(0, indices_count, 1)` (one instance). A new draw call starts on a change of texture, pipeline, clip, viewport, model matrix, render pass or draw mode, on reaching vertex/index capacity, or on `break_batching`, which `set_uniform` sets. `max_vertices`/`max_indices` are constructor parameters, so the defaults are not in that file. — [macroquad src/quad_gl.rs](https://raw.githubusercontent.com/not-fl3/macroquad/master/src/quad_gl.rs)
- macroquad 0.4.16 depends on miniquad =0.4.11 (its own GL/Metal layer, **not wgpu**), fontdue ^0.9 for text, and image ^0.24. — [crates.io API, macroquad 0.4.16 dependencies](https://crates.io/api/v1/crates/macroquad/0.4.16/dependencies)
- ggez 0.10.0 (2026-06-03) is wgpu-based. It depends on wgpu ^29 (one major version behind wgpu 30), winit ^0.30, glyph_brush ^0.7 for text, and lyon ^1.0 for shapes. good-web-game, the ggez-on-miniquad web port, last released 0.6.1 on 2024-05-24 and is effectively dormant. — [crates.io API, ggez deps](https://crates.io/api/v1/crates/ggez/0.10.0/dependencies); [crates.io API, good-web-game](https://crates.io/api/v1/crates/good-web-game)
- bevy_sprite 0.20.1 depends on `radsort` (sorting for batching and transparency order) and `wgpu-types ^30`. — [crates.io API, bevy_sprite 0.20.1 deps](https://crates.io/api/v1/crates/bevy_sprite/0.20.1/dependencies)
- Unverified secondary claim: mobile WebGL is "CPU-bound at roughly 200–500 draw calls per frame, versus 2,000–5,000 on desktop". This comes from abratabia.com via search snippets, and I could not check it against an authoritative source. — [abratabia: reducing draw calls](https://abratabia.com/mobile-browser-performance/reducing-draw-calls.php) (search snippet only; **not confirmed**)

### Inferences
- Judgment: for an engine that must run on WebGL2, design the sprite path as **instanced quads fed from a per-instance vertex buffer**, as Bevy does. Storage-buffer sprite pulling is unavailable on WebGL2. CPU vertex batching (macroquad style) is the simpler fallback and is also WebGL2-safe.
- Judgment: textures are the main reason a batch breaks. Atlases, or texture arrays (WebGL2 supports `TEXTURE_2D_ARRAY` in core; my judgment, not checked against a source this session), let differently textured sprites share one draw. For hand-painted art with many large layers (Hollow Knight / Ori style), expect to sort by layer, then by atlas page, to keep draw counts low.
- Judgment: on WebGL2, wgpu's `max_vertex_buffer_array_stride` of 255 bytes caps per-instance stride. Bevy's 80-byte sprite instance fits.

### Gaps
- No published benchmark of sprites per frame for Bevy, macroquad or raw wgpu on **mobile WebGL2 or iOS Safari**. Bevy's numbers are M1 Max native.
- The default `max_vertices` for macroquad was not confirmed (it is set outside `quad_gl.rs`).
- Whether Bevy 0.20 changed the 0.12 sprite instancing design (for example, moving to GPU-driven sprites) was not checked.

## Vector shapes / paths (lyon, vello, vello_cpu, vello_gpu/vello_hybrid, femtovg, tiny-skia): which run on WebGL2

### Takeaway
On a WebGL2 baseline the realistic options are: **lyon** (CPU tessellation to triangles, which any backend can draw; no built-in anti-aliasing), **vello_gpu** (formerly vello_hybrid; CPU preprocessing plus GPU raster, with an opt-in native WebGL2 backend and no compute needed, but immature), **femtovg** (an OpenGL ES 3.0 backend via glow plus an optional wgpu backend), and **tiny-skia / vello_cpu** (pure CPU raster, uploaded as a texture). The compute-based **vello** renderer is experimental and needs compute shaders, so it **cannot run on WebGL2**.

### Cited Findings
- lyon is "A path tessellation library written in rust for GPU-based 2D graphics rendering". Its tessellators turn shapes into triangles. "There is currently no built-in support for antialiasing in the tessellators", and the README suggests MSAA, TAA or FXAA. lyon is not an SVG renderer. — [lyon GitHub README](https://github.com/nical/lyon)
- lyon 1.0.19 (2026-03-08) and lyon_tessellation 1.0.23 (2026-10-20) are still receiving patch releases on the 1.0 line. — [crates.io API lyon](https://crates.io/api/v1/crates/lyon), [lyon_tessellation](https://crates.io/api/v1/crates/lyon_tessellation)
- The vello repository now holds two families of renderer:
  - The compute-centric `vello` renderer "performs most rendering work in GPU compute shaders and remains an experimental implementation for compute-capable GPUs."
  - The "Sparse Strips" renderers are `vello_cpu` and `vello_gpu`. `vello_gpu` "supports a native WebGL2 backend and a wgpu backend without requiring compute shaders" and "is intended to become the primary renderer for production GPU use cases as it matures". The README also says "Vello CPU is currently overall more mature." MSRV is 1.89.
  — [vello GitHub README](https://github.com/linebender/vello)
- vello_gpu docs:
  - It is "A GPU renderer for 2D vector graphics with CPU-side preprocessing". The CPU does paths, tiling and strip scheduling; the GPU rasterizes strips and composites.
  - Features: `wgpu` (default) and `webgl` (opt-in WebGL2 backend with GLSL shaders); text via `Scene::glyph_run` (default).
  - Limitations: "Mask layers, complex filter graphs, and some blend modes for non-isolated blending will panic". Glyph caching is experimental.
  - "This package was renamed from `vello_hybrid`."
  — [docs.rs vello_gpu](https://docs.rs/vello_gpu/latest/vello_gpu/)
- vello 0.11.0 depends on wgpu ^30 (optional), skrifa and peniko. vello_gpu 0.3.0 depends on vello_common, wgpu ^30 (optional), and web-sys/js-sys (optional, for WebGL). vello_hybrid 0.2.0 depended on wgpu ^29.0.3. — [crates.io API dependencies: vello](https://crates.io/api/v1/crates/vello/0.11.0/dependencies), [vello_gpu](https://crates.io/api/v1/crates/vello_gpu/0.3.0/dependencies), [vello_hybrid](https://crates.io/api/v1/crates/vello_hybrid/0.2.0/dependencies)
- femtovg:
  - The README says "Rendering is done via one OpenGl (ES) 3.0+ backend" and also lists an "OpenGl ES2 backend" and a "WGPU backend".
  - Features: anti-aliasing, gradients, stroke dashing, clipping, composition modes, gaussian blur, layers/masks, text shaping, color fonts. No custom shaders or 3D transforms.
  — [femtovg GitHub README](https://github.com/femtovg/femtovg)
- femtovg 0.28.0 (2026-10-27) depends on glow ^0.18, wasm-bindgen and web-sys (non-optional), and optional wgpu ^30, rustybuzz ^0.20 and swash. — [crates.io API femtovg deps](https://crates.io/api/v1/crates/femtovg/0.28.0/dependencies)
  - Judgment: the glow + web-sys dependencies mean the WebGL path goes through glow, outside wgpu. The README itself does not mention WebGL or wasm.
- tiny-skia:
  - It is "A tiny Skia subset ported to Rust", CPU-only and the backend for resvg. It is "20-100% slower than Skia on x86-64 and about 100-300% slower on ARM".
  - It has high-quality AA, gradients, patterns, dashing and clipping. **No text** (tracked in issue #1). It calls itself "more of a research project".
  - The README does not mention wasm, and CPU features are not detected at runtime.
  — [tiny-skia GitHub README](https://github.com/linebender/tiny-skia)

### Inferences
- Judgment: for a Hollow Knight / Ori quality bar, most vector work (UI shapes, debug, procedural line art) can be **tessellated once with lyon and cached as meshes**, with MSAA or shader-based edge AA. That is WebGL2-safe and cheap at runtime. vello_gpu is the most "real 2D renderer" option on WebGL2, but its panic-on-unsupported-features and maturity caveats make it a risky core dependency for now.
- Judgment: "painted / hand-drawn line art" at that quality bar is usually authored as raster textures (sprites), not runtime vector paths. Vector rendering matters mainly for UI, debug overlays and procedural effects.
- Judgment: CPU rasterizers (tiny-skia, vello_cpu) suit baking textures at load time (for example, rasterizing SVG UI to an atlas). They are not suited to per-frame drawing on mobile.

### Gaps
- No measured performance of vello_gpu's WebGL2 backend on iOS was found.
- Whether femtovg runs on wasm32 with WebGL2 in practice is **not confirmed** from the README.
- wasm binary-size cost of lyon, vello_gpu and femtovg was not found.

## Text (glyphon, cosmic-text, parley, fontdue, ab_glyph, swash, glyph_brush, SDF/MSDF, shaping, wasm size)

### Takeaway
The current wgpu-native stack is **glyphon 0.12 (wgpu 30) on cosmic-text 0.19**. cosmic-text now shapes with **harfrust** (the HarfBuzz port that replaced rustybuzz) and reads fonts with **skrifa**. Bevy 0.20's text has moved to **parley** + swash. All of these rasterize glyph bitmaps into an atlas, which is crisp at fixed sizes but not scalable. For scalable, zoomable or effect-heavy text, (M)SDF atlases are the standard approach. The Rust options are fdsm (pure Rust, 2025) and msdfgen bindings (stale since 2023), or pre-baking atlases offline with Chlumsky's msdf-atlas-gen. I found no explicit WebGL2 statement for glyphon, and no published wasm size cost for shaping.

### Cited Findings
- glyphon is "Fast, simple 2D text rendering for wgpu". It does "shaping/calculating layout/rasterizing glyphs (with cosmic-text)" and "packing the glyphs into texture atlas (with etagere)". "To avoid extra render passes, rendering uses existing render passes" (middleware pattern). README MSRV badge is 1.92. The README says nothing about WebGL2 or wasm. — [glyphon GitHub README](https://github.com/grovesNL/glyphon)
- glyphon 0.12.0 depends on cosmic-text ^0.19, etagere ^0.3, lru, and wgpu ^30.0.0. — [crates.io API glyphon deps](https://crates.io/api/v1/crates/glyphon/0.12.0/dependencies)
- cosmic-text 0.19.0 depends on harfrust ^0.5 (shaping), skrifa ^0.40, fontdb ^0.23, unicode-bidi, unicode-linebreak, unicode-script and unicode-segmentation. swash is optional. — [crates.io API cosmic-text deps](https://crates.io/api/v1/crates/cosmic-text/0.19.0/dependencies)
- bevy_text 0.20.1 depends on parley ^0.11 and swash ^0.2.6. — [crates.io API bevy_text deps](https://crates.io/api/v1/crates/bevy_text/0.20.1/dependencies)
- iced maintains a fork, `iced_glyphon`, "temporary until" wgpu issue #5756 is fixed. The issue's content was not opened. — [search result: cryoglyph README](https://git.tfcconnection.org/chris/cryoglyph/raw/commit/ba9d0ba054fa6ddd959ae279a21f9cf11bce328c/README.md) (search snippet only)
- HarfRust:
  - It is "a Rust port of HarfBuzz text shaping engine". It forked from RustyBuzz to move font parsing from `ttf-parser` to `read-fonts`.
  - It tracks HarfBuzz 15.0.0 and is "less than 25% slower than HarfBuzz on most common fonts".
  - No wasm or binary-size information.
  — [harfrust GitHub README](https://github.com/harfbuzz/harfrust)
- rustybuzz's last release was 0.20.1 on 2024-11-12. harfrust 0.15.0 was released on 2026-10-22. — [crates.io API rustybuzz](https://crates.io/api/v1/crates/rustybuzz), [harfrust](https://crates.io/api/v1/crates/harfrust)
  - Judgment: rustybuzz is effectively superseded by harfrust.
- fontdue:
  - It is a pure Rust TrueType/OpenType "rasterizer and layout tool", `no_std` (needs `alloc`), and designed to replace rusttype, ab_glyph and parts of glyph_brush.
  - **No shaping**: "It's unlikely I'll have time to integrate with a shaping library". It points to Cosmic Text for full text. "The layout API is immature".
  - It is a solo project. Its "fastest font renderer in the world" claim is shown only in charts.
  — [fontdue GitHub README](https://github.com/mooman219/fontdue)
- glyph_brush's last release was 0.7.12 (2025-02-21). wgpu_glyph's last was 0.28.0 (2026-03-12). wgpu_text (a glyph_brush-based wgpu text crate) is at 30.0.1 (2026-09-23), tracking wgpu 30. ab_glyph's last was 0.2.32 (2025-09-28). — [crates.io API](https://crates.io/api/v1/crates/glyph_brush) ([wgpu_glyph](https://crates.io/api/v1/crates/wgpu_glyph), [wgpu_text](https://crates.io/api/v1/crates/wgpu_text), [ab_glyph](https://crates.io/api/v1/crates/ab_glyph))
- MSDF:
  - msdfgen generates multi-channel distance fields that "reproduce sharp corners almost perfectly by utilizing all three color channels". The shader takes the median of RGB.
  - It is MIT-licensed and described in the author's Master's thesis.
  - For full font atlases the author recommends the separate **MSDF-Atlas-Gen** tool.
  — [msdfgen GitHub README](https://github.com/Chlumsky/msdfgen)
- The Rust `msdfgen` bindings crate's latest is 0.2.1 (2023-01-17). The pure-Rust `fdsm` crate's latest is 0.8.0 (2025-10-02). — [crates.io API msdfgen](https://crates.io/api/v1/crates/msdfgen), [fdsm](https://crates.io/api/v1/crates/fdsm)

### Inferences
- Judgment: glyphon draws through a normal wgpu render pass with an atlas texture and needs no compute. It should therefore work on wgpu's WebGL2 backend. This is **not confirmed** by any page I opened, and it needs a spike test.
- Judgment: for a game (as opposed to a UI toolkit), offline-baked MSDF atlases (msdf-atlas-gen at build time) plus a tiny runtime shader avoid shipping a shaper and rasterizer in the wasm binary. The cost is no complex-script shaping at runtime. Use runtime cosmic-text/harfrust only if localization into complex scripts is needed.

### Gaps
- No published wasm size cost for cosmic-text, harfrust, swash or skrifa was found.
- glyphon's WebGL2 status: **not confirmed** either way.
- wgpu issue #5756 (the reason for the iced_glyphon fork) was not opened.

## iOS Safari 15–26 practical limits (texture size, memory before tab kill, wasm memory, canvas size, compressed textures, Basis/KTX2)

### Takeaway
- **There is no documented per-tab memory limit.** iOS kills the web content process under memory pressure, and Safari silently reloads the page.
- **Before about iOS 18.2**, wasm developers reliably got only about 300–500 MB, and less after reloads, because of a WebKit wasm/Gigacage fragmentation bug. WebKit fixed it in 2024. Community reports from Dec 2024 to Feb 2025 say iOS 18.2+ allows about 1.6 GB, and up to 4 GB of wasm heap.
- **WebGL2 MAX_TEXTURE_SIZE is at least 16384** on about 99% of iOS reports.
- **ASTC and ETC are both exposed on about 99.9% of iOS WebGL2 reports.**
- **WebGPU shipped on iOS in Safari 26** (Sept 2025). That changes what the baseline should be for iOS 26+.

### Cited Findings
- **Memory, WebKit bug 269777.** "Only ~300 MB of RAM is reliably available to WebAssembly pages" (filed 2024-02-20, Safari 17 / iOS 17).
  - Devices: iPhone Xs, iPad Pro 3rd gen, iPhone 12 (4 GB RAM) and iPhone 14 Pro (6 GB).
  - About 1 GB on first visit, about 300–500 MB after a reload, and **28 MB** after a reload on an iPhone Xs. Android Chrome reached 4 GB each time.
  - Closed as a duplicate of 269937.
  — [WebKit bug 269777](https://bugs.webkit.org/show_bug.cgi?id=269777)
- **Memory, WebKit bug 269937.** "MegaBug: WASM memory, SAB and Gigacage fragmentation, causes unpredictable wasm memory allocation".
  - "WASM memory and SAB use the same small protected region." An 8 GB iPad offered only about 1.88 GB (bug 268816).
  - Fix: on 2024-05-15 the Gigacage was increased to fit WASM memory (bug 272171). Bug 272232, "[JSC] Enable wasm fast-memory on iOS", was RESOLVED FIXED (commit 277124@main, 2024-04-05).
  - WebKit engineer Justin Michaud: "if you ask for 1.3gb of memory, you shouldn't be immediately killed. That would be a WebKit bug." He also noted that WebKit can't ask the app to give memory back.
  — [WebKit bug 269937](https://bugs.webkit.org/show_bug.cgi?id=269937); [WebKit bug 272232](https://bugs.webkit.org/show_bug.cgi?id=272232)
- **Memory, WebKit bug 221530 (2021).** Calling `memory.grow()` until exhaustion crashed or reloaded the tab instead of failing gracefully. A WebKit developer said iOS kills processes on system pressure, not on a fixed limit. — [WebKit bug 221530](https://bugs.webkit.org/show_bug.cgi?id=221530) (via search summary; page not opened directly)
- **Memory, community reports (Unity Discussions, community posters, no Unity staff).**
  - About 500 MiB tab-kill threshold on 2 GiB devices (Oct 2024).
  - iOS 18.2 fixed Safari memory problems, with "up to 4 GB" (Dec 13, 2024).
  - About 1600 MB without a crash on an iPhone SE 2020 on iOS 18.2 (Dec 19, 2024).
  - 4 GB behavior confirmed on iOS 18.3 (Feb 2025).
  - A 2 GB starting heap often crashed an iPhone SE on load, and 512 MB crashed after a few 4096×2048 textures (Feb 2025).
  - Growing the heap briefly needs both the old and new buffers (for example 256 MB + 288 MB).
  — [Unity Discussions thread p.2](https://discussions.unity.com/t/webgl-memory-increment-issue-and-crash-on-ios/894771?page=2)
- **Memory, Unity's own manual.** It gives no iOS-specific number. The heap "can expand up to 4 GB" depending on Maximum Memory Size. For mobile, Unity recommends setting Initial Memory Size to typical heap usage. Resizing can crash "if the browser fails to allocate a contiguous memory block". — [Unity 6.2 manual: WebGL memory](https://docs.unity3d.com/6000.2/Documentation/Manual/webgl-memory.html)
- **Memory, portal policy.** CrazyGames disables Unity games on iOS by default "due to memory-related crashes". On iOS it forces devicePixelRatio 1. — [CrazyGames technical requirements](https://docs.crazygames.com/requirements/technical)
- **Memory, WebGL2 context leak.** WebGL2 canvases stayed in memory on Safari, which caused iPhone tab-reload crashes. The reporter filed WebKit bug 284281, and the three.js issue was closed as completed on 2025-01-20. — [three.js issue #30047](https://github.com/mrdoob/three.js/issues/30047)
- **WebGL2 availability.** Safari 15 (WebKit blog dated 2021-10-26): "WebKit now supports WebGL2" and "the WebGL implementation now runs on top of Metal". Safari 15 also added wasm streaming compilation, bulk memory and reference types. — [WebKit: New WebKit Features in Safari 15](https://webkit.org/blog/11989/new-webkit-features-in-safari-15/)
- **WebGPU on iOS.** Safari 26.0 (2025-09-15): "now shipping in Safari 26.0 for macOS, iOS, iPadOS, and visionOS", and "WebGPU supersedes WebGL ... and is preferred for new sites". The same post says a new in-place wasm interpreter lets "large WebAssembly modules to launch even faster and use less memory". — [WebKit: WebKit Features in Safari 26.0](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)
- **MAX_TEXTURE_SIZE (WebGL2).** No page date was shown.
  - iOS and Safari: 100% are at least 8192, and **99% are at least 16383**.
  - Android: 100% are at least 4096 and 76% at least 8192, so **24% of Android reports are 4096–8191**.
  — [web3dsurvey WebGL2 MAX_TEXTURE_SIZE](https://web3dsurvey.com/webgl2/parameters/MAX_TEXTURE_SIZE)
- **Canvas size.** MDN: "notably iOS devices limit the canvas size to only 4,096 x 4,096 pixels". Exceeding the limit "renders the canvas unusable". The linked canvas-size test page did not render its table for me. — [MDN `<canvas>`](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/canvas)
  - Conflict/caveat: a search snippet cited "a ~16.7 MP canvas cap" (4096² = 16.78 MP, so likely the same figure expressed as area) from a low-reliability GitHub issue. **Not confirmed** whether MDN's figure refers to 2D canvas, WebGL drawing buffers or both.
- **Compressed textures, WebGL2 support share** (web3dsurvey; no date range shown):
  - `WEBGL_compressed_texture_astc`: iOS **99.91%**, Safari 97.85%, macOS 89.96%, Android 99.83%, Windows 1.68%.
  - `WEBGL_compressed_texture_etc`: iOS **99.9%**, Safari 97.84%, macOS 89.94%.
  - `WEBGL_compressed_texture_pvrtc`: iOS 98.29%, Safari 96.82%.
  — [web3dsurvey ASTC](https://web3dsurvey.com/webgl2/extensions/WEBGL_compressed_texture_astc), [ETC](https://web3dsurvey.com/webgl2/extensions/WEBGL_compressed_texture_etc), [PVRTC](https://web3dsurvey.com/webgl2/extensions/WEBGL_compressed_texture_pvrtc)
- **ASTC baseline.** The ASTC extension is Baseline Widely Available since 2022-07-15, with iOS Safari 12 the first supporting release (per web-features/caniuse search snippets; page not opened directly). — [web-features explorer: ASTC](https://web-platform-dx.github.io/web-features-explorer/features/webgl-compressed-texture-astc)
- **Basis/KTX2 in Rust.**
  - `basis-universal` (aclysma) wraps Binomial's **C++** library. It says the bindings "should be production-ready". It does not state wasm32-unknown-unknown support, and its last release was 0.3.1 (2023-11-02). — [basis-universal-rs README](https://github.com/aclysma/basis-universal-rs); [crates.io API](https://crates.io/api/v1/crates/basis-universal)
  - `ktx2` 0.5.0 (2026-04-19) is a KTX2 container reader. — [crates.io API ktx2](https://crates.io/api/v1/crates/ktx2)

### Inferences
- Judgment: the safe engineering budget for iOS 15–17 is **about 300 MB total for the wasm heap plus GPU resources**, with memory reserved up front (no runtime `memory.grow` spikes). iOS 18.2+ is much more permissive, but still kills on system pressure, not a fixed cap. Lower-RAM devices (for example, the iPhone SE) are the binding constraint.
- Judgment: hand-painted art at Hollow Knight / Ori density makes texture memory the dominant cost. One 4096×4096 RGBA8 texture is 64 MiB uncompressed (arithmetic). The same texture is 16 MiB in ASTC 4×4 or ETC2 RGBA (1 byte/px), or about 4 MiB in ASTC 8×8 (arithmetic). Shipping ASTC/ETC2 on iOS is therefore close to mandatory for the quality bar. A Basis/KTX2 universal pipeline would need either the C++ transcoder compiled to wasm (not confirmed workable via the Rust crate) or a JS-side transcoder.
- Judgment: because Safari 26 ships WebGPU on iOS, a tiered plan of **WebGPU on iOS 26+, WebGL2 on iOS 15–18** would let compute-based renderers (for example, vello) run on newer devices. Still, WebGL2 has to remain the floor if iOS 15 is a target.
- Judgment: since the iOS canvas is limited to about 4096×4096 per MDN and CrazyGames forces DPR 1 on iOS, render-target sizes should be clamped. Retina phones at native DPR can approach that limit on iPad.

### Gaps
- No Apple-published per-tab memory limit exists (WebKit engineers explicitly describe it as pressure-based).
- Which Safari version first shipped the 2024 Gigacage/fast-memory fix: **not confirmed** (asked in bug 269937, unanswered there). Community attributes the improvement to iOS 18.2.
- Whether ETC2 is exposed on iOS 15 specifically (web3dsurvey is aggregate, undated): **not confirmed**.
- A pure-Rust Basis Universal transcoder that targets wasm32: none found.
- WebKit bug 284281 (WebGL2 context leak) status: not opened.

## Download size guidance for web games and wgpu+winit wasm binary size

### Takeaway
- **CrazyGames** sets hard limits: initial download ≤ **50 MB**, ≤ **20 MB** for mobile homepage eligibility, total ≤ 250 MB, ≤ 1500 files.
- **Poki**'s current quality page gives no number. It stresses small initial downloads and that players leave after 10 s of loading. A search snippet cites an older Poki target of under 8 MB, which I could not confirm on Poki's current page.
- Published wgpu wasm sizes are sparse. Bevy's (2022) table shows about **4.8–8.5 MB after wasm-opt** for a small 3D app. A 2021 wgpu issue cites 5–6 MB uncompressed examples.

### Cited Findings
- CrazyGames:
  - Initial download ≤ 50 MB. For mobile homepage eligibility, initial download ≤ 20 MB, measured until the first `Gameplay start` event.
  - Total ≤ 250 MB, file count ≤ 1500, and time to gameplay ≤ 20 s for externally hosted files.
  - "Games that don't work well on Safari will be disabled on Safari."
  — [CrazyGames technical requirements](https://docs.crazygames.com/requirements/technical)
- Poki:
  - `sdk.poki.com/requirements` redirects to developers.poki.com. That page lists "Desktop, mobile, and tablet support" as a hard requirement and says "Players tend to move to another game if loading takes more than 10 seconds".
  - No numeric size limit appears on that page.
  — [Poki requirements & quality](https://developers.poki.com/guide/requirements-quality)
  - A search snippet attributed "aim for an initial download size under 8 MB" to sdk.poki.com/new-requirements. **Not confirmed**: the page was not opened and may be outdated. — [sdk.poki.com/new-requirements (search snippet)](https://sdk.poki.com/new-requirements)
- Bevy WASM sizes, "as of July 2022", for "a small project with a basic 3d model and two lights":

  | Profile | With wasm-opt | Without wasm-opt |
  |---|---|---|
  | Default | 8.5 MB | 13.0 MB |
  | `opt-level="z"` | 6.1 MB | 12.7 MB |
  | `"z"` + `lto="fat"` | 5.1 MB | 9.4 MB |
  | `"z"` + `lto="fat"` + `codegen-units=1` | 4.8 MB | 8.5 MB |

  It recommends `wasm-opt -Oz` on the `_bg.wasm`. — [Bevy examples README (WASM section)](https://github.com/bevyengine/bevy/blob/main/examples/README.md)
- wgpu issue #1464 (2021): "our examples, built in release, sit at about 5-6MB uncompressed". A WebGPU-only build was 708 KB uncompressed, 222 KB compressed. (Search snippet; the issue was not opened directly.) — [gfx-rs/wgpu#1464](https://github.com/gfx-rs/wgpu/issues/1464)
- Rust and WebAssembly book:
  - `lto = true`, and `opt-level = 's'` or `'z'` ("`s` can sometimes result in smaller binaries than `z`. Always measure!").
  - `wasm-opt -Oz` "can often get another 15-20% savings on code size".
  - Avoid panics or use `wasm-snip`. The default allocator is about 10 KB.
  - Gzip often gives "over 50% reductions in size".
  — [Rust and WebAssembly book: Shrinking .wasm size](https://rustwasm.github.io/book/reference/code-size.html)

### Inferences
- Judgment: a wgpu (WebGL2 backend, which pulls in naga for WGSL→GLSL) + winit + text-shaping wasm build is plausibly **2–6 MB uncompressed after `-Oz`**, and roughly half that over the wire with gzip or brotli. This is extrapolated from the Bevy and wgpu numbers above, not measured. Budget it against the 20 MB CrazyGames mobile limit. Assets (painted textures, audio), not code, will dominate the download.
- Judgment: measure early with `twiggy` and `cargo-bloat` on the actual engine skeleton. Published wgpu-specific size data is old (2021–2022).

### Gaps
- No 2025–2026 measurement of a minimal wgpu 30 + winit wasm binary was found.
- Poki's current numeric size target: **not confirmed**.
- itch.io: no size requirements were looked up (not opened).
