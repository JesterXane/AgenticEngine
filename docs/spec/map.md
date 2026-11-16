# Maps (`engine-map`)

A game's map as data: what each cell's ground is, which named place a cell belongs to, and the things that stand on it. The walkable village's map build 2 (`docs/design/minds-village-map.md`).

**Decided** Nov 15 (`DECISIONS.md`, "map build 2, the map as data", "named places as areas", and "a new crate, engine-map"): maps are made in an AI-assisted editor in the engine, from a written brief, with the owner keeping or changing what it makes; named places are areas marked on the map; everything open walks the same; the showcase village's map is about 256 by 192 tiles of 32 art pixels. The crate depends only on `engine-core`, so the renderer's tile layer, collision, pathfinding, the minds and the map editor can each read a map without depending on one another.

## The document

```json
{
  "tile": 32,
  "grounds": [
    { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
    { "name": "water", "letter": "w", "walk": false, "rank": 1 }
  ],
  "ground": ["ggww", "gggg"],
  "areas": [ { "name": "mill", "letter": "m" } ],
  "area": ["..mm", "..mm"],
  "things": [ { "name": "bakery", "kind": "stall", "at": [0, 1], "size": [2, 1] } ]
}
```

- **`tile`** is a cell's side in art pixels, 1 to 4,096.
- **`grounds`** are the kinds of ground, 1 to 250: a name, the one letter the rows use for it, whether it can be walked on, whether it can be seen through (`"see_through": false` for trees, decided Nov 15; true if left out, and written only when false), and its rank from 0 to 255 (the renderer's tile layer cuts the higher against the lower; `docs/spec/render.md`, "Tile layers"). No two share a name or a letter. A letter is not a full stop, a space, a quote or a backslash.
- **`ground`** is the map: a string a row, a letter a cell. Every row is as long as the first; a side is at most 4,096 cells.
- **`areas`** are the named places, and **`area`** says which cells belong to each, in the same shape as `ground`, with a full stop for a cell that belongs to none. Both may be left out, and then nowhere has a name.
- **`things`** stand on the map: a name of its own, a kind (the game's word), `at` the cell of its top-left corner, `size` in cells (one by one if left out), and `solid` (true if left out). No two things share a name, a thing fits on the map, and two solid things don't share a cell.

`Map::parse` reads a document, or returns every problem in it as `MapError { path, message }` (`grounds[1].letter`, `ground[2]`, `things[0].at` and so on). `Map::to_text` writes a map so that `parse` reads it back the same, a row of the map a line, which is what the editor saves.

## A map in code

- `Map::new(cols, rows, tile, grounds)`: a new map, all its first ground.
- `cols()`, `rows()`, `tile()`, `grounds()`, `areas()`, `things()`.
- `ground_at(x, y)`, `area_at(x, y)`, `thing_at(x, y)`: what a cell is, which named place it belongs to, and the first thing covering it. Nothing off the map.
- `area_named(name)`, `thing_named(name)`.
- `walkable(x, y)`: the cell's ground can be walked on and no solid thing covers it.
- `blocks_sight(x, y)`: the cell's ground can't be seen through, or a solid thing without an inside covers it. Off the map nothing does.
- `wall_between(a, b)`: whether a thin wall stands between two cells side by side (below). `door_cell(index)`: the cell inside a building that its door opens from.

**An inside on a map of its own** (decided Nov 15, "A map document of its own"; the document's shape is mine). A building's inside may say the map it is on: `"inside": { "door": ["south", 3], "map": "inn" }` (`Thing::inside_map`). The building is then solid on this map, with no floor and no walls here; its door on its outline is the way in. A map that is a building's inside says where it is come into: `"entrance": { "at": [x, y], "side": "south" }` (`Map::entrance()`, `Entrance { at, side }`), set with `Map::set_entrance` (refused off the map or where it can't be walked) and read by the public `read_entrance`, which the map editor's plans also use, the floor cell just inside its door and the side it is gone out by, on the map and on ground that can be walked. Each is written only where there is one. A game hands the minds its maps by name.

**Insides** (decided Nov 15, `DECISIONS.md`, "map build 5, insides": "Thin walls along cell edges"). A solid thing may have an inside: `"inside": { "door": ["south", 1] }`. Its whole footprint is then floor, walked and seen across as its ground allows, with thin walls along its outline but for the door: a gap in the named side, so many cells along it from its west or north end. `Thing::inside` is `Option<Door { side, along , open }>`, `Side` is `North`, `East`, `South` or `West`. A door is written by its side and how far along it (mine), so it moves with its building and can't be off its outline. A door is open or closed when a world begins: `"inside": { "door": ["south", 1], "open": true }`, closed unless it says so (decided Nov 15, "what opens and shuts a door"; the key is mine), written only when open. Refused: an inside on a thing that isn't solid; a door further along than its side is long; a side that isn't one of the four; a door of another shape; an inside with no door; and a key it doesn't know. Written only for a building with an inside. `walkable` no longer counts such a building's cells as solid; `fits` still keeps two solid things, insides or not, from sharing a cell. `add_thing` and `move_thing` refuse an inside on a thing that isn't solid and a door off its side. `read_inside(value)` (public) reads an inside as the document writes it, giving every problem at a path below the inside's own, and `Door::off_side(size)` says what is wrong with a door on a building of that size: the map editor's plans use both.
- `set_ground(x, y, ground)`, `set_area(x, y, area)`, `add_area(name, letter)`.
- `add_thing(thing)`, `move_thing(index, to)`, `remove_thing(index)`: each refused, with nothing changed, where the result would break a rule of the document.

## Mine, not asked (say if any should be otherwise)

- **The document is JSON with rows of letters,** like the engine's other documents, so a map can be read and compared as text. The editor writes it; nobody is expected to type one.
- **A thing is a rectangle of cells with a kind and a name.** What a kind means (a house, a stall, a door) is the game's. Who a house belongs to is not in the document yet (insides and doors are, below): they come with the builds that need them (map build 5, and the routines builds).
- **`walk` is yes or no,** as the owner chose: there is no cost of walking.
- **The key is called `see_through`,** and a ground is seen through unless it says otherwise, so no map written before it changes.
- **`rank` lives in the map's grounds,** so the tile layer and the map agree on which ground is cut against which.

## Read into the parts that use it (`engine-glue`, `maps`)

The map crate knows nothing of drawing, collision or paths. Three functions in the glue crate are where they meet it:

- **`map_tiles(map)`** is the ground as the renderer's `TileGrid`, each cell the index of its ground, and **`map_ranks(map)`** each ground's rank by index. A `TileLayer` is made from them with its kinds in the map's order of grounds.
- **`map_solids(map, layer)`** is collision (`Solids` with a `TileMap`): a cell is solid where it can't be walked, for its ground or for a solid thing on it. A cell is the map's tile across in world units, from the origin.
- **`map_nav(map)`** is the grid paths are found on (`NavGrid`): every cell that can be walked costs 1, since everything open walks the same, and every other cell is a wall.

Each is made once from a map; a map that changes afterwards is read again. **Tests** (`engine/glue/tests/maps.rs`, 3, native, Nov 15): the grid cell for cell with the ranks picking a path's edges; solid exactly where the map can't be walked, with a cell's box and the map's bounds; and the path grid cell for cell, a way found round the pond by the path, and none into the pond.

## Not built

- The map editor, and the assistant that lays a map out from a brief.
- Holding more than one map at once, and crossing between them (the minds' part; the document part is above).

## Tests

`tests/map.rs`, 21 since an entrance can be set (refused on a wall or off the map); `tests/map.rs`, 20 since insides on maps of their own (a building whose inside is elsewhere, solid here with its door on its outline, and its map's name; a map's entrance, and its problems; both did not build before the code); `tests/map.rs`, 18 since a door's first state (the eighteenth: closed unless the map says open, written only when open, and anything but true or false refused); `tests/map.rs`, 16 since insides (five more: a building with an inside and its door, walkable and seen across; its outline walled but for its door; a door written out and read back; every problem in a door; a door moving with its building; they did not build before the code); 17 with the sixth, a building whose door is off its side not put down by `add_thing`, and the reader and the check that the map editor shares (`read_inside`, `Door::off_side`), which did not build before the code, native, Nov 15, all passing (the eleventh, a ground that can't be seen through, what blocks sight, and its key written only when false): a small map's ground, named places and things read back; walking; fifteen problems in one bad document each at its path, with what is not JSON, an empty document, mismatched place rows and a thing off the map; two things sharing a name or a cell; a written map reading back the same and writing the same text twice; changing ground, places and adding a place; putting down, moving and taking away things; and a new map of 256 by 192 cells written and read back. They did not build before the code existed.
