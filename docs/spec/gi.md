# 2D global illumination (3b-GI)

The design is `docs/design/2d-gi.md`; the decisions are `DECISIONS.md`'s "3b-GI" rows. Milestones M1 to M12 are in the design's section 12. The CPU reference that every GPU result is checked against is in `docs/spec/testkit.md` (`gi_reference` and the modules beside it).

## Settings and roles (`engine_render::gi`, M2 part a)

Decided (`DECISIONS.md`, "3b-GI M2" rows):
- **`Renderer::set_gi(Option<Gi>)`**, with `Gi { preset, domains, bounce, rim, disc_budget, elevation, height_scale, sky }`, checked by `Gi::check`. A bad setting is refused and changes nothing; none turns GI off (the default).
    - **Presets:** `GiPreset::{Low, Medium, High, Ultra, Custom(GiQuality { scale, spacing, margin })}`. Ultra is full scale with probes 1 apart, native, for GPUs above the desktop floor (`DECISIONS.md`, "Native comes first"). Low is scale 1/4 with probes 1 apart; Medium 1/2, probes 2 apart; High 1/2, probes 1 apart (`DECISIONS.md`, "3b-GI, the cost spike"; full scale stays reachable through `Custom`). Each reaches 25% past the view on every side.
    - **Domains:** `GiDomain::group(range)` gives each layer group in the range its own domain. Ranges must be non-empty and not overlap.
    - **Bounce:** `bounce`, at least 0, scales reflected light.
    - **Rim:** `rim`, in world units and at least 0, is how far light reaches into rock (`GI_RIM`, 10, by default; `DECISIONS.md`, "3b-GI, rock and sky").
    - **Auto:** `GiPreset::Auto` follows the machine with no game code. See "Automatic quality" below.
    - **Discs:** `disc_budget` (`GI_DISC_BUDGET`, 256, by default; 0 turns them off) is how many small glowing shapes per domain become analytic discs each frame, in scene order. See "Small glowing shapes" below.
    - **Sky:** `GiSky::Ambient` lets rays leaving any side of the domain see the layer's ambient, which suits outdoor scenes. `GiSky::Above` lets only rays leaving through the top see it, which suits caves. A cave taller than the view still takes sky from above until its roof comes into range.
- **`Scene::set_gi_layers(Vec<GiLayers>)`**: sorted, overlap refused, not blended. Kinds:
    - `occluding(r)`, also what uncovered layers do: occludes, and glows and emitter nodes emit;
    - `emissive_only(r)`: emits, never occludes;
    - `none(r)`: neither.
- **`Scene::set_gi(handle, Option<GiNode>)`** sets or clears a node's override (None follows the layer). A `GiNode` is `occluder(Occlusion::Binary { threshold } | Occlusion::Transmittance)`, `emitter(Color)` or `none()`, with `.albedo(Color)` and `.height(f32)`; height is used from M10.
- **Frames carry them:** each world `DrawItem` carries its node's override (`gi`), and the world `PassFrame` carries the ranges (`gi_layers`). The screen pass carries none.
- **`gi::role(item, ranges)`** says what an item does: `Role { occludes, emits, albedo }`. Overrides win over the layer, except that lights, rays, distortion and groups never take part.
    - **Sprites and meshes** occlude (binary at 0.5) on occluding layers.
    - **Glows** (tint alpha 0) never occlude, and emit what they draw (`Emission::Art`) on layers other than `none`.
    - **Text** does nothing without an override.
    - **Emitter nodes** emit their color (`Emission::Color`) and occlude by their layer's rule.

## Automatic quality (`DECISIONS.md`, "GI follows the machine")

`GiPreset::Auto` starts from the device's type (`gi_auto_start`: WebGL2 Low, WebGPU Medium; natively software Low, integrated Medium, discrete High), or from the level stored for this GPU by an earlier run. The renderer then steers by its own GPU timers against the display's refresh rate, which the host passes in:
- **The ladder** (`gi_auto_level`) has no fixed top. Levels 0 to 3 are Low, Medium, High and Ultra. Then the bilinear fix on every level (`GiQuality::fix_under`), 2 and 4 rays per direction (`GiQuality::rays`), a 50% margin, and rising GI resolution, up to 4 times the output's.
- **Climbing:** it moves up when the next level is predicted to fit in 90% of the frame's period, from GI's measured time and `gi_auto_cost`, and fits `gi_auto_memory_cap`: 8 GiB on a discrete GPU, 2 GiB on others, 512 MiB on the web and software, cautious guesses since wgpu reports no video memory that was found.
- **First run:** with nothing stored it climbs every 8 frames until it stops, which is the short first-run measurement. The host then stores the level per GPU (`engine_host::gi_store`).
- **After that:** it climbs after 120 spare frames and backs off after 30 frames over, waiting 180 frames after any change. A level that ran over isn't tried again for 1,800 frames, doubling each time it runs over again, up to 32 times that.
- **Where there are no GPU timers,** WebGL2 among them, it stays where it started.

