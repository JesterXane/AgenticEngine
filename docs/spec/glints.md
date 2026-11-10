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

## Tests

`tests/light.rs` (written, not run, by the owner's rule): the gloss's checks and its reaching the
draw item, the highlight's peak, falloff and sharpness, the mean direction (one light, none, two
cancelling), and point specular only on mapped, non-emissive texels in the light's colour.
