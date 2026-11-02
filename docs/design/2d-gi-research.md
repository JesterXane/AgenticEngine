# 3b-GI Phase 2: research

The brief's Phase 2 (`docs/2d-gi-brief.md`, lines 61-65), done Nov 1, 2026, after the owner answered the Phase 1 questions (`docs/design/2d-gi-phase1-findings.md`). Research only: no design decisions and no engine code.

**Rules followed.** Every fact cites a page or file opened in this session, with a short quote where the wording matters. "Not confirmed" means I looked and couldn't source it. My own conclusions are marked **Judgment**. Numbers are the sources' own, on their hardware. None were measured here.

**How the sources were read.** Papers were downloaded into their own empty folders and read as text with `pdftotext`; the radiance cascades paper was read from its LaTeX source. Web pages were opened with a fetch tool that returns a summary with quotes, so wording quoted from web pages is as that tool returned it. Section (b) was gathered partly by a helper agent under the same rules; its sources are listed with the rest.

## (a) Radiance cascades

### A.1 The primary source: Sannikov, "Radiance Cascades: A Novel Approach to Calculating Global Illumination [WIP]"

Source: Alexander Sannikov (Grinding Gear Games), LaTeX source `RadianceCascades.tex` at commit `f853e06` (Apr 27, 2025) of https://github.com/Raikiri/RadianceCascadesPaper. The repository's README says the paper was never submitted to a journal. References below are to that file's sections.

- **Core observation.** Resolving light from an object needs "higher linear resolution next to it, and higher angular resolution farther away from it" (abstract).
- **The penumbra condition.** For the smallest light of size w at distance d from an occluder, resolving its penumbra at distance D needs a spatial step Δp ≲ D and an angular step Δω ≲ 1/D (section "The Penumbra Condition"). The "penumbra hypothesis" is that meeting this is enough for a discretization to represent the field. The paper says it fails for "infinitesimally small light sources located infinitesimally close to occluders" but "holds quite well for almost all practical purposes".
- **Radiance intervals.** L_{a,b}(p, ω) is the radiance reaching p along ω from distances a to b only, with a transparency β for that segment. Adjacent intervals merge like front-to-back blending: L_{a,c} = L_{a,b} + β_{a,b} L_{b,c}, and β_{a,c} = β_{a,b} β_{b,c} ("Merging radiance intervals"). There is a volumetric form with a continuous opacity σ (equation `def_radiance_volume`), which is what participating media need.
- **Interval extension.** An interval can be doubled by shifting it along its direction and merging it with itself, so "it is possible to avoid raymarching long paths and instead raymarch a tiny path and then keep iteratively doubling it" ("Extending radiance intervals"). This works for regular grids (flatland and 3D world space), not for screen-space probes with depth ("Radiant 2d").
- **Cascades.** Cascade i is a uniform grid of probes storing the interval [t_i, t_{i+1}]. With probe spacing doubling per cascade, the penumbra condition gives Δp ∼ 2^i, Δω ∼ 1/2^i, t_i ∼ 2^i (equation `cascade_scaling`). Data in a cascade that meets the condition "can be linearly interpolated in both space and direction, without the need of any bilateral filtering or disocclusion schemes".
- **Memory in 2D ("flatland").** Each cascade needs half the memory of the one below, so any number of cascades costs at most twice cascade 0: "exactly equal to twice the amount of memory required to store cascade 0" ("Flatland").
- **Rays against cost.** Each added cascade doubles the effective ray count at half the previous cascade's cost: rays(N) = 2^N rays(0), cost(N) < 2 cost(0) (section "Analysis"). The paper adds that the number of cascades "can not actually be greater than log(P0)".
- **Irradiance.** For diffuse light, cascades N-1..0 are merged down onto cascade 0, each step "averaging 2 or 4 texels of cascade i+1 and merging the result with a texel of cascade i". Specular can be approximated by querying cones ("Calculating indirect lighting").
- **The 2D implementation ("Radiant 2d").** Per-pixel 2D GI "in a constant time of about 30ms on a GTX3060, depending on required fidelity"; a figure caption gives "2, 102 and 1002 particles in the same amount of time of about 12ms". Radiant 2d used 4x angular resolution per cascade instead of 2x, which "seemingly produced higher quality:cost ratio"; the author says it "remains to be seen" why.
- **Path of Exile 2.** Screen-space probe cascades filled by screen-space ray marching, "running in ~3ms on GTX1050"; it marches 4 rays at once and "stores occlusion in 128-bit bitmask". The paper notes RC "combine particularly well with normal mapping, providing accurate directional lighting".
- **Temporal use.** The paper's applications "explicitly do not rely on temporal reuse and react instantaneously" ("Related Work"). One variant (screen-space probes with world-space intervals) adds reprojection and temporal accumulation, "sacrificing some lighting responsiveness".
- **Limitations (section "Limitations").** The constant cost can be high: "calculating just cascade 0 in a high level of detail can take milliseconds". Cascade 0's spacing, angular step and interval length "dramatically affect both accuracy and performance ... and can take some amount of fiddling to get right". Screen-space data means "light sources outside of the view don't cast indirect light, invisible occluders don't cast shadows"; the paper says this comes from marching screen-space data, "**not** due to the fact that cascades themselves are stored in screenspace". When the hypothesis breaks (a point light too small, a penumbra too sharp, or poorly chosen cascade 0 parameters), "a unique type of problems can indeed arise". Degradation is graceful: "normally sharp shadows become blurrier as if they were cast by an area light source" ("Conclusions").
- **What the paper does not cover.** It does not describe the bilinear fix, ringing, light leaks through thin walls, camera motion, an off-screen margin or any WebGL or fragment-pass details (checked by reading the whole source).

