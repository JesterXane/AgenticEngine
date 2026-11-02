# 3b-GI Phase 1: engine findings

The brief's Phase 1 (`docs/2d-gi-brief.md`, lines 46-59), answered from the code on Nov 1, 2026, at commit `6287816` ("Add the timing harness (3b-P step 5)"). This stops at the brief's checkpoint: no design, no research, no engine code.

**Labels.** Every statement in answers 1 to 8 is **Verified** (code or doc cited by file and line) unless marked **Unconfirmed** (not checked, or needs a device or the owner) or **Judgment** (mine). No measurements were run for this report.

**What I couldn't see.** 3b-P step 6 (HDR display output) and any in-progress gate decisions are not in this worktree: `ROADMAP.md:97` lists step 6 without "done", `DECISIONS.md` has no step 6 row, and the code has no HDR surface path (answer 2). If the main checkout has uncommitted step 6 work, answers 2 and 4 may be out of date on output color.

## 1. Graphics backend, API, shading language, minimum level

- **Crate:** wgpu `=30.0.1` (`Cargo.lock:2895-2896`; wgpu-core, wgpu-hal, wgpu-types and naga also 30.0.1: `Cargo.lock:2925`, `:2986`, `:3063`, `:1388`). Native features `dx12`, `metal`, `vulkan`, `wgsl`; web features `webgl`, `webgpu`, `wgsl` (`engine/render/Cargo.toml`, the two `[target...]` sections). Re-exported as `engine_render::wgpu` (`docs/spec/render.md:49`).
- **Shading language:** WGSL, written as string constants in the renderer (for example `SPRITE_SHADER`, `engine/render/src/renderer.rs:171`).
- **Toolchain:** Rust 1.99.1 (`rust-toolchain.toml`), edition 2024 (`Cargo.toml`, `[workspace.package]`).
- **Backends at startup:** natively `wgpu::Backends::PRIMARY` (`engine/host/src/app.rs:118`), high-performance adapter first, any adapter as fallback (`engine/host/src/display.rs:55-63`); on the web WebGPU first, dropped for WebGL2 when `is_browser_webgpu_supported` finds no adapter, overridable by `?gpu=webgl2` (`app.rs:201-214`; `docs/spec/host.md:73-74`).
- **Tiers:** `Tier::{WebGl2, WebGpu, Native}` from the adapter's backend (`engine/render/src/gpu.rs:16-51`), with `Capabilities` probes (`gpu.rs:27-42`, `:110-136`).
- **Limits:** WebGL2 opens with `Limits::downlevel_webgl2_defaults()` raised to the adapter's texture sizes; WebGPU and native open with the adapter's own limits (`gpu.rs:66-72`).
- **Features requested:** the timestamp features the adapter has (`gpu.rs:80`, `engine/render/src/timing.rs:35-37`), `RG11B10UFLOAT_RENDERABLE`, and BC/ASTC/ETC2 where offered (`gpu.rs:77-81`). `FLOAT32_FILTERABLE` and other optional features are not requested.
- **Minimum feature level:** WebGL2 is the floor. HDR needs `Rgba16Float` and `Rg11b10Ufloat` renderable, blendable and filterable (on WebGL2 the color-buffer-float extensions); without them the renderer falls back to 8-bit (`renderer.rs:142-170`). A browser with neither WebGPU nor WebGL2 gets the failure screen (`docs/spec/host.md:92-95`).
- **Decided platforms:** web (desktop and mobile, iOS 26 minimum), Steam on Windows and macOS, Steam Deck, and later native iOS and Android (`SPEC.md:36-38`). Native builds use Vulkan, Metal, DX12 (`SPEC.md:44`).
- **Actually exercised by tests:** WARP 1.0.20 (DX12) and Mesa 26.1.3 lavapipe (Vulkan) natively, SwiftShader WebGL2 in Chrome for Testing 156, and WebGPU in that Chrome on one pinned Intel `xe-lpg` GPU (`engine/testkit/src/pixels.rs:17-19`, `:39-47`). **Unconfirmed:** Metal, the iPhone 15, Galaxy S24, Steam Deck and an RTX GPU have not run the engine's tests or bench in this repo (only one baseline exists: `bench/baselines/intel-r-arc-tm-graphics-vulkan-desktop.txt`).

