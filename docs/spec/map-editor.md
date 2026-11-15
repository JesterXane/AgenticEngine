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

## The assistant's plans (`plan`)

A map of 256 by 192 cells is too much to write a letter at a time, so the assistant writes a **plan**: a size, the grounds, a ground to fill with, and steps laid in order, each over what came before.

- `rect`: a rectangle of ground; what falls off the map is left out.
- `line`: a band of ground `width` cells wide through its points, for a path or a river. A band of even width takes its extra row and column to the south and east, as a brush does.
- `blob`: a ragged oval patch, for a wood or a pond; the same `seed` lays the same patch.
- `area`: a rectangle of cells marked as a named place, added if it is new.
- `thing`: a thing put down, named by its kind as the editor names them unless it gives a `name` of its own (a game's name for what its minds already know, such as the bakery). It is one cell and solid unless it says otherwise.

`plan::lay_out(text)` turns a plan into a map, or returns every problem in it at its path (`steps[4].at`). `plan::picture(map, scale)` draws a map small, each ground in a colour its name suggests, things over it and a pale edge round each named place; `plan::sheet(pictures, across, gap)` sets several side by side.

**`cargo run -p engine-map-editor --bin map-plan -- <out folder> <plan.json>...`** lays each plan out and writes `<name>.map.json`, `<name>.png` and one `sheet.png` of them all, for the owner to choose from.

**The showcase village's brief and candidates** are in `examples/minds-village/map/`: `brief.md` (drafted by the assistant from the showcase's present nine places and roads, for the owner to change), and `plans/village-a.json` and `plans/village-b.json`. A has the places spread across the map; B is A drawn three quarters of the way in toward the middle, so walks are shorter. **The owner kept A on Nov 15** (`DECISIONS.md`, "the showcase village's map is candidate A"): it is `examples/minds-village/map/village.map.json`, which the showcase will load and the editor will paint on.

**Mine, not asked (say if any should be otherwise):**
- **A plan is the assistant's working file, and the map is what it lays out.** The owner chose a written brief over a rule-based generator; a plan is how the assistant turns the brief into cells without a generator choosing for it. Every rectangle, line and patch in a plan is one the assistant placed.
- **The ragged edge of a patch** is two sine waves round the oval, by the engine's own sine so it comes out the same on every machine.
- **Colours in the small pictures** go by a ground's name (grass green, water blue, a path tan) and otherwise by its place in the list. They are not the village's art.

## Not built

- **The window program:**
 drawing the map through the tile layer, the tools' buttons and lists, the mouse and keys, opening and saving a file.
- **Art.** Until the village's art exists the program draws plain coloured squares.

## Tests

Native, Nov 15, all 24 passing. `tests/editor.rs`, 10: the brush at each size and at the map's edge; a fill stopped by a wall of water and by corners; named places added and marked; things put down, named, moved and taken away; strokes undone and done again, and forgotten after a new stroke; saving; a region copied with its ground, places and the things inside it, pasted elsewhere and at the edge; layers hidden and shown; the view's scrolling, zooming and cell under a point, and the cells in view; and the minimap's size, frame and click.

`tests/plan.rs`, 10: a plan of only its fill; a rectangle and what falls off the map; a band through its points and a dab; a ragged patch the same for the same seed; later steps over earlier; named places and things; a thing given its own name; eight problems in one plan each at its path; a map drawn small; and a sheet of three.

`tests/village_plans.rs`, 4, on the showcase village's two candidates and the kept map: the kept map is candidate A as laid out (until it is first painted on); each is 256 by 192 with the nine places, the nine things the minds know by name and fifteen houses; every thing and every place can be walked to from the farmhouse; and with the ford and the bridge both shut the east bank can't be reached, while either alone is a way across.

They did not build before the code existed.

