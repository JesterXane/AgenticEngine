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

## Tests

`tests/shafts.rs` (written, not run, by the owner's rule): the checks, the disc, the blur carrying
the source outward and fading, every direction alike when nothing's in the way, an occluder over
half the disc darkening only the shafts it faces, a short reach, and the decay's weights.