## 2. How a frame is rendered today

- **No render graph.** `Renderer::render` (`renderer.rs:3914-4713`) records every pass into one command encoder in a fixed order and submits once (`renderer.rs:4329`, `:4688`).
- **Paths:** "direct" (8-bit, no groups, no lights, no final pass) draws straight into the target (`renderer.rs:3938`); everything else splits the world into layer groups (`renderer.rs:3939-3943`, `groups::split`).
- **Pass order per frame:**
  1. Per layer group, back to front: its **light** pass into its light buffer (`renderer.rs:4335-4364`); its **item** pass (sprites, meshes, text, rays) into its target, optionally with a velocity target (`:4367-4405`); **motion** blur, three passes (`:4409-4447`); depth-of-field **blur**, two passes (`:4449-4473`); distortion **offsets** (`:4475-4500`).
  2. **Scene** composite of the groups back to front, split where a group distorts, with a **distort** resample between (`:4518-4585`); the bloom source is written in the same pass (`:4536-4543`).
  3. **Bloom** chain: first downsample, downsamples, tent upsamples (`:4586-4616`).
  4. **Frame** (output) pass: the final pass shader (bloom, exposure, tone map, LUTs, vignette, dither), then the screen pass (UI) on top (`:4617-4686`).
- **Render targets:** kept in `Option` slots on the renderer and recreated only when format or size change (`fit_offscreen`, `renderer.rs:1527-1573`); MSAA targets kept per format and size and dropped when unused (`:4307-4311`); light buffers per group (`light_targets`, `:1587`). Offscreen targets have `RENDER_ATTACHMENT | TEXTURE_BINDING` usage only, not `STORAGE_BINDING` (`renderer.rs:1548`), so compute cannot write them as they are made today.
- **Formats:** HDR group targets `Rgba16Float`, HDR scene `Rg11b10Ufloat` (`renderer.rs:130-132`); light buffers `Rgba16Float` in HDR, `Rgba8Unorm` storing light / 2 in 8-bit (`:135`, `:4149-4153`); offsets and velocity `Rg16Float` (`:934`); bloom chain `Rg11b10Ufloat` (`:4286`, `:4293`); output and host target `Rgba8UnormSrgb` (`gpu.rs:12`; `display.rs:157-161`).
- **HDR or LDR:** HDR internally by default where supported (`docs/spec/host.md:8`; `renderer.rs:142-170`), 8-bit fallback otherwise. Output is **SDR**: an 8-bit sRGB target, presented to an sRGB surface if offered (`engine/render/src/present.rs:11-16`), color space `SurfaceColorSpace::Auto` (`display.rs:67-79`). `SPEC.md:38` says the engine is SDR-only today.
- **Color space:** linear light, premultiplied alpha throughout (`DECISIONS.md:52`, "Render API"; `docs/spec/render.md:7`); sRGB encoding on store or in the presenter (`present.rs:41-42`).
- **Tone mapping and grading:** scene + bloom, times 2^exposure, Khronos PBR Neutral without its 0.04 offset (passes colors up to 0.76 exactly), sRGB-encoded 3D LUT mix, vignette in linear light, interleaved-gradient-noise dither (`final_fs`, `renderer.rs:1168-1238`; `DECISIONS.md:67`).
- **Host:** renders into an offscreen target at the render scale's size, clamped to 4096 on its longer side, then presents with linear upscaling (`display.rs:150-196`; `engine/render/src/scale.rs:17-21`).

## 3. Sprites, layers, cameras, coordinates

