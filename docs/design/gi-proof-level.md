# 3b-GI proof level: the drowned glassworks

The owner's choices are in `DECISIONS.md`, "3b-GI proof level" (Nov 1 and Nov 9, 2026). This file
is the level's design: what is where, and what each part proves. Layout and light sources are
my design, approved by the owner on Nov 9, 2026.

## What it is

An original place: a half-flooded glassblowers' workshop cut into a cliff. Daylight falls through
broken skylights, the furnace still glows, coloured glass waits on racks, and the lower cistern has
flooded. It proves 3b-GI in a scene built to the quality bar's technique (hand-painted look,
layered parallax, lit by GI), without imitating either reference game's look.

- **Art:** made in code first (vector shapes, gradients, value noise, normal maps from code-made
  height fields), as the sample level's is. Painted art replaces it piece by piece later; until then
  it won't reach the hand-painted bar.
- **Scope:** four screens, left to right, seen along a scripted camera path of about 40 s with a
  held view at each screen. No player.
- **Crate:** `examples/glassworks`, a library with the level and its camera path, a window binary,
  a shots binary for native renders, and a web build.

## Layer groups

| Group | Parallax | What's in it |
| --- | --- | --- |
| Far | 0.3 | The cliff face and sky beyond the skylights; emissive only (a backdrop). |
| Back wall | 0.6 | The workshop's back wall: brick and plaster that catch light, receiving light from the playfield across depth (M11). Seen behind the cistern. |
| Playfield | 1.0 | Floors, walls, racks, the furnace, water, props: GI's main domain. Over the hall and the colour room it has its own wall for the shafts and tinted pools to land on (owner's choice, Nov 9): brick over the hall, whole so the sky shows only through the skylights, and pale plaster in the colour room (my details); brick in the furnace room too (owner's choice, Nov 10). |
| Near | 1.3 | Pillars and hanging chains passing in front of the camera, dark and soft. |

GI domains: the back wall and the playfield each have their own; the playfield's point and spot
lights inject into the back wall across a gap (D with depth). The far and near groups take no GI.

## The four screens

1. **The skylight hall.** Daylight shafts through two broken skylights as dusty light rays with
   density; mist low over the flooded floor (a fog medium); pale stone that bounces the daylight
   into the room. Proves: rays as media, fog as a medium, sky from above, bounce.
2. **The colour room.** Racks of coloured bottles and a stained-glass screen standing between the
   furnace's glow and the room, throwing tinted pools of light. Proves: tinted glass carrying colour
   through the cascades (M9).
3. **The furnace.** The furnace mouth as the main emitter, embers as small glows (analytic discs),
   a gather of hot glass on a blowpipe as an emitter node, smoke as a medium. Proves: emitters and
   small glowing shapes, coloured bounce, ambient occlusion in the furnace's corners.
4. **The cistern.** A flooded lower room with a lantern on a drifting raft, a moving point light
   whose light reaches the back wall across depth. Proves: a moving light settling without lag or
   pop (Q8), light across layers (M11), normal-mapped stone lit from the lantern's direction (M7).

Not shown: height-aware occlusion (M10), which is for top-down and isometric games.

Water (`docs/spec/water.md`; added after the reference stills, `DECISIONS.md`, "Glassworks against
the references"): the hall's pool and the cistern each have a water surface over their water mesh,
mirroring the playfield and what's behind it, rippling, and mirroring their emission into GI. The
hall's is pale and lively under the daylight; the cistern's darker, stiller and a clearer mirror
of the raft's lantern (`POOL_WATER`, `CISTERN_WATER`; my judgment for this level).

## What's measured and checked

- GI's cost at Medium and High, 1920×1080, on this laptop's Intel Arc, at each held view.
- The web build on WebGPU and WebGL2, with what it leaves out (native-only media and depth
  injection) said where it shows.
- Done when the owner's side-by-side review passes: native renders and a recorded flythrough
  beside reference stills from both games that the owner picks, with `docs/demo-checklist.md`, an
  independent review, and the measured costs.

Glints (`docs/spec/glints.md`; also from "Glassworks against the references"): every stone the
level places has a wet sheen (`STONE_GLOSS`); each bottle in the colour room has a slow glint on
its shoulder, coloured by the light on it (`BOTTLE_GLINT`); and both waters carry quicker glints
along their surface, which their mirrors reflect (`WATER_GLINT`). Sizes, rates and the colour
boost above 1 (so a twinkle can bloom in HDR) are my judgment for this level, tuned once by eye
on the held views.