A change of resolution drops bounce history, so light rebuilds over several frames. Rays and merge changes don't.

## Small glowing shapes (`DECISIONS.md`, "3b-GI, small glowing shapes")

A small emitter is narrower than one ray's angle where cascade levels hand over, so it makes a blocky pattern. So an emitter node or glow becomes an analytic disc when:
- it's a shape, or a sprite showing the whole of an image loaded through `load_atlas`. Packed pages' images and part of an image aren't known, and stay as they were;
- it doesn't sway or partly transmit;
- as a disc in GI texels its radius is at most `GI_LIGHT_DISC` (2), so the marks' reach holds for it. An opaque emitter keeps its mean width (`gi_small_opaque_disc`), and a glow keeps its area (`gi_small_disc`), since that's what each one's light follows.

The disc goes in K2's table with a negative core marking it. Each direction takes the share of its bin the disc covers, at the shape's radiance, with no falloff and no window. A glow becomes the disc emitting the same total (`gi_glow_as_disc`). A disc neither draws into emission nor blocks light, and walls shadow it as they do point lights. Lights drawn as shapes (`Light::Sprite`, `Light::Mesh`) aren't converted. Past the budget, shapes draw into emission as before and can show the pattern. A shape crossing the size limit, or the budget's edge, changes path, which can show as a small step.

## Domains and GI batching (M2 part b1)

- **`gi::domain(view, viewport, pixels_per_logical, quality)`** gives a `Domain { origin, texel, size }`. The texel is 1 / (zoom × pixels per logical pixel × scale) world units, with the zoom rounded to a power of two in log2. The domain covers the view plus the margin, its corner snapped to whole texels, so panning never moves the grid. Its size is the span over the texel, rounded up, plus one: it depends only on the span and the texel, never on the camera's position, since a changed size would drop the targets and the bounce history (`DECISIONS.md`, "3b-GI M4, bounce and surfaces"). `gi::domain_view(&domain)` maps world units to the domain's texels.
- **`batch::batch_gi(pass, view, time, region, mesh_known, text)`** batches the items with a role through that view, without motion. Normal batching and GI batching share one item loop (`batch_items`), so sprites, swaying sprites, meshes and text batch the same way. GI items take no fog or ambient, so those fields carry the role:
    - fog = [occlusion 0/1/2 (none, binary, transmittance), threshold, emission 0/1/2 (none, what it draws, a color), albedo overridden 0/1];
    - fog_ramp = [emitted color, mip level], the level being log2 of art texels per GI texel along the longer side, at least 0, for sprites;
    - light = [straight albedo, 0].

## P1, the inject pass (M2 part b2)

`DECISIONS.md`, the "3b-GI M2" rows, including "the continuous tint rule".
- **Targets:** each layer group a domain names gets three targets over its domain, cached, and counted in `gpu_memory().targets`:
    - emission: `Rgba16Float`, or `Rgba8Unorm` storing emission / 8 where `Capabilities::half_float_targets` is false;
    - albedo: `Rgba8Unorm`, albedo × weight with the weight in alpha;
    - transmittance: `Rgba8Unorm`.
- **The pass:** a "gi inject" pass runs before the group's light and item passes. It clears to no emission, no albedo and full transmittance, then draws the group's `batch_gi` draws through the item kinds' vertex shaders and GI fragment entry points. Each kind's `gi_color` is what it draws, premultiplied and weighted by coverage: a sprite's art at the mip level matching a GI texel's footprint, times its tint; a mesh's paint; text's glyph color.
    - **Emission** adds: a glow's drawn color, or an emitter's color × coverage × alpha.
    - **Transmittance** multiplies: binary is 0 where a ≥ the threshold; fractional is (1 − a) × mix(1, straight color, a).
    - **Albedo** goes over, weighted by opacity, the mean of 1 − transmittance.