- **Scene graph:** retained, generational handles, two passes: `Pass::World` through the view and `Pass::Screen` in logical viewport pixels, top-left origin (`engine/render/src/scene.rs:1-19`, `:91-97`). Within a pass: integer layer, then tree order (`scene.rs:10-12`).
- **Sprite:** texture id, source rectangle in texels, size in units, anchor (0 to 1), tint (`scene.rs:58-64`); drawn as a unit quad mapped by a 2x3 affine computed in f64, stored as f32 (`engine/render/src/batch.rs:5-8`, `:426-440`).
- **Y direction:** y down, positive rotation clockwise on screen (`engine/render/src/transform.rs:1-2`; `shapes.rs:47-48`). Exception: six-way light maps use x right, **y up**, z toward the viewer (`light.rs:242`, `:289`).
- **Camera:** `engine_core::camera::Camera` (all 22 Keren techniques, f64, `docs/spec/core.md:151-197`). The render `View` is a center and zoom only (`scene.rs:110-140`), set each step by the game's render-sync system (`View::from_camera`, `scene.rs:118`; `set_view`, `:412`). The view never rotates (`batch.rs:9-10`); camera rotation is planned for 3b-C (`ROADMAP.md:103`, step 5).
- **Units:** world units are the game's own; at zoom 1 one world unit is one logical viewport pixel (`View::matrix`, `scene.rs:126-139`). The logical viewport comes from the game's `Fit` (`docs/spec/platform.md:261-266`); render size is logical size times `render_scale` (`engine/platform/src/viewport.rs:50-58`) times the quality and dynamic-resolution factor, 0.5 to 1 in 1/16 steps (`scale.rs:60-66`; `docs/spec/render.md:366-372`).
- **Layer groups:** each a layer range with its own target, scale (0.25 to 1), parallax (x, y), zoom, blur and bloom amount (`groups.rs:27-66`); each sees the camera through its own parallax and zoom (`groups.rs:56-65`), so groups have different world-to-pixel maps.
- **Interpolation:** nodes and view blend previous and current step by the frame's alpha (`scene.rs:597-604`).
- **Pixel snapping:** none today. No position snapping in batching; atlas sampling is trilinear (`renderer.rs:2428-2433`). The only rounding is group scale to sixteenths (`groups.rs:110`). The pixel-art camera, snapping and sub-pixel scrolling are 3b-C steps 1 to 3, after 3b-GI (`ROADMAP.md:103`).
- **Depth:** no depth buffer, Z or camera rotation (`DECISIONS.md:90`, "2.5D means all four"); `PointLight.height` is the only "toward the viewer" quantity (`light.rs:35-48`).

## 4. Compute, storage textures, float targets, timestamps per platform

| | WebGL2 | WebGPU (browser) | Native (DX12, Vulkan, Metal) |
| --- | --- | --- | --- |
| Compute shaders | No: `Capabilities::compute` false; storage buffers 0 (`gpu.rs:123-129`; `engine/render/tests/browser.rs:38-42`, `:62-66`) | Yes (`browser.rs:44-45`, `:74-87`), since 3b-P step 2 | Yes (`gpu.rs:66-72`; `engine/render/tests/gpu.rs:1233-1241`) |
| Storage textures | No | Yes: a 16x16 write-only `rgba8unorm` storage texture read back exactly (`engine/render/tests/common/mod.rs:2560-2620`) | Yes, same test on WARP and lavapipe |
| Float render targets | Only with the color-buffer-float extensions; SwiftShader passes (`renderer.rs:142-170`; `browser.rs:47-50`). **Unconfirmed** on real browsers (`docs/research/aaa-2d-features.md`, 4.18) | `Rgba16Float` yes; `Rg11b10Ufloat` needs `RG11B10UFLOAT_RENDERABLE`, requested where offered (`gpu.rs:80-81`) | Yes on WARP and lavapipe (`gpu.rs` tests `:1242`) |
| Timestamp queries | None (`timing.rs:1-4`; `browser.rs:41-42`) | Where the browser exposes them; Chrome rounds to 100 µs (`DECISIONS.md:104`). Safari 26: **not confirmed** (`DECISIONS.md:104`) | Where the adapter has them (`timing.rs:35-37`) |

- **Limits of what's verified:** only the tested adapters in answer 1. Float storage formats (for example `rgba16float` as a storage texture), `FLOAT32_FILTERABLE`, and compute on Metal, the iPhone, the S24 and the Deck are **Unconfirmed** from this repo.
- **No engine compute API:** the test uses wgpu directly; "an engine compute API is designed with its first real user (GI or particles)" (`DECISIONS.md:97`; `docs/spec/render.md:71`).
- **GPU timing covers render passes only:** `GpuTimer` produces `RenderPassTimestampWrites` and in-pass scopes (`timing.rs:88-123`); compute passes are not timed yet.

