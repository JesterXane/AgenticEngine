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
- **Engine features shown:** layer groups and parallax, the HDR scene and lighting (the lantern a moving point light, the glowing plants emitters), depth fog and blur from depth, particles (motes, the beetle's sparks), the rigs, the sample game's movement and jump, and 3d's audio (an ambient bed, footsteps, the giant's breath, the score's director).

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
- **Each cut part becomes a derived master**, `masters/<class>/<rig>-<part>.png`: the part's pixels opaque on a flat grey ground (alpha 254, so a workflow can tell ground from hole), its hidden region transparent (ComfyUI's `LoadImage` reads transparency as the area to paint), traced by a `cut` event in its log naming the master, its SHA-256, the rig and the outline. The masters check accepts a derived master when its source is a valid master and its bytes match the event; it needs no keep of its own.
- **Inpainting:** one recipe a part on an inpainting template (klein base: the reference's transparent area masked for the sampler, the rest kept), its reference the derived master; the fill comes back with a transparent ground, cut to the part's silhouette; the owner keeps the best fill on a sheet.
- **The part's shape** at load: the kept fill, cut back to the part's silhouette (its pixels plus its hidden region), from a mask the cutter writes beside the rig file.

**What the first fills taught (Nov 14).** Built as above, the fills came back with grey or invented things in the holes. Four changes:

- **Each part is cropped and scaled up** by a whole number (nearest pixel) to about 1024 before painting, so the model sees a boot or a hand at a size where it reads; the `cut` event records the crop and the scale, and scaling down by the same factor returns the kept pixels exactly.
- **The soft edge of a part in front** (2 px into the part behind) is painted over too, so no red rim of lantern or sliver of skin stays on the part behind.
- **No reference conditioning.** klein's edit template feeds the reference to the model as well as to the sampler; with the holes grey in the reference, the model copied the grey back. The noise mask alone gives the model the part around the hole.
- **Two strengths.** A hole that borders the ground (a boot's top, a hand's edge) has nothing around it saying what continues there, and the model continued the ground; for those the cutter seeds each hidden pixel with the colour of the nearest of the part's own pixels, and `flux2-klein-base-4b-inpaint` repaints from step 8 of 20, refining the seed. A large hole inside a part (the hood's face, the body's lantern) is repainted from noise by `flux2-klein-base-4b-inpaint-full`: seeded, the glow around the lantern's hole grew a new lantern every time.

## The thorn-beetle (step 4; Nov 15)

`DECISIONS.md`, "The thorn-beetle's master, rig parts and turn" and "M15: the builder may pick fills; finishing a sheet names its unmarked rows".

- **Rig:** take 1, cut into 14 parts (`art/rigs/thorn-beetle.rig.toml`): the body (shell, belly and neck plate), the head, and each leg as an upper and a lower. Each lower's outline runs past its knee under its upper, and the far uppers and the head run under the body, so every joint has painted cover. The near uppers have nothing in front of them and need no fill.
- **Code:** `src/cutout.rs` holds what both characters share (parts, pictures, skeleton, skin, track helpers); `src/thorn_beetle.rs` is the beetle's parts and clips.
- **Clips:** idle (2 s); patrol (0.9 s), a tripod gait, near front, near rear and far middle against the other three, carrying the beetle 120 master pixels a second; turn (0.36 s), the squash-flip: the body's x scale from 1 to −1 in one eased sweep with a 14 hop, then the game flips the root and plays the patrol again. Two eased segments meeting at 0 left a sliver on screen for four frames; one segment passes 0 at its fastest.
- **Fills:** the owner kept one and handed the other ten to the builder, who picked them with `cargo xtask asset-pick` by how little grey is left in each hole and how its colour meets the part around it, then by eye. Wherever a hole's outline is wider than the leg, the model continues the ground into the corners; those corners sit under the part in front at rest, and no painted grey shows in any patrol frame. Narrower knee and hip outlines would avoid them for the giant.

## The forest giant (step 5; Nov 15)

`DECISIONS.md`, "The forest giant lies down and lifts its head; the builder picks its picture".

- **Picture and rig:** the builder's pick of five takes, lying with its legs folded; four parts (`art/rigs/forest-giant.rig.toml`): the body, the neck, the head with its antlers, and the eye, cut from the head so the head's fill under it is a shut eyelid. The eye is scaled to nothing in y while asleep and opens by scaling back.
- **Clips:** sleep (5 s; the neck lowered 0.28, the head 0.22, a slow breath), wake (1.8 s; the eye opens, then the head lifts with a small overshoot), awake (3 s, breathing).
- **The head-follow** (`forest_giant::follow`): the angle between the giant's gaze (from the eye along the snout) and the target as seen from the eye, the neck taking 40% and the head the rest, each within its limits, applied through `engine_core::ik`'s aim. The engine's chain solvers need bone lengths, which cut-out bones don't carry. The shots binary's `giant-meet-` frames put the wanderer in front of it: it wakes as the wanderer nears and lowers its head to follow it, a jump included.
- **What the body's fill taught:** sleep tips the neck forward, so the body's painted band behind the neck is on show most of the time. The first cut let that band reach up the neck's back edge, and the painted wedge stood up behind the lowered neck; a hole's outline should stop where the part's own silhouette does (here the moss line). Body fills were then judged rendered in the pose that shows them.

## The scene (step 6; Nov 15)

`DECISIONS.md`, "The scene's layout, the beetle's hit, the ending and the backdrop picks" and "A pop-up book look, and knees for the wanderer".

- **Play:** `bar-test-window` runs `src/vignette.rs` on the engine's host: three screens (5760 at a 1920 by 1080 view), the floor, a ledge 180 up mid-way with the thorn-beetle on it, the forest giant at the far right. The sample game's movement and jump against boxes; a beetle touch costs one of three lanterns (a hit-stop, safe time, a blinking wanderer) and losing the last restarts; standing still before the awake giant starts the ending: it bows, the lantern brightens, the screen fades to the night sky. The shots binary's `play` and `lose` scripts draw it as the window would.
- **Light:** a dusky ambient over the playfield, the lantern's point light on its bone (brighter as the giant bows), the giant's flowers and the beetle's thorns lit faintly, bloom, drifting motes, sparks on a hit.
- **What the owner found first:** the trunks' layer floated over a gap, having no ground of its own; the ledge, a piece cut from an endless strip, faded away at its ends; the wanderer's legs didn't bend. The builder had checked frames for function only (`DECISIONS.md` has the account).
- **The pop-up book:** the scenery stands as cards at depth under a camera 1500 in front (far trees at 2500, trunks at 800, ferns 350 in front), each card on its own ground, with depth fog and blur from depth. Every cut piece is paper: a cream rim, its picture's alpha grown at load, and a soft shadow behind. A character's rim and shadow are copies of its rig in grown silhouettes, so only its outline is rimmed. Trunks and fern clumps fold up from flat as they come on screen. A faint grain lies over the view; the level starts at the book's page edge and ends in its gutter.
- **Knees:** the wanderer's boots hang from thighs, bones with no picture since the cloak covers them; its walk, jump and land bend the knees.
- **2D GI, left out** (`DECISIONS.md`, 2026-11-16, "the bar test leaves 2D GI out"): the engine's GI models a side-on world of solid rock lit at its rims. Over this art the painted ground, made to block light, went black (a 250-unit rim lit only the mound's top, and the grass blades' alpha cast black columns); with nothing blocking, GI only dimmed the playfield, for 4 to 5 ms of GPU a frame at 1080p.
- **The frame rate** (Nov 16): no MSAA (the art's edges are its pictures' alpha) and dynamic resolution on a 15 ms budget; about 51 frames a second maximized at 4K, from 7 or 8.
- **The characters fold too** (Nov 16): the beetle and the giant fold up into view like the scenery, hinged at their feet, their rims and shadows with them; the wanderer is always on screen.

## Sound (step 7; Nov 16)

`DECISIONS.md`, 2026-11-16, "the palette recalibrated for ink and watercolour, and how its sound is made".

- **The score:** calm and tense sections generated with ACE-Step 1.5 through M15 (a template fixed at 84 bpm in D minor over 16 bars), picked by the builder from measures (tempo, key, bass, tick, steadiness), cut on their bars from the takes' middles and looped by crossfading the last beat with the beat before the start; one piece of two sections through 3d's music director: calm at the start, tense on a hit, near the beetle or as the giant wakes, the bow a stinger on the next bar, the score fading with the night. The first tense pick's frame drum ticked every two beats, which the owner heard as a metronome; it was replaced by a strings-only take.
- **The forest bed:** 30 s of an ACE-Step take looped on its own bus, sent to the PCM arena a share a step so the score's rings stay fed.
- **Effects:** synth patches in code (footfalls, jump, landing and the lantern's clink, the beetle's taps and scrape, the giant's breath and groan, hit, loss, bow), varied per step by a hash, panned by screen position.
- **Checking it without ears:** `bar-test-shots <folder> listen` plays the scripted run through the engine's own mixer into a WAV and prints the sections and the graph's counters.

## The measure (step 8; Nov 16)

`bar-test-shots <folder> measure`: the scripted run, 1,200 steps at 1080p, as the window draws it (1x MSAA, HDR, the vignette's groups, the sound through the mixer), at render scale 1 (the dev box) and 0.75 (a phone's Medium tier). There is no measured ratio from the dev box's RTX 5070 Ti to a phone, so the times are the dev box's; the budgets that carry to a phone are the owner-approved 3b gate budgets (`DECISIONS.md`, "3b gate budgets") and the phone's 350 MB GPU share (trait 34).

| Measure | Dev box, 1080p | Phone Medium (1440x810) | Budget |
| --- | --- | --- | --- |
| GPU frame | median 0.48 ms, 99th percentile 0.67 ms (wall clock 0.63) | median 0.28 ms, 99th percentile 0.48 ms (wall clock 0.40) | |
| CPU frame (step, sound, scene, submit) | median 0.82 ms; the first frame 122 ms (pipelines compile) | median 0.69 ms | |
| Overdraw, layers a pixel | mean 3.64 in play (worst 3.95); 4.95 during the fades | the same | 2.75 |
| Overdraw, peak | 22 | 22 | 8 |
| Frame cost at worst | 25 passes, 32.6M samples, 161.5 MiB of targets | 25 passes, 18.3M samples, 90.8 MiB | 40, 90M, 490 MiB |
| GPU memory held (renderer, output target, 1080p swapchain) | 400.6 MiB | 326.5 MiB (98% of the share) | 333.8 MiB (350 MB) |

- **Over budget:** overdraw. Three full-screen layers make most of it: the sky (1.0), the paper grain over the view (1.0) and, in the fades in and out, the fade itself (1.0); the groups' scenery adds about 1.9 (playfield 1.07, trunks 0.53, far trees 0.25, ferns 0.11). Memory at full 1080p is over the phone's share, as the 3b gate found for 1080p HDR generally; the phone's tier (Medium, render scale 0.75) fits, narrowly.
- **The dev box is shared:** with another session's ComfyUI holding its models (12.4 GB of the 16 GB card), the same frame took about 19 ms, the game's targets crowded out of video memory; with them unloaded, 0.48 ms. The owner's first reports of 7 or 8 frames a second came in part from this.

## The comparison and the review (step 9; Nov 16)

- **The comparison page** is local only (`target/bar-test-shots/compare.html`, from `bar-test-shots <folder> stills`): six stills of the scripted run beside the seven reference frames in `still_references`, which stay on the dev box (`DECISIONS.md`, 2026-11-16).
- **The demo document:** [Bar test: the dusk forest vignette](https://claude.ai/artifact/9o4usXrcnV8Tdp7d7ZekxU).
- **An independent review** judged it about two tiers below the Hollow Knight and Ori register. Its first findings, two confirmed by the builder in the stills: the giant's neck joint shows a grey streaked block; the wanderer is hard to read; the lantern lights nothing visible and the night is a flat darkening; the ground strips' joins and the soil's blocky underside show; the jump holds one pose and the cloak hangs rigid. Its order for gains: the seams, the lantern as a real light, a larger, lighter, better-posed hero. The owner's verdict closes Phase 3.

**Fixed after the review (Nov 16, the owner's ask: "fix what's rough and give the lantern an emissive particle").**

- **The giant's neck:** its body and neck fills repainted from noise (`flux2-klein-base-4b-inpaint-full`; from step 8 the stretched seed showed through as streaks); the neck keys out the grey its fill left under the back of the head, so no straight-cut sliver pokes out as the head turns; the bow is deeper and more of it the neck's.
- **The paper:** cut round the silhouette by true distance, anti-aliased, faint specks trimmed (the square box made the soil's stair-steps and the boxes round the flowers); the floor's strips fade after the cut over 240 units, so meadows blend.
- **The lantern:** a light's radius is scaled by its node, so the lantern's had reached about 53 pixels; it is now 520 world units across. Its glass has a flame of glowing dots whose fire lights flicker on what is near, a breathing haze, and embers drifting off on the air, simulated in the world and left behind as the wanderer walks.
- **The wanderer:** the jump follows its arc (driving up, tucked over the top, reaching down to land, the arms with it); the cloak is looser and moves in an evening breeze. The lantern now lights it warm against the blue, which carries most of its readability; its size is unchanged (about 130 pixels tall at 1080p).
- **Then (the owner: "fix the rough parts"; the lantern "just a ball of light"):** the lantern drawn unlit and 1.35 times larger, its flame small tongues inside the glass, its light gentler; the far leg drawn with the near leg's pictures, darkened; the wanderer settled onto the slope under its middle; the gutter a crease with the facing page rising from it; night falling in the ending (ambient, a wash over the cards, the rims sinking) so only the lights glow before the page fades; a third card of distant trunks at depth 1500 (b0f96f4).
- **Still rough:** the review's mixed styles and smaller items are untouched; the wanderer's size is unchanged.
- **Cost:** GPU 0.57 ms a frame at 1080p (0.48 before both rounds), 0.32 at the phone's 0.75; overdraw outside the fades 4.13 layers a pixel (3.64), mostly the night's wash; memory at the phone's scale 331.1 MiB of its 333.8.