### A.2 Ringing and the bilinear fix

Source: C. M. J. Osborne and A. Sannikov, "Radiance Cascades: A Novel High-Resolution Formal Solution for Multidimensional Non-LTE Radiative Transfer", arXiv:2408.14425v1 (Aug 26, 2024), https://arxiv.org/abs/2408.14425, section 2.5 "Artefacts". This is an astrophysics application by the same author, and the first published description of the fix that I found.

- **The artifact.** "a slight ringing that is visible around bright optically thick sources", which "occurs where the different cascades meet". In their worst case (a tiny, very dense source in empty space) "the error extends up to slightly over 10%". In realistic models, "typically less than a few per cent".
- **The cause.** A probe of cascade i and its four bilinear neighbours in cascade i+1 see the same light from different positions, so the merge can count it twice: "The ringing artefact is therefore due to parallax between the different probes of cascade i + 1 and cascade i, leading to non-conservation of energy at locations where cascades overlap a light source."
- **The fix.** Each interval of cascade i "is traced from its usual starting position to the starting position of the associated child cone on each of the four probes of cascade i + 1 that are normally bilinearly interpolated", then each of the four is merged with its own cascade i+1 sample and the four results are averaged with the bilinear weights.
- **Its cost.** "a 4× increase in the number of rays that need to be traced on every cascade except" the top one.
- **Its side benefit.** It "also addresses potential issues related to light leaking through an occluder that is too small". The paper adds that leaking "are typically an indication that the penumbra criterion is violated for some property of the model (e.g. the spacing of cascade 0 probes is too large)".
- **Edges.** Outside the outermost probes the lookup is clamped, so the falloff is lost there: "lose the falloff due to there being no further probes" (end of section 2.5).
- **Branching factor.** They use a branching factor of 2 (4x directions per cascade in 2D): "In all examples presented in this work we employ" it, and "each cascade contains the same number of rays" in 2D with it (section 2.4).
- Later papers credit the fix to this source: Holographic RC (section 2) and Split RC (section 2, "introduces the bilinear fix method which removes ringing artifacts in 2D implementations").

### A.3 Holographic radiance cascades (HRC)

Source: R. Freeman, A. Sannikov, A. Margel, "Holographic Radiance Cascades for 2D Global Illumination", arXiv:2505.02041 (2025), https://arxiv.org/abs/2505.02041.

- **What it changes.** Probes lose resolution "only in the direction parallel to the probe's" view rather than in both axes, and an acceleration structure builds long rays from short ones (section 4). The stated goal is "removing redundancies in the radiance field encoding, making it more efficient and capable of handling hard shadows".
- **Why.** "standard RC cannot handle distant lights with a low angular resolution": a small occluded light far away is picked up by a coarse cascade whose spacing can be wider than the penumbra, giving "interpolation artifacts" (section 3.1, Fig. 5).
- **Results.** On an RTX 3080 Laptop GPU (Rust, LuisaCompute over CUDA, half floats): 0.55 ms at 256², 1.85 ms at 512², 7.67 ms at 1024², 33.9 ms at 2048² (Table 1). Against an "optimized Radiance Cascades implementation ... adjusted for an equal time comparison", RC's shadow error was twice HRC's (section 5.0.1). Cost is constant: "As our algorithm does not branch based on the scene data, it has constant time for a given size".
- **Its artifacts.** "checkerboard patterns", reduced by a cross blur, and "Moiré pattern like behavior, especially with small lights", which "generally ceases to be a concern for sources larger than 8 times the base probe resolution" (section 5.0.3). Shadows blur "by around 4 pixels" against the reference (5.0.1).
- **Its limits.** "artifacts that become visible when light sources are smaller than 8 times the base probe resolution"; memory is dominated by the acceleration structure, which "takes up almost all the memory footprint" (section 6). Output fluence "only has 4 directions, which prevents it from being used for specular reflections" (section 4.2).
- **Bounce.** "For multiple diffuse bounces, we can simply feed the output fluence values into another iteration of the algorithm (which can be done temporally)" (section 4.2). Their Cornell box converged "after 6 bounces (temporally accumulated)" (Fig. 14).
- **Volumes.** Media cost nothing extra, since it does not rely on empty-space skipping: path tracing took "12x as long" on a detailed volume, while "our algorithm is unchanged" (section 5.0.4).
- **Resolution.** "in an actual renderer, the output fluence would likely be interpolated from these probes onto a screen 2x or 4x the size (merging with rays traced to the probes to avoid light leaks)" (section 5).

