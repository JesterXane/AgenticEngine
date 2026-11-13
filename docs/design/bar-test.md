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
