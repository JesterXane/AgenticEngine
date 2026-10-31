# wgpu for a Rust 2D/2.5D engine: version to pin, WebGL2 limits, offscreen pixel tests (native + headless Chrome), GPU timing

Research date: 2026-10-30. All version claims carry the date seen on the source. "Judgment" marks my own inference, not a sourced fact.

## Q1. Latest wgpu release, MSRV, compatibility with winit 0.31 and wasm-bindgen 0.2.130, breaking-change cadence

### Takeaway
The latest wgpu on crates.io as of 2026-10-30 is **30.0.1 (published 2026-08-22)**. Its MSRV is 1.87, so toolchain 1.99.1 is fine. It needs `wasm-bindgen ^0.2.127`, which 0.2.130 satisfies. It shares `raw-window-handle ^0.6` with winit 0.31.0-beta.4. wgpu ships a breaking major roughly every three months: v23 through v30 came out between 2024-10-30 and 2026-07-01. A v31 would be due around now but is **not on crates.io yet**.

### Cited Findings
- crates.io reports `max_version` = `max_stable_version` = `newest_version` = **30.0.1**, with `updated_at` 2026-08-22T02:53:38Z — [crates.io API: wgpu](https://crates.io/api/v1/crates/wgpu)
- Publish dates and `rust_version` (MSRV) per version — [crates.io API: wgpu versions](https://crates.io/api/v1/crates/wgpu/versions):
  - 30.0.1: 2026-08-22, MSRV 1.87
  - 30.0.0: 2026-07-01, MSRV 1.87
  - 29.0.4: 2026-07-02 (a backport patch published after 30.0.0), MSRV 1.87
  - 29.0.3: 2026-05-02; 29.0.2: 2026-05-01; 29.0.1: 2026-03-26
  - 29.0.0: 2026-03-19, MSRV 1.87
  - 28.0.0: 2025-12-18, MSRV 1.92
  - 27.0.0: 2025-10-01, MSRV 1.88 (27.0.1 followed on 2025-10-02)
  - 26.0.0: 2025-07-10, MSRV 1.84
  - 25.0.0: 2025-04-10, MSRV 1.84
  - 24.0.0: 2025-01-15 (MSRV not recorded)
  - 23.0.0: 2024-10-30 (MSRV not recorded)
  - None of these versions is yanked.
- The CHANGELOG headings give the same dates: v30.0.1 (2026-08-21), v30.0.0 (2026-07-01), v29.0.4 (2026-07-01), v29.0.0 (2026-03-18), v28.0.0 (2025-12-17). The changelog has an "Unreleased" section and no v31 heading. One date looks wrong: the heading "v28.0.1 (2025-03-01)" is earlier than v28.0.0, which looks like a typo, and the crates.io list I read does not show a 28.0.1 — [wgpu CHANGELOG.md (trunk)](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- The v29.0.0 notes say "This release has an MSRV of **1.87**", which is *lower* than v27 (1.88) and v28 (1.92) — [CHANGELOG](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- Cadence and MSRV policy: "we release a breaking version every three months". Raising the `wgpu` MSRV counts as a breaking change, so it can only rise in those releases. The MSRV of `wgpu` and of core/hal/naga/types is 1.87. `wgpu-core` must not need a newer Rust than Firefox's nightly MSRV, and `wgpu` must not need a newer one than Servo's — [wgpu README](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/README.md)
- Repo-internal MSRV (tests and examples): the README says 1.95, but trunk's `ci.yml` sets `REPO_MSRV: "1.96.1"`, `WGPU_MSRV: "1.87"` and `CORE_MSRV: "1.87"`. The two sources disagree on the repo MSRV, which probably means trunk is moving; it does not affect consumers — [README](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/README.md); [ci.yml](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/.github/workflows/ci.yml)
- wgpu 30.0.1 dependencies:
  - `raw-window-handle ^0.6.2`, required.
  - On wasm32 (not emscripten), these are optional: `wasm-bindgen ^0.2.127`, `wasm-bindgen-futures ^0.4.77`, `web-sys ^0.3.104` (features HtmlCanvasElement and OffscreenCanvas) and `js-sys ^0.3.104`.
  - `wgpu-core`, `wgpu-hal`, `wgpu-types` and `naga` are all `^30.0.0`.
  - [crates.io API: wgpu 30.0.1 deps](https://crates.io/api/v1/crates/wgpu/30.0.1/dependencies)
- Release notes on wasm-bindgen: v30.0.0 upgraded the vendored WebGPU bindings to wasm-bindgen 0.2.115, and the v30.0.1 patch raised them to 0.2.127 — [CHANGELOG](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- winit 0.31.0-beta.4 depends on `raw-window-handle ^0.6` (required, `std` feature) and has no rwh_05 shim. It has no direct dependency on `wasm-bindgen`, `web-sys` or `js-sys`; its web support comes through `winit-web =0.31.0-beta.4` — [crates.io API: winit 0.31.0-beta.4 deps](https://crates.io/api/v1/crates/winit/0.31.0-beta.4/dependencies)
- Breaking changes in recent majors that touch surface and window code — [CHANGELOG](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md):
  - v29: `Surface::get_current_texture` now returns a `CurrentSurfaceTexture` enum instead of `Result<SurfaceTexture, SurfaceError>`.
  - v29: `DisplayHandle` is optional when creating a surface if one was already passed to `InstanceDescriptor`. With winit, it "can be populated using `EventLoop::owned_display_handle`".
  - v30: `SurfaceConfiguration` gained a required `color_space` field. `SurfaceColorSpace::Auto` keeps the old behavior.
  - v30: GLES supports only the sRGB color space (no extended sRGB, Display P3 or HDR).
- Unreleased, on trunk after 30.0.1: a new `Features::UNRESTRICTED_BYTES_PER_ROW`, so `bytes_per_row` "need only be a multiple of the texel block copy size, not of 256". There is also a DX12 fix that zeroes the padding bytes after `copy_texture_to_buffer` — [CHANGELOG](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- The companion crate `wgpu-profiler` 0.28.0 (2026-07-31) depends on `wgpu ^30.0.0`. Its dev-dependency is still `winit ^0.30` — [crates.io API: wgpu-profiler](https://crates.io/api/v1/crates/wgpu-profiler); [deps](https://crates.io/api/v1/crates/wgpu-profiler/0.28.0/dependencies)

### Inferences
- Judgment: pin `wgpu = "=30.0.1"`.
  - The MSRV (1.87) is well under 1.99.1.
  - The wasm-bindgen requirement (^0.2.127) accepts the pinned 0.2.130.
  - wgpu and winit 0.31 share raw-window-handle 0.6, so `Instance::create_surface(window)` should type-check. I did not compile it.
- Judgment: expect a v31 any week. The ~3-month cadence puts the next major around Sep–Oct 2026, and the 2025 majors landed on Oct 1 and Dec 17, so the gaps have stretched to 3–3.5 months. Budget one migration per quarter if you track the latest. The surface API changed in both v29 and v30, so isolating `Surface` code behind the engine's own render-backend trait limits the churn.
- Judgment: the wasm-bindgen version (0.2.130) must equal the wasm-bindgen-cli / test-runner version. wgpu's caret requirement allows that, but a future wgpu that requires `^0.2.13x` above your pin would force a CLI bump.

### Gaps
- Whether wgpu v31 is imminent: there is no v31 heading or milestone on the pages I read, so this is not confirmed.
- I did not compile wgpu 30.0.1 against winit 0.31.0-beta.4. Compatibility is inferred from the shared `raw-window-handle ^0.6` requirement only.
- Why 29.0.4 shipped after 30.0.0: not confirmed (a backport is likely).

## Q2. The WebGL2 (GLES) backend: limits and flags, 2D-relevant issues, and how WebGPU vs WebGL2 is chosen on the web

### Takeaway
On WebGL2, wgpu reports `Limits::downlevel_webgl2_defaults()`:
- **no compute** and **zero storage buffers or storage textures** in any stage
- a **2048** guaranteed 2D texture size (the actual adapter value comes from `GL_MAX_TEXTURE_SIZE`)
- 256 array layers, a 16 KiB uniform binding and 4 color attachments
- no `BASE_VERTEX`, no indirect draws and no binding arrays

MSAA is reported as at least 2x/4x. sRGB surfaces are presented through an extra shader pass. The canvas is created with `antialias:false`. A WebGL adapter **requires a `compatible_surface`** (a canvas). With both the `webgpu` and `webgl` features on, the backend is decided when the instance is created: use `wgpu::util::new_instance_with_webgpu_detection` (async) to get a real fallback to WebGL2.

### Cited Findings
- `downlevel_webgl2_defaults()` "are guaranteed to be compatible with GLES-3.0 and WebGL2" — [wgpu-types 30.0.1 limits.rs](https://docs.rs/wgpu-types/latest/src/wgpu_types/limits.rs.html). Values, as defaults / downlevel / **webgl2**:
  - max_texture_dimension_2d: 8192 / 2048 / **2048**
  - max_texture_array_layers: 256 / 256 / **256**
  - max_bind_groups: **4**
  - max_storage_buffers_per_shader_stage: 8 / 4 / **0**
  - max_storage_textures_per_shader_stage: 4 / 4 / **0**
  - max_uniform_buffers_per_shader_stage: 12 / 12 / **11**
  - max_uniform_buffer_binding_size: 64 KiB / 16 KiB / **16 KiB**
  - max_vertex_attributes: **16**
  - max_color_attachments: 8 / 4 / **4**
  - max_inter_stage_shader_variables: 16 / 15 / **15**
  - every max_compute_*: **0**
- Which `DownlevelFlags` WebGL2 lacks — [DownlevelFlags docs](https://docs.rs/wgpu-types/latest/wgpu_types/struct.DownlevelFlags.html):
  - COMPUTE_SHADERS: "WebGL2, and GLES3.0 devices do not support compute".
  - INDIRECT_EXECUTION is absent.
  - READ_ONLY_DEPTH_STENCIL is absent.
  - DEPTH_TEXTURE_AND_BUFFER_COPIES is absent on GLES/WebGL.
  - BUFFER_BINDINGS_NOT_16_BYTE_ALIGNED is absent.
  - UNRESTRICTED_INDEX_BUFFER is absent.
  - VIEW_FORMATS and SURFACE_VIEW_FORMATS are absent.
  - UNRESTRICTED_EXTERNAL_TEXTURE_COPIES is absent.
  - NONBLOCKING_QUERY_RESOLVE is absent.
- The GLES adapter code sets these flags as follows — [wgpu-hal v30.0.1 gles/adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu-hal/src/gles/adapter.rs):
  - WebGL 2.0 is parsed as "OpenGL ES 3.0".
  - BASE_VERTEX needs ES 3.2, so it is off on WebGL2.
  - FRAGMENT_STORAGE needs ES 3.1 or SSBO, so it is off.
  - COMPUTE_SHADERS needs ES 3.1, so it is off.
  - INDEPENDENT_BLEND needs ES 3.2 or `GL_EXT_draw_buffers_indexed`.
  - CUBE_ARRAY_TEXTURES needs ES 3.2 or an extension.
  - MULTISAMPLED_SHADING needs ES 3.2 or `OES_sample_variables`.
  - These are always set: NON_POWER_OF_TWO_MIPMAPPED_TEXTURES, COMPARISON_SAMPLERS, SHADER_F16_IN_F32.
  - ANISOTROPIC_FILTERING is set only if max aniso ≥ 16.
- MSAA sample counts on the GL backend — [gles/adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu-hal/src/gles/adapter.rs):
  - X2/X4/X8/X16 are derived from `MAX_SAMPLES`.
  - The fallback comment reads: "The lowest supported level in GLE3.0/WebGL2 is 4X … so we always fall back to supporting 4x here". This is because some platforms, "e.g. iOS Safari", return 0 for MAX_SAMPLES.
- Other values from the same file — [gles/adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu-hal/src/gles/adapter.rs):
  - Max 2D texture size is read from `GL_MAX_TEXTURE_SIZE`, and array layers from `MAX_ARRAY_TEXTURE_LAYERS`.
  - `max_binding_array_elements_per_shader_stage: 0`, so there are no bindless texture arrays.
  - `FULLY_FEATURED_INSTANCING` and `INDIRECT_FIRST_INSTANCE` need GL 4.2 and `ARB_shader_draw_parameters`, which means never on WebGL. Plain instanced draws are not gated by these flags.
  - Float32 filterable needs `OES_texture_float_linear`; float renderable needs `EXT_color_buffer_float`.
  - Compile-time WebGL gates include `EMULATE_BUFFER_MAP` and `GET_BUFFER_SUB_DATA`.
- How the WebGL surface works — [wgpu-hal v30.0.1 gles/web.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu-hal/src/gles/web.rs):
  - The context is requested as `"webgl2"` with only `antialias: false` set. `premultipliedAlpha`, `preserveDrawingBuffer` and `alpha` are left at browser defaults.
  - `supports_srgb()` returns true because "present.frag takes care of handling srgb conversion". sRGB swapchain formats draw a full-screen triangle with an `srgb_present` shader into the back buffer. Non-sRGB formats use `blit_framebuffer` with NEAREST and a Y-flip, because "GL's presentation is not flipped" while "main rendering is".
  - OffscreenCanvas surfaces are supported, via `create_surface_from_offscreen_canvas` and `RawWindowHandle::WebOffscreenCanvas`.
- Background on sRGB: WebGL2 supports sRGB textures and framebuffers, but there is no way to ask for an sRGB backbuffer — [jgilbert, "sRGB WebGL" (HackMD)](https://hackmd.io/@jgilbert/sRGB-WebGL). I saw this only as a search snippet and did not open the page, so it is not fully confirmed.
- On the web, WGSL is translated by Naga to GLSL when the `webgl` feature is used. Without it, WGSL is passed through to the browser's WebGPU — [README](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/README.md)
- The feature flags in 30.0.1 — [docs.rs wgpu 30.0.1](https://docs.rs/wgpu/latest/wgpu/):
  - `webgpu` is on by default: "Enables the WebGPU backend on WebAssembly".
  - `webgl` is opt-in: "Enables the GLES backend on WebAssembly only".
  - `noop` is "the noop backend for testing", and is used only if explicitly enabled through `NoopBackendOptions`.
- How `Instance::new` picks the WebGPU or WebGL backend — [instance.rs v30.0.1](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu/src/api/instance.rs):
  - It uses the WebGPU context if WebGPU is the only compiled backend, or if `Backends::BROWSER_WEBGPU` is requested **and** the browser's `navigator.gpu` property is present.
  - Otherwise it falls through to wgpu-core, which is the WebGL/GLES path.
- `wgpu::util::new_instance_with_webgpu_detection(desc) -> Instance` is async. It creates the instance "but disabling Backends::BROWSER_WEBGPU if no WebGPU support was detected", checking via `is_browser_webgpu_supported`. The docs say to prefer it "over Instance::new if you want to target WebGPU", because `Instance::new` is synchronous and cannot fully determine support — [docs.rs](https://docs.rs/wgpu/latest/wgpu/util/fn.new_instance_with_webgpu_detection.html)
- "When targeting WebGL2, a compatible_surface must be specified; using RequestAdapterOptions::default() will not succeed" — [Instance docs](https://docs.rs/wgpu/latest/wgpu/struct.Instance.html); and on `compatible_surface`: "For WebGL, this is strictly required, as an adapter can not be created without a surface" — [RequestAdapterOptions docs](https://docs.rs/wgpu-types/latest/wgpu_types/struct.RequestAdapterOptions.html)
- The README rates WebGL2 as 🆗 (downlevel/best-effort) and WebGPU on wasm as first class — [README](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/README.md)
- A known iOS 15 WebGL2 issue: WebKit bug 230107, "[WebGL2, Safari 15 - iOS15] Problems with drawElements in some conditions".
  - Symptom: rendering stalls at 5000+ ms per frame, then the page crashes. It was seen with Metal-backed WebGL on an iPhone XS, an iPhone 12 and an iPad.
  - Cause: the provoking-vertex rewrite in a flat-shaded shader.
  - Fixed in WebKit r283014 on 2021-09-23. The iOS release that shipped the fix is not stated.
  - [WebKit Bugzilla 230107](https://bugs.webkit.org/show_bug.cgi?id=230107)

### Inferences
- Judgment: for a 2D/2.5D engine, design to `downlevel_webgl2_defaults()` as the baseline:
  - Uniform or vertex-buffer sprite batching with instancing, and no storage buffers.
  - Texture atlases or texture arrays of up to 256 layers, rather than binding arrays.
  - Atlas pages of 2048² or smaller unless the adapter reports more.
  - At most 4 color attachments.
  - No compute-based particles or lighting on the web baseline. They can be gated behind a WebGPU/native capability check.
- Judgment: avoid relying on `base_vertex` (absent on WebGL2) and keep uniform bindings 16-byte-aligned in size (BUFFER_BINDINGS_NOT_16_BYTE_ALIGNED is absent).
- Judgment: MSAA 4x is the only sample count you can count on. For pixel art you probably want no MSAA at all.
- Judgment: the sRGB present shader on WebGL2 adds a full-screen pass, and it is one place native and web output can differ. A render test that reads back an offscreen texture (Q3/Q4) bypasses the present path, so swapchain/present needs its own separate test if it matters.
- Judgment: since a WebGL adapter needs a surface, headless browser tests must create a canvas or OffscreenCanvas even when they render only to offscreen textures.

### Gaps
- I did not read wgpu's current issue tracker for open WebGL2 bugs relevant to 2D (blending, premultiplied alpha, readback). Not confirmed.
- Whether wgpu-on-WebGL works on iOS Safari 15.0 specifically: no wgpu-specific source found. The only evidence is the iOS-15 WebKit bug above, fixed in a later build.
- The exact behavior of `is_browser_webgpu_supported` (whether it calls `requestAdapter` or only checks `navigator.gpu`): not opened.

## Q3. Offscreen rendering and readback natively, software adapters, and how wgpu, Bevy, vello and iced compare images in CI

### Takeaway
The building blocks:
- Render to a `Texture` with `RENDER_ATTACHMENT | COPY_SRC` and no surface.
- `copy_texture_to_buffer` with `bytes_per_row` padded to **256** (`COPY_BYTES_PER_ROW_ALIGNMENT`), then `map_async`.
- On Windows CI, wgpu itself installs **WARP 1.0.20 from NuGet** next to the test binary. It also installs Mesa 26.1.3 llvmpipe/lavapipe on Windows and Linux.

Tolerance strategies in the wild:
- wgpu uses **NVIDIA FLIP** with mean or percentile thresholds, and per-renderer reference images.
- iced uses **exact** RGBA or SHA-256 matching, again with per-renderer files.
- Bevy uploads screenshots to an external service, Pixel Eagle.

### Cited Findings
- `COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256`: "Buffer-texture copies must have bytes_per_row aligned to this number. This doesn't apply to Queue::write_texture, only to copy_buffer_to_texture() and copy_texture_to_buffer()" — [docs.rs](https://docs.rs/wgpu/latest/wgpu/constant.COPY_BYTES_PER_ROW_ALIGNMENT.html)
- `force_fallback_adapter`: "Indicates that only a fallback adapter can be returned. This is generally a 'software' implementation on the system" — [RequestAdapterOptions docs](https://docs.rs/wgpu-types/latest/wgpu_types/struct.RequestAdapterOptions.html)
- Environment variables honored by tests, examples and `::from_env()`: `WGPU_BACKEND` (comma list of vulkan, metal, dx12, gl), `WGPU_ADAPTER_NAME` (a case-insensitive substring) and `WGPU_DX12_COMPILER` (dxc, static-dxc or fxc) — [README](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/README.md)
- How wgpu's own test suite is organized — [docs/testing.md](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/docs/testing.md):
  - GPU tests (`tests/tests/wgpu-gpu`) use a `#[apply(gpu_test!)]` harness that runs each test on every available adapter. Its parameter system handles unsupported adapters and expected failures caused by drivers.
  - Example tests use `nv-flip` image comparison "within tolerance of the expected output".
  - Validation and trace tests use the `noop` backend, which "does not connect to a real GPU".
  - Linux CI sets `LVP_POISON_MEMORY=true` so llvmpipe/lavapipe fills new memory with non-zero values and uninitialized reads fail.
  - Commands are `cargo xtask test` and `cargo nextest`.
- How wgpu's image comparison works — [tests/src/image.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/tests/src/image.rs):
  - `ComparisonType::Mean(f32)` fails if the mean FLIP error is above the value.
  - `ComparisonType::Percentile { percentile, threshold }` fails if that percentile of FLIP error exceeds the threshold. The docs suggest thresholds of 0.01–0.1, and high percentiles (95–99%) for errors that are large but confined to a small area.
  - Alpha is stripped before FLIP, using `nv_flip::DEFAULT_PIXELS_PER_DEGREE`.
  - It writes `{stem}-{backend-name-driver}-actual.png` and a magma-colored `-difference.png`.
  - A missing or mis-sized reference is silently **written and passes**.
  - The comparison is compiled out (a no-op) on wasm32 and miri.
- The wgpu CI job `gpu-test` — [ci.yml](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/.github/workflows/ci.yml):
  - Runners: windows-2022, macos-14 and ubuntu-24.04.
  - Windows installs DXC, WARP, the Agility SDK, Mesa and the Vulkan SDK. Linux installs the Vulkan SDK and Mesa.
  - Env: `WGPU_DX12_COMPILER=dxc`, `WGPU_CI=true`, `LVP_POISON_MEMORY=true`.
  - It uploads `**/*-actual.png` and `**/*-difference.png` as artifacts, and prints `.gpuconfig` to show which adapters were available.
- WARP install (`cargo xtask install-warp`) — [xtask/src/install_warp.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/xtask/src/install_warp.rs):
  - Downloads `https://www.nuget.org/api/v2/package/Microsoft.Direct3D.WARP/1.0.20`.
  - Extracts `build/native/bin/x64/d3d10warp.dll` and copies it to `{target_dir}/` and `{target_dir}/deps/`, so test binaries load it.
- Mesa install — [install-mesa action](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/.github/actions/install-mesa/action.yml):
  - Version 26.1.3.
  - Linux: from `gfx-rs/ci-build` releases (`libvulkan_lvp.so` with a self-written icd.json, `VK_DRIVER_FILES`).
  - Windows: from `pal1000/mesa-dist-win` (`mesa3d-26.1.3-release-msvc.7z`). llvmpipe is provided through `opengl32.dll` and `libgallium_wgl.dll`, lavapipe through `vulkan_lvp.dll` and `lvp_icd.x86_64.json`. The action sets `VK_DRIVER_FILES` and `GALLIUM_DRIVER=llvmpipe`, and copies the DLLs into target-dir and target-dir/deps.
- WARP, per Microsoft — [Microsoft Learn: WARP guide (updated 2025-07-24)](https://learn.microsoft.com/en-us/windows/win32/direct3darticles/directx-warp):
  - A "high speed, fully conformant software rasterizer".
  - Windows 10 1709+ WARP supports D3D12 feature levels 12_0 and 12_1, and FL 12_2 is coming in a future Windows 11 update.
  - For D3D12 you get it via `IDXGIFactory4::EnumWarpAdapter`.
  - NuGet WARP DLLs are "for developers to use for testing"; you place `D3d10warp.dll` next to the exe. They "cannot be redistributed".
  - Supports up to 8x MSAA.
  - "WARP can help provide a more deterministic or debuggable result in some cases". Where WARP and hardware differ slightly, the differences "are found to be within the tolerances defined by the Direct3D 10 specification".
- vello — [vello ci.yml](https://raw.githubusercontent.com/linebender/vello/main/.github/workflows/ci.yml); [vello_tests README](https://raw.githubusercontent.com/linebender/vello/main/vello_tests/README.md):
  - Native GPU snapshot tests run on ubuntu-latest with Mesa from `ppa:kisak/turtle` (xvfb, libgl1-mesa-dri, mesa-vulkan-drivers), and on macos-latest. CI says this setup was adapted from Bevy.
  - The windows-latest job runs with the GPU off: "The windows runners theoretically have CPU fallback for GPUs, but this failed in initial testing". WARP is not mentioned.
  - Snapshots live in Git LFS, with a cache job to save bandwidth.
  - WebGL tests: `wasm-pack test --headless --chrome --features webgl --release`, with `webdriver.json` timeouts of 1200 s. Failing tests append their diff image to the page.
- Bevy `example-run.yml` — [Bevy example-run.yml](https://raw.githubusercontent.com/bevyengine/bevy/main/.github/workflows/example-run.yml):
  - Runs each example under `CI_TESTING_CONFIG=<ron>` and `bevy_ci_testing`.
  - Platforms: macos-14 (Metal), ubuntu (Mesa from kisak PPA under `xvfb-run`; not on PRs) and windows-latest (`WGPU_BACKEND=dx12`; not on PRs).
  - Screenshots are uploaded as artifacts and sent to the Pixel Eagle service (`send-screenshots-to-pixeleagle.yml`). The tolerance logic lives outside this file.
- iced `Snapshot` — [iced test/src/simulator.rs](https://raw.githubusercontent.com/iced-rs/iced/master/test/src/simulator.rs); iced_test 0.14.0 on [docs.rs](https://docs.rs/iced_test/latest/iced_test/):
  - `matches_image` compares raw RGBA bytes to a PNG with **exact equality**. `matches_hash` compares a SHA-256 of the RGBA buffer.
  - File names embed the renderer name (`{stem}-{renderer}.png` or `.sha256`).
  - A missing baseline is written and passes.
  - The backend is selected with `ICED_TEST_BACKEND`.
- FLIP itself is NVIDIA's LDR-FLIP/HDR-FLIP image-error metric "for visualizing and communicating the errors in rendered images" (Andersson/Ebelin, Nilsson, Akenine-Möller et al., 2020), released under BSD-3-Clause — [NVlabs/flip](https://github.com/NVlabs/flip)

### Inferences
- Judgment: a robust Windows-first setup is the one wgpu itself uses:
  - Download the pinned NuGet WARP DLL (1.0.20) into `target/<profile>/` and `deps/`.
  - Select it with `WGPU_BACKEND=dx12` plus `force_fallback_adapter: true`, or by adapter name ("Microsoft Basic Render Driver"; that name is not confirmed from a source I opened).
  - This gives the same rasterizer locally and in GitHub Actions.
  - Optionally add Mesa lavapipe for a Vulkan path on Windows and Linux (Steam Deck).
- Judgment: golden images should be **per-adapter** (iced and wgpu both key file names on renderer/backend/driver), or tolerance-checked against a single reference:
  - **Exact or hash** matching is viable only when you pin one software adapter (for example WARP 1.0.20, or SwiftShader in a pinned Chrome) and avoid MSAA, filtering edge cases and transcendentals.
  - **FLIP mean/percentile** (as in wgpu) is better when comparing across GPUs.
  - For 2D pixel art with nearest sampling, a per-channel absolute threshold (for example ≤1–2/255) plus a cap on the count of differing pixels is a simpler, explainable alternative. This is my design idea and is not sourced.
- Judgment: copy one behavior and fix two others from wgpu's harness:
  - Copy: upload the actual and diff PNGs as CI artifacts.
  - Fix: do **not** auto-pass when the reference is missing. That conflicts with the "never weaken a test" rule; fail instead and require an explicit opt-in env var to bless.
  - Fix: wgpu's comparison is compiled out on wasm, so a web-side comparator has to be written separately.
- Judgment: the `nv-flip` crate would be a new dependency, which needs owner approval under rule 4.
- Judgment: a `noop` backend exists in wgpu 30 for logic and validation tests that need a `Device` without a GPU.

### Gaps
- Whether `force_fallback_adapter` maps to WARP on the DX12 backend in wgpu 30: I did not open the dx12 instance code. Not confirmed.
- vello's actual diff tolerance: the source file paths 404'd (`vello_test_support/src/diff.rs`). Not confirmed.
- How Pixel Eagle (Bevy) computes tolerance: not opened.
- Concrete evidence that WARP output is bit-identical run-to-run or across WARP versions: not confirmed. Microsoft says only "more deterministic … in some cases".
- Whether GitHub `windows-latest` runners expose the system WARP via DXGI: vello's comment suggests problems, but nothing authoritative.

## Q4. Headless Chrome: WebGL2 support, SwiftShader/ANGLE flags, canvas readback in wasm-bindgen-test, determinism

### Takeaway
Since Chrome 132, `--headless` *is* the new headless mode; the old one is the separate `chrome-headless-shell`. Automatic WebGL fallback to SwiftShader was deprecated from Chrome 130 and removed (targeted for desktop M137). On a GPU-less machine, **WebGL needs `--enable-unsafe-swiftshader`**, optionally with `--use-gl=angle --use-angle=swiftshader-webgl`, or `--use-angle=swiftshader` to force SwiftShader. wgpu's own browser tests pass exactly `--enable-unsafe-swiftshader` to Playwright Chromium. wasm-bindgen-test runs in a real page, so tests can create canvases and read pixels. Chrome args go in `webdriver.json` under `goog:chromeOptions`.

### Cited Findings
- "Since Chrome 132.0.6793.0 the old Headless mode is only available as a standalone binary named `chrome-headless-shell`". "Chrome now has unified Headless and headful modes". Since Chrome 112, headless "creates, but doesn't display, any platform windows". The page says nothing about GPU or WebGL — [Chrome for Developers: Headless (updated 2024-10-21)](https://developer.chrome.com/docs/chromium/headless)
- Chromium's SwiftShader doc — [Chromium docs/gpu/swiftshader.md (main)](https://chromium.googlesource.com/chromium/src/+/main/docs/gpu/swiftshader.md):
  - "WebGL context creation will soon fail instead of falling back to SwiftShader".
  - Flags for SwANGLE as the GLES driver: `--use-gl=angle --use-angle=swiftshader`.
  - Flags for the unsafe WebGL fallback: `--use-gl=angle --use-angle=swiftshader-webgl --enable-unsafe-swiftshader`.
  - SwiftShader is useful on "systems that are headless or do not have a supported GPU", but is "not intended for running untrusted content".
- "Intent to Remove: SwiftShader Fallback" (blink-dev, 2025-02-13) — [blink-dev](https://groups.google.com/a/chromium.org/g/blink-dev/c/yhFguWS_3pM/m/oLrB5up_BwAJ):
  - The deprecation began in Chrome 130, with removal on desktop estimated at Chrome 137.
  - Headless and testing use "will still be supported by opting in" with `--enable-unsafe-swiftshader`.
  - Later replies suggest the timeline was under review.
- Other browsers' policy pages give different dates. Samsung says WebGL creation began failing in M139; Microsoft Edge pages say 139 in one place and 144 in another. These are not Chrome-authoritative — [Samsung policy](https://developer.samsung.com/browser/policy/enable-unsafe-swift-shader.html); [MS Edge policy](https://learn.microsoft.com/en-us/DeployEdge/microsoft-edge-policies/enableunsafeswiftshader). Seen as search snippets only; not opened.
- wgpu's own browser test runner — [xtask/src/test_wasm.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/xtask/src/test_wasm.rs); [tests/wasm/runner/index.js](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/tests/wasm/runner/index.js):
  - `cargo xtask test-wasm` builds `wgpu-test` (`--test wgpu-gpu`) and `wgpu-examples` for wasm32 with features `webgl,exhaust` and `--cfg wasm_test`.
  - It runs them with Node and Playwright Chromium, launched with exactly one arg, `--enable-unsafe-swiftshader`. The comment says "Playwright >=1.59 sets this flag automatically" but it is kept to avoid "confusing errors".
  - Tests report pass or fail through `sessionStorage`.
  - It does not use wasm-bindgen-test-runner. The CI job sets `WASM_BINDGEN_TEST_TIMEOUT: 300`.
- vello runs its WebGL snapshot tests with `wasm-pack test --headless --chrome --features webgl --release` on ubuntu-latest **without any extra Chrome flags** in the workflow or `webdriver.json`, which holds only timeouts — [vello ci.yml](https://raw.githubusercontent.com/linebender/vello/main/.github/workflows/ci.yml); [vello webdriver.json](https://raw.githubusercontent.com/linebender/vello/main/vello_tests/webdriver.json)
- wasm-bindgen-test in browsers — [wasm-bindgen guide: testing in browsers](https://wasm-bindgen.github.io/wasm-bindgen/wasm-bindgen-test/browsers.html):
  - `wasm_bindgen_test_configure!(run_in_browser)` (or `WASM_BINDGEN_USE_BROWSER=1`) runs tests in a browser page, with worker variants available.
  - `CHROMEDRIVER` sets the driver path.
  - `NO_HEADLESS=1` serves the tests for interactive debugging.
  - Extra Chrome args go in `webdriver.json` (crate root, or the path in `WASM_BINDGEN_TEST_WEBDRIVER_JSON`) under `"goog:chromeOptions"`. "the `headless` argument is always enabled".
- `readPixels(x, y, w, h, format, type, pixels)`: x and y are measured "from the lower left corner". In WebGL2 it gains pixel-pack-buffer `offset` and `dstOffset` overloads. Reading into a `Uint8Array` with RGBA/UNSIGNED_BYTE is the example given — [MDN readPixels](https://developer.mozilla.org/en-US/docs/Web/API/WebGLRenderingContext/readPixels)
- wgpu's WebGL context sets only `antialias:false`, leaving `preserveDrawingBuffer` at the browser default — [gles/web.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu-hal/src/gles/web.rs)
- A third-party blog (Microlink) reports that `--use-angle=gl` on Mesa llvmpipe was ~4× faster than SwiftShader for a three.js scene. It also says `--disable-gpu` silently forces SwiftShader back on. This is a vendor post, not authoritative — [microlink: WebGL without a GPU](https://microlink.io/blog/webgl-without-a-gpu). Seen as a search snippet only; not opened.

### Inferences
- Judgment: for the pinned Chrome for Testing 156, add `"goog:chromeOptions": {"args": ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"]}` (or `swiftshader-webgl`) to `webdriver.json`:
  - This makes WebGL2 available on GPU-less CI.
  - It also forces the same software rasterizer on a developer's Windows machine that has a real GPU, so goldens agree locally and in CI.
  - Without `--use-angle=swiftshader`, headless Chrome on a machine with a GPU will probably use the hardware ANGLE backend (D3D11 on Windows). That would make golden images machine-dependent. Not confirmed from a source I opened.
- Judgment: for in-browser readback, prefer the **same wgpu path as native**:
  - Render to an offscreen texture, `copy_texture_to_buffer` with 256-byte padding, then `map_async`.
  - On WebGL this is emulated by wgpu (the `EMULATE_BUFFER_MAP` / `GET_BUFFER_SUB_DATA` gates), so tests exercise identical engine code.
  - A canvas is still needed for adapter creation (`compatible_surface`); an OffscreenCanvas works.
  - Reading the presented canvas with `readPixels` or `getImageData` is less reliable: `preserveDrawingBuffer` defaults to false, so contents may be cleared after compositing (not confirmed from an opened source). It is also bottom-left origin and goes through wgpu's sRGB present shader.
- Judgment: since wgpu's comparator is native-only, a wasm test needs the reference PNG embedded (`include_bytes!`) plus a decoder, or raw RGBA or hash goldens to avoid a PNG dependency. A hash or raw-RGBA golden fits the repo's "golden hashes as constants" style.
- Judgment: determinism risk. SwiftShader output in a pinned Chrome build should be stable run-to-run, but it will likely differ from WARP or lavapipe. Keep separate per-adapter goldens for native-WARP and web-SwiftShader rather than expecting cross-platform pixel equality, while the existing state-hash replay test keeps covering simulation determinism.

### Gaps
- Exact Chrome milestone where the SwiftShader WebGL fallback was removed (137, 139 or later): sources conflict and none I opened confirms it.
- Whether `--use-angle=swiftshader` vs `swiftshader-webgl` differ in behavior in Chrome 156: not confirmed.
- Whether WebGPU (the optional upgrade path) works in headless Chrome 156 on GPU-less CI (it would need SwiftShader Vulkan / `--enable-unsafe-webgpu`): not researched or confirmed. wgpu's own browser tests run only `webgl`.
- MDN's notes on `preserveDrawingBuffer` and on readback after compositing: not on the page opened.

## Q5. GPU timing: timestamp-query support per backend, and alternatives

### Takeaway
`Features::TIMESTAMP_QUERY` is supported on Vulkan, DX12, Metal, GL (only with `GL_ARB_timer_query`) and WebGPU. wgpu's GLES adapter never enables it via the WebGL `EXT_disjoint_timer_query_webgl2` extension, so **WebGL2 has no GPU timestamps in wgpu**. The `wgpu-profiler` crate (0.28.0, built for wgpu 30) wraps timer queries into scopes.

### Cited Findings
- `TIMESTAMP_QUERY` supported platforms: "Vulkan, DX12, Metal, OpenGL (with GL_ARB_timer_query), WebGPU". Raw values are multiplied by `Queue::get_timestamp_period` to get nanoseconds — [wgpu-types Features](https://docs.rs/wgpu-types/latest/wgpu_types/struct.Features.html)
- `TIMESTAMP_QUERY_INSIDE_ENCODERS` and `TIMESTAMP_QUERY_INSIDE_PASSES` are native-only:
  - Supported on Vulkan, DX12, Metal (AMD and Intel only, not Apple GPUs) and GL with ARB_timer_query.
  - INSIDE_PASSES is "generally unavailable on tile-based rasterization GPUs".
  - `PIPELINE_STATISTICS_QUERY` is Vulkan and DX12 only.
  - [wgpu-types Features](https://docs.rs/wgpu-types/latest/wgpu_types/struct.Features.html)
- In wgpu-hal's GLES adapter, the timestamp features are gated only on `GL_ARB_timer_query`. There is no `EXT_disjoint_timer_query` path and no WebGL-specific timestamp path — [gles/adapter.rs v30.0.1](https://raw.githubusercontent.com/gfx-rs/wgpu/v30.0.1/wgpu-hal/src/gles/adapter.rs)
- `EXT_disjoint_timer_query_webgl2` is the WebGL2 version of the extension. MDN marks it as not Baseline: "does not work in some of the most widely-used browsers" — [MDN EXT_disjoint_timer_query](https://developer.mozilla.org/en-US/docs/Web/API/EXT_disjoint_timer_query)
- The v30.0.0 changelog: "Implemented query set initialization tracking, ensuring unwritten query slots resolve to 0; avoiding UB" — [CHANGELOG](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/CHANGELOG.md)
- `wgpu-profiler` 0.28.0 (2026-07-31): "Simple profiler scopes for wgpu using timer queries". It requires `wgpu ^30.0.0`, with optional puffin and tracy-client integrations — [crates.io wgpu-profiler](https://crates.io/api/v1/crates/wgpu-profiler); [deps](https://crates.io/api/v1/crates/wgpu-profiler/0.28.0/dependencies)

### Inferences
- Judgment: treat GPU timing as an optional, capability-gated debug feature. Check `adapter.features().contains(TIMESTAMP_QUERY)` and fall back to CPU frame time.
  - On the WebGL2 baseline, use CPU-side `performance.now()` around submit, or `requestAnimationFrame` deltas. These measure CPU and frame pacing, not GPU work.
  - On WebGPU, the feature exists in wgpu, but browser availability (Chrome's `timestamp-query`, possibly quantized) is not confirmed.
- Judgment: `wgpu-profiler` 0.28 lines up with a wgpu 30 pin, but it is a new dependency that needs approval. Its dev-dependency on winit 0.30 does not affect consumers.

### Gaps
- Whether Chrome 156 exposes WebGPU `timestamp-query` without flags, and its precision or quantization: not researched.
- Browser support for `EXT_disjoint_timer_query_webgl2` (Chrome, Safari, iOS 15): the MDN compatibility table was not rendered in the fetched text. Not confirmed.
- Whether DX12-on-WARP supports timestamp queries: not confirmed.