### A.4 Pre-averaging and texture layouts

Source: Alex (Yaazarai) and Xor, "GM Shaders Guest: Radiance Cascades 2", Jul 13, 2024, https://mini.gmshaders.com/p/radiance-cascades2 (a GameMaker implementation in fragment shaders). The Chalmers thesis below credits pre-averaging to this post (its reference [7]).

- **Pre-averaging.** "we can cast four rays into the scene, then store as one averaged result", giving "a whopping 75% reduction in both samples and memory storage". The post also says "In basic cases, this is unnecessary".
- **Layouts.** Probe-first is the paper's ("each block of memory represents one probe"); direction-first groups "a group of rays each cast from their respective probes". The post's update says "the direction-first layout is NOT actually faster" but "is still easier for debugging". Its conclusion still says direction-first "over doubled performance", which contradicts the update (not resolved by the source).
- **Hardware filtering.** With rays grouped by direction, "we can enable hardware interpolation" for the merge, but the borders need clamping to avoid "interpolation leaks between direction-first probes at their borders".
- **Gaps between cascades.** "add a final minor overlap to the cascade interval to bright the slight gap between cascades to fix light leak".
- **Parameters.** Four rays in cascade 0, then 4x per cascade, with intervals 4x longer and 4x farther. Distances are scaled to "fit within the 2-byte float precision".
- **In the fragment stage.** "The Radiance Cascades implementation is almost entirely a single shader", "less than 100 lines of code", in a GameMaker `.fsh` fragment shader.
- **Scope.** It "only covers one narrow design domain of Radiance Cascades using screenspace raymarching".
- Split RC (arXiv:2607.20384, section 5, "Merging") does the same in 3D: "we directly compute the averaged value used for the next step of merging rather than storing them separately".
- K. Gavras, "Exploration and Optimization of Radiance Cascades for Real-Time Applications", Chalmers master's thesis, 2025 (https://odr.chalmers.se/items/3ee9fb4e-1880-46c2-802a-a660e38dc9ee), measured layouts and pre-averaging in its own 3D variant. Direction-first "was found to provide significantly more cohesive results when debugging cascades" (section 4.6.1). Pre-averaging "Improves performance by reducing the number of merging operations by 75%" (section 5.1). Its 2D chapter builds the distance field with JFA in O(log n) passes and follows Jason McGhee's blog (section 3.4).

### A.4b Merge strategies, side by side

Each row is from the source named; the "cost" column is the source's own statement, or "not stated".

| Strategy | What it does | Cost or artifact stated | Source |
| --- | --- | --- | --- |
| Vanilla (bilinear merge) | Each interval merges with the bilinear blend of the 4 nearest cascade i+1 probes | Ringing near lights; leaks during the merge | Osborne and Sannikov, section 2.5; Jason McGhee, https://jason.today/rc ("there are some serious ringing artifacts!"; "it's possible to leak light from one side to the other during the merge step") |
| Hardware-filtered merge | Direction-first layout lets the texture unit do the bilinear blend | Needs clamping at probe borders | GM Shaders part 2 (A.4) |
| Bilinear fix | 4 rays per interval, each reprojected to one bilinear neighbour, merged, then blended | 4x rays on every cascade but the top; fixes ringing and small-occluder leaks | Osborne and Sannikov, section 2.5; Yaazarai's repository (below) |
| Nearest fix | One reprojected ray to the nearest cascade i+1 probe | "this causes pixelation due to 2x2 groups of cN probes sharing the same cN+1 bilinear-probe" | https://github.com/Yaazarai/GMShaders-Radiance-Cascades |
| Nearest-interlaced fix | As nearest, with neighbours offset so adjacent probes don't share one | "produces stylistic dithering artifacts while solving ringing and occlusion" | same |
| Pre-averaging | Trace 4 rays, store their average | 75% fewer stored samples; "In basic cases, this is unnecessary" | GM Shaders part 2 (A.4) |
| Interval overlap | Extend each interval slightly into the next | Fixes the gap leak between cascades; no cost stated | GM Shaders part 2 (A.4) |
| Holographic (HRC) | Anisotropic probe grids plus an acceleration structure for long rays | Checkerboard and moiré for lights under 8x the base probe spacing; memory dominated by the acceleration structure | Freeman et al. (A.3) |
| 4x angular branching | 4x directions per cascade (equal storage per cascade) | "seemingly produced higher quality:cost ratio", unexplained | Sannikov, "Radiant 2d" (A.1); also Osborne and Sannikov's branching factor 2 |

