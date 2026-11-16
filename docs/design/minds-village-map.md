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

## Where things stand (Nov 15)

- **Map build 1, the tile layer:** built (`docs/spec/render.md`, "Tile layers").
- **Map build 2, the map as data:** built. The map document and its crate (`docs/spec/map.md`); the map read into the tile grid, collision and the path grid (`engine-glue`, `maps`); the editor's logic, the assistant's plans, and the editor's program (`docs/spec/map-editor.md`). The owner kept candidate A as the showcase village's map (`examples/minds-village/map/village.map.json`). The editor's window has not been run by a person yet.
- **Map builds 3 and 4:** built (`docs/spec/minds.md`, "The walkable village, map build 3" to "map build 4, ninth part").
- **Map build 5, insides:** thin walls and doors built in the map, the minds and the editor; the village's houses and stalls have doors; doors open or closed on the ground. Doors as things villagers act on, and insides on maps of their own: below.
- **Map builds 6 to 8:** not built.

## Map builds 3 and 4, as decided (Nov 15)

The owner's answers (`DECISIONS.md`, "map build 3, where a mind stands" and "map builds 3 and 4"):

- A villager walks 2 tiles a game second.
- Open country between the named places is no place.
- Eyes: 120 degrees ahead to 12 tiles, and 2 tiles all round; walls block.
- Loud things are heard within a distance in any direction, a little less far through walls; hearing tells that and roughly where, never who, and turns the villager to look.
- To do something to someone a villager walks up to within a step or two first.
- Moods catch from, and joining in counts, those a mind can see.
- A thing is used from a free cell beside it, by as many as fit round it.
- Villagers step round each other and do not stop on an occupied cell.
- A mind weighs what it is doing against what else it could do every few seconds and may break off; how readily is its own (a rate in the trait catalogue, settable in its start state).

**How I mean to build it (mine, for the owner to change).** Where a mind's place is read today, by a count on Nov 15: `senses.rs` 9 uses of `Whereabouts`, `intent.rs` 8, `gossip.rs` 4, `episodes.rs` 3, `setup.rs` 3, `tiers.rs` 3, `catching.rs` 2, `events.rs` 2, `inspect.rs` 2, `places.rs` 2. Each is a place where "in the same region" becomes "in sight", "within reach" or "in this named area or none".

1. **A mind gets a standing:** a position in tiles and the way it faces. A world built without a map has none and plays as today, which is how the harness runs either way.
2. **Its named place follows from the area under its feet,** and may be none. Every use of a mind's place listed above is gone through for a mind that is nowhere.
3. **What it sees is what its eyes see:** the perceive step takes those in the cone and close by, with the map's solid cells blocking, in place of everyone in the region. Catching, joining in, witnessing and acting all read that one list.
4. **A journey is a path:** found on the map's path grid to a free cell beside the thing or the person, walked at 2 tiles a second, stepping round others; it ends on arrival, not on a timer. What a journey costs when a mind weighs it is the path's length.
5. **Hearing** is a second, wider and blunter list: loud events within a distance, less through walls.
6. **Breaking off:** the choice is run again every few seconds for a mind in the middle of something, with a bonus for carrying on that its trait sets.

Asked before each is built: which acts are loud and how far they carry; how often a mind reconsiders and how large the bonus is; the rate's name and what moves it.

## Map build 5, the rest: doors acted on, and insides on maps of their own (Nov 15)

Decided (`DECISIONS.md`, Nov 15, "map build 5, insides" and the rows after it): the inn, the farmhouse, the almshouse and the forge have insides on maps of their own, each a named place of its own; walls are thin, along cell edges; every door is open or closed, opened and shut by acts villagers choose; a closed door is heard through and not seen through, an open one seen through as far as the eyes reach, onto the other map too.

**How I mean to build it (mine, for the owner to change):**

1. **Within reach is not across a wall.** A cell beside the one acted on counts only if no wall or closed door stands between (for a corner, if a way round it is open). Today an act can be done across a wall.
2. **Doors are things.** For a world on a map whose world document has a kind called `door`, setup gives each building's doorway an entity of that kind, standing in the doorway's inside cell, in the place marked there, knowing which building it belongs to. It is perceived and acted on as any thing is.
3. **Opening and closing are acts.** An affordance may say `"door": "open"` or `"door": "close"`: when such an act on a door is done, the door is so. It is on offer only where it would change something: opening at a closed door, closing at an open one. Its appeal is the game's, through what the affordances document can already weigh (moods, needs, traits); privacy, air and warmth are for the village's data.
4. **Going through a closed door opens it on the way:** a walker whose next step crosses a closed doorway stops, takes the opening act's time, and the door is open; then it walks on. Whether it shuts the door behind it is a choice like any other.
5. **Several maps.** A map document may name doors that lead to another map (`"to": ["inn.map.json", "front"]`, say). A standing gains the map it is on; the census holds a ground per map; sight, hearing, reach and walking compare positions on the same map only, and cross a door between maps as the owner decided: sound at its through-walls reach through a closed door, sight through an open one by laying the far map against the doorway. A way to a place on another map goes to the door, through it, and on.
6. **The four insides** are laid out by the map assistant from a written brief each, kept or changed by the owner as the village was; their places are four new regions in the geography, and with them the village's data changes (the harness's and showcase's numbers move, and are explained).

Asked before each is built where it is not settled: the doors' acts' numbers and appeals in the village's data; whose homes move into the four new places (with the start states); and anything the insides' briefs leave open.


## Questions for the owner

Asked in rounds. First: the order above; what the player can do among the villagers; how an inside is shown; and the go-ahead to run the asset pipeline. Then, per build: the map's size and tiles; how a mind's region follows from where it stands; how fast a villager walks; what stands where; whose a house is.
