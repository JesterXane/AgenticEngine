# 2D global illumination (3b-GI)

The design is `docs/design/2d-gi.md`; the decisions are `DECISIONS.md`'s "3b-GI" rows. Milestones M1 to M12 are in the design's section 12. The CPU reference that every GPU result is checked against is in `docs/spec/testkit.md` (`gi_reference` and the modules beside it).

## Settings and roles (`engine_render::gi`, M2 part a)

Decided (`DECISIONS.md`, "3b-GI M2" rows):
- **`Renderer::set_gi(Option<Gi>)`**, with `Gi { preset, domains, bounce, sky }`, checked by `Gi::check`. A bad setting is refused and changes nothing; none turns GI off (the default).
    - **Presets:** `GiPreset::{Low, Medium, High, Custom(GiQuality { scale, spacing, margin })}`. Low is scale 1/4 with probes 1 apart; Medium 1/2, probes 2 apart; High full scale, probes 1 apart. Each reaches 25% past the view on every side.
    - **Domains:** `GiDomain::group(range)` gives each layer group in the range its own domain. Ranges must be non-empty and not overlap.
    - **Bounce and sky:** `bounce` (at least 0) and `sky` (`GiSky::Ambient`) are stored now and used from M3/M4.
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

Tests:
- `engine-render`'s `tests/gi.rs`, natively and in the browser: presets, settings and node checks, range validation and the uncovered default, every role rule, and the scene's storage.
- `tests/gpu.rs`: the renderer's setting kept and checked.

Proposed, to be built in M2's parts (b) and (c): P1's inject targets, the JFA distance field, and the `Occlusion`, `Emission` and `DistanceField` debug views (`DECISIONS.md`, "3b-GI M2, inputs and distance field").
