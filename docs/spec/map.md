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
- **`grounds`** are the kinds of ground, 1 to 250: a name, the one letter the rows use for it, whether it can be walked on, and its rank from 0 to 255 (the renderer's tile layer cuts the higher against the lower; `docs/spec/render.md`, "Tile layers"). No two share a name or a letter. A letter is not a full stop, a space, a quote or a backslash.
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
- `set_ground(x, y, ground)`, `set_area(x, y, area)`, `add_area(name, letter)`.
- `add_thing(thing)`, `move_thing(index, to)`, `remove_thing(index)`: each refused, with nothing changed, where the result would break a rule of the document.

## Mine, not asked (say if any should be otherwise)

- **The document is JSON with rows of letters,** like the engine's other documents, so a map can be read and compared as text. The editor writes it; nobody is expected to type one.
- **A thing is a rectangle of cells with a kind and a name.** What a kind means (a house, a stall, a door) is the game's. Doors, insides and who a house belongs to are not in the document yet: they come with the builds that need them (map build 5, and the routines builds).
- **`walk` is yes or no,** as the owner chose: there is no cost of walking.
- **`rank` lives in the map's grounds,** so the tile layer and the map agree on which ground is cut against which.

## Not built

- Reading a map into the renderer's `TileLayer`, into collision (`engine-physics` `Solids`) or into pathfinding (`engine-behavior` `NavGrid`).
- The map editor, and the assistant that lays a map out from a brief.
- Doors and insides; more than one map (a building's inside as a map of its own).

## Tests

`tests/map.rs`, 10, native, Nov 15, all passing: a small map's ground, named places and things read back; walking; fifteen problems in one bad document each at its path, with what is not JSON, an empty document, mismatched place rows and a thing off the map; two things sharing a name or a cell; a written map reading back the same and writing the same text twice; changing ground, places and adding a place; putting down, moving and taking away things; and a new map of 256 by 192 cells written and read back. They did not build before the code existed.