**Judgment:** the sources agree that ringing and merge leaks come from the merge, not the march, and every published fix trades rays, memory or a substitute artifact. None reports a side-by-side measurement of all of them on the same scenes and hardware. That measurement is what Phase 3's "merge strategy" option needs.

### A.5 Distance fields for the march: jump flooding

- G. Rong and T.-S. Tan, "Jump Flooding in GPU with Applications to Voronoi Diagram and Distance Transform", I3D 2006, pp. 109-116 (https://www.comp.nus.edu.sg/~tants/jfa.html): "a constant time algorithm on GPU to compute an approximation to the Voronoi diagram of a given set of seeds in a 2D grid"; its errors "are hardly noticeable to the naked eye in all our experiments". The page links a separate "JFA Variants" page, which I didn't open.
- Pass count: the Chalmers thesis gives log2(max(width, height)) passes with halving steps (Algorithm 1). The reference prototype does the same (`docs/2d-lumen-prototype.html`, `render()`, the `for (let s = Math.max(w, h) >> 1; ...)` loop).

### A.6 Running radiance cascades in fragment passes (WebGL2)

- **The reference prototype is one.** It builds the field and all five cascades in WebGL2 fragment passes, needing `EXT_color_buffer_float` or `EXT_color_buffer_half_float` (`docs/2d-lumen-prototype.html`, lines 244-249 and `render()`).
- **GM Shaders' implementation** is a single fragment shader per cascade with hardware bilinear filtering (A.4).
- **Jason McGhee's posts** build RC for the browser; they are covered in (b), section B.4.
- **TypeGPU's package** (Software Mansion, https://docs.swmansion.com/TypeGPU/ecosystem/typegpu-radiance-cascades/) runs on WebGPU. The holographic solve "Records the solve into one compute pass", and fragment shaders are used only for previews. Its SDF runner offers merge modes `'hardware'` (default) and `'bilinear-fix'`, which "performs additional visibility checks, which can reduce light leaking around obstacles" at higher cost. Its HRC memory "grows as O(N² log N)": 9 MiB at 256², 38 MiB at 512², 160 MiB at 1024², 672 MiB at 2048² (scalar transmission). It lists its limits: "The domain is finite, with a black exterior", "Emission is isotropic", and "half-precision storage limits accuracy in very dim and high-dynamic-range scenes".
- **No fragment HRC found.** I found no source running HRC in fragment passes or on WebGL2 (not confirmed either way). The HRC paper used CUDA, and TypeGPU uses compute.

### A.7 Questions the sources don't answer

- **Camera motion.** No source on stability of 2D RC under camera motion (probe grids anchored to world space, sub-pixel pans) was found. Searches turned up nothing specific to RC (not confirmed).
- **Off-screen lights.** The RC paper's own explanation is that screen-space limits come from what is marched, not where cascades are stored (A.1). No 2D source measures an off-screen margin (not confirmed).
- **Sprites and art.** No source covers normal-mapped or height-mapped sprites lit from 2D cascades. Solis 2D claims "normal map calculation" (B.4), and the RC paper says RC pairs well with normal maps in PoE2 (A.1). The nearest height-field GI work I found is Snyder's "Fast Global Illumination on Dynamic Height Fields" (Microsoft Research, page dated 2009, https://www.microsoft.com/en-us/research/?p=363272): multi-resolution pyramids for shadows and bounce, "512×512 height fields (>500K triangles) at 36Hz". It is 3D terrain, not sprites.
- **2D test scenes.** The HRC paper notes "there are no standard test scenes for 2D" (section 5).

## (b) Other engines and libraries

Versions are those current on the research date, as the AAA research found them: Unity 6.6, Unreal 5.8, Godot 4.7 (`docs/research/aaa-2d-features.md`, section 3.1). Items marked "re-checked" were opened again by me after the helper agent; the rest come from its report, with the quotes its fetch tool returned.

### B.1 Unity 6.6, URP 2D Renderer

- **What it does.** Shadows go into shadow textures, lights into light textures, then lit sprites draw: "Draws the shapes of 2D shadows into one or more shadow textures. Draws the color and shape of each 2D light into one or more light textures." It states "2D lighting is not physically-based" ([2D lights](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/lights-2d-intro)). There are four light types: spot, freeform, sprite and global ([Light 2D reference](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/2dlight-properties)).
- **Shadow casters.** Casters come from a Shadow Caster 2D shape (sprite outline, collider or hand-edited), with an alpha cutoff whose "default is 0.1" ([Shadow Caster 2D](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/2d-shadows/shadow-caster2d)).
- **Normal maps.** These are secondary textures, which add "a depth pre-pass for each layer batch that renders a full-size render texture" ([Secondary textures](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/secondary-textures)).
- **Cost model.** Re-checked: "Unity draws a shadow caster once for each 2D light that lights it" and "Unity creates a light texture for each blend style that a group of sorting layers uses" ([2D profiler module](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/2d-graphics-profiler-module-reference)). Light textures default to half the screen resolution (default 0.5) and at most 4 at once ([2D Renderer asset](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2drenderer-data-overview)). "Each different blend style you use creates a new light render texture"; best practice is "only one or two different blend styles in a scene" ([Blend styles](https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/2d-light-blend-modes)).
- **Limits.** "You can only use one global light per blend style and sorting layer" (Light 2D reference). Devices without HDR use emulation, so "reduce the value if there are visible bands" (2D Renderer asset).
- **2D GI or bounce:** not found on any 2D page opened (here and in the AAA audit).

### B.2 Godot 4.7

- **What it does.** 2D is "unshaded" by default. PointLight2D and DirectionalLight2D light it, and LightOccluder2D polygons cast shadows ([2D lights and shadows](https://docs.godotengine.org/en/stable/tutorials/2d/2d_lights_and_shadows.html); [LightOccluder2D](https://docs.godotengine.org/en/stable/classes/class_lightoccluder2d.html)). Lighting is applied in the normal draw pass: "In Godot 4.x all lighting is done during the regular draw pass" ([CanvasItem shaders](https://docs.godotengine.org/en/stable/tutorials/shaders/shader_reference/canvas_item_shader.html)).
- **A 2D distance field.** Occluders can feed "a real-time generated signed distance field that can be used in custom shaders" (LightOccluder2D page), read through `texture_sdf` and related functions. The project settings give the SDF a 50% resolution scale by default, and an oversize of 120% that "covers 20% of the viewport's size outside the viewport on each side" ([ProjectSettings](https://docs.godotengine.org/en/stable/classes/class_projectsettings.html), `rendering/2d/sdf/*`). The feature list says it "can be used for improved 2D lighting effects including 2D global illumination" ([Features](https://docs.godotengine.org/en/stable/about/list_of_features.html)), but GI itself is not built in.
- **Cost model.** "Larger lights have a higher performance cost as they affect more pixels on screen", and "PCF13 should only be used for a few lights at once due to its high rendering cost" (2D lights tutorial). There is one 2D shadow atlas (default 2048, ProjectSettings).
- **Light caps (re-checked in source).** `MAX_LIGHTS_PER_ITEM = 16` and `MAX_LIGHTS_PER_RENDER = 256` (`servers/rendering/renderer_rd/renderer_canvas_render_rd.h:108-109`, Godot `master`, file history at commit `4cf3084`). The per-item loop stops at `light_count == MAX_LIGHTS_PER_ITEM - 1` (`renderer_canvas_render_rd.cpp:2380-2384`), so **at most 15 lights reach one canvas item**, and lights past 256 per render are skipped (`:530`, `:593`). The tutorial does not mention these caps (helper agent). Whether a warning is logged: not confirmed.
- **Limits.** "Directional shadows will always appear to be infinitely long". Softer shadows come "at the cost of visible streaks" ([Light2D](https://docs.godotengine.org/en/stable/classes/class_light2d.html)). "Additive sprites cannot cast shadows" (tutorial).
- **2D GI add-ons.** The asset library returns "0 items total" for "global illumination 2d" and for "radiance cascades".

### B.3 Unreal Engine 5.8

- **What it does.** Paper 2D sprites can be lit through `DefaultLitSpriteMaterial` ([Sprite material](https://dev.epicgames.com/documentation/unreal-engine/paper-2d-sprite-material-in-unreal-engine)). The only real-time GI is Lumen, which is 3D and "works with" the orthographic camera ([Orthographic camera](https://dev.epicgames.com/documentation/en-us/unreal-engine/orthographic-camera-in-unreal-engine)).
- **Cost and limits (re-checked, [Lumen technical details](https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-technical-details-in-unreal-engine)).**
  - About 8 ms "on next-generation consoles" for GI and reflections at 1080p internal resolution.
  - Software ray tracing "Requires an NVIDIA GeForce GTX-1070 or higher card".
  - "supported on Android Vulkan".
  - "Walls should be no thinner than 10 centimeters (cm) to avoid light leaking"; "Distance Fields cannot represent extremely thin features".
  - Lighting "changes too slowly causing it to fade rather than quickly turn on or off".
  - "Fast camera movement will cause Lumen Scene updating to fall behind where the camera is looking."
- **Orthographic caveats.** "Unreal Engine's priority has always been perspective view cameras", and newer features "might not be optimized for Orthographic cameras" (Orthographic camera page).
- **Sprites in Lumen.** Whether flat Paper 2D sprites enter Lumen's scene or distance fields: not confirmed.

### B.4 Libraries and community implementations

| Name | Technique | Cost model stated | Limits stated |
| --- | --- | --- | --- |
| bevy_magic_light_2d ([repo](https://github.com/zaycev/bevy-magic-light-2d)) | "Experimental dynamic 2D global illumination system for Bevy, based on SDF ray-marching" with "screen space irradiance cache probes"; blends the "previous eight frames" | Shades "1 / 64 number of pixels (for 8x8 probe size)" and interpolates the rest | "heavily under construction"; open items include "SDF for offscreen occluders", camera scale and rotation, multiple layers; bounce still a TODO |
| bevy_light_2d ([repo](https://github.com/jgayfer/bevy_light_2d)) | Point lights, "Light occlusion", "Dynamic shadows", "Web support for WebGL2 and WebGPU"; method not confirmed | Not stated | No GI |
| solis_2d ([lib.rs](https://lib.rs/crates/solis_2d)) | "2D global illumination with radiance cascades", "a optimized version of radiance cascade", normal maps | Not stated | "currently work in progress"; normal maps "very experimental"; Bevy 0.14, last release Oct 12, 2024 |
| box2dlights ([repo](https://github.com/libgdx/box2dlights)) | Box2D ray casts plus "Gaussian blurred light maps" | Not stated | Maintainers "will not fix bugs or ensure compatibility" |
| Yaazarai's GameMaker RC ([repo](https://github.com/Yaazarai/GMShaders-Radiance-Cascades)) | RC in fragment shaders after "fad's implementation from Shadertoy"; position-first and direction-first | Bilinear fix "Casts 4x rays" | Nearest fixes pixelate or dither (A.4b) |
| GM Shaders part 1 ([post](https://mini.gmshaders.com/p/radiance-cascades), Apr 13, 2024) | Screen-space RC with 4x branching | "all cascades remain the same size in memory" | "occasional light leaks and non-linear attenuation transitions"; top-cascade rays start "offscreen contributing nothing" |
| Sam Bigos, 2DGI #1 ([post](https://samuelbigos.github.io/posts/2dgi1-2d-global-illumination-in-godot.html), 2020) | Per-pixel rays sphere-traced through a JFA field, 32 rays and 128 steps at 360x240 | JFA "very cheap" against the GI pass; no timings | "a lot noisier"; no bounce in part 1, the only part listed |
| Jason McGhee ([GI](https://jason.today/gi), [RC](https://jason.today/rc)) | Naive per-pixel march with a JFA field, then RC, in the browser | Naive version "can't be made much bigger and run smoothly"; RC is "a high resolution pass with fewer rays, and a lower resolution pass with more rays" | Ringing and merge leaks (A.4b) |
| TypeGPU radiance cascades (A.6) | WebGPU compute: HRC, or SDF marching with a bilinear-fix mode | HRC memory O(N² log N), 160 MiB at 1024² | Finite domain with "a black exterior"; isotropic emission; half precision limits HDR |

### B.5 Shipped games with primary sources

- **Path of Exile 2** (Grinding Gear Games): the only shipped game using radiance cascades for which I opened a primary technical source (Sannikov's paper, A.1). It uses screen-space 2D-like cascades over a 3D game, "~3ms on GTX1050". It doesn't capture off-screen lights or occluders.
- **Core Keeper and Kyora:** named as 2D RC games only in the Split RC paper ("RC delivers state of the art results in 2D, as can be seen in games such as Core Keeper and Kyora", arXiv:2607.20384, section 1). No primary developer source was found (not confirmed).
- **Dwerve** (Half Human Games, Unity): direct 2D lighting with soft shadows through the "Smart Lighting 2D" asset, not GI ([Game Developer](https://www.gamedeveloper.com/design/art-design-deep-dive-dynamic-2d-lighting-in-dwerve), 2020). The asset initially "lacked minor features and had mild performance bottlenecks".
- **Excluded:** Noita, Factorio, The Last Night, Sable, Children of Morta, Dead Cells and Hades. No primary source on their lighting was opened (helper agent's search). Hollow Knight and Ori are already covered in `docs/research/aaa-2d-features.md`, Phase 2: hand-made art and lights, no GI.

## (c) Where existing solutions fall short

This list defines what "better" has to mean for 3b-GI. Each item cites the evidence above; the "so better means" line is **Judgment**, a target for the Phase 3 quality and performance bars, not a design.

1. **No mainstream engine ships 2D GI.** Unity's 2D lighting is "not physically-based" with no bounce documented (B.1). Godot offers a distance field as a building block and has no 2D GI add-ons (B.2). Unreal's Lumen is 3D, "developed for next-generation consoles ... and high-end PCs", with orthographic caveats (B.3; AAA audit, section 3.2). *So better means:* GI built in, on every tier we ship (WebGL2 in fragment passes, WebGPU, native), at the decided floors.
2. **Direct-light cost grows with lights and casters, and some engines cap or drop lights.** Unity draws each shadow caster once per light and adds a light texture per blend style per sorting-layer group (B.1). Godot's cost grows with each light's screen area, PCF13 is "for a few lights at once", and at most 15 lights reach an item and 256 a frame, with the tutorial silent on it (B.2). *So better means:* cost flat from 1 to 1,000 lights (the brief's test), no light caps, and nothing dropped silently.
3. **Occluders are authored apart from the art.** Unity needs Shadow Caster 2D shapes with an alpha cutoff, and Godot needs occluder polygons. Directional shadows in Godot are "always ... infinitely long" (B.1, B.2). *So better means:* occlusion that follows the art (the design proposes what counts, with test scenes; owner's answer).
4. **Thin geometry leaks.** Lumen needs walls of at least 10 cm (B.3). Vanilla RC leaks in the merge (A.4b), and leaks signal a violated penumbra criterion (A.2). The reference prototype leaks through thin walls (brief). *So better means:* a stated minimum occluder thickness with a pass/fail leak test, and the cost of meeting it measured.
5. **Ringing, or a different artifact in its place.** Vanilla RC rings near lights. The bilinear fix costs 4x rays, the nearest fixes pixelate or dither, and HRC shows checkerboard and moiré for lights under 8x the probe spacing (A.2, A.3, A.4b). No source compares them on the same scenes. *So better means:* no visible ringing at default settings without a substitute artifact, judged on a fixed scene set, with each strategy's cost measured on our devices.
6. **Off-screen light is missing or pops in.** PoE2's screen-space data ignores off-screen lights and occluders (A.1). Top-cascade rays start off screen and contribute nothing in GM Shaders' version (B.4). TypeGPU's domain has "a black exterior" (A.6). bevy_magic_light_2d lists off-screen occluders as open (B.4). Godot's distance field is the one with a margin: 20% beyond the viewport on each side by default (B.2). *So better means:* lights and occluders entering from off screen arrive without popping, with the margin's cost measured.
7. **Lag versus noise.** Lumen's light "changes too slowly" and falls behind fast cameras (B.3). bevy_magic_light_2d blends eight previous frames (B.4). Naive marching is noisy (B.4), and RC's temporal variant trades responsiveness (A.1). *So better means:* a stated response time (frames for a light switched on or off to settle) alongside noise-free stability, both tested.
8. **Stability under camera motion is unmeasured.** No 2D RC source measures shimmer under sub-pixel pans (A.7). bevy_magic_light_2d lists camera scale and rotation as open (B.4). *So better means:* a world-anchored stability test under slow and fast pans. Snapping, integer scales and rotation are revisited in 3b-C (owner's answer).
9. **Bounce is missing, single, or temporal.** Unity, Godot and Bigos' part 1 have no bounce, and bevy_magic_light_2d's is a TODO (B.1, B.2, B.4). PoE2's RC computes one indirect bounce (A.1). HRC gets multiple bounces by feeding results back, temporally (A.3). *So better means:* multi-bounce that converges without blowing up, with a test of energy over frames.
10. **Directional detail for sprites is weak or expensive.** Unity's normal maps add a full-size pre-pass per layer batch (B.1). HRC's output "only has 4 directions" (A.3). solis_2d's normal maps are "very experimental" (B.4). No source lights painted six-way maps from 2D GI (A.7). *So better means:* six-way painted maps and normal plus height maps both lit by the GI's directional radiance (owner's answer), with the per-pixel cost measured.
11. **Web and mobile reach.** Lumen supports Android Vulkan but not WebGL, and its software path needs a GTX 1070 (B.3). The fastest 2D RC variants found (HRC, TypeGPU) are compute-only, and no fragment-pass HRC was found (A.6). *So better means:* the full GI on WebGL2 in fragment passes (owner's answer), at a cost proposed in Phase 3 and measured on the decided devices.
12. **Memory.** TypeGPU's HRC needs 160 MiB at 1024² (A.6), more than half of the ~300 MB iOS budget on its own (`DECISIONS.md`, "Render foundation (Phase 3a)"). Classic 2D RC costs at most twice cascade 0 (A.1). *So better means:* a per-tier memory budget proposed in Phase 3 and enforced by a test, like the 3b gate's target-memory budget.
13. **HDR precision.** Unity's HDR emulation bands (B.1). Half-precision storage "limits accuracy in very dim and high-dynamic-range scenes" (TypeGPU, A.6). *So better means:* HDR correct end to end, and the 8-bit fallback still working (owner's answer), with a banding check.
14. **Layers and parallax.** Unity scopes lights and globals to sorting layers and blend styles (B.1). Godot uses cull masks (AAA audit). bevy_magic_light_2d lists multiple layers as open (B.4). No source does GI across parallax layers. *So better means:* GI for layered 2.5D scenes (per-layer or thin-volume, which 3b-GI ships). Whether it crosses layer groups is the owner's choice from Phase 3's costed options.
15. **No shared test scenes.** "there are no standard test scenes for 2D" (A.3). *So better means:* the brief's standard scene set with exact goldens per rasterizer (owner's answer), usable to compare against the other engines.

## For the owner (things this research turned up)

1. **Unopened primary sources.** Much RC practice lives in the Graphics Programming Discord's RC thread, linked from the paper's README. I can't open it (it needs a login), so nothing from it is used. Sannikov's ExileCon talk on PoE2 was not opened either. If you want either considered, please supply the material or say to skip it.
2. **Comparing GI against engines that have none.** Unity and Godot have no 2D GI, and Unreal's is 3D Lumen. Phase 3's comparison would therefore set our GI against their direct 2D lights and shadows, and against Lumen with an orthographic camera. Some open 2D RC implementations run in a browser with nothing installed (Jason McGhee's posts, TypeGPU's examples). May Phase 3 also use those, alongside Unity, Unreal and Godot, as comparison points?
3. **Core Keeper and KYORA** are named as 2D RC games only by a secondary source (B.5). *Answered Nov 1:* no primary developer source confirms radiance cascades in either, so both stay out of the evidence.

## Sources opened

Papers and files (read as text):
- Sannikov, "Radiance Cascades" (LaTeX source, commit `f853e06`): https://github.com/Raikiri/RadianceCascadesPaper
- Osborne and Sannikov, arXiv:2408.14425: https://arxiv.org/abs/2408.14425
- Freeman, Sannikov, Margel, arXiv:2505.02041: https://arxiv.org/abs/2505.02041
- Freeman, Sannikov, Pitt-Francis, arXiv:2607.20384 (Split RC): https://arxiv.org/abs/2607.20384
- Gavras, Chalmers thesis 2025: https://odr.chalmers.se/items/3ee9fb4e-1880-46c2-802a-a660e38dc9ee
- Godot source, `renderer_canvas_render_rd.h` and `.cpp` (master): https://github.com/godotengine/godot/tree/master/servers/rendering/renderer_rd
- `docs/2d-lumen-prototype.html` (this repo)

Web pages (opened by me):
- https://mini.gmshaders.com/p/radiance-cascades2
- https://github.com/Yaazarai/GMShaders-Radiance-Cascades
- https://docs.swmansion.com/TypeGPU/ecosystem/typegpu-radiance-cascades/
- https://www.comp.nus.edu.sg/~tants/jfa.html
- https://lib.rs/crates/solis_2d
- https://www.microsoft.com/en-us/research/?p=363272
- https://80.lv/articles/asbjorn-lystrup-s-sticky-slime-simulation-gets-better-lighting/ (press only, not used as evidence)
- https://dl.digra.org/index.php/dl/article/view/2775 (a 2026 RC-versus-Unity comparison in URP. It appears to be 3D and its results are not in the abstract; not used as evidence)
- https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/2d-index/2d-graphics-profiler-module-reference
- https://dev.epicgames.com/documentation/en-us/unreal-engine/lumen-technical-details-in-unreal-engine

Web pages opened by the helper agent (its quotes are as its fetch tool returned them):
- Unity: lights-2d-intro, 2d-shadows/2dshadows, 2drenderer-data-overview, 2dlight-properties, 2d-light-batching-debugger, 2d-light-blend-modes, 2d-shadows, shadow-caster2d, 2d-graphics-profiler-module-reference and secondary-textures. All are under https://docs.unity.com/en-us/engine/6000.6/manual/unity2d/2d-urp/.
- Godot docs: the 2D lights and shadows tutorial, CanvasItem shaders, ProjectSettings, Light2D, LightOccluder2D, renderers and features pages; `canvas_sdf.glsl`; asset-library searches for "radiance cascades" and "global illumination 2d" (both 0 results).
- Unreal docs: Lumen technical details, orthographic camera, Paper 2D sprite material.
- Libraries and articles:
  - https://github.com/zaycev/bevy-magic-light-2d
  - https://github.com/jgayfer/bevy_light_2d
  - https://github.com/lommix/solis_2d
  - https://github.com/libgdx/box2dlights
  - https://github.com/Yaazarai/GMShaders-Radiance-Cascades
  - https://mini.gmshaders.com/p/radiance-cascades
  - https://samuelbigos.github.io/posts/2dgi1-2d-global-illumination-in-godot.html
  - https://sambigos.itch.io/2d-global-illumination-in-godot
  - https://jason.today/gi
  - https://jason.today/rc
  - https://www.gamedeveloper.com/design/art-design-deep-dive-dynamic-2d-lighting-in-dwerve

Searched, nothing primary found: Core Keeper and Kyora lighting, 2D RC camera-motion stability, 2.5D sprite GI with height, Noita and Factorio lighting, any fragment-pass HRC.