## 5. Existing lighting, shadows and post-processing

- **Lighting I and II (3b steps 3 and 4):** point and spot lights with Karis's windowed inverse-square falloff (`light.rs:35-60`), shape lights (sprite or mesh) and light rays (`light.rs:206-216`), ambient `LightRange`s ramped across layers (`light.rs:228`), per-node lit amount where 0 is emissive (`scene.rs:322`), glows as alpha-0 additive color (`color.rs:67`), and six-way painted light maps shaded by a pseudo-normal against four light targets (`lit_mapped`, `renderer.rs:262-293`; `LIGHT_SHADER`, `:494-532`).
- **How it works:** a light lights only its own layer group (`DECISIONS.md:64`). Each lit group gets a screen-space light buffer at its target size; lights are drawn additively as quads over their radius (no light cap); item shaders read the buffer at their pixel and do `rgb *= mix(1, ambient + light, lit)` before fog (`renderer.rs:4218-4243`, `:4335-4364`, `:509-530`). The six-way path uses 4 color attachments, the WebGL2 maximum (`renderer.rs:1497-1498`).
- **Shadows and occlusion:** none. Nothing blocks light; the only "shadow" code is text drop shadows and the cut-paper letters' poster stack (search of `engine/render/src`). No GPU distance field; the only distance transform is the CPU one for runtime glyphs (`engine/render/src/glyphs.rs:68`).
- **Post-processing:** per-group Gaussian blur with a guard band (`groups.rs:1-10`, `:230`), per-layer height fog (`fog.rs`), bloom (`bloom.rs`), distortion (HDR), motion blur (not WebGL2), the final pass (answer 2), the coverage report and overdraw view (`docs/spec/render.md:270-284`).
- **Configuration:** look settings live in the `Scene` and blend between steps (fog, lighting, bloom, finish, motion blur, wind, time: `docs/spec/render.md:38-43`); renderer settings (groups, HDR, MSAA) are set once in `Game::load` (`docs/spec/render.md:405-407`, "Open").
- **Reference outside this repo:** Meat Grinder's gore-engine branch has CPU and WebGL2 lighting with analytic shadow casters that have depth (`C:\Users\jgodowns\Desktop\MeatGrinder\src\gpu-light.js:1-7`, `src\lighting.js:36-39`), marked "Extract" in `docs/source-map.md:50`. Not ported.

## 6. Scene structure; emitters, occluders, albedo

- **Two structures.** Gameplay state is the fat-struct `World<E>` with u64 flags (`docs/spec/core.md:65-76`). Rendering is the separate retained `Scene`, updated by the game's render-sync system at the end of each step (`scene.rs:1-8`; for example `examples/sample-game/src/draw.rs:148-186`). Render state is outside the simulation hash (`DECISIONS.md:52`).
- **Emission today** can be: a `Visual::Light` node (`scene.rs:81-82`); `set_lit(handle, 0)` (unlit, so "emissive" in the sense of ignoring light: `scene.rs:322`); tints above 1 in HDR (`DECISIONS.md:62`); `Color::glow` additive shapes (`color.rs:67`); the six-way emissive mask in map B's alpha (`docs/spec/render.md:91`, `:217`).
- **Occluders:** no concept in the code.
- **Albedo:** a sprite's page color times its tint (`renderer.rs:241-247`); there is no separate albedo channel.
- **Where per-node data can attach today (facts, not a recommendation):** per-node scene settings (`set_lit`, `set_sway`: `scene.rs:322`; `docs/spec/render.md:40`); the `Visual` enum (`scene.rs:68-89`); per-texture map pages (`AtlasBuilder::add_lit`, `docs/spec/render.md:91`); per-layer ramps (`ramp::LayerRamp`, `light.rs:21`, `:228`); per-group settings (`LayerGroup`, `groups.rs:27-40`). Which one GI uses is open: see the questions.

