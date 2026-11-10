# Water

`engine_render::water` (`DECISIONS.md`, "Water reflections and refraction" and "Water: placement,
ripples and 8-bit"). Pulled forward from 3b-C step 6 for the glassworks proof level. A water
node's rectangle is the water and its top edge the mirror line: what's already drawn above the
line is mirrored down into it (screen space, vertical only; things above the screen don't
reflect), faded with depth, tinted and gloss-blurred. Ripples, closed-form waves from the scene's
time, bend the reflection and what's seen through the water (refraction).

## The model (step 1)

Everything is in the water node's space: x across, depth y down from the line at y = 0.

- **`Water`** (`Water::new(size)`; `check()`): `size`, the rectangle from the node's origin;
  `strength` 0 to 1, the reflection at the line; `fade`, the depth over which it falls to 1/e
  (`f64::INFINITY` for none); `tint`, multiplying the reflection; `gloss`, the blur radius per
  unit of distance from what's reflected (twice the depth), 0 for a sharp mirror; `ripples`.
- **`Ripples`** (`Ripples::NONE` for still water): `amplitude` and `wavelength` of the largest
  wave, its `speed`, and a `seed` picking each wave's direction (±x) and phase. Three waves
  (`RIPPLE_WAVES`, wavelength and amplitude ×1, ×0.53 and ×0.5, ×0.29 and ×0.25); each travels at
  `speed` × √(its relative wavelength), as deep-water waves do. Wave i's phase is
  k·(x − direction·speed·t) + `RIPPLE_DEPTH` (0.35)·k·depth + a seeded phase, k = 2π / wavelength.
- **`ripple_offset(ripples, x, depth, time)`**: Σ amplitude·sin(phase) down and half that ×
  cos(phase) across, times a smoothstep fade-in over the first `RIPPLE_EDGE` (4) amplitudes
  below the line, so the line doesn't tear.
- **`reflectance(water, depth)`** = strength × e^(−depth / fade), 0 outside the water's depth;
  **`gloss_radius(water, depth)`** = gloss × 2 × depth.
- **`mirror_at(water, p, time)`** → `Mirror { source, weight, blur }`: the point mirrored about
  the line (x + dx, −depth + dy), never below the line, with the reflectance and blur there;
  `None` outside the water. **`refraction_at`** is the ripple offset there.
- **`shade(behind, reflected, weight, tint)`**: what's behind, mixed toward reflected × tint by
  the weight.

My details within the owner's choices: the parameter names and ranges, the three waves and their
ratios, the depth term, the √wavelength speeds, the fade-in under the line, the exponential fade
and the gloss growing with the mirrored distance.

## Drawing (step 2)

- **`Visual::Water(Water)`**, a node's visual, world pass only, drawing nothing in the scene itself.
  Batching gives one `WaterInstance` per checked water node (136 bytes: the quad through the
  node's affine in viewport pixels; each wave's k, its phase shift at the frame's time, taken
  modulo 2π on the CPU (`wave_shift`) so f32 keeps it exact, and its amplitude; the node's linear
  part, carrying ripples to pixels; strength, 1 / fade, gloss in pixels per unit of depth and the
  ripples' fade-in depth; the tint; the size) in `Batches::water_instances`, in draw order. Water
  that fails its check is skipped and counted.
- **Ripples:** in HDR with float targets (as distortion), a group with water draws its water's
  ripples (`RIPPLES_SHADER`, the waves of `ripple_offset` faded in under the line, carried to
  pixels by the node's linear part) into its own half-size `Rg16Float` ripple buffer, added, after
  its offsets pass. Not the distortion offsets.
- **Refraction and mirror:** the scene composite stops after a water group, as after a distorting
  one (a group with both resamples its distortion first). One pass into the other scene target:
  the scene so far resampled through the ripple buffer (the distort pass's shader; without a
  ripple buffer it reads a 1×1 black texture, a plain copy), then the water's quads
  (`water_mirror_shader`): each pixel mirrored about its line (the quad's top edge straight above
  it), bent by the ripple buffer, never sampled below the line, gloss-blurred by eight taps
  around it plus its middle (at most `WATER_MAX_BLUR`, 24 pixels), faded by e^(−depth / fade) and
  tinted, drawn "over" with the reflectance as alpha (`shade`). A source above the screen
  reflects nothing. The rest of the groups composite over the result, so groups in front aren't
  reflected and draw over the water.
- **8-bit:** a frame with water always runs the final pass, so there is a scene target to mirror
  from, and the scene target pair is in the scene's format (`Rgba8UnormSrgb` in 8-bit). Ripples and
  refraction drop there; the mirror stays.
- **Not yet:** the reflection isn't in bloom's source.

My details within the owner's choices: the eight-tap gloss and its cap, the line taken straight up
the quad, the black texture for no ripples, and running the refraction and mirror as one pass.

## GI (step 3)

Reflected light enters GI by mirroring the domain's emission above each water line below it,
before the field and cascades, in the same frame (`DECISIONS.md`, "Water reflections and
refraction"):
- **Batching:** GI batching lets a group's own water through as `WaterInstance`s in the domain's
  texels (another group's injected water isn't); they draw nothing in the inject pass.
- **"gi water", after the inject pass:** the emission is copied into a scratch target the
  domain's size (`Renderer::gi_water`, counted in GI's memory) through the distort shader with no
  offsets, then each water quad adds the copy mirrored about its line × strength × e^(−depth /
  fade) × the tint into emission's colour (`GI_WATER_SHADER`, blended by adding); emission's
  alpha, K2's marks, is unchanged. No ripples or gloss in GI. What's added is emission without
  occlusion, so the field and cascades treat it as glow: light from the water that blocks
  nothing.
- **Not yet:** a change in water's strength alone doesn't count as GI's light changing for the
  settle-aware upper levels ("3b-GI's cost").

My details within the owner's choices: the fade and tint applied as well as the strength, no
ripples or gloss in GI, and the copy through the distort shader.

## Tests

`tests/water.rs` (written, not yet run, by the owner's rule): the checks, still water, ripple
bounds, time and seed, the fade-in under the line, each wave's speed and direction, reflectance
and fade, gloss, the mirror and its bounds, ripples never pushing the source below the line,
refraction, shading, wave shifts, the instance's fields and bytes, and water batching as instances
(world pass only, bad water skipped). `tests/gpu.rs` (written, not run):
`water_mirrors_what_is_above_its_line_on_every_backend` (8-bit and HDR: the mirrored row half red
over black, the bar above the line unchanged, black past the bar's top and beside it) and
`ripples_bend_the_reflection_in_hdr_and_drop_in_8_bit`; step 3:
`water_mirrors_emission_into_gi_below_its_line` (a glow above the line unchanged, its mirror half
as strong in each channel, nothing where nothing is mirrored or without water).
