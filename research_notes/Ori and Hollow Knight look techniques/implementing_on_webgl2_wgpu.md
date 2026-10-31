# Implementing painted-2D look techniques (Ori / Hollow Knight style) on a WebGL2 baseline vs native, for Rust + wgpu

Scope note: these notes cover implementation (algorithm, passes, render targets) and cost on WebGL2 (down to iOS Safari 15, mobile tile-based GPUs) vs desktop native. Every fact has a URL to a page that was opened. Lines under "Inferences" are my own judgments and are labelled as such. Where a fetched page did not support a claim, it is listed under Gaps.

Correction to the brief: GPU Gems 3 **chapter 23** is "High-Speed, Off-Screen Particles" (low-res off-screen rendering), not depth of field. The depth-of-field chapter is **chapter 28**, "Practical Post-Process Depth of Field". Both are covered below because both are relevant.

---

## 0. Platform baseline: what wgpu's WebGL2 backend and iOS Safari actually give you

### Takeaway
On wgpu's WebGL2 backend you get no compute, no storage buffers or storage textures, 16 KiB uniform bindings, 2048 px max 2D textures and 256 px max 3D textures by default, and 4 colour attachments. Half-float (Rgba16Float) and Rg11b10Ufloat render targets work only when the colour-buffer-float extensions are present. Survey data says that is effectively 100% of iOS/Safari reports. Every effect in this list therefore has to be built as fragment-shader passes over render targets.