## 7. Benchmarking, profiling, testing, CI

- **Tests:** `cargo test` per crate; the full suite is `cargo xtask check`, 11 steps: format, three clippy runs, test native, test without runtime text, test wasm (headless Chrome, SwiftShader WebGL2), test wasm WebGPU (real GPU), the Safari 26 gate, and the host-demo and look-test web builds (`xtask/src/main.rs:91-160`).
- **Headless rendering and image comparison:** offscreen `Target` plus `read_rgba` (`gpu.rs:152-262`; `docs/spec/render.md:55-59`). Pixel goldens are **exact** XXH3-64 hashes per rasterizer, kept as constants; a missing golden fails; failures write a PNG (`engine/testkit/src/pixels.rs:71`, `:151-195`; `DECISIONS.md:51`). Tolerance comparisons exist only for compressed atlases (24, or 33 for ETC2: `engine/render/tests/gpu.rs:1483`; `tests/common/mod.rs:2497`). WebGPU goldens run only on the pinned Intel `xe-lpg` and skip elsewhere (`pixels.rs:39-47`). A recording render backend logs frames as text (`engine/testkit/src/render.rs:12`, `:69`).
- **The 3b gate scenes:** `examples/look-test` diorama and feature grid at 1920x1080 with goldens (`examples/look-test/tests/look_gate.rs:17-26`), coverage budgets (`tests/look_budget.rs`), and the scene lint (`tests/look_lint.rs`).
- **Profiling:** CPU `FrameTimings`; GPU `GpuTimings` per pass label through wgpu-profiler `=0.28.0` (`timing.rs:8-31`; `Cargo.lock:3052`); `FrameCost` with every pass, samples written and target memory, measured not predicted (`docs/spec/render.md:281`); an on-screen overlay; a GPU overdraw view.
- **Benchmarks:** `cargo xtask bench [--floor desktop|deck|phone] [--save] [--compare <file>]` (`xtask/src/main.rs:63`, `:82`), implemented in `examples/look-test/src/bench.rs` (60 warm-up and 600 measured frames, floors 2560x1440, 1280x800, 1920x1080: `bench.rs:16-18`, `:27-60`), and `?bench` in the web build (`examples/look-test/src/bench_web.rs`). Regression rules: `DECISIONS.md:105-107`. One baseline exists, an Intel Arc integrated GPU on Vulkan (`bench/baselines/intel-r-arc-tm-graphics-vulkan-desktop.txt:1-6`).
- **CI:** none. The repo has no remote and no `.github` folder; ARM checks wait for hosted CI (`DECISIONS.md:108`). Everything runs locally through `cargo xtask check`.

## 8. Where the roadmap lives and its format

- `ROADMAP.md`: phases as `##` headings; sub-phases as bold bullets naming their source rows, then numbered steps, each marked **Done (date)** when finished, a **Gate:** line, checklist traits, and "Then its demo document" (for example `ROADMAP.md:97`, `:103`). Decisions are dated rows in `DECISIONS.md`; each built system gets `docs/spec/<system>.md` (`CLAUDE.md` rule 8).
- **3b-GI already has an entry** at `ROADMAP.md:98-102` with four steps (findings, research, design document at `docs/design/2d-gi.md` "or where the owner confirms", milestones), including candidates 3, 4 and 6 and the 3D-character look prototype. The brief's Phase 4 milestones would go under its step 4.

## Already decided since the brief

