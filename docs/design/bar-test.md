# The bar test: design and build plan

`SPEC.md`, "Bar test"; `DECISIONS.md`, the Nov 13 rows "3e found built; the bar test's shape", "The bar test moves to a new original world", "The bar test's world, characters, animation and model" and "The bar test's character parts and model".

## What it is

Phase 3's gate. A short playable vignette, side-on, in an original world, made entirely through the agent pipeline, judged by the owner in play and in stills side by side with frames they capture from their own copies of Hollow Knight and Ori (kept on the dev box, out of every repo). Measured on the dev box at 1080p for now, against a phone-sized budget; a real phone later.

- **World:** a luminous hand-painted forest at dusk: deep layered parallax, glowing plants, drifting motes; Ori's register, original in its creatures and shapes.
- **Characters**, all original:
  - the **wanderer**, a small cloaked figure with a lantern (the hero; the player);
  - the **thorn-beetle**, a spiny beetle that patrols a ledge (the enemy);
  - the **forest giant**, a huge moss-covered stag-like guardian that sleeps, wakes as the wanderer nears, and turns its head to follow them (the large creature).
- **Art:** FLUX.2 klein base 4B through ComfyUI (Apache-2.0), with its BiRefNet cutout twin for sprites; every picture through M15's recipes, contact sheets and provenance.
- **Animation:** 3c-A's bone rigs, slots and IK. Each character is generated whole in a rest pose, the owner picks it, and it is cut into its rig's parts along outlines drawn in code, each joint's hidden overlap inpainted.
- **Engine features shown:** layer groups and parallax, the HDR scene and lighting (the lantern a moving point light, the glowing plants emitters), 2D GI, depth fog and blur from depth, particles (motes, the beetle's sparks), the rigs, the sample game's movement and jump, and 3d's audio (an ambient bed, footsteps, the giant's breath, the score's director).

## Build plan

Each step ends in something the owner can look at; picks happen on contact sheets.

1. **The art folder** `examples/bar-test/art`: a style bible for the luminous forest (proposed rules, a palette left pending until calibrated from kept art), the klein base templates and their weights, the pipeline's budgets.
2. **The backdrop:** recipes for each parallax layer (sky, far trees, mid trees, near foliage) and the ground and ledge pieces; the owner keeps the best on the sheets; the palette is then calibrated from what was kept.
3. **The wanderer:** generated whole in a rest pose, kept by the owner; the part cutter (outlines per rig, inpainted overlaps) built and run; the rig and its clips (idle, walk, jump, land).
4. **The thorn-beetle:** the same, with a patrol walk and a turn.
5. **The forest giant:** the same, at scale, with sleep, wake and a head that follows the wanderer through IK.
6. **The scene:** the layers, lighting, GI, fog, particles and the three characters in one playable example, with the sample game's movement and jump.
7. **Sound:** an ambient forest bed and the characters' sounds, through 3d's director.
8. **The measure:** 1080p frame times on the dev box against a phone-sized budget.
9. **The comparison page:** the vignette's stills beside the owner's reference frames, local only; the demo document; the owner's verdict closes Phase 3.

Design questions inside each step are asked as they come up.

## The part cutter (step 3; Nov 13)

`DECISIONS.md`, "The wanderer's rig parts" and "The part cutter fits M15 as derived masters".

- **A rig file**, `art/rigs/<id>.rig.toml`, names the master it cuts (path and SHA-256) and lists the parts front to back. Each part has an outline (a polygon in the master's pixels), a pivot, its parent, and optionally an extension outline: the area it covers when it moves that the picture never showed (a boot's top under the cloak's hem).
- **`cargo xtask asset-parts <art> <rig id>`** cuts each part: its pixels are those inside its outline, opaque in the master, and not taken by a part in front of it. Its **hidden region** is the rest of its outline the master shows opaque (covered by a part in front), plus its extension outline.
- **Each cut part becomes a derived master**, `masters/<class>/<rig>-<part>.png`: the part's pixels opaque on a flat grey ground, its hidden region transparent (ComfyUI's `LoadImage` reads transparency as the area to paint), traced by a `cut` event in its log naming the master, its SHA-256, the rig and the outline. The masters check accepts a derived master when its source is a valid master and its bytes match the event; it needs no keep of its own.
- **Inpainting:** one recipe a part on an inpainting template (klein base: the reference's transparent area masked for the sampler, the rest kept), its reference the derived master; the owner keeps the best fill on a sheet.
- **The part's shape** at load: the kept fill, cut back to the part's silhouette (its pixels plus its hidden region), from a mask the cutter writes beside the rig file.
