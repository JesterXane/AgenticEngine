# Graphics APIs and Rendering Abstraction Layers for an HK/Ori-quality 2D/2.5D engine (native + web back to iOS Safari 15)

Research date: 2026-10-30. Every cited finding comes from a page opened during this session. Items marked "Judgment" are the researcher's own reasoning, not sourced facts.

## Q1. Which layers can target native backends (Vulkan/Metal/D3D12) AND the browser (WebGL2 and/or WebGPU) from one codebase?

### Takeaway
Of the layers checked, these reach both native modern APIs and the browser with a WebGL2 path (needed for iOS Safari 15–18): **wgpu** (WebGPU or WebGL2 on wasm), **sokol_gfx** (GLES3/WebGL2 and WebGPU on web; Metal/D3D11/GL natively; Vulkan experimental), **bgfx** (WebGL 1/2 on Emscripten; its WebGPU backend is Dawn-native only) and **Diligent Engine** (WebGL and WebGPU via Emscripten). **Dawn/emdawnwebgpu** is WebGPU-only on the web, so it does not cover Safari 15–18. **SDL3 GPU** has no merged web backend; an experimental WebGPU PR is open. **raylib/rlgl** is OpenGL/GLES only, with no Vulkan, Metal or D3D.

### Cited Findings
**wgpu (v30.0.1 on docs.rs)**
- wgpu "runs natively on Vulkan, Metal, D3D12, and OpenGL; and on top of WebGL2 and WebGPU on wasm". Without the `webgl` feature, a wasm build uses the browser's WebGPU. With `webgl` enabled, it uses WebGL2 — [gfx-rs/wgpu README](https://github.com/gfx-rs/wgpu)
- Platform table legend: Vulkan on macOS/iOS needs MoltenVK, and OpenGL ES on macOS needs ANGLE. OpenGL is "Downlevel/Best Effort" (GL 3.3+ / GLES 3.0+ / WebGL2) — [gfx-rs/wgpu README](https://github.com/gfx-rs/wgpu)
- wgpu is the core of WebGPU in Firefox, Servo and Deno. MSRV is Rust 1.87 — [gfx-rs/wgpu README](https://github.com/gfx-rs/wgpu)
- `Limits::downlevel_webgl2_defaults()` sets every compute limit to 0: workgroup storage, invocations, workgroup size X/Y/Z and workgroups per dimension. It also sets storage buffers per stage, storage buffer binding size, storage textures per stage and dynamic storage buffers to 0 — [docs.rs wgpu::Limits (v30.0.1)](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)
- The same WebGL2 limits: 2D textures 2048, 3D textures 256, 256 array layers, 4 color attachments, 32 color-attachment bytes per sample, 16 sampled textures and 16 samplers per stage, 11 uniform buffers per stage, 16 KiB uniform buffer binding size, 8 vertex buffers, 16 vertex attributes, vertex stride 255, 15 inter-stage variables — [docs.rs wgpu::Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)
- `downlevel_defaults()` differs from the WebGL2 set mainly by adding 4 storage buffers per stage (128 MiB binding), 4 storage textures per stage, and compute (256 invocations, workgroup size 256/256/64, 16352 bytes of workgroup storage). Texture sizes and color attachments are the same — [docs.rs wgpu::Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)

**Dawn / emdawnwebgpu**
- Emdawnwebgpu is Dawn's implementation of `webgpu.h` for Emscripten, built on the browser's WebGPU JS API. It is a fork of Emscripten's original `USE_WEBGPU` bindings and is used via `--use-port=emdawnwebgpu`. A newer remote port requires Emscripten 4.0.10+. The core `webgpu.h` is "stable" (bugfixes only). The Dawn/Emscripten-specific parts and `webgpu_cpp.h` are not stable — [Dawn emdawnwebgpu README](https://dawn.googlesource.com/dawn/+/refs/heads/main/src/emdawnwebgpu/pkg/README.md)
- That README does not list Dawn's native backends. Diligent's README states "Native WebGPU currently uses Dawn's Direct3D12 backend on Windows" — [DiligentEngine README](https://github.com/DiligentGraphics/DiligentEngine)
- Dawn is Chromium's WebGPU engine, and the post describes it as a standalone, portable package — [web.dev, Nov 25 2025](https://web.dev/blog/webgpu-supported-major-browsers)

**bgfx**
- Backends: D3D11/12, Metal, OpenGL 2.1/3.1+, GLES 2/3.1, Vulkan, WebGL 1.0/2.0, "WebGPU (Dawn Native only)", and GNM (licensed PS4 developers only). Platforms include Windows 7+, Linux (X11/Wayland), macOS 13.0+, iOS/iPadOS/tvOS 16.0+, Android 4.0+ and Wasm/Emscripten — [bgfx overview](https://bkaradzic.github.io/bgfx/overview.html)
- So bgfx's browser path is WebGL, not browser WebGPU. This follows from "Dawn Native only" on the [bgfx overview](https://bkaradzic.github.io/bgfx/overview.html).

**sokol_gfx**
- Backends: GL 3.3 (`SOKOL_GLCORE`), GLES3/WebGL2 (`SOKOL_GLES3`), Metal, D3D11, WebGPU (`SOKOL_WGPU`), and Vulkan (`SOKOL_VULKAN`, "experimental"). sokol_app platforms: Win32, macOS, Linux X11, iOS, WASM, Android, UWP. There is no D3D12 backend — [floooh/sokol README](https://github.com/floooh/sokol)
- The README's latest dated entry is 29-Oct-2026, which shows active maintenance — [floooh/sokol README](https://github.com/floooh/sokol)
- WebGPU backend post (Oct 16, 2023): sokol_app supports WebGPU only through Emscripten, so native WebGPU needs e.g. GLFW. Some vertex formats (UINT10_N2), several 16-bit/PVRTC formats and ASTC were unsupported on WebGPU at the time — [floooh blog, 2023-10-16](https://floooh.github.io/2023/10/16/sokol-webgpu.html)
- Search results (minifeed mirrors of floooh's blog, which I did not open) list a storage-buffer/compute update (Mar 2025), "compute milestone 2" (May 2025), a resource view update (Aug 2025) and an experimental Vulkan backend (Dec 2025). Not confirmed from the primary pages.

**SDL3 GPU API**
- Official backends: Vulkan, Direct3D 12 and Metal. The wiki does not mention web, Emscripten or WebGPU — [SDL3 CategoryGPU wiki](https://wiki.libsdl.org/SDL3/CategoryGPU)
- Minimum requirements: Vulkan 1.0 plus `VK_KHR_swapchain`/`VK_KHR_maintenance1` and several features. D3D12 needs Windows 10+, Feature Level 11_0 and Resource Binding Tier 2. Metal needs macOS 10.14+ or iOS/tvOS 13.0+ with an A9 GPU or newer. Compute passes with storage buffers/textures are supported — [SDL3 CategoryGPU wiki](https://wiki.libsdl.org/SDL3/CategoryGPU)
- Web status: PR #16020 "GPU: Experimental WebGPU SDLGPU Backend" was opened Jul 18, 2026 and is still open (updated Oct 24, 2026). Issue #10768 (WebGPU backend feature request, Sep 2024) is open. An earlier PR #12046 was closed unmerged on Mar 16, 2025 — [SDL GitHub issues search](https://github.com/libsdl-org/SDL/issues?q=webgpu%20gpu)
- PR #16020 details: the main target is Emscripten via emdawnwebgpu. Shaders are WGSL. All 34 SDLGPU examples reportedly run. It works in Chrome; Firefox can freeze; Safari, iOS and Android are untested. It is not thread-safe, lacks buffer/texture cycling and mipmap generation, and depth sampling is broken. A maintainer says WebGPU would sit at the bottom of the driver list and the C++ Dawn dependency cannot be a default. There is no merge timeline — [SDL PR #16020](https://github.com/libsdl-org/SDL/pull/16020)
- SDL3 GPU has no WebGL2 path in any source opened. Safari 15–18 is therefore unreachable via SDL GPU even if the WebGPU PR merges (follows from the above).

**Diligent Engine**
- Backends: D3D11, D3D12, OpenGL/GLES, Vulkan, Metal, WebGPU, plus WebGL on the web (Emscripten builds can pick WebGL or WebGPU). Its Metal backend on macOS/iOS/tvOS/visionOS is marked commercially licensed; otherwise Vulkan via MoltenVK. The repo is Apache 2.0. Web demos need cross-origin isolation headers — [DiligentEngine README](https://github.com/DiligentGraphics/DiligentEngine)

**ANGLE**
- ANGLE translates OpenGL ES calls to D3D9/D3D11/desktop GL/Vulkan/Metal. A WebGPU backend is in progress for ES 2.0. Chrome and Firefox use ANGLE as the default WebGL backend on Windows. Other platforms' browsers use parts of ANGLE's shader translator — [ANGLE README](https://chromium.googlesource.com/angle/angle/+/main/README.md)
- ANGLE is a GLES-on-X layer, not a multi-API abstraction. wgpu uses it for GLES on macOS — [gfx-rs/wgpu README](https://github.com/gfx-rs/wgpu)

**raylib / rlgl**
- "Hardware accelerated with OpenGL: 1.1, 2.1, 3.3, 4.3, ES 2.0, ES 3.0". rlgl is an "OpenGL abstraction layer". There is a software renderer (rlsw). HTML5 is a supported platform. Vulkan, Metal and D3D are not mentioned — [raylib README](https://github.com/raysan5/raylib)

### Inferences
- Judgment: for a single codebase reaching iOS Safari 15–18 (WebGL2 only) plus native Vulkan/Metal/D3D12, the realistic candidates are **wgpu** (Rust), **sokol_gfx** (C; D3D11 not D3D12; Vulkan experimental), **bgfx** (C/C++) and **Diligent** (C++; Metal needs a commercial license). SDL3 GPU and Dawn alone cannot reach WebGL2-only browsers.
- Judgment: when wgpu targets WebGL2, the engine must design to `downlevel_webgl2_defaults`: no compute, no storage buffers, 4 color attachments, 16 KiB uniform blocks. Any feature built on compute needs a fragment-shader fallback, or must be fragment-only from the start.
- Judgment: a JS/TS engine (which the AgenticEngine repo's Node-test setup suggests) could write WebGL2 directly. None of these native layers would then apply on the web side. This trade-off is outside this note's scope and is flagged for the report writer.

### Gaps
- Dawn's own list of native backends was not opened on dawn.googlesource.com. Only Diligent's statement (D3D12 on Windows) is sourced.
- bgfx's shader compiler (shaderc) and its current Emscripten/WebGL2 maturity were not documented on the overview page.
- sokol_gfx's Vulkan maturity and compute-on-WebGPU status were not confirmed from primary pages (only search snippets of mirrored posts).
- Steam Deck specifics (Vulkan on SteamOS/Linux, Proton) were not researched from a primary source. Not confirmed.

## Q2. Which rendering features do HK/Ori-style looks need, and which need compute, float RTs, MRT, instancing or storage buffers? Are they all achievable on WebGL2 (Safari 15)?

### Takeaway
The canonical techniques for bloom, depth of field, color grading and motion blur are fullscreen fragment-shader passes that need no compute or storage buffers. HDR bloom needs half-float or R11G11B10F color-renderable targets, which WebGL2 provides only through the `EXT_color_buffer_float` extension. The 3D-LUT color grading needs 3D textures, which WebGL2 has. Ori's "GPU simulated water" is the main feature whose implementation is undocumented. On WebGL2 it would have to be fragment-shader ping-pong simulation (judgment).

### Cited Findings
**Ori and the Blind Forest (Moon Studios), MCV/DEVELOP interview with Gennadiy Korol, 1 Dec 2014**
- Moon built its own "Ubershader" framework to "hide all the complexity of the thousands of shader permutations" while exposing artist features modularly — [MCV/UK](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- Requirements included "GPU simulated water, motion blur, and much more", and "insane levels of parallaxing that required to run at a solid and consistent 60fps without any loading screens". The team shipped on Unity 5 for its level-streaming optimizations, on Xbox One — [MCV/UK](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- No source found describing how Ori's water or motion blur were implemented (e.g. a GDC talk). Not confirmed.

**Bloom**
- LearnOpenGL Bloom: HDR scene in `GL_RGBA16F`. MRT writes scene color and bright color in one pass (`layout(location=0/1)`, `glDrawBuffers`). A separable Gaussian with ping-pong FBOs runs 10 iterations (5 horizontal + 5 vertical). Bloom is added before tone mapping. Bloom "works best in combination with HDR" but can use 8-bit buffers — [LearnOpenGL Bloom](https://learnopengl.com/Advanced-Lighting/Bloom)
- LearnOpenGL Physically Based Bloom (2022): a COD: Advanced Warfare-style downsample (13-tap) and upsample (3×3 tent) mip chain in `GL_R11F_G11F_B10F`, about 5–6 mips, all fragment shaders (no compute), mixed at ~0.04 strength — [LearnOpenGL Phys. Based Bloom](https://learnopengl.com/Guest-Articles/2022/Phys.-Based-Bloom)

**Float render targets on WebGL2**
- `EXT_color_buffer_float` makes R16F, RG16F, RGBA16F, R32F, RG32F, RGBA32F and R11F_G11F_B10F color-renderable in WebGL2. It must be requested with `getExtension`. MDN marks it Baseline "Widely available" across browsers since September 2021 — [MDN EXT_color_buffer_float](https://developer.mozilla.org/en-US/docs/Web/API/EXT_color_buffer_float)
- The exact Safari/iOS Safari version that first exposed it was not shown in the fetched content. "Since Sept 2021" lines up with Safari 15's release window, but that is not confirmed.

**Depth of field**
- GPU Gems 3 Ch. 28 (CoD4): a gather-based post-process DOF built entirely from pixel shaders (SM 2.0). The CoC comes from depth through an artist-set piecewise curve, then a quarter-res downsample, Gaussian blurs, a near-CoC pass and a composite of small, medium and large blurs. It cost 1–1.5 ms at 1024×768 on a Radeon X1900/GeForce 7900, at about 9.6 texture lookups per pixel — [GPU Gems 3 Ch. 28](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-28-practical-post-process-depth-field)
- The depth there was written to a 32-bit float color target, because DX9 could not sample depth — [GPU Gems 3 Ch. 28](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-28-practical-post-process-depth-field)

**Color grading**
- GPU Gems 2 Ch. 24: bake the grade into a 3D LUT (typically 32³). The whole correction is "a single (3D) texture lookup" with hardware trilinear filtering, using scale (N−1)/N and offset 1/(2N). For HDR input, 1D "shaper" LUTs wrap the 3D LUT — [GPU Gems 2 Ch. 24](https://developer.nvidia.com/gpugems/gpugems2/part-iii-high-quality-rendering/chapter-24-using-lookup-tables-accelerate-color)
- wgpu's WebGL2 limits allow 3D textures up to 256 per side, which covers a 32³ LUT — [docs.rs wgpu::Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)

**Motion blur**
- GPU Gems 3 Ch. 27: a post-process pixel shader that reconstructs world position from depth plus the inverse view-projection matrix, reprojects it with the previous frame's view-projection, and gathers N samples along the velocity. It handles camera motion only. Dynamic objects need a separate velocity texture — [GPU Gems 3 Ch. 27](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-27-motion-blur-post-processing-effect)

**Shader-side limits on WebGL2 targets**
- sokol-shdc's glsl300es (GLES3.0/WebGL2) output has "no compute". Storage buffers "are not supported for the output formats glsl300es and glsl410". Storage images are compute-only — [sokol-shdc docs](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md)
- wgpu's WebGL2 limits: 0 compute, 0 storage buffers, 4 color attachments (MRT up to 4) — [docs.rs wgpu::Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)

### Inferences
- Judgment: mapping HK/Ori looks to required features:
  - Painted parallax layers and many sprites: instancing or dynamic vertex batching. WebGL2 (GLES 3.0) has instanced drawing; that is GLES 3.0 knowledge not re-verified this session. The 16 sampled textures per stage limit applies.
  - Soft 2D lighting: additive light accumulation into an RGBA16F target, or normal-mapped sprites with MRT (≤4). This needs `EXT_color_buffer_float`.
  - Bloom: the downsample/upsample chain in R11F_G11F_B10F or RGBA16F, fragment-only.
  - DOF (per-layer blur in 2.5D): blur from a per-layer depth/CoC value. The CoD4 method is fragment-only. A 2.5D game can often simply pre-blur distant layers or blur them by layer index.
  - Color grading: a 3D LUT, fragment-only.
  - Motion blur: velocity buffer plus a gather, fragment-only. Needs MRT or an extra pass.
  - GPU particles: without compute or storage buffers on WebGL2, use CPU-simulated instanced particles, or fragment-shader state textures (float RT ping-pong) or transform feedback. Transform feedback is a GLES 3.0 feature, not verified this session.
  - GPU water (Ori): implement as a height-field simulation in fragment shaders with ping-pong float textures, or on the CPU.
- Judgment: every effect listed in the brief can run on WebGL2 with fragment passes, provided `EXT_color_buffer_float` is present. Compute only becomes necessary for features designed around it, such as large GPU particle counts with sorting or compute-based tiled lighting.

### Gaps
- No primary technical talk (GDC Vault or similar) on Ori's or Hollow Knight's rendering was found or opened. Hollow Knight (Team Cherry, Unity) rendering specifics are not covered.
- The Safari-version-specific availability of `EXT_color_buffer_float` and of `OES_texture_float_linear` (filtering 32F) was not confirmed.

## Q3. WebGPU availability as of 2026 per browser and OS; fraction of users lacking it

### Takeaway
As of October 2026, WebGPU ships in Chromium on Windows, macOS, ChromeOS, Android 12+ (Qualcomm/ARM/Intel GPUs) and some Linux configurations; in Firefox on Windows (141) and macOS (145/147); and in Safari 26 on macOS, iOS, iPadOS and visionOS. caniuse puts global support at about 87.8%, so roughly 12% of users lack it. Every iOS device below iOS 26 (Safari 15–18) lacks it, as do Firefox on Linux and Android and many Linux Chrome setups.

### Cited Findings
- gpuweb implementation status wiki (last edited Oct 2, 2026):
  - Chromium: supported on Mac, Windows x86/x64 and ChromeOS from 113. Android 12+ on ARM/Qualcomm/Intel from 121, and Imagination GPUs on Android 16+ from 139. Samsung Xclipse is TBD. Linux: Intel Gen12+ from 144, NVIDIA driver ≥535.183.01 on Wayland from 147, otherwise behind flags. Windows ARM64 is behind a flag.
  - Firefox: Windows from 141; macOS 26+ from 145 and "all macOS versions" from 147; Linux Nightly only, with Mozilla expecting to ship in 2026; Android behind a flag.
  - Safari 26: enabled by default on macOS Tahoe 26, iOS 26, iPadOS 26 and visionOS 26.
  - Source: [gpuweb wiki implementation-status](https://github.com/gpuweb/gpuweb/wiki/implementation-status)
- web.dev (Nov 25, 2025): WebGPU is supported in Chrome/Edge, Firefox and Safari 26. Firefox 141 on Windows, Firefox 145 on macOS Tahoe 26 ARM64. Linux, Android and Intel Macs were then in progress for Firefox. Chrome Android 121+ on Android 12+ with Qualcomm/ARM GPUs — [web.dev](https://web.dev/blog/webgpu-supported-major-browsers)
- WebKit, Safari 26.0 (Sep 15, 2025): "WebKit for Safari 26.0 adds support for WebGPU" and "WebGPU supersedes WebGL on macOS, iOS, iPadOS, and visionOS and is preferred for new sites and web apps." It also says WebGL "required significant translation overhead due to being derived from OpenGL" — [WebKit blog 17333](https://webkit.org/blog/17333/webkit-features-in-safari-26-0/)
- caniuse WebGPU (usage data labeled Sept 2026):
  - 87.82% global (85.8% full + 2.02% partial).
  - Safari iOS 17.4–18.7 "disabled by default"; iOS 26.0+ supported.
  - Safari macOS 26.0–27.1 TP "partial", with no reason given in the fetched text.
  - Chrome 113+, Chrome Android 156 and Samsung Internet 24+ supported.
  - Source: [caniuse webgpu](https://caniuse.com/webgpu)
- Conflict: the fetched caniuse text lists Firefox 63–162 as "Disabled by default", while the [gpuweb wiki](https://github.com/gpuweb/gpuweb/wiki/implementation-status) and [web.dev](https://web.dev/blog/webgpu-supported-major-browsers) say Firefox ships it on Windows from 141 and macOS from 145/147. caniuse may be classing Firefox by its weakest platform; that is not confirmed. Treat the wiki as authoritative for per-OS status.
- WebGL 2.0: Safari macOS and iOS first supported in 15 (10.1–14.x disabled by default). Chrome 56, Firefox 51. 97.13% global usage — [caniuse webgl2](https://caniuse.com/webgl2)

### Inferences
- Judgment: WebGL2 reaches about 97% of users and WebGPU about 88%. The roughly 9-point gap is largely iOS/iPadOS <26, Linux browsers and Firefox outside Windows/macOS. Supporting iOS Safari 15 makes a WebGL2 path mandatory regardless of WebGPU's growth.
- Judgment: because Apple says WebGPU "supersedes" WebGL, WebGL2 is the legacy path on Apple platforms. Nothing opened says it is being removed.

### Gaps
- No per-version iOS share data was opened, e.g. the share of iOS 15–18 among iOS users in Oct 2026. The exact fraction of *game-relevant* users lacking WebGPU is not confirmed.
- What caniuse's "partial" means for Safari macOS 26 was not confirmed.
- The Safari 15 release notes page returned no body text, so WebGL2's Safari 15 Metal/ANGLE implementation detail is not confirmed from Apple.

## Q4. Performance evidence: sprite batching throughput, WebGL2 vs native overhead, WebGPU vs WebGL2

### Takeaway
The only rigorous-looking primary measurement found is floooh's (Oct 2023). Per-draw overhead on the web is about 7–13× worse than native, and WebGPU in 2023 was not reliably faster than WebGL2 for many small uniform-update/draw pairs. PixiJS (2024) says WebGPU "does not automatically guarantee improved performance" and helps mainly in scenes with many batch breaks. Batching design matters more than API choice for a 2D sprite engine (judgment, supported by the PixiJS v7→v8 numbers).

### Cited Findings
- floooh, Oct 16, 2023, measuring uniform-update plus draw-call pairs before dropping below the refresh target:
  - Windows Chrome: WebGL2 about 64k, WebGPU about 16k, native D3D11 about 450k.
  - M1 Mac (120 Hz): WebGL2 about 8.5k, WebGPU about 11k, native Metal about 110k.
  - The bottleneck was `setBindGroup()` with dynamic offsets, whose cost ranged from about equal to "much higher" than WebGL2's `glUniform4fv()`. Moving to WebGPU "will not be as clear a win" as GLES3→Metal on iOS.
  - Source: [floooh blog](https://floooh.github.io/2023/10/16/sokol-webgpu.html)
- The same post describes how sokol's WebGPU backend batches a whole frame's uniforms into one `wgpuQueueWriteBuffer` at commit and caches BindGroups, because buffer mapping and per-call writes were slower — [floooh blog](https://floooh.github.io/2023/10/16/sokol-webgpu.html)
- PixiJS v8 launch (Mar 5, 2024), with three statements:
  - "WebGPU does not automatically guarantee improved performance over WebGL in all scenarios."
  - "For scenes with numerous batch breaks, such as filters, masks, and blend modes, WebGPU may offer better performance."
  - "The performance of v8 is faster for both renderers."
  - Source: [PixiJS blog](https://pixijs.com/blog/pixi-v8-launches)

  Bunnymark at 100k sprites, v7 → v8, CPU and GPU time per frame:

  | Scenario | CPU per frame | GPU per frame |
  |---|---|---|
  | All moving | ~50 ms → ~15 ms | ~9 ms → ~2 ms |
  | Static | ~21 ms → ~0.12 ms | ~9 ms → ~0.5 ms |

  Source: [PixiJS blog](https://pixijs.com/blog/pixi-v8-launches)
- SDL's WebGPU PR also notes that WebGPU buffer mapping is slow, so uploads use queue writes — [SDL PR #16020](https://github.com/libsdl-org/SDL/pull/16020)
- Search turned up blogs claiming 8.5× or ">200k vs 15k cubes" WebGPU advantages without methodology (volumeshader.dev, abratabia.com). I did not open them and they are unverified; excluded as evidence.
- The Construct blog "From WebGL to WebGPU in Construct" returned HTTP 403 and could not be read. Not confirmed.

### Inferences
- Judgment: for HK/Ori-scale 2D (thousands of sprites, not hundreds of thousands), a well-batched WebGL2 renderer has headroom. Even 2023 WebGL2 handled 8.5k–64k draws per frame in floooh's test, and a batched renderer issues far fewer draws. The bigger web-side costs are fill rate for fullscreen post passes, overdraw from painted layers and JS/wasm CPU time. Those were not measured here.
- Judgment: the 2023 WebGPU numbers are old. Implementations have matured since, but no newer primary benchmark was found.

### Gaps
- No 2025–2026 primary benchmark of WebGPU vs WebGL2 sprite throughput, or of fill-rate-bound post-processing on mobile Safari, was found.
- No published wgpu-on-WebGL2 vs raw WebGL2 overhead measurement was found.

## Q5. Shader language strategy for multi-backend

### Takeaway
There are three viable single-source strategies:
- **WGSL-first** (wgpu/naga): naga emits SPIR-V, MSL, HLSL and GLSL ES 300.
- **Vulkan-GLSL-first** (sokol-shdc): glslang → SPIR-V → SPIRV-Cross for GLSL ES/HLSL/MSL, and Tint for WGSL.
- **HLSL-first** (Diligent, SDL_shadercross): HLSL/SPIR-V → DXIL/DXBC/MSL/SPIR-V.

Whichever source is used, the WebGL2 (GLSL ES 3.00) output cannot use compute or storage buffers, so shaders must be written to that subset or carry per-target variants.

### Cited Findings
- naga front-ends: SPIR-V (primary), WGSL (primary, fully validated), GLSL (secondary, 440+ Vulkan semantics only). Back-ends: SPIR-V, MSL and HLSL (SM 5.0+) are primary; WGSL and GLSL (330+ and GLSL ES 300+) are secondary — [naga README](https://github.com/gfx-rs/wgpu/tree/trunk/naga)
- wgpu takes WGSL as its main input. Native builds translate it through naga. On browser WebGPU it is passed straight through. With the `webgl` feature, naga translates WGSL to GLSL — [gfx-rs/wgpu README](https://github.com/gfx-rs/wgpu)
- sokol-shdc:
  - Input is "annotated GLSL" (Vulkan-style 450, separate textures and samplers, `@vs/@fs/@cs/@program` tags).
  - Outputs: glsl300es (WebGL2, no compute), glsl310es (not currently supported by sokol_gfx), glsl410, glsl430 (compute), hlsl4/hlsl5, metal_macos/ios/sim, wgsl, spirv_vk.
  - Toolchain: glslang → SPIRV-Tools → SPIRV-Cross (GLSL/HLSL/MSL), plus Tint via floooh/tint-extract for WGSL.
  - Source: [sokol-shdc docs](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md)
- sokol_gfx itself does not translate shader dialects, and generated headers must match the sokol-shdc version — [floooh/sokol README](https://github.com/floooh/sokol)
- WebGPU needed texture and sampler type hints up front, so sokol-shdc gained meta-tags for unfilterable-float textures and non-filtering samplers. SDL's WebGPU PR needed a similar `//!SDLGPU_COMPAT_F32_UNFILTERABLE` hack — [floooh blog](https://floooh.github.io/2023/10/16/sokol-webgpu.html); [SDL PR #16020](https://github.com/libsdl-org/SDL/pull/16020)
- SDL_shadercross is a separate tool or library that cross-compiles HLSL or SPIR-V to SPIR-V, DXBC, DXIL and MSL. Offline compilation is preferred — [SDL3 CategoryGPU wiki](https://wiki.libsdl.org/SDL3/CategoryGPU). SDL's WebGPU PR uses WGSL, with SPIR-V→WGSL in shadercross only a possible future addition — [SDL PR #16020](https://github.com/libsdl-org/SDL/pull/16020)
- Diligent uses HLSL as its universal language. glslang converts HLSL/GLSL to SPIR-V at runtime for Vulkan. Its WebGPU build bundles Tint and Dawn. A Render State Packager precompiles shaders offline — [DiligentEngine README](https://github.com/DiligentGraphics/DiligentEngine)
- Tint is the WGSL compiler used in the Dawn-based toolchains above (sokol-shdc via tint-extract; Diligent's WebGPU build) — [sokol-shdc docs](https://github.com/floooh/sokol-tools/blob/master/docs/sokol-shdc.md); [DiligentEngine README](https://github.com/DiligentGraphics/DiligentEngine)

### Inferences
- Judgment: for an engine whose web baseline is WebGL2, write one shader source in the common subset: fragment and vertex only, uniform blocks of 16 KiB or less, at most 16 textures, at most 4 MRT outputs. Cross-compile offline to GLSL ES 3.00, plus WGSL/MSL/HLSL/SPIR-V for the other backends. An Ori-style ubershader with compile-time feature permutations fits this model, since permutations are generated offline (judgment, informed by [MCV/UK](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)).
- Judgment: if the engine is pure JS/TS on WebGL2 with no native layer, hand-written GLSL ES 3.00 needs no cross-compiler. Adding naga or sokol-shdc later would mean a build step, which `CLAUDE.md` says needs explicit approval.

### Gaps
- shaderc (Google) and bgfx's shaderc were not opened; their capabilities are not confirmed this session.
- The SPIRV-Cross repository itself was not opened. Its role is sourced only through the sokol-shdc docs.
- The quality and performance of naga's GLSL ES output relative to hand-written GLSL was not found.