- **WebGPU is a browser target**, with WebGL2 fallback, a tier enum and capability probes (`SPEC.md:48`; `DECISIONS.md:90`, "AAA 2D/2.5D research checkpoint"; `:93-96`, "3b-P sequencing and step 1" through "pinning WebGPU goldens"). Code: `gpu.rs:16-51`, `app.rs:201-214`.
- **Compute on native and WebGPU** (`DECISIONS.md:97`, "3b-P step 2, the compute tier"); native-only compute features allowed (`DECISIONS.md:90`). No engine compute API yet; GI may be its first user (`DECISIONS.md:97`).
- **Timestamp queries and per-pass GPU timing**, natively and on WebGPU (`DECISIONS.md:58`, "Camera, render scale and timing"; `:103-104`, "3b-P step 5" rows). Code: `timing.rs`.
- **HDR render targets** (`DECISIONS.md:62`, "Layer groups and HDR"). Code: `renderer.rs:130-170`.
- **The timing harness** with per-device baselines and regression margins (`DECISIONS.md:103-107`). Code: `examples/look-test/src/bench.rs`, `xtask/src/main.rs:82`.
- **HDR display output** is required on Steam for Windows and macOS and on the Deck OLED (`SPEC.md:38`; `DECISIONS.md:91`, "AAA research open points answered"); it is 3b-P step 6 and **not built in this worktree** (output is 8-bit sRGB, answer 2).
- **Devices and floors:** iPhone 15 and Galaxy S24 at 1080p60 where WebGPU is available, Deck 1280x800 at 90 (OLED) and 60 (LCD), desktop 1440p120, RTX 3060 to 5090 (`SPEC.md:38`; `DECISIONS.md:91`). Tablet and macOS tiers still open (`DECISIONS.md:139`, question 22).
- **Determinism:** GI may differ slightly between GPUs; gameplay stays on the CPU (`SPEC.md:48`; `DECISIONS.md:90`).
- **GI is given**; its design must cover each tier's fit, the floors and the memory budgets (`DECISIONS.md:90`; `ROADMAP.md:101`). Candidates 3, 4 and 6 are GI milestones; the 2D G-buffer is not scheduled (`DECISIONS.md:92`, "Roadmap placement").
- **Budgets:** iOS about 300 MB total and 20 MB first load (`DECISIONS.md:51`, `:90`); the 4096 clamp (`DECISIONS.md:100`; `scale.rs:17-21`).
- **Comparison engines for the AAA research:** Unity, Unreal and Godot at their current versions (`DECISIONS.md:90`). Whether that also answers the brief's GI comparison question is asked below.
- **Prototype location:** `docs/2d-lumen-prototype.html`, not `docs/reference/` (`docs/2d-gi-brief.md:7-8`).

## Inconsistencies seen (not fixed; one change per request)

- `docs/spec/render.md:52` and the module comment `gpu.rs:3-5` still say every device opens with WebGL2 limits and no storage buffers; the code and `docs/spec/render.md:71` say WebGPU and native use the adapter's limits since 3b-P step 2.
- `DECISIONS.md:90` records the development machine as "an NVIDIA GeForce"; the only baseline and the WebGPU golden pin are an Intel Arc integrated GPU (`bench/baselines/...:3`; `pixels.rs:39`).
- `docs/research/aaa-2d-features.md`, section 4.5, says the device never requests compute; superseded by 3b-P step 2.

## Questions for the owner

