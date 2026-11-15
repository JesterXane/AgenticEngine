# The map editor (`engine-map-editor`)

Where a game's map (`docs/spec/map.md`) is looked at and changed. The walkable village's map build 2 (`docs/design/minds-village-map.md`).

**Decided** Nov 15 (`DECISIONS.md`, "an AI-assisted map editor", "maps from a brief", "the map editor's first version and home"): maps are made in an editor that is part of the engine; most of a map comes from an assistant working from a written brief, with the owner keeping or changing what it makes; the first version is the full tool (scroll and zoom, painting with brush sizes, a fill, placing, moving and deleting things, marking named places, copy and paste of regions, a minimap, layers that can be hidden, undo, save); and it is a native program in the repository built with the engine's own window, renderer and UI.

## Built so far: the editor's logic, with no window

The library holds everything the editor does to a map and to its own view of it. The window program will draw what it holds and turn the mouse and keys into its calls.

**`Editor`**, a map being edited:
- **Strokes.** `begin()` starts a stroke; everything changed until the next `begin` is undone as one. `undo()` and `redo()` step back and forward; a new change after an undo forgets what was undone; a stroke that changed nothing leaves nothing to undo. Up to 100 strokes are kept.
- **The brush.** `set_brush(cells)`, 1 to 9 cells across. A brush is a square round the cell it is on; an even brush takes its extra row and column to the south and east. At the map's edge it paints what is on the map.
- **Ground.** `paint(x, y, ground)` under the brush. `fill(x, y, ground)` changes the cell and every cell of the same ground joined to it by a side (not by a corner).
- **Named places.** `add_area(name)` adds one, giving it the first letter free for the map's file. `mark(x, y, area)` marks the cells under the brush as that place's, or as nobody's.
- **Things.** `place(kind, at, size, solid)` puts one down and names it after its kind with the first number free (`house_1`). `thing_at`, `move_thing`, `delete_thing`. Each is refused where the map's rules would be broken.
- **Copy and paste.** `copy(region)` takes a region's ground, its named places by name, and the things wholly inside it. `paste(x, y)` puts it down with its corner at a cell: what lands off the map is left out, and each thing that fits gets a new name of its kind.
- **Layers.** `shows(layer)` and `toggle(layer)` for the ground, the named places' tint, the things and the grid lines. Hiding a layer changes nothing in the map.
- **Saving.** `save()` gives the map's file text and marks the map unchanged; `changed()` says whether it differs from how it was opened or last saved.

**`ViewPort`**, the view:
- It opens on the map's middle at one screen pixel an art pixel. `drag(by)` scrolls so what was under the pointer stays under it; `zoom_about(factor, point)` zooms keeping the point of the map under a point of the window, between an eighth and eight screen pixels an art pixel; the window's middle always stays on the map.
- `cell_at(point)` is the cell under a point of the window; `cells_in_view()` the cells the window shows, for drawing only those.
- `minimap(width)` is the minimap's size, the whole map in its own shape; `minimap_frame(width)` the part in view as a rectangle on it; `minimap_click(width, point)` moves the view there.

## Mine, not asked (say if any should be otherwise)

- **Undo keeps whole copies of the map,** one a stroke, up to 100. Simple and exact; a 256 by 192 map is about a hundred kilobytes a stroke.
- **A thing is named by the editor,** since the engine's UI has no text entry yet (`docs/spec/ui.md`). A name can be changed in the map's file.
- **A named place gets its file letter from the editor,** in the order a to z, A to Z, 0 to 9: sixty-two places.
- **Brush sizes are 1 to 9; zoom is an eighth to eight.**
- **A pasted place the map no longer has is pasted as nobody's.**

## Not built

- **The window program:** drawing the map through the tile layer, the tools' buttons and lists, the mouse and keys, opening and saving a file.
- **The assistant** that lays a map out from a brief, and the sheet of candidates the owner keeps one from.
- **Art.** Until the village's art exists the program draws plain coloured squares.

## Tests

`tests/editor.rs`, 10, native, Nov 15, all passing: the brush at each size and at the map's edge; a fill stopped by a wall of water and by corners; named places added and marked; things put down, named, moved and taken away; strokes undone and done again, and forgotten after a new stroke; saving; a region copied with its ground, places and the things inside it, pasted elsewhere and at the edge; layers hidden and shown; the view's scrolling, zooming and cell under a point, and the cells in view; and the minimap's size, frame and click. They did not build before the code existed.
