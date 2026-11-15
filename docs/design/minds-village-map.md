# Living Minds: the village as a map you walk (Phase 1 step 2)

**Status: asked for on Nov 15, 2026; the builds below are a proposal; nothing is built.**

**What the owner has said** (`DECISIONS.md`, Nov 15, the three "village seen from above" and "start states" rows):
- "Instead of stills, build regions link to the past style. Every thing should have a graphic."
- One continuous village map; built now, before sleep; pixel art, the project's own, through the asset pipeline with the owner keeping what they like.
- "A character you walk around", with the view "Close in following the player character that you are moving."
- The parts are built in the engine, for any game.
- A house is "A building you can go inside".

**How I read the first line:** a top-down village in the manner of the 16-bit action-adventure games, with the project's own original art. No other game's graphics, characters or maps are copied.

## What the engine already has

From a read-only survey of the repository on Nov 15 by an agent (specs and code read; nothing built or run). "Tested" means a spec or `DECISIONS.md` records a test run.

| Need | What exists | Where |
|---|---|---|
| Solid tiles | `TileMap` inside `Solids`: a grid of solid cells for collision. Tested | `engine/physics/src/solids.rs` |
| Moving a body | `Actor` with `move_x` and `move_y`, swept a axis at a time against solids; `ActorGrid` to find neighbours. Boxes only; actors do not block each other. Tested | `engine/physics` |
| Finding a path | `NavGrid` (a cost a cell, walls, eight neighbours, no cutting corners), `astar`, `smooth`, `Follower`; deterministic. Tested, with a 31-walker replay | `engine/behavior/src/path/` |
| Not bumping | Steering: `arrive`, `avoid_obstacles`, `avoid_collisions`, `flock`. Tested | `engine/behavior/src/steer` |
| Bodies as components | `Body`, `Velocity`, `Scenery(Solids)`, `Crowd`, `move_bodies`, `steer` | `engine/glue` |
| A view that follows | `Camera` with follow windows, bounds, smoothing, lookahead. Tested | `engine/core`, `camera.rs` |
| Crisp pixels | `Fit::Integer`, nearest sampling on an atlas, snapping to the art's pixel grid | `engine/platform`, `engine/render/src/atlas.rs`; `examples/pixel-camera` |
| Animation | `Clip` and `Player`, `flipbook::show`, `Animated` in the glue | `engine/core`, `engine/render/src/flipbook.rs` |
| Drawing in depth order | `Scene::set_sorting` with a top-down axis. Tested; its GPU goldens are still to record | `engine/render` |
| Art | The asset pipeline: recipes, `cargo xtask asset-run` (a ComfyUI on this machine with Stable Diffusion 3.5 Large), contact sheets served by `cargo xtask asset-sheet`, keeps copied to `masters/`, `cargo xtask pack-atlas`. `cargo xtask gen-pixel-art` reduces masters to palette pixel art but is tied to one example | `docs/spec/agent.md`, `xtask/src` |

**Missing:**
- **A tile layer that draws.** Tiles are drawn today one sprite node at a time by each example; `docs/research/aaa-2d-features.md` says "Tilemap. None exists."
- **A map as a game's data:** its tiles, what is solid, what stands where, and which part of it is which region.
- **Where a mind stands.** A mind has only `Whereabouts(RegionId)` and, while going, the time since it set off (`docs/spec/minds.md`: "Not built: real distance from positions").
- **A system that walks something along a path** (the glue's "M12 paths" is listed as not built).
- **Insides of buildings.**
- **A player among the minds.** The tiers measure from "a player" point; no mind has ever perceived one.
- **Walk cycles in four directions,** and cutting frames from one sheet.
- **Text entry in the UI,** which the NPC editor will want.

## The proposal (mine, for the owner to change)

**The minds keep thinking in places; the map gives the places a shape.** A villager still decides "go to the mill" as it does now. What changes is that the mill is somewhere, the way there is a path round buildings, and the walk takes as long as the path is.

Eight builds, engine parts first and each with tests:

1. **A tile layer that draws** (`engine-render`): a grid of tiles from an atlas, drawn in chunks, crisp under the pixel-art camera.
2. **A map as data** (a document a game supplies): tiles, solid cells, things with a place (a house, a stall, a hearth, a field, a door), and areas that are the minds' regions.
3. **Where a mind stands** (`engine-minds` with the glue): a position on the map; the region follows from the area it stands in; a journey is a path found on the map, and takes the time the walk takes. A world without a map plays as it does today, so the harness can run either way.
4. **Walking:** following the path a step at a time, not through walls, giving way to others.
5. **Insides:** a building with an inside reached by its door; who is inside sees and is seen by those inside.
6. **The player:** a figure moved by the player, the view following it; the minds perceive it as someone present.
7. **The art,** through the pipeline with the owner's keeps: ground, paths and water tiles; each building and thing; four villager figures and the player's, walking in four directions.
8. **The showcase on the map:** the village laid out, the inspector and the buttons kept, the heatmap drawn over the map, new stills, and its demo document.

Then the thirteen routines builds go on from where they stopped (start states and houses next), now with real houses to sleep in.

**What it costs.**
- **Time.** This is the largest piece of work asked for in Living Minds so far, and it comes before sleep.
- **Every measured moment of the village moves,** because walks take their real length. The village is tuned again.
- **Art takes the owner's time:** each kind of thing is a round of contact sheets.
- **Three of the engine parts are new ground for this repository** (a tile layer, a map document, insides), so each has its own design questions.

## Questions for the owner

Asked in rounds. First: the order above; what the player can do among the villagers; how an inside is shown; and the go-ahead to run the asset pipeline. Then, per build: the map's size and tiles; how a mind's region follows from where it stands; how fast a villager walks; what stands where; whose a house is.