1. **Design document location.** Should the design go in `docs/design/2d-gi.md`, as the brief and `ROADMAP.md:101` say, or somewhere else? Should this findings file stay in `docs/design/`, and should the milestones go under step 4 of the existing 3b-GI entry (`ROADMAP.md:102`)?
2. **Timing against 3b-P.** `ROADMAP.md:97` puts 3b-P (still missing step 6, HDR output, and its device gate) before 3b-GI. May 3b-GI's research and design proceed now, in parallel, with the design's cost numbers waiting for the gate's device baselines? Or should GI wait until 3b-P's gate is met?
3. **GI's share of the frame.** The floors are decided (`SPEC.md:38`). What share of each frame may GI use: 16.7 ms at 1080p on the phones, 11.1 ms (OLED) and 16.7 ms (LCD) at 800p on the Deck, 8.3 ms at 1440p on desktop? May GI run below output resolution to meet them?
4. **Development stand-in device.** The only committed baseline and the WebGPU golden pin are an Intel Arc integrated GPU, while `DECISIONS.md:90` says the development machine is an NVIDIA GeForce. Which GPU should GI's design and benchmarks treat as the desktop reference until the RTX 3060 (minimum), the phones and the Deck have baselines? Which of those devices can you run benchmarks on now?
5. **WebGL2 tier.** Must GI run on WebGL2 (fragment passes only, no compute or storage textures)? Options include full GI, reduced GI, or 3b's lighting without GI on that tier. The Oct 30 "one WebGL2-level baseline" row (`DECISIONS.md:112`) and the Nov 1 rule that features may require WebGPU (`SPEC.md:48`) both bear on this.
6. **8-bit fallback.** Must GI work when HDR is off (the 8-bit path, `renderer.rs:4130-4153`), or may it be HDR-only like bloom and distortion?
7. **Memory budget.** The 3b gate row (`DECISIONS.md:82`) left open that 4x MSAA at 1080p already exceeds the ~300 MB iOS budget and that a mobile tier needs deciding. What memory may GI use per tier, and should the mobile tier (MSAA, render scale) be decided first?
8. **Comparison engines and tools.** For the brief's comparison method: compare against Unity, Unreal and Godot at current versions (as decided for the AAA research), or other engines and libraries too? May those engines be installed on the development machine to render the same test scenes (a new tool under `CLAUDE.md` rule 4)?
9. **How games mark emitters, occluders and albedo.** The code has no occluder concept and no albedo channel separate from a sprite's color (answer 6). Do you want to choose the attachment model now (per-node scene settings like `set_lit`, new `Visual` kinds, per-texture material pages like `add_lit`, per-layer or per-layer-group settings, or a mix), or should the Phase 3 design propose one for your approval?
10. **What counts as an occluder.** For painted art with soft edges and for additive glows (alpha 0): should occlusion come from sprite alpha above a threshold, from a separate mask or material page, from explicit shapes, or from a per-node switch?
11. **3b's lights and GI.** Should the existing point, spot, shape and ray lights (`light.rs:206-216`) become GI emitters, stay as direct lights beside GI, or be selectable per light?
12. **Across layer groups.** Today a light lights only its own layer group (`DECISIONS.md:64`), and each group has its own parallax view. Should GI light and occlude across groups (a playfield torch lighting the background; a foreground silhouette blocking light), or stay within each group?
13. **Golden tests.** GI goldens: exact hashes per rasterizer, as every render golden is today (`DECISIONS.md:51`), or tolerance-based, as the brief says? Is GI that depends on earlier frames (bounce from last frame, temporal accumulation) acceptable, given tests can render a fixed frame sequence and earlier effects keep "replays draw the same" (`DECISIONS.md:64`, `:69`)?
14. **Engine compute API.** `DECISIONS.md:97` says the engine compute API is designed with its first real user. Should 3b-GI's design include it, as its own design questions and decision row?
15. **2.5D scope inside 3b-GI.** Z, depth testing and camera rotation don't exist yet and arrive in 3b-C and 3b-D, both after 3b-GI (`ROADMAP.md:103`, `:106`). Which of the brief's 2.5D features (normal-mapped sprites lit from directional radiance, height-aware occlusion, per-layer or thin-volume GI) must 3b-GI ship, and which should it only design for, to build when Z and rotation land?
16. **Material maps for directional GI.** The research says candidate 3 needs your asset decision (`docs/research/aaa-2d-features.md`, 4.3): six-way painted maps (built) or generated normal and height maps. Which should GI's directional lighting serve: six-way only, normal maps too, or both?
17. **Pixel-art camera.** 3b-C (after GI) adds integer-scale pixel-art cameras, snapping and camera rotation; today nothing snaps. Must GI's world-anchored stability tests already cover snapping, integer scales and rotation, or are those revisited in 3b-C?
18. **GPU timing on the iPhone.** Safari 26's timestamp support is not confirmed (`DECISIONS.md:104`), so the iPhone may report CPU time only. Is CPU frame time acceptable as GI's performance proof on the iPhone, or is another method needed?
19. **Meat Grinder's lighting as a reference.** Its gore-engine branch has GPU lighting with analytic shadow casters that have depth (`src/gpu-light.js`, `src/lighting.js`; `docs/source-map.md:50`). Should Phase 2 include it as a reference beside the prototype?
20. **Stale docs.** `docs/spec/render.md:52` and `gpu.rs:3-5` still describe WebGL2 limits on every device. Should that be fixed as its own change, and by this session or the main one?
