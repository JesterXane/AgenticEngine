# Specular glints

`DECISIONS.md`, "Specular glints". Technique 3 of 4 from "Glassworks against the references".
Two parts, both decided: a specular term in lit shading on normal-mapped art, and authored glint
sprites (their own questions come when that part starts). Lit by point and spot lights and by GI's
dominant direction; gloss per node; on every backend where mapped art is lit. Specular GI stays
out of scope (`docs/design/2d-gi.md`): this is a direct highlight, not reflected light.

## The specular term: the model (step 1)

`engine_render::light`, the CPU reference the shaders follow. Vectors as the six-way maps have
them: x right, y up, z toward the viewer.
- **`Gloss { strength, sharpness }`** (`check()`: strength finite and at least 0, sharpness finite
  and at least 1), a node's, set with `Scene::set_gloss(node, Some(gloss))` and carried on
  `DrawItem::gloss`. None shows no highlight.
- **`highlight(n, l, sharpness)`** = max(n · h, 0)^sharpness, h the half-vector between the light
  direction `l` and the view straight on (0, 0, 1): Blinn-Phong for a side view. Light from
  straight behind gives none.
- **`mean_direction(sample)`**: the point lights' direction at a texel from the half-axis
  intensities the six-way light targets already hold, normalize(plus − minus); exact for one
  light, straight on where none or where they cancel.
- **`point_specular(sample, a, b, gloss)`**: the point lights' colour × strength × the highlight
  along their mean direction, on texels with maps (A's alpha) that aren't emissive (B's alpha).
  The shaders add it over the lit colour, scaled by the texel's coverage.

My details within the owner's choices: Blinn-Phong with the view straight on, the mean direction
from the half-axes (several lights make one highlight between them), the highlight in the light's
colour added over the lit colour, and no energy normalisation (strength is the brightness).

## The specular term: drawing (step 2)

- **Instance:** the sprite `Instance` carries the node's gloss after its motion (strength,
  sharpness; 0, 0 without), as attribute 10; it was 152 bytes, and the flash (3c step 2) made it 168. Meshes keep their own attribute
  offsets and ignore it.
- **Point lights** (`lit_mapped`, every backend): a mapped texel adds `point_glint`, the
  shader's `point_specular`, × the node's lit amount × its coverage, over its lit colour.
- **GI's direction** (the GI-direction kinds' hook): `gi_directed` also returns each cascade 1
  direction's highlight at the gloss's sharpness, weighted by its light (and its sector's height
  shadow) over their total; the texel adds GI's light × that × strength, where mapped and not
  emissive, plus the point lights' glint, × its lit amount and coverage.
- In 8-bit, highlights clamp at white; in HDR they can bloom.

My details within the owner's choices: GI's highlight as the light-weighted mean over cascade 1's
16 directions (a sharp gloss shows its bins' steps more than a soft one), the height shadow
applied to it, and the node's lit amount scaling it.

## Glint sprites (step 3)

`DECISIONS.md`, "Glint sprites". `engine_render::glint`, the CPU reference, and `Visual::Glint`:
- **`Glint { size, color, rate, low, seed }`** (`Glint::new(size, seed)`; `check()`: size and
  rate above 0, low 0 to 1, colour finite and at least 0): its rays' reach tip to tip, its colour
  at full twinkle, twinkles a second, its brightness between, and its rhythm's seed.
- **`twinkle(glint, time)`**: low + (1 − low) × ((1 − cos 2πf) / 2)³, f the fraction of time ×
  its rate (varied by up to `GLINT_RATE_SPREAD`, 30%, by the seed) plus a seeded phase. Closed
  form: no state, replays exactly.
- **`glint_shape(p)`**, p in its half-size from its middle: the larger of a soft core,
  (1 − (r / `GLINT_CORE`)²)² with `GLINT_CORE` 0.2, and two cross rays fading as (1 − |along|)²,
  each `GLINT_RAY` (0.12) × that wide either side, softened across by a smoothstep.
- **Drawing:** batching gives one `GlintInstance` (56 bytes: its square in viewport pixels, its
  colour × its twinkle at the frame's time, and its layer's ambient and lit amount) per checked
  glint, in `Batches::glint_instances`, drawn in order with the other items as `Source::Glints`
  (`Kind::Glints`, and velocity and count kinds writing no motion). The shader draws the shape ×
  the colour through `lit`, so it shines as the light where it stands (ambient seen, lights and
  GI's read; at its own colour on unlit layers and the screen pass), added (alpha 0).
- **GI:** glints have no GI role; they add nothing.

My details within the owner's choices: the twinkle's cubed raised cosine and the rate's spread,
the shape's core and ray sizes, and the twinkle taken on the CPU at batching.

## Tests

`tests/light.rs` (written, not run, by the owner's rule): the gloss's checks and its reaching the
draw item, the highlight's peak, falloff and sharpness, the mean direction (one light, none, two
cancelling), and point specular only on mapped, non-emissive texels in the light's colour.
`tests/batch.rs`: the instance's bytes in order (168 since the flash) and a node's gloss reaching its instance.
`tests/gpu.rs`: `gloss_adds_a_highlight_where_the_sphere_faces_halfway_to_the_lamp` (six-way and
normal art, 8-bit and HDR: brighter at the highlight, unchanged on the far side and off the sphere).
`tests/glint.rs` (written, not run): the checks, the twinkle's range, period within the rate's
spread and seed, the shape's core, rays and cross, the instance, and batching as glint draws.
`tests/gpu.rs`: `a_glint_shines_as_the_light_where_it_stands` (8-bit and HDR: bright at the core
and along both rays under full ambient, nothing off the cross, nothing in the dark).