- **Blending:** where the adapter has `DownlevelFlags::INDEPENDENT_BLEND` (`Capabilities::independent_blend`), one pass writes all three targets. Elsewhere one pass runs per target. Measured: true on WARP and lavapipe, false on SwiftShader's WebGL2.
- **Lights (M3 part b):** every `Light::Sprite`, `Light::Mesh` and `Light::Ray` draws into emission with its tint, on any GI layer kind (`DECISIONS.md`, "3b-GI M3, part (b)"). Point and spot lights enter through K2 in part (c). `Visual::Ray` stays out, since it draws additively in the air.
- **Point and spot lights (M3 part c, K2):** `gi::gi_light_table` puts a domain's lights in a table, clustering touching marks onto consecutive rows, up to 2,047 lights (any beyond are skipped and counted). A "gi marks" pass after the inject pass draws a square per light into emission's alpha, its cluster's first row + 1, blended by max. It reaches twice the light's range each way (the disc and half a direction's bin, 2 + 1.05 × the spacing). Marks stay out of the field, which would slow every ray (`DECISIONS.md`, "3b-GI M3, part (e)"). The CPU also builds a coarse `R32Float` grid each frame: cells of 16 GI texels, each its Chebyshev distance in cells to the nearest marked one. The table is an `Rgba32Float` texture, three texels a row, written each frame (`DECISIONS.md`, "3b-GI M3, part (c), K2").
- **`Renderer::read_gi_inputs(gpu, group)`** reads a group's targets back as `GiInputData { domain, emission, albedo, transmittance }`, for tests and debugging.

## The distance field, P2 to P4 (M2 part c1)

`DECISIONS.md`, "3b-GI M2, part (c)". After the inject pass, each GI group runs these full-screen passes:
- **"gi seed":** inside texels with a free 8-neighbour seed themselves; outside the domain counts as free. Inside means anything that dims light, any channel's transmittance under 1 − 1/512, or emits, so the march walks media and glass and stops at emitters too (`DECISIONS.md`, "3b-GI M3, the march"; until M9, opacity at least 0.5). What needs to know whether a texel is rock (the merge, the surface pass, the read) asks the transmittance by the 0.5 rule, not the field's sign.
- **"gi jfa":** halving jump steps from at most 64, then one at 1, ping-ponging between two seed targets. What lies beyond 64 texels reads as 64 (`DECISIONS.md`, "3b-GI, the cost spike").
- **"gi distance":** the signed distance in GI texels into `R16Float`. Outside it's |p − seed| − 0.5; inside it's −(|p − seed| + 0.5).

Seeds are `Rg16Uint` where it renders (WARP, lavapipe, SwiftShader's WebGL2 and WebGPU all do, measured), else `Rg32Float`; `use_float_gi_seeds` (hidden) forces the fallback for tests. Every target is counted in GPU memory. `Renderer::read_gi_distance(gpu, group)` reads the field back.

## The cascades, P5 and P6 (M3 part a)

`DECISIONS.md`, "3b-GI M3" rows. GI needs `Rgba16Float` targets: `set_gi` refuses it where they don't render, and the game keeps its 3b lights (`DECISIONS.md`, "3b-GI M6, closing") (`pretend_no_half_float_targets`, hidden, reaches the refusal in tests).
- **Geometry (`gi::cascades(size, spacing)`):** cascade 0 has 4 directions at the preset's probe spacing. Each level up has 4× the directions (a block of 2^(i+1) × 2^(i+1) texels per probe) and 2× the spacing. The intervals are t0 × 4^i end to end with t0 = the spacing, and N is the fewest levels reaching the domain's diagonal; the top may overrun it, and its rays stop at the domain's edge (`DECISIONS.md`, "3b-GI M3, the intervals").
- **World-fixed probes (M3 part d):** the domain snaps to whole texels, and each level's probes sit on that level's own grid fixed in the world (`Cascade::placed`), so panning never moves one. Rays are computed relative to a whole texel near their probe, so their arithmetic doesn't depend on where the domain is. Cascade targets hold one more probe row and column.
- **"gi cascade", one pass a level, top first:** each texel is one direction of one probe, probe-first, ping-ponging between two `Rgba16Float` targets sized for the largest level. A ray marches the field:
    - far from anything, it steps by the distance less 0.71;
    - within 1.5 texels, it walks the grid texel by texel;
    - an opaque texel (every channel's transmittance under 1/512) returns its emission and what it reflects, and blocks;
    - a partly see-through one (M9) passes its transmittance per channel to the power of the world length crossed, and shows what it reflects in what it doesn't pass, as the CPU reference does;
    - a glow adds emission × the length inside it, in world units, so presets and zoom agree (`DECISIONS.md`, "3b-GI M3, part (b)");
    - fog that is a medium (M9) dims and shows along every step, at most 4 texels long.
- **Memory budgets** count GI's own targets (`Renderer::gi_target_memory`): WebGL2 48 MiB at Low 1080p, phone 72 at Medium 1080p, Deck 96 at Medium 800p, none on desktop (`DECISIONS.md`, "3b-GI M6, memory budgets and comparisons").
- **K2's lights draw in their own pass** ("gi lights"), added over each level after the main "gi cascade" pass, and skipped with no lights in the domain (`DECISIONS.md`, "3b-GI M6, lights in their own pass").
- **The merge:** levels from probe spacing 8 up merge plainly, one ray with the upper probes' average through it (`DECISIONS.md`, "3b-GI, the cost spike"), and marching the short step from where its ray ended to where each upper probe's ray starts, so a wall there blocks that probe and shows what it reflects, while what glows there adds nothing and an emitter doesn't block ("3b-GI M5"; a known limit for glowing walls). The step is skipped when the field shows nothing near that end. Below that, the bilinear fix (`DECISIONS.md`, "3b-GI M3, the bilinear fix"): for each of the four upper probes, the ray runs from this probe's interval start to where that probe's interval begins, and that probe's four child directions merge through it. Out: rgb light, a the transmittance to the sky beyond.
- **K2's lights (M3 part c; `DECISIONS.md`, "3b-GI M3, K2's rays and bars" and "the cost spike"):** where a domain has lights, each direction of each probe also walks its own straight ray, not the bilinear fix's skewed ones, through the coarse grid and the marks only: it skips empty grid cells in big steps, steps at most 3.4 × the light's range near a mark (the shortest chord of a mark it should see), and always looks at its interval's end. On reaching a cluster it takes each light whose disc (radius 2 GI texels) overlaps the direction's bin: color × Karis(d) × cone × that share of the bin × 2π / the disc's angle, so the bins average to 3b's light, if the field shows no occluder on the way to the light. Levels hand a light over along ramps of 2 × the level's spacing around each interval's boundary. Lights never occlude. A ray near no light reads no field.
- **"gi integrate":** irradiance, `Rgba16Float` at the domain's size. Each texel takes the bilinear blend of cascade 0's probes, each the mean of its 4 directions: rgb the mean light, a the sky's visibility. `Renderer::read_gi_irradiance(gpu, group)` reads it back. All the targets are counted in GPU memory.

- **"gi surface", P7 (M3 part b, M4; `DECISIONS.md`, "3b-GI M4, bounce and surfaces"):** `Rgba16Float` at the domain's size. Free texels keep their irradiance. Occluder texels, where a probe sees nothing, walk out along the field's gradient by the depth and gather cascade 1's 16 directions, bilinear between its probes, by their cosines to the surface's way out, over the cosines' sum: even light L gathers L. The way out blends the field's gradient over spans of 3, 6 and 9 texels, stopping at a span open at both ends, which is wider than the rock, and kept only on the one-texel gradient's side, since at a room's inner corner a span reaches through the wall to the air outside; this is a one-texel gradient faces a sloped edge's stair risers sideways. Where the one-texel gradient leans off the wider one (a dot product under 0.999), which is stairs, the gather also runs up to 3 open texels further along it and keeps the brighter of the two, since a probe in a stair's corner can miss light; a flat face gathers once, where it is (`DECISIONS.md`, "3b-GI M7, the rim's stripes"). A walk leaving the domain sees what a ray leaving it does: no light, and the sky if it's there. Light and sky fade with depth into the occluder, by `gi_rim_texels(rim, texel)`: from 2 GI texels in, so the surface values rays and bounce read keep their value, to the rim in world units, at most the field's reach less one. Below the fade, a texel keeps only its own emission, so rock goes dark and a glowing occluder stays lit (`DECISIONS.md`, "3b-GI, rock and sky"). `Renderer::read_gi_surface(gpu, group)` reads it back.
- **Bounce (M4):** in the next frame's cascades, an opaque texel a ray hits shows its emission plus the surface light × its albedo × `Gi::bounce`, from the last frame's texels, shifted by the domain's whole-texel move. History starts again when the domain's size or texel changes. Bounce n arrives on frame n, so an albedo of 0.8 is within 5% by frame 15.

## P8, the read (M3 part b)

`DECISIONS.md`, "3b-GI M3, part (b)" and "the read pass". A GI group has no 3b light pass.
- **"gi read":** once per pixel, before the group's items, into a target of the group's size in the slot 3b's light buffer uses. It's the surface light, bilinear between GI texels, dropping samples inside an occluder (opacity ≥ 0.5) the pixel isn't in (design 3.2). Light goes in rgb, 1 − sky visibility in alpha, scaled as light targets are (light / 2 in 8-bit).
- **Items** read that one texel with the same shaders as 3b: rgb × mix(1, gi.rgb + ambient(layer) × visibility, lit). 3b's lights leave alpha 0, so other groups see the whole sky and render as before. Layers with no ambient range, and nodes set unlit, keep their color.
- **Mapped art (M7; `DECISIONS.md`, "3b-GI M7, reading cascade 1" and "one read for every build"):** pages with maps draw through `Kind::DirSprites`, which reads cascade 1's directions per pixel, with no added target. Light = ambient seen × the front map + the read's flat light × the ratio from `gi_directed`: each direction's share per colour times the art's response, Lambert for normal art and the half-axis rule for six-way art, at `Gi::elevation`.
- **Height self-shadowing (M7; `DECISIONS.md`, "3b-GI M7, height self-shadowing"):** normal art given a height map through `AtlasBuilder::add_normal` casts shadows on itself. The 16 directions group into 4 sectors, and each sector's light casts its own shadow from its mean direction, walking 8 steps across the height map with a 2-pixel soft edge, and stopping at texels with no maps. `Gi::height_scale` says how tall a height map's 1 is, 16 world units by default (`GI_HEIGHT_SCALE`, a judgment). Pages with height maps draw through their own kinds (`Kind::HeightDirSprites`, `Kind::VelHeightDirSprites`), the only ones whose shader has the walk, built once such a page is loaded: on this laptop's Intel Arc, the walk's presence alone doubled every mapped sprite's cost. At Medium 1080p a screenful of normal art costs about 2.3 ms, the same as before height, and of height-mapped art about 4.5 ms. Smooth art like the sample level's boulders shows almost no shadow at 45°, since a dome's slopes rarely rise steeper than the light; tall, steep features show it.

## Shared distance-field effects (M8; `DECISIONS.md`, "3b-GI M8, shared distance-field effects")

Native only for now: the web build draws neither.

- **Ambient occlusion:** `LayerGroup::ambient_occlusion`, `AmbientOcclusion { strength, radius }` (strength 0 to 1, none by default; radius in world units, `AO_RADIUS` 24 by default, a judgment). In a GI group's read, each pixel samples the GI distance field at 8 directions on 2 rings out to the radius, each sample's rock cover smoothed over a texel, and loses `strength` × the share covered. A pixel in rock counts from half cover, so a flat face isn't darkened, only a crevice or corner. On the Arc at Medium 1080p, the read went from 0.24 to 0.40 ms in the sample level.
- **Contact shadows:** dropped from M8 after two designs failed their measurements (the decision row says how).
- **Outlines and glows (`engine_render::halo`):** `Scene::set_outline(node, Some(Outline { color, width }))` and `Scene::set_glow(node, Some(Glow { color, radius }))`, in logical screen pixels up to `HALO_REACH` (32, a judgment), for sprites and meshes (not text, which keeps its MSDF outline, nor swaying sprites yet). Batching gives each such node a `Source::Halo` draw just before its own and a copy of its instance, with its halo's id, in the group's mask. Per group, the renderer draws the silhouettes (coverage at least 0.5) into a mask, seeds a jump flood from it and floods out to the widest reach, each texel holding the offset to its nearest silhouette and that silhouette's id (offsets, so half floats hold them exactly). A halo draw covers its node's box grown by its reach and keeps the pixels whose nearest silhouette is its own: the outline within `width` of the edge, over the glow fading as (1 − d / radius)². So a halo sits behind its node and over whatever was drawn before. The passes keep to the halos' box where the group has no guard band. On the Arc at 1080p, the sample level's two halos cost 0.4 to 0.7 ms (1.6 ms before the passes kept to their box).
- **A glow lights the scene:** a glowing sprite or mesh emits its glow's color into GI over its own silhouette (`gi::role`), as an emitter node does, on any layer, unless its GI node says otherwise: `GiNode::none()` keeps it out, and an emitter's own color wins.

## Participating media (M9; `DECISIONS.md`, "3b-GI M9, participating media")

Native first: on the web the march takes partial transmittance and grey media, but not tinted cascades, fog as a medium, lit fog or dusty rays yet.

- **Media and glass:** `GiNode::medium(color)` is `GiNode::occluder(Occlusion::Transmittance).albedo(color)`: art whose coverage is its density. A transmittance texel passes (1 − a) × mix(1, color, a) per world unit crossed, so a thick pane of alpha 0.5 passes far less than a thin one. Against the CPU reference's tinted glass (`gi_tinted_glass_passes_tinted_light_as_the_reference_does`), WARP reads 0.156, 0.170, 0.177 behind the pane against 0.152, 0.166, 0.173, and blue over red 1.137 against 1.139.
- **Colour through cascades:** a domain with tinted media or glass, or tinted fog, gives each cascade level a second `Rgba8Unorm` target, its colour transmittance (`Kind::GiCascadeTinted`), so light from further out keeps its tint through the merges; other domains merge through one grey transmittance as before.
- **Fog as a medium:** `Fog::densities`, GI's extinction per world unit at its two heights, 0 by default. A domain's medium is the fog of its group's occluding layers, the densest where they differ (`gi::domain_fog`). The march integrates its optical depth exactly over the ramp between the heights, clamped beyond, and its color tints what passes: the channels the color has least of are lost up to twice as fast (my rule; grey and black fog pass grey). It shows last frame's light there times its color, so a lit volume glows and multiple scattering builds over frames. Black fog in a room lit from inside is within 6% of the CPU reference in each band (`gi_fog_dims_light_as_the_reference_does`); the reference has no volume scattering, so the scattering is checked only for direction and tint (`gi_fog_shows_the_light_it_catches`).
- **Lit fog on art:** in a GI group, fog with density on a layer takes its color × (GI's light + ambient × sky visibility) at each pixel instead of a fixed color (instances say so by desaturation + 2; `gi_fog_on_art_takes_gis_light_where_its_a_medium`). Fog without density, and fog outside GI groups, look as before.
- **Light rays:** `Ray::density`, 0 by default. In a GI group a light ray (`Light::Ray`) no longer emits; with density it is dust in GI's inject pass, transmittance e^(−density × its drawn intensity) per world unit, its color's hue as albedo. Either way it draws over the GI read into the group's light target (`Kind::GiLitRays`), each pixel its color × its intensity × (GI's light + its layer's ambient × sky visibility), so a shaft shows where light crosses it and not in shadow (`gi_light_rays_are_dust_lit_by_gi`). A ray in the air (`Visual::Ray`) draws as before.

## Debug views (M2 part b3)

- **`Renderer::set_gi_debug(Option<GiDebug>)`**, like `set_overdraw_view`: each layer group with GI draws one of its inputs, through its own view, in place of its items. Groups without GI draw as usual, and a viewed group has no motion blur that frame.
- **The views:**
    - `GiDebug::Occlusion` shows the albedo target: albedo × (1 − mean transmittance), black where clear.
    - `GiDebug::Emission` shows emission, scaled back up where it's stored as emission / 8.
    - `GiDebug::DistanceField` shows the signed distance: outside, grey rising with distance, saturating at 48 GI texels, with a darker line every 8; inside, red deepening over 16 texels (`Kind::GiFieldView`).
    - Both go through the normal composite and final pass.
- **How it draws:** one full-screen triangle (`Kind::GiView`). Its params map the group target's UV to the domain's through the group's view, a scale and a shift.

Tests:
- `engine-render`'s `tests/gi.rs`, natively and in the browser: presets, settings and node checks, range validation and the uncovered default, every role rule, the scene's storage, domains (coverage, whole texels, zoom rounding, panning), and GI batches (domain texels, role packing, mip levels, sway, overridden text, lights and none layers left out).
- `tests/gpu.rs`: the renderer's setting kept and checked; the capabilities.
- **The occluder set as the CPU reference sees it** (`tests/common/gi.rs`, on WARP, lavapipe and SwiftShader in `tests/browser_look.rs`): a soft rock, binary and fractional; tinted glass; the threshold at alpha 0.5 and 0.49; a glow; and an emitter. They're drawn from art painted at 16 texels per GI texel and read back against the same art averaged on the CPU:
    - transmittance within 4/255;
    - emission within 1%;
    - albedo × weight and weight within 4/255.

  Binary texels within 0.1 of the threshold over non-uniform art are counted (under 200), not compared.
- **The distance field of that scene** against the CPU's exact transform (`glyphs::distance_field`, negated) of the same frame's occupancy (occluding or emitting): within 1 texel everywhere, with some free texel at least 30 away. On WARP and lavapipe (with integer and forced float seeds), SwiftShader and WebGPU. A JFA without its long jumps fails it.
- **The three debug views of that scene,** untoned: sanity checks at set pixels (the rocks' and emitter's grey, the glow's orange, the clamped emitter, black where clear; red inside the rock, light grey on the far floor, dark grey beside the rock) and goldens on WARP, lavapipe, SwiftShader and WebGPU (`tests/gpu.rs`, `tests/browser_look.rs`), recorded Nov 2, 2026.


- **The cascades' geometry** (`tests/gi.rs`): levels by fours, spacing and block doubling, probes covering the domain, intervals end to end from t0 = the spacing, reaching the diagonal with no level wholly past it.
- **Irradiance against the CPU reference** on the same frame's inputs (occluders by the 0.5 rule; on WARP, lavapipe, SwiftShader and WebGPU). Every 6th free texel is checked:
    - each within 15% or 3% of the brightest sample, the mean within 5%;
    - sky visibility within 0.15, and 0.05 on average.

  Texels within 2 texels of a surface are counted, not held to the per-texel bar. Up to 2% may miss, and every miss is printed. On WARP today: a 3.8% mean and 2 misses of 376. Medium's figures are printed for M5 and M6, not gated (`DECISIONS.md`, "3b-GI M3, the intervals").
- **A glow's brightness** at Medium and at zoom 2 against full scale, read at the same world points: within 25% and 5%. Without the world unit, Medium is 38% low and zoom 2 doubles.
- **Shape lights and rays** (design 4.6's check, on all four rasterizers): a soft sprite, a gradient mesh and a dusty ray, drawn once through 3b's light buffer onto a white backdrop and once into emission on a `none` layer, agree at every pixel within 3/255 in linear light.
- **Surfaces** (on all four rasterizers): free texels hold exactly their irradiance; occluder texels are lit, where a probe inside reads 0; and at most 100 zigzags in the scene.
- **Bounce** (all four rasterizers; `DECISIONS.md`, "3b-GI M4, bounce and surfaces"): Q5, a closed box of albedo 0.9 rising to within 8% of the reference, never above it, finite; the 0.99 stress case natively on WARP, its level printed. Q6, the white wall's red over green within 10% of the reference, and none through a grey wall. Q8, light follows its switch in the same frame, within 5% by frame 15. Q9, a wall's lit and unlit faces within 10% on average. Even light gathers within 2% (a furnace of glowing walls). At bounce 0, no bounce. History starts again when the grid changes.
- **The read** (on all four rasterizers, with goldens `gi-lit` and `gi-room`, recorded Nov 3, 2026):
    - pixels against the surface light and ambient: the white backdrop and the grey rock's middle, within 5/255 in linear light;
    - a sealed room under ambient: no ambient inside, with its red lamp on 3b's curve within 0.05 and not getting out; 0.4236 in the open, where the room's corners span 55° of the sky; all of it on a wall's outer face, by the Lambertian gather (0.5 within 0.1 on that grey); a layer beyond the ambient's range and a node set unlit keep their color;
    - no "light" pass in the frame's costs, and a "gi read" pass;
    - rock's rim (`gi_rock_keeps_a_lit_rim_in_world_units`): a lit face with sky, partly lit inside the rim, and exactly nothing past it, at the same world depth at zooms 1 and 2;
    - a glowing block's middle reads its own emission and no sky, and rock past the field's reach reads exactly nothing;
    - the rim along sloped rock: under lamps on both sides its colour mix strays at most 0.1 from its neighbours' (`gi_rim_along_a_slope_has_no_stripes`, 0.82 before the fix), and under a rising roof no texel falls below 0.6 of its neighbours (`gi_rim_under_a_rising_roof_has_no_dark_ticks`, 0.20 to 0.47 before it);
    - `GiSky::Above`: the open grid's middle sees 0.25 of the sky within 0.04 (0.273 on WARP; `Ambient` sees 1), a tunnel open at both ends sees none (`Ambient` sees over 0.08), and a gap in its roof lets sky in;
    - Q1 (`gi_point_lights_dont_ring`): a point light's profile along 16 rays rises at most 1/255, with mean error at most 5% and worst at most 10%, at spacings 1 and 2. A 2×2 glowing shape's numbers are printed, not gated (`DECISIONS.md`, "3b-GI M5");
    - Q2: walls 2 texels or thicker let at most 1% of the open value into the probe region, and show at most 1/255 above a thick wall, on a sample of offsets and angles (`gi_walls_at_the_minimum_thickness_dont_leak`; the whole grid is an ignored test), and hold at every distance behind them in a 512-wide scene (`gi_walls_stop_light_however_far_behind_them`);
    - Q4 (`gi_lights_enter_from_off_screen_without_popping`): radius 64 and 192, the light moving or the camera panning, no step above 3 × the mean of the steps either side, until the light is 2 × its core from the sample (a real pop reads 9.7 to 11.9, the fade 0.95). A point or spot light fades in across the margin (`gi_entry_fade`), all of it anywhere in the view;
    - the guard at Medium: a wall one GI texel thick with a bright glow on its far side leaves its dark side unlit. Removing the guard reads 0.92 there against 0 further off;
    - a mapped sprite reads the same as a plain one.
- **K2's table** (`tests/gi.rs`): touching marks cluster transitively, lights outside the domain drop, rows and marks in order, the cap at 2,047, the marks' reach and step, the coarse grid's distances. **Its marks** (all four rasterizers): the index in emission's alpha, nothing in its rgb, and the field unaffected.
- **K2's calibration** (design 4.6.1, gated at full scale and the High preset; `DECISIONS.md`, "3b-GI M3, K2's rays and bars"): 3b's curve at d / core of 0.25, 0.5, 1, 2, 4 and 8 along 8 directions, within 5% or 1/255 in linear light after tone mapping. Core 16, 64 and 256 zoomed to about 16 GI texels, and core 8 texels from 0.5 × core, on all four rasterizers; core 64 texels at zoom 1 natively. Worst on WARP: 5.3%, and mostly under 2%. Medium is printed, not gated (worst 4.0% at core 16).
- **Spots:** on the bar more than a probe spacing inside the inner edge, at most 0.5% of the on-axis value (or 1/255) more than one past the outer; edge values are printed for M5. Cone edges read soft at short range.
- **Walls and clusters:** behind a tall wall at most 1% of the open value (0% on WARP), and the same for a thin wall inside a light's mark; two lights sharing a cluster both arrive, on the sum of their curves.
- **Near walls, not gated, for M5:** a light reads low on the lit side, 90–92% of 3b by 2 texels from a wall, 70% on the last free texel, then 109–126% on the wall's own first texels. The room's golden shows this as a thin band inside the walls.
- **Q3, the pan** (`DECISIONS.md`, "3b-GI M3, part (d)"; bounce settled first): at 0.1, 0.25, 0.5, 1 and 32 logical pixels a frame, irradiance at world-fixed texels, past one coarsest-probe spacing from the domain's edge, is bit-identical on WARP, SwiftShader and WebGPU; lavapipe within 0.2% of a value (its sprites' emission varies by a half-float step with screen position); untidy positions on WARP within 0.1%. Each backdrop pixel matches the fixed surface light at its world position within 2/255 after tone mapping.
- **The refusal** without `Rgba16Float`.

M2 is done (Nov 2, 2026). M3 parts (a) to (d) are done (Nov 3, 2026). Part (e)'s bench is `cargo xtask bench --gi-lights`, design 3.3's scenes (`--floor desktop` at High, others at Medium), writing `bench/results/<device>-<floor>-gi-lights.txt`. It gates the cascades at 1,000 emitters at most 3× those of 1, and drawing emitters at most 0.5 ms (`DECISIONS.md`, "3b-GI M3, part (e)"); M6 sets the final bar. The cost spike is done (`DECISIONS.md`, "3b-GI, the cost spike"). M3 is done (Nov 3, 2026), M4 (Nov 4, 2026). `examples/gi-level` is a sample cavern showing where GI stands (real renders: [Cavern GI Sample Level](https://claude.ai/artifact/X94zCECXcmqnxaUMzeHagk)). M5 is done (Nov 4, 2026). Next is M6.