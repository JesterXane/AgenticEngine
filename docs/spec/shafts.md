# Occluded light shafts

`DECISIONS.md`, "Occluded light shafts" and "Light shafts: what occludes". Technique 4 of 4 from
"Glassworks against the references". Screen space: a shaft node is a source whose soft disc, cut
by what's drawn on layers in front of the node's own layer (in its group, and the groups in
front), is blurred radially outward from its position on screen, so what stands in front of it
cuts dark gaps into its shafts. Added after its layer group; on every backend, with fewer taps on
the web. The method is the post-process in GPU Gems 3, ch. 13, as recalled (not confirmed).

## The model (step 1)

`engine_render::shafts`, the CPU reference the shaders follow:
- **`Shaft { color, strength, radius, length, decay }`** (`Shaft::new(radius)`; `check()`: strength
  at least 0, radius above 0, length and decay above 0 and at most 1, colour finite and at least
  0), carried by `Visual::Shaft`, a world-pass-only visual that batches into nothing (its group's
  passes read it from the items).
- **`shaft_disc(d)`**: the source disc, (1 − d²)² at d its distance over its radius, 0 from 1 out.
- **`radial_shaft(uv, center, length, decay, taps, source)`**: `taps` samples of the cut disc
  stepping from the pixel toward the source, `length` / taps of the way each, the k-th weighted by
  decay^k, summed and divided by the taps.
- `SHAFT_TAPS` 64 natively and `SHAFT_TAPS_WEB` 32; at most `MAX_SHAFTS` (8) a group.

My details within the owner's choices: the parameters and their ranges, the disc's shape, the tap
counts and the cap.

## Drawing (step 2)

- **Which:** each layer group's checked shafts, at most `MAX_SHAFTS` by layer, with their centre
  and radius in the scene's UV (through the group's view, less its guard band's margin). A frame
  with shafts always has a scene target, in 8-bit too.
- **Masks:** for each layer a group's shafts stand on, the group's items on layers in front of it
  are batched again in the scene's view (without outlines or glows) and drawn into a half-size
  `Rgba8Unorm` mask through the item pipelines; then the groups in front of it composite over it.
  So the walls and sky behind a shaft don't cut it.
- **Each shaft:** its disc × colour × strength, × (1 − the mask's coverage), into a half-size
  target ("shafts", `fs_disc`), then blurred radially toward its centre with `SHAFT_TAPS` taps (32
  on the web) and added into the group's result (`fs_blur`). Targets are `Rgba16Float` in HDR,
  the 8-bit target format otherwise; each group with shafts keeps three (counted in GPU memory).
- **Into the scene:** the composite stops after a shaft group (after its distortion and water,
  if any) and adds its result (`fs_add`), so groups in front draw over the shafts. Shafts aren't in
  bloom's source.

My details within the owner's choices: half-size targets, one mask per shaft layer, the
composite of the groups in front by their own coverage, and shafts added under the groups in
front of their group.

## In the glassworks (step 3)

A shaft under each skylight (`DAYLIGHT_SHAFT`: cool, reaching 0.9 of the way) and one at the
furnace's light (`FURNACE_SHAFT`: warm, shorter), on the props' layer, in front of the
playfield's walls; my judgment for this level. Rendered once on High on the RTX 5070 Ti: the
daylight's shafts read as soft glows under the skylights; the look waits on the demo review.

## Tests

`tests/shafts.rs` (written, not run, by the owner's rule): the checks, the disc, the blur carrying
the source outward and fading, every direction alike when nothing's in the way, an occluder over
half the disc darkening only the shafts it faces, a short reach, and the decay's weights.
`tests/gpu.rs` (passing on WARP and lavapipe since Nov 18): `a_shaft_lights_the_open_side_and_what_stands_in_front_casts_a_gap`
(8-bit and HDR: the open side brighter with the shaft; behind a bar on a layer in front over half the
source disc, under a quarter of the open side's gain;
a wall on a layer behind cutting nothing). The glassworks' `tests/level.rs`:
`daylight_and_the_furnace_cast_shafts_from_the_air_in_front_of_the_walls`.