### Cited Findings
- `Limits::downlevel_webgl2_defaults()` is documented as "guaranteed to be compatible with GLES-3.0 and WebGL2". It sets `max_storage_buffers_per_shader_stage: 0`, `max_storage_textures_per_shader_stage: 0`, `max_storage_buffer_binding_size: 0`, all compute workgroup limits to 0, `max_uniform_buffers_per_shader_stage: 11`, `max_inter_stage_shader_variables: 15` and `max_vertex_buffer_array_stride: 255`. It inherits from `downlevel_defaults()`: `max_uniform_buffer_binding_size: 16 << 10` (16 KiB), `max_texture_dimension_2d: 2048`, `max_texture_dimension_3d: 256`, `max_color_attachments: 4`, and `max_color_attachment_bytes_per_sample: 32` (from `defaults()`) — [wgpu-types limits.rs](https://docs.rs/wgpu-types/latest/src/wgpu_types/limits.rs.html)
- In wgpu-hal's GLES adapter, `DownlevelFlags::COMPUTE_SHADERS` requires ES 3.1+ / GL 4.3+ or `GL_ARB_compute_shader`, and WebGL2 is reported "as OpenGL ES 3.0", so compute is off. `FRAGMENT_STORAGE`/`VERTEX_STORAGE` depend on storage-block support. `INDEPENDENT_BLEND` needs ES 3.2/GL 4.0 or `GL_EXT_draw_buffers_indexed` — [wgpu-hal gles/adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs)
- wgpu-hal per-format capabilities on GLES/WebGL ([adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs)):
  - `Rgba16Float => filterable | storage | half_float_renderable`. Filtering is always available; render-attachment, blend and multisample depend on half-float renderability (`GL_EXT_color_buffer_half_float` or the color_buffer_float extensions).
  - `Rg11b10Ufloat => filterable | float_renderable`. Renderable only with `EXT_color_buffer_float`.
  - `Rgba32Float => unfilterable | storage | float_renderable | texture_float_linear`. Filterable only with `OES_texture_float_linear` (the `FLOAT32_FILTERABLE` feature).
- wgpu-hal reads `MAX_SAMPLES`. A code comment notes that some platforms, such as iOS Safari, report `MAX_SAMPLES` as 0, so wgpu "always fall[s] back to supporting 4x" — [adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs)
- Compressed formats on the WebGL backend are detected via `WEBGL_compressed_texture_astc` (with LDR/HDR profile checks), `WEBGL_compressed_texture_etc`, and the BCn set `WEBGL_compressed_texture_s3tc` + `EXT_texture_compression_bptc` (all of the BCn list must be present) — [adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs)
- MDN: "On WebGL 2, `EXT_color_buffer_float` checks for render-to-float-texture support for both float32 and float16. `EXT_color_buffer_half_float` is present on systems which only support rendering to float16 textures." It also says "Float16-blending is always supported", while float32 blending needs `EXT_float_blend` — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- MDN warns that RGBA32F render targets often give `FRAMEBUFFER_INCOMPLETE_ATTACHMENT`: "It may work on your system, but _most_ mobile systems will not support it!" — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- web3dsurvey, WebGL2 `EXT_color_buffer_float` support: 99.95% overall, iOS 100%, Safari 100%, Android 99.78%. The page shows no collection date, and it counts reports/browsers, not devices — [web3dsurvey EXT_color_buffer_float](https://web3dsurvey.com/webgl2/extensions/EXT_color_buffer_float)
- web3dsurvey, WebGL2 `OES_texture_float_linear` (filtering of 32-bit float textures): 90.57% overall, iOS 53.95%, Safari 58.7%, Android 76.09% — [web3dsurvey OES_texture_float_linear](https://web3dsurvey.com/webgl2/extensions/OES_texture_float_linear)
- MDN precision notes:
  - "If you have a float texture, iOS requires that you use `highp sampler2D foo;`, or it will very painfully give you `lowp` texture samples!"
  - `mediump` (float16) "often results in corrupted rendering due to lack of precision (particularly mobile systems)".
  - WebGL2 guarantees `highp` = float32 and `mediump` = float16.
  — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- MDN on tilers: "When you're done with the contents of a framebuffer attachment, use WebGL 2.0's `invalidateFramebuffer` to discard the data… DEPTH/STENCIL and/or multisampled attachments in particular are great candidates" — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- MDN fill-rate advice: render "into a smaller back buffer, and upscal[e] the result", and "Do as much work as you can in the vertex shader, rather than in the fragment shader" — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- MDN: "RGB8 in particular is often surprisingly slow… Prefer to use RGBA8". Also "for 2d resources that are never 'zoomed out', don't pay the 30% memory surcharge for mipmaps" — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- WebGL2 in Safari 15: search results attribute to the Khronos WebGL wiki the line "WebGL 1.0 and 2.0 are supported on all recent iOS hardware as of Safari 15", and a Khronos blog says Safari runs WebGL on Metal via ANGLE. I could not open the wiki page (HTTP 403), so this is **not confirmed** from a primary page I read — [Khronos wiki SafariiOS (403 when fetched)](https://wikis.khronos.org/webgl/Implementations/SafariiOS); [Khronos blog](https://www.khronos.org/blog/webgl-2-achieves-pervasive-support-from-all-major-web-browsers) (search snippet only)
- MDN marks `texImage3D` (TEXTURE_3D) as part of `WebGL2RenderingContext`, "Baseline: Widely available… since September 2021" — [MDN texImage3D](https://developer.mozilla.org/en-US/docs/Web/API/WebGL2RenderingContext/texImage3D)

### Mobile tile-based GPU cost model (cited)
- Arm Mali MSAA guide:
  - The slow path (render to a multisampled texture, resolve explicitly) makes "the GPU… write out a full 4xMSAA buffer, which is four times the size of a regular texture"; it is "highly recommended to avoid this path on Mali".
  - The fast path (transient MSAA attachment, `STORE_OP_DONT_CARE`, resolve attachment) lets tilers "completely avoid writing out the multisampled framebuffer to memory". 4x MSAA is then "practically 'free'", with a "typically 1-2 % speed hit".
  — [Arm Vulkan SDK: Multisampling](https://arm-software.github.io/vulkan-sdk/multisampling.html)
- Arm render-pass guidance, seen as search-result excerpts only: each attachment needs initialising in tile memory at pass start and may be written back at pass end, so transient attachments should be discarded. The first command in a pass should clear or invalidate attachments. Use `glInvalidateFramebuffer` in GLES — [search excerpts from Arm docs / AMD Mali-G78AE whitepaper](https://docs.amd.com/r/en-US/wp557-versal-gen-2-gpu/Tile-Based-Rendering-on-the-Arm-Mali-G78AE?contentId=OAmVcrBtl9Bk8i4eZq9yKg) (not opened in full; treat as **not confirmed**)

### Inferences (my judgment)
- Every effect below must be a raster/fragment pass. Compute-based bloom, DoF or histogram auto-exposure is native-only.
- Design for the WebGL2 baseline: 2D, ≤4 MRT, 16 KiB uniforms. For example, a per-frame light list larger than about 1000 vec4s does not fit in one uniform binding; put it in a data texture.
- On tilers, each full-screen post pass is a render-target switch with a full write-out to memory. The cost scales with (passes × resolution × bytes per pixel). The levers are fewer passes, smaller targets, and 4-byte formats (Rg11b10Ufloat or RGBA8) instead of 8-byte Rgba16Float.
- `Rg11b10Ufloat` is the best HDR target where `EXT_color_buffer_float` exists (iOS ~100% per web3dsurvey). Keep an RGBA8 LDR fallback path for the rest.
- Do not rely on linear filtering of 32-bit float textures on iOS (~54%). Use 16-bit float or UNORM for anything you sample bilinearly.

### Gaps
- No per-iOS-version breakdown (e.g., iOS 15.0 specifically) of `EXT_color_buffer_float` was found. web3dsurvey aggregates across versions and shows no date.
- I could not extract text from Arm's Vulkanised 2025 mobile best-practices PDF (binary), so I have no Arm bandwidth/energy-per-byte numbers.
- Apple's TBDR page and the Imagination PowerVR docs page returned no body text (Apple) or a 404 (Imagination). No Apple-sourced facts are included.
- Not confirmed whether wgpu's WebGL backend issues `invalidateFramebuffer` for `StoreOp::Discard`. I did not open that code.

---

## 1. Parallax layers with depth, layered depth-of-field, per-layer fog/tint

### Takeaway
There are two approaches. One is orthographic layers with per-layer scroll factors. The other puts layers at real Z depths under a perspective camera; community sources say Hollow Knight does this, but Team Cherry has not confirmed it. For depth-of-field, a painted 2D game with discrete layers can skip per-pixel circle-of-confusion DoF (GPU Gems 3 ch. 28). Instead, blur each background layer group once, or once per change, and add per-layer fog/tint as a uniform lerp in the sprite shader.

### Cited Findings
- Unity's Hollow Knight case study (Korean-language page, quoted via search snippet) says Team Cherry built levels by layering 2D assets in a 3D environment using Unity's 2D tooling — [Unity case study (KR)](https://unity.com/kr/case-study/hollow-knight) (snippet only)
- A Godot forum thread describes the "3D Hollow Knight method": backgrounds sit at further Z and are scaled up so a perspective camera scrolls them slower. The thread says this is how Team Cherry did it, as hearsay — [Godot forum: How to 'Hollow Knight' in Godot](https://forum.godotengine.org/t/how-to-hollow-knight-in-godot/41321) (snippet only; **not confirmed**)
- GPU Gems 3 ch. 28 (Infinity Ward, CoD4) DoF:
  - Artists drive CoC with a piecewise linear curve over depth ("The most intuitive way to edit this is by using a piecewise linear curve").
  - It downsamples to quarter resolution, applies a Gaussian blur, then blends between the unblurred scene, a small 17-tap blur and the large Gaussian based on CoC.
  - Six render-target switches. Each full-res pixel is written ~1.31×. ~9.6 texture lookups per pixel.
  - "1 to 1.5 milliseconds at 1024x768" on Radeon X1900 / GeForce 7900.
  - Limits: focused foreground bleeds onto blurred background, and transparency is not handled (transparent surfaces use the CoC of the opaque object behind).
  — [GPU Gems 3 ch. 28](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-28-practical-post-process-depth-field)
- GPU Gems 3 ch. 23 renders expensive, soft content to a 2×2- or 4×4-downscaled off-screen buffer and composites it back:
  - Measured at 1600×1200: 25 FPS full-res vs 51 FPS mixed-res (4×4) vs 61 FPS low-res.
  - Artifacts are blocky edges and halos. A Sobel-edge + stencil pass re-renders edges at full res.
  - It suits "soft, low-frequency effects like smoke and fog".
  — [GPU Gems 3 ch. 23](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-23-high-speed-screen-particles)
- Unity URP mobile guidance: "For depth-of-field, Unity recommends that you use Gaussian Depth of Field for lower-end devices" (Bokeh on console/desktop) — [URP post-processing integration](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/integration-with-post-processing.html)
- Godot can get a cheap blurred read of the screen by sampling the screen texture with `textureLod` at a higher LOD and a mipmap filter: "Godot will automatically calculate the blurred texture for you" — [Godot screen-reading shaders](https://docs.godotengine.org/en/stable/tutorials/shaders/screen-reading_shaders.html)

### Inferences (my judgment)
- Per-pixel CoC DoF fits 3D scenes with continuous depth poorly suited to 2D layering. With discrete parallax layers, every pixel of a layer shares one depth. My recommended design:
  - Render each blurred layer group to an offscreen target at ½ or ¼ resolution (ch. 23 idea).
  - Blur it with a separable Gaussian or a short downsample chain.
  - Composite in layer order. This has no CoC buffer and no foreground-bleed problem.
  - Static far backgrounds can be blurred offline (authored), or once on load. Only layers containing animated content need per-frame blur.
- Perspective-camera parallax gives correct parallax and scale for free, plus a real depth value per layer for fog. Orthographic layers with scroll factors give exact pixel control and integer-pixel snapping. Either works on WebGL2. Neither has a meaningful GPU cost difference; the cost is overdraw of large translucent layers.
- Per-layer fog/tint is a uniform per layer (colour + amount) applied as `mix(color, fog, amount)` in the sprite fragment shader. It costs nothing measurable and needs no extra pass.
- Overdraw is the main mobile cost here. Painted layers are mostly alpha-blended full-screen-ish quads, so blending defeats hidden-surface removal on tilers. Trim sprite quads to tight meshes, and draw opaque parts front-to-back where possible. (General TBDR reasoning; the Apple page fetched with no body text, so this is **not confirmed from a source I read**.)

### Gaps
- No primary source (Team Cherry / Moon Studios talk) confirming Hollow Knight's or Ori's exact camera setup was opened.
- No measured cost of layered blur on mobile GPUs was found.

---

## 2. 2D lighting: soft light sprites, low-res light maps, normal-mapped lights, shadows, god rays

### Takeaway
The cheapest standard is additive or multiplicative light sprites/shapes accumulated into a light texture, which can be low-res, then multiplied over the scene: the Unity URP 2D model, with up to 4 blend styles each with a render-texture scale. Normal-mapped 2D lighting is supported by Unity and Godot. For painted art, Moon Studios chose hand-painted per-asset light maps over automated lighting to avoid a "plasticky look". Shadows are polygon-occluder based in Godot. God rays are either radial-blur post (GPU Gems 3 ch. 13) or authored additive sprites.

### Cited Findings
- Unity URP 2D light blend styles:
  - Up to four Light Blend Styles. Each has a Mask Texture Channel, a Render Texture Scale, and a Blend Mode (Multiply: Modulate 1 / Additive 0; Additive: 0/1; Subtractive: 0/−1).
  - Lowering Render Texture Scale "can improve performance and reduce memory use with large Lights". Set too low, it causes artifacts/shimmering when objects move.
  — [Unity URP Light Blend Styles](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/LightBlendStyles.html)
- Unity URP 2D light types: Freeform (spline polygon with falloff), Sprite (light shape from a sprite), Spot (inner/outer radius and angle), and Global (one per blend style per sorting layer) — [Unity URP 2D Light types](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/LightTypes.html)
- Unity 2D renderer: disabling the depth/stencil buffer "might improve your project's performance, especially on mobile platforms". It provides a `CameraSortingLayerTexture` (scene captured up to a sorting layer, with 2× bilinear / 4× box / 4× bilinear downsampling) for later layers to sample — [Unity 2D Renderer Data](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/2DRendererData_overview.html)
- Unity 2D normal maps are attached as Sprite "Secondary Textures" named `NormalMap` / `MaskTex`, "sampled with the same UV coordinates as the Texture of the selected Sprite" — [Unity Secondary Textures](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/SecondaryTextures.html)
- Godot 2D lights:
  - CanvasModulate gives ambient darkness. PointLight2D / DirectionalLight2D have blend modes Add (default), Subtract ("negative lights") and Mix.
  - "Larger lights have a higher performance cost as they affect more pixels on screen".
  - Shadows come from LightOccluder2D polygons. Filters are None / PCF5 / PCF13, and "PCF13 should only be used for a few lights at once due to its high rendering cost". Directional shadows are always infinitely long.
  - Normal and specular maps come via CanvasTexture.
  - "Additive sprites are much faster to render, since they don't need to go through a separate rendering pipeline". They cannot cast shadows or use normal maps.
  — [Godot 2D lights and shadows](https://docs.godotengine.org/en/stable/tutorials/2d/2d_lights_and_shadows.html)
- GDQuest (Godot 3): the shader decodes `NORMAL = 2.0 * texture(normal_map, UV).rgb - 1.0`. Light height controls the embossed strength. A dark CanvasModulate makes shading more believable — [GDQuest lighting with normal maps](https://www.gdquest.com/library/lighting_with_normal_maps)
- Normal maps for painted art:
  - Moon Studios hand-drew ~30,000 light maps for ~7,000 assets in Ori and the Will of the Wisps, a "light direction map for each asset". Lead artist Daniel van Leeuwen: "We expanded the system so the artists could take a whole group of assets and paint light and shadows on top of that", avoiding the "very cheap [and] plasticky look" of scripted alternatives (TheGamer interview, 13 Oct 2020) — [TheGamer](https://www.thegamer.com/ori-and-the-will-of-the-wisps-artists-hand-painted-30000-light-maps/)
  - Search snippets (not primary pages) say most automatic normal-map generators treat brightness as height, which fails on drawn art. Sprite Lamp is a paid tool for hand-drawn 2D normal maps — [search results incl. Sprite Lamp](https://alternativeto.net/software/sprite-lamp/about) (snippet only, **not confirmed**)
- God rays, GPU Gems 3 ch. 13:
  - Per pixel, march from the pixel toward the screen-space light position, summing samples. Parameters are NUM_SAMPLES, Density, Weight, Decay (exponential, [0,1]) and Exposure.
  - Occlusion pre-pass: render occluders black and untextured, radial-blur that image, then additively blend over the normally shaded scene. Downsampling the source "reduces bandwidth".
  - Limits: shafts flicker as occluders cross the screen edge. A light perpendicular to view needs its screen position clamped "to an appropriate guard-band region".
  — [GPU Gems 3 ch. 13](https://developer.nvidia.com/gpugems/gpugems3/part-ii-light-and-shadows/chapter-13-volumetric-light-scattering-post-process)

### Inferences (my judgment)
- Recommended WebGL2 baseline:
  - Render light sprites/shapes additively into a ¼–½ resolution light-accumulation target. Use RGBA8, or Rgba16Float/Rg11b10Ufloat where available, for >1.0 light.
  - Composite as `scene * (ambient + lightmap)` in the final sprite or composite pass.
  - This is one extra small render target and a few hundred bytes of uniforms. The light count is bounded by fill rate of light quads, not by a uniform array.
- Normal-mapped per-pixel lights need per-light shading over each lit sprite: either a uniform array of lights per draw or deferred-style light quads reading a normal G-buffer (a second MRT attachment). Both fit WebGL2 (≤4 attachments, 16 KiB uniforms) but cost much more fill on mobile than the light-map approach.
- Painted art already has baked shading. Ori's choice (painted light/shadow layers) suggests that for painted assets, normal maps are a per-asset art decision, not a default. Generated normal maps from brightness will fight painted shading.
- 2D shadows (occluder polygons → shadow mask, or Godot's 1D shadow-map approach) are a per-light extra pass. Painted games mostly fake them in art. Treat them as optional.
- God rays: the radial blur is one full-screen pass with N samples (fill-rate bound). Doing it at ¼ resolution on the occlusion mask makes it affordable on mobile. Authored additive shaft sprites, with scrolling noise UVs, cost almost nothing and are fully art-directable. For painted games I would make sprites the default and radial blur an optional native/high-tier effect.

### Gaps
- No primary source found on whether Hollow Knight uses normal maps or dynamic 2D lights.
- No measured mobile cost of normal-mapped 2D lighting found.
- Bevy has no first-party 2D lights in the pages I opened. Not investigated further.

---

## 3. Bloom: downsample/upsample chain, HDR vs LDR on WebGL2

### Takeaway
Use the Jimenez/CoD:AW (SIGGRAPH 2014) chain:
- A 13-tap downsample with a Karis average on the first mip.
- A 3×3 tent upsample, additively blended up the chain.
- 5–6 mips in `R11F_G11F_B10F`.
- Final lerp with a small bloom strength (~0.04).

It is pure fragment work, so it runs on WebGL2. HDR targets need `EXT_color_buffer_float`, which survey data says is near-universal on iOS. Keep an LDR + threshold fallback.

### Cited Findings
- LearnOpenGL "Physically Based Bloom" (attributed to Jorge Jimenez, SIGGRAPH 2014, CoD: Advanced Warfare):
  - Downsample: each pass halves resolution with a 13-tap filter of five overlapping boxes (centre 0.125, inner ring 0.5 total), "about 36 lookups" with bilinear. An optional Karis average weighted 1/(1+luma) on the first pass suppresses fireflies. Clamp the first downsample to ≥0.0001 to avoid black boxes.
  - Upsample: 3×3 tent, additive blend (`GL_ONE, GL_ONE`) into the next larger mip, filter radius ~0.005 in UV.
  - "5 or 6 is usually good enough" mips. Format `GL_R11F_G11F_B10F`, linear filtering, clamp-to-edge.
  - Composite `mix(scene, bloom, strength)` with ~0.04 (0.03–0.15). No threshold in the physically based version; a soft threshold is an optional art-direction bonus.
  — [LearnOpenGL Phys. Based Bloom](https://learnopengl.com/Guest-Articles/2022/Phys.-Based-Bloom)
- Bevy's `Bloom` component requires `Hdr` on the camera. It has a `prefilter` threshold ("physically inaccurate" but can emulate older-game looks), Energy-conserving vs Additive composite modes, `max_mip_dimension`, and a parametric curve blending lower-frequency mips — [Bevy Bloom docs](https://docs.rs/bevy/latest/bevy/post_process/bloom/struct.Bloom.html)
- Unity URP: Bloom is "mobile-friendly" when High Quality Filtering is off — [URP post-processing integration](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/integration-with-post-processing.html)
- On wgpu WebGL, `Rg11b10Ufloat` is renderable only with float-renderable support, and `Rgba16Float` only with half-float renderability — [adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs). `EXT_color_buffer_float` has 100% iOS / Safari support in web3dsurvey — [web3dsurvey](https://web3dsurvey.com/webgl2/extensions/EXT_color_buffer_float)
- MDN: `generateMipmaps` fails for float formats if the system cannot render to them — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)

### Inferences (my judgment)
- Passes: N downsample + (N−1) upsample + 1 composite. With 5 mips, about 10 small passes. The total pixel area of mips 1..N is ≈ ⅓ of full resolution, so bandwidth is dominated by the first downsample read of the full-res scene. On tilers the cost is mainly the number of render-target switches, each a small write-out.
- A painted 2D game does not need physically based HDR. An LDR scene (RGBA8) with an explicit soft threshold, or an emissive mask in alpha, plus the same chain in RGBA8 works everywhere and is cheaper (4 B/px). Use `Rg11b10Ufloat` (also 4 B/px) when supported, so bright additive lights/VFX can exceed 1.0.
- Cheaper variant for low tier: start the chain at ½ resolution, use 4 mips, and upsample with a single bilinear tap instead of the 3×3 tent.

### Gaps
- Jimenez's original SIGGRAPH 2014 slides were not opened; the attribution is via LearnOpenGL.
- No measured mobile timings for this chain were found.

---

## 4. Colour grading with 3D LUTs on WebGL2

### Takeaway
GPU Gems 2 ch. 24:
- Bake any per-pixel colour transform into a small 3D LUT (32³).
- Sample it with hardware trilinear filtering, using scale `(N−1)/N` and offset `1/(2N)` to hit texel centres.
- Use more than 8-bit precision to avoid banding.

3D textures are core WebGL2, and wgpu's WebGL2 limits allow 3D textures up to 256³, so a 32³ LUT is well within limits. The grading itself is one texture fetch, normally folded into the final composite pass.

### Cited Findings
- GPU Gems 2 ch. 24 ([GPU Gems 2 ch. 24](https://developer.nvidia.com/gpugems/gpugems2/part-iii-high-quality-rendering/chapter-24-using-lookup-tables-accelerate-color)):
  - Example LUT is 32×32×32, which fits in a 256×128 2D image.
  - Remap coordinates with scale = (size − 1)/size and offset = 1/(2 × size). Without this, 8-bit errors on a 32³ LUT amount to clamping data outside roughly [4..251].
  - Trilinear interpolation comes from hardware linear filtering.
  - "8-bit storage is not enough to avoid banding" (paraphrase). HDR needs shaper 1D LUTs.
  - Authoring: run an identity LUT through any colour-correction tool, then load the result.
  - Constraint: the output must depend only on the pixel's own colour.
- 3D textures (`TEXTURE_3D` via `texImage3D`) are core WebGL2, Baseline since September 2021 — [MDN texImage3D](https://developer.mozilla.org/en-US/docs/Web/API/WebGL2RenderingContext/texImage3D)
- wgpu WebGL2 default `max_texture_dimension_3d` is 256 — [wgpu-types limits.rs](https://docs.rs/wgpu-types/latest/src/wgpu_types/limits.rs.html)
- Unity URP lists Color Grading among the effects that are "mobile-friendly" by default — [URP post-processing integration](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/integration-with-post-processing.html)
- `Rgba16Float` textures are always filterable on wgpu's GLES backend — [adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs)

### Inferences (my judgment)
- Store the LUT as `Rgba16Float` 3D (32³ × 8 B = 256 KiB), or `Rgb10a2Unorm`, to avoid 8-bit banding. Both are filterable on WebGL2 without extensions; RGBA16F is per wgpu's table, and RGB10_A2 is a core WebGL2 format (I did not open a page confirming its filterability, so **not confirmed**).
- Fold the LUT lookup into the same final pass as vignette/grain/CA, so grading adds no extra render target.
- Per-area grading (cross-fade two LUTs) costs two fetches and a lerp. Cheap.

### Gaps
- No source opened on 3D-texture sampling performance on mobile GPUs.

---

## 5. Motion blur in 2D

### Takeaway
Two options:
- Camera-only blur: reconstruct each pixel's previous screen position (GPU Gems 3 ch. 27), one full-screen pass, N taps.
- Per-object velocity blur: needs a velocity buffer, i.e., an extra MRT attachment or prepass. Bevy's version requires a motion-vector prepass.

In a 2D orthographic side-scroller, camera motion is a uniform translation per layer, so camera blur reduces to a per-layer directional blur. My judgment: this is low value and should be optional or off on mobile.

### Cited Findings
- GPU Gems 3 ch. 27 ([GPU Gems 3 ch. 27](https://developer.nvidia.com/gpugems/gpugems3/part-iv-image-effects/chapter-27-motion-blur-post-processing-effect)):
  - Reconstruct world position from depth with the inverse view-projection, reproject with the previous frame's view-projection, take the screen-space difference as velocity, and sample `g_numSamples` along it.
  - It "works perfectly for static objects because it only takes into account the movement of the camera".
  - Objects that should stay sharp need a mask.
  - Per-object motion requires rendering objects with current and previous transforms into a velocity texture.
  - Cost is one texture fetch per sample per pixel.
- Bevy `MotionBlur` is "Per-object, per-pixel motion blur". It requires `MotionVectorPrepass`, with `samples` per direction (0 disables) and `shutter_angle` 0..1 — [Bevy MotionBlur](https://docs.rs/bevy/latest/bevy/post_process/motion_blur/struct.MotionBlur.html), [Bevy post_process index](https://docs.rs/bevy/latest/bevy/post_process/index.html)
- Unity URP gives no mobile guidance on motion blur, only "avoid in VR" — [URP post-processing integration](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/integration-with-post-processing.html)

### Inferences (my judgment)
- In 2D, a velocity buffer means a second colour attachment (e.g., RG16F, or RG8 with scale) written by every sprite. This doubles sprite write bandwidth on tilers, and the blur pass reads it back. That is a poor trade on mobile for a look these games do not prominently use.
- Cheaper variants:
  - Per-sprite smear in the vertex shader: stretch the quad along velocity and fade alpha.
  - Authored smear frames in animation.
  - Per-layer directional blur only during fast camera moves.
- My recommendation: no motion blur in the baseline. If wanted, do sprite-local smears.

### Gaps
- No source found on Ori or Hollow Knight using motion blur.

---

## 6. Screen-space distortion / refraction (heat haze, water)

### Takeaway
GPU Gems 2 ch. 19:
- Render the opaque scene to a texture.
- Draw distortion meshes that sample it with UVs offset by a normal or noise map's XY × small scale (~0.05).
- Mask with alpha to stop foreground objects leaking in.

In engines, the cost is a scene copy (Godot copies the screen once per frame when the first screen-reading shader draws). An alternative is a dedicated distortion buffer: accumulate offsets, then apply them in one full-screen pass.

### Cited Findings
- GPU Gems 2 ch. 19 ([GPU Gems 2 ch. 19](https://developer.nvidia.com/gpugems/gpugems2/part-ii-shading-lighting-and-shadows/chapter-19-generic-refraction-simulation)):
  - Render the opaque scene into texture S. Draw refractive meshes sampling S at screen-projected coords offset by normal-map XY scaled by e.g. 0.05.
  - Masking: clear S's alpha to white and draw refractive meshes into it in black, so distortion only samples inside refractive areas.
  - Uses include water (single pass, Fresnel blend with reflection), glass, and Far Cry heat haze and sniper scope.
  - Limit: overlapping refractive surfaces are wrong without sorting and re-copying.
- Godot ([Godot screen-reading shaders](https://docs.godotengine.org/en/stable/tutorials/shaders/screen-reading_shaders.html)):
  - The first node using `hint_screen_texture` triggers a full-screen copy to a back-buffer. Later nodes do not get another copy "because this ends up being inefficient", so overlapping screen-reading shaders miss each other unless a BackBufferCopy node sits between them.
  - Region-only copies make out-of-region reads "undefined".
- Unity URP lists Lens Distortion (a full-screen geometric distortion, distinct from local heat haze) as mobile-friendly — [URP post-processing integration](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/integration-with-post-processing.html)

### Inferences (my judgment)
- wgpu cannot sample the attachment it is rendering to, so a scene copy (or rendering the scene to an offscreen target) is required. If the scene already renders to an offscreen HDR target for bloom, that target is the distortion source for free.
- Two designs:
  - **(a) Copy-then-draw**, Godot style: one copy per distortion group.
  - **(b) Distortion buffer** (my design suggestion): render distortion sprites into a small RG8/RG16F offset target, ½ res is fine since haze is low-frequency. Then one full-screen pass samples the scene at `uv + offset`.

  (b) costs one extra small target and one full-screen pass regardless of how many distortion sprites there are, and folds into the final composite. It handles any number of overlapping haze sources but cannot refract other refractive surfaces.
- Water surfaces in a 2D side view can do the GPU Gems water trick directly: one pass sampling the scene copy with a scrolling normal map plus a tint.
- Mobile: mostly the cost of the full-res scene copy (bandwidth) if (a) is used repeatedly. Limit it to one copy per frame.

### Gaps
- No mobile measurement found.

---

## 7. Vertex sway/wobble for foliage and water; interactive foliage

### Takeaway
GPU Gems ch. 7 grass:
- Move only the top vertices, identified by UV v.
- Drive the offset with sin/cos of time plus position, plus wind direction and strength.
- Vary per object by using the object's centre position, not the vertex position, to avoid distortion.

This is vertex-shader work, which MDN recommends over fragment work. For interaction, push per-object or per-region bend values through instance data, a small uniform array or a data texture.

### Cited Findings
- GPU Gems 1 ch. 7 ([GPU Gems ch. 7](https://developer.nvidia.com/gpugems/gpugems/part-i-natural-effects/chapter-7-rendering-countless-blades-waving-grass)):
  - "Each of our techniques moves only the upper vertices of the grass objects". They are identified by texture v (sample tests `TexCoords.y <= 0.1`).
  - Displacement uses "trigonometric functions, especially sine and cosine" of position, time and wind.
  - Three variants:
    - Per cluster: CPU-computed constant, one draw per cluster.
    - Per vertex: one draw but can distort; add pseudo-randomness.
    - Per grass object: object centre passed in TEXCOORD1, giving local variation without distortion.
  - Interactive bending is not covered.
- MDN: "Do as much work as you can in the vertex shader, rather than in the fragment shader" — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- wgpu WebGL2: `max_vertex_buffer_array_stride: 255`, and no storage buffers in vertex shaders — [wgpu-types limits.rs](https://docs.rs/wgpu-types/latest/src/wgpu_types/limits.rs.html)

### Inferences (my judgment)
- For 2D sprites, a single quad cannot bend. Foliage sprites need a subdivided strip mesh (e.g., 1×N or 2×N quads) with a per-vertex weight, so the top moves and the base is pinned. Water surfaces need a horizontal strip with a sum of sines or a spring-chain simulation on the CPU uploading heights.
- Interactive foliage, WebGL2-safe options:
  - (a) CPU computes a bend value per foliage instance (spring toward rest, kicked by the player) and writes it into instance vertex data.
  - (b) A small "interaction" texture (e.g., 64×1 or a low-res world-space RG8 texture) written each frame and sampled in the vertex shader.

  Vertex texture fetch is core in WebGL2/GLES3 per the GLES 3.0 spec, which I did not open, so **not confirmed**. Option (a) avoids the question and keeps the simulation deterministic and CPU-testable, which fits this repo's headless-test rule.
- Cost is negligible on all tiers. Vertex counts stay tiny compared with fragment cost.

### Gaps
- No source opened on interactive 2D foliage specifically (e.g., a Godot or Unity tutorial).

---

## 8. Film grain, vignette, chromatic aberration (final pass)

### Takeaway
All three are per-pixel math in one final full-screen pass:
- Vignette: a radial falloff.
- Grain: a hash/noise or tiled grain texture added in a perceptual space.
- Chromatic aberration: three offset taps.

Combine them with the LUT and tonemap so they add no render target. Unity lists vignette and chromatic aberration as mobile-friendly.

### Cited Findings
- Unity URP: "these effects are the most "mobile-friendly" by default": Bloom (with High Quality Filtering off), Chromatic Aberration, Color Grading, Lens Distortion, Vignette. Chromatic aberration and lens distortion should be avoided in VR, and vignette is recommended for VR. "Post-processing effects can take up a lot of frame time." — [URP post-processing integration](https://docs.unity3d.com/Packages/com.unity.render-pipelines.universal@14.0/manual/integration-with-post-processing.html)
- Bevy's PostProcessPlugin "Adds bloom, motion blur, depth of field, and chromatic aberration support". Film grain and vignette are not listed on that index page — [Bevy post_process index](https://docs.rs/bevy/latest/bevy/post_process/index.html)

### Inferences (my judgment)
- Cost: chromatic aberration adds two extra texture taps per pixel, and grain adds one tap or a few ALU ops. With LUT + tonemap + bloom-composite in the same pass, the final pass is ~5–7 taps per pixel. That is fine on mobile at native or slightly reduced resolution.
- Grain should be animated with a frame-seeded hash. For deterministic replay tests, seed it from the simulation frame counter, not wall time, so rendered output stays reproducible.
- Grain also dithers away 8-bit banding in painted gradients after grading, a useful side benefit (my judgment; no source opened).

### Gaps
- No primary source opened for a specific film-grain algorithm.

---

## 9. Texture compression for painted 2D art

### Takeaway
No single GPU format covers both platforms:
- iOS and Android WebGL2 have ASTC and ETC2 (~99.9% per web3dsurvey).
- Windows desktop WebGL2 effectively has only BCn (ASTC/ETC ~1.7%; BPTC/BC7 99.8%).
- macOS has all of them.

KTX2 + Basis Universal UASTC (8 bpp, transcodes to ASTC 4×4 / BC7 / ETC2) is the one-file solution. Khronos recommends UASTC over ETC1S for high-detail colour. Alternatively ship per-platform ASTC + BC7 KTX2 files. Rust tooling exists:
- `basis-universal` crate (bindings).
- `ctt` crate/CLI (wraps astcenc, bc7enc-rdo, ISPC, etcpak, Compressonator; writes KTX2 with zstd).

### Cited Findings
- WebGL2 extension support (web3dsurvey):
  - `WEBGL_compressed_texture_astc`: overall 47.53%, iOS 99.91%, Safari 97.85%, Android 99.83%, Windows 1.68%, macOS 89.96% — [web3dsurvey ASTC](https://web3dsurvey.com/webgl2/extensions/WEBGL_compressed_texture_astc)
  - `WEBGL_compressed_texture_etc`: overall 48.07%, iOS 99.9%, Android 99.94%, Windows 1.7%, macOS 89.94% — [web3dsurvey ETC](https://web3dsurvey.com/webgl2/extensions/WEBGL_compressed_texture_etc)
  - `EXT_texture_compression_bptc` (BC6H/BC7): overall 83.99%, iOS 53.75%, Safari 58.22%, Android 23.48%, Windows 99.77%, macOS 81.12% — [web3dsurvey BPTC](https://web3dsurvey.com/webgl2/extensions/EXT_texture_compression_bptc)
- MDN:
  - Compressed formats are "smaller on in GPU memory, and are faster to sample from… [reducing] texture memory bandwidth, which is precious on mobile", but "have worse quality than JPG".
  - "WebGL 2 has universal support by combining" s3tc (desktop) and etc (mobile).
  - ASTC "has both higher quality and/or higher compression, but is only supported on newer hardware".
  - Basis Universal supports "all common compressed texture formats with a single compressed texture file".
  — [MDN WebGL best practices](https://developer.mozilla.org/en-US/docs/Web/API/WebGL_API/WebGL_best_practices)
- ASTC: 2D blocks 4×4 to 12×12, all 128-bit blocks. 4×4 = 8.00, 6×6 = 3.56, 8×8 = 2.00, 10×10 = 1.28, 12×12 = 0.89 bits per texel. "ASTC at 8 bpt for LDR is comparable to BC7 at 8 bpt". ASTC at 3.56 bpt beats ETC2 at 4 bpt by ~0.7 dB. Up to four partitions per block — [Arm astc-encoder Format Overview](https://github.com/ARM-software/astc-encoder/blob/main/Docs/FormatOverview.md)
- Basis Universal v2.5 ([basis_universal README](https://github.com/BinomialLLC/basis_universal)):
  - ETC1S: "roughly .3-3bpp low to medium quality supercompressed mode".
  - UASTC LDR 4×4: "An 8 bits/pixel LDR high quality mode" with optional RDO.
  - Standard ASTC LDR 4×4–12×12, and XUASTC LDR ~0.3–5.7 bpp (typical 4×4 ~2.25 bpp).
  - LDR codecs transcode to ASTC LDR, BC1–5, BC7, ETC1/ETC2, PVRTC and uncompressed.
  - The transcoder builds to WebAssembly and has no third-party dependencies except optional Zstd.
  - KTX2 support for XUASTC is "still being worked out with Khronos".
- KTX 2.0 defines supercompression schemes BasisLZ (1), Zstandard (2) and ZLIB (3). ETC1S "must be supercompressed" with BasisLZ; "UASTC images can be supercompressed with Zstandard" — [KTX 2.0 spec](https://github.khronos.org/KTX-Specification/ktxspec.v2.html)
- Khronos KTX Artist Guide ([KTX Artist Guide](https://github.com/KhronosGroup/3D-Formats-Guidelines/blob/main/KTXArtistGuide.md)):
  - ETC1S "works better with large areas of solid colors or mostly monochromatic values", and is poor for complex textures or saturated colours side by side. UASTC "offers higher visual quality for high-contrast high-detail color textures".
  - The author switched glass textures from ETC1S to UASTC because of colour variation.
  - Example flags: `toktx --t2 --encode uastc --uastc_quality 4 --uastc_rdo_l 0.5 (or 0.25) --uastc_rdo_d 65536 --zcmp 22 --genmipmap`.
  - Use 8-bit PNG sources, not JPEG. Dimensions must be multiples of 4.
  - Example: GPU size of a 512² texture went from 1.5 MB to 277 KB.
- Rust tooling:
  - `ctt` 0.6.1: Rust library + CLI with a unified `Encoder` over bc7enc-rdo, BC7F (from Basis Universal), Intel ISPC, etcpak, AMD Compressonator and astcenc. Coverage: BC7 (4 backends), BC1/3/4/5, BC6H, ETC1/ETC2/EAC (etcpak), ASTC (astcenc). Outputs KTX2 (all formats, optional zstd/zlib) or DDS (no ETC/ASTC). Quality presets ultra-fast…very-slow, mipmaps. Needs "a Rust toolchain and a C++ compiler". MSRV 1.90; MIT/Apache-2.0/Zlib — [docs.rs ctt](https://docs.rs/crate/ctt/latest)
  - `basis-universal` 0.3.1: "Bindings for the basis-universal Supercompressed GPU Texture Codec by Binomial". Supports encoding and transcoding, UASTC and ETC1S. The page does not state the upstream version, KTX2 support or wasm support — [docs.rs basis-universal](https://docs.rs/basis-universal/latest/basis_universal/)
  - `intel_tex` 0.1.4 (ISPC bindings: BC6H, BC7, ETC1, ASTC, BC1/BC3) was last updated Feb 2019 per a crate-index mirror — [rust-digger intel_tex](https://rust-digger.code-maven.com/crates/intel_tex) (search snippet; **not confirmed** on crates.io)
- wgpu WebGL backend exposes ASTC (with LDR/HDR profile checks), ETC2 and BCn features based on those same WebGL extensions — [adapter.rs](https://raw.githubusercontent.com/gfx-rs/wgpu/trunk/wgpu-hal/src/gles/adapter.rs)

### Inferences (my judgment)
- Painted 2D art is mostly smooth gradients plus soft edges. That favours 8 bpp modes: ASTC 4×4 / BC7 / UASTC. ETC1S and large ASTC blocks risk visible blocking in gradients; the KTX guide's warning about "obvious block compression artifacts" points the same way. ASTC 6×6 (3.56 bpp) is a reasonable middle ground for large far-background layers that will be blurred anyway.
- Two deployment designs:
  - **(a) KTX2/UASTC + zstd, one file, transcoded at load** to ASTC (iOS/Android), BC7 (Windows) or ETC2. The transcoder is C++. On the web this means a wasm build of the Basis transcoder alongside the Rust wasm, which is a new dependency and build step and needs the user's approval per CLAUDE.md rule 4.
  - **(b) Offline-encode two (or three) KTX2 sets** (ASTC 4×4/6×6 + BC7, optionally ETC2) with `ctt` or astcenc directly, then pick at load from wgpu `Features`. No runtime transcoder, more download/storage.
- Fallback: RGBA8 uncompressed for anything that fails a quality check (e.g., UI, crisp line art), consistent with MDN's note that compressed formats are worse than JPG.
- wgpu WebGL2 default `max_texture_dimension_2d` is 2048, so large painted backgrounds must be tiled into ≤2048 px pieces unless the adapter reports higher limits and the engine requests them.

### Gaps
- No objective measurement (PSNR/SSIM) of compressed painted-gradient art found. Quality judgment above is inferred.
- `basis-universal` crate's upstream version, KTX2 and wasm32 support not confirmed from its docs page.
- Not confirmed whether a pure-Rust UASTC transcoder exists.
