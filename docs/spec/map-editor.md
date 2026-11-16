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
- **Buildings with an inside** (map build 5, `docs/spec/map.md`, "Insides"). `place_building(name, kind, at, size, door)` puts down a solid thing with that door, named by its kind unless it is given a name; also refused for a door further along than its side is long. The plans use it; the program's Thing tool does not yet.
- **Copy and paste.** `copy(region)` takes a region's ground, its named places by name, and the things wholly inside it. `paste(x, y)` puts it down with its corner at a cell: what lands off the map is left out, and each thing that fits gets a new name of its kind.
- **Layers.** `shows(layer)` and `toggle(layer)` for the ground, the named places' tint, the things and the grid lines. Hiding a layer changes nothing in the map.
- **Saving.** `save()` gives the map's file text and marks the map unchanged; `changed()` says whether it differs from how it was opened or last saved.

**`ViewPort`**, the view:
- It opens on the map's middle at one screen pixel an art pixel. `drag(by)` scrolls so what was under the pointer stays under it; `zoom_about(factor, point)` zooms keeping the point of the map under a point of the window, between an eighth and eight screen pixels an art pixel; the window's middle always stays on the map.
- `cell_at(point)` is the cell under a point of the window; `cells_in_view()` the cells the window shows, for drawing only those.
- `minimap(width)` is the minimap's size, the whole map in its own shape; `minimap_frame(width)` the part in view as a rectangle on it; `minimap_click(width, point)` moves the view there.

## The program (`app`, and the `map-editor` binary)

**`cargo run -p engine-map-editor --bin map-editor --release -- <map.json>`** opens the editor in a window on a map file. For the showcase village: `examples/minds-village/map/village.map.json`.

`app::App` is the program without its window: it holds an `Editor` and its `ViewPort`, draws them into a scene, and turns a step's input into the editor's calls. The binary gives it a window, and writes the file when a save is asked for.

**On screen** (a fixed 1,920 by 1,080 view): the map fills the window, drawn through the renderer's tile layer (`docs/spec/render.md`, "Tile layers") in a plain colour for each ground until the village's art exists; each named place is tinted over its cells; a thing is a brown rectangle; lines run between the cells while a cell is at least half its size; the brush is outlined under the pointer, and a selected region is outlined. A panel at the right has the tools, the map's grounds, its named places, the kinds of thing, the brush, undo and redo, copy and paste, save, the four layers, three lines of status, and the minimap with the part in view edged on it.

**The status line for the cell under the pointer** gives the cell, its ground (and "can't be seen through" where it can't), its named place or "no place", and the thing on it: `cell 36, 2: trees, can't be seen through, no place`. In a building with an inside it adds ", inside" after the thing's name, and on the building's door cell ", door south" (its side): `cell 4, 5: grass, mill, house_1, inside, door south`. A building with an inside is still drawn as a brown rectangle on screen.

**The mouse.**
- The left button uses the tool in hand on the cell under the pointer.
- The right or the middle button drags the map.
- The wheel zooms about the pointer.
- A click on the minimap moves the view there.

**The tools.**
- **Paint** lays the chosen ground under the brush for as long as the button is held; a drag is one stroke to undo.
- **Fill** floods from the cell clicked.
- **Mark** gives the cells under the brush to the chosen named place, or to none. "+ new" adds a place called `place_1`, `place_2` and so on.
- **Thing** puts the chosen kind down where clicked (a house and a stall four cells by three, a hearth seven by five, a forge six by five, a field marker and a well one cell), or picks up the thing clicked and puts its corner where the button is let go.
- **Erase** takes away the thing clicked.
- **Select** drags out a region; Copy copies it and Paste puts it down with its corner at the pointer.

**The keys.** `[` and `]` shrink and grow the brush. With Control held: Z undoes, Y does again, C copies, V pastes, S saves.

**`cargo run -p engine-map-editor --bin map-editor-shot --release -- <map.json> <out folder>`** renders the editor on this machine's GPU with no window, as the Living Minds showcase takes its stills, and writes two pictures: as it opens, and zoomed out with a region selected. It is how the program's drawing was checked: on Nov 15 both pictures of the village's map showed the map, the tints, the things, the grid, the panel with every label, the status lines and the minimap. The first run showed a panel with no words, which was the shot tool dropping all but its last draw's text changes; the window program keeps them.

## Mine, not asked (say if any should be otherwise)

- **Which button and key does what,** the panel's layout, the six kinds of thing it offers and their sizes, and the colours of the tints.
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
- `thing`: a thing put down, named by its kind as the editor names them unless it gives a `name` of its own (a game's name for what its minds already know, such as the bakery). It is one cell and solid unless it says otherwise. A solid thing may have an inside, written as in a map's document: `"inside": { "door": ["south", 1] }`. It is refused, at the step's path, wherever a map's document refuses it: at `steps[n].inside` on a thing that isn't solid, or for an inside that isn't an object; at `steps[n].inside.door` for a door further along than its side is long, a side that isn't one of the four, a door of another shape or no door; and at `steps[n].inside.<key>` for a key it doesn't know. Its inside may be a map of its own, `"map": "inn"` in it (map build 5), which the building carries (`Editor::place_building` takes the map's name).
- `entrance` (beside the steps, not one of them): where the plan's map is come into from another, `{ "at": [x, y], "side": "south" }`, for an inside's plan (map build 5), read by the map document's own `read_entrance` and refused at `entrance` where the map would refuse it.

`plan::lay_out(text)` turns a plan into a map, or returns every problem in it at its path (`steps[4].at`). `plan::picture(map, scale)` draws a map small, each ground in a colour its name suggests, things over it and a pale edge round each named place. A building with an inside is drawn as its floor (the colour of a ground called floor) with a dark line, in a solid thing's colour, along each walled edge of its outline, and a gap where its door is, so it reads differently from a solid block. `plan::sheet(pictures, across, gap)` sets several side by side.

**`cargo run -p engine-map-editor --bin map-plan -- <out folder> <plan.json>...`** lays each plan out and writes `<name>.map.json`, `<name>.png` and one `sheet.png` of them all, for the owner to choose from.

**The four insides** (Nov 15, map build 5; `examples/minds-village/map/insides/`): the brief (`brief.md`, the assistant's draft) and one plan each for the inn, the farmhouse, the almshouse and the forge, kept by the owner (Nov 16) and saved as `<name>.map.json` beside their plans. Their places are named apart from their buildings (the taproom, the kitchen, the hall, the workshop), since a place and a thing can't share a name (mine). Their buildings have their doors and their maps in plan A and the kept village map since map build 8's first part.

**The village's doors** (Nov 15, map build 5): each house and stall in both plans has `"inside": { "door": [side, 1] }`, its door in the middle of the side whose outside cell is open ground nearest a path, the cobbles or the bridge on foot (mine, worked out by a script from the laid-out maps; 6 face south, 6 north, 4 east and 1 west in candidate A). The kept map was laid out again from plan A. The inn, the farmhouse, the almshouse and the forge stay solid until their insides come as maps of their own.

**The showcase village's brief and candidates** are in `examples/minds-village/map/`: `brief.md` (drafted by the assistant from the showcase's present nine places and roads, for the owner to change), and `plans/village-a.json` and `plans/village-b.json`. A has the places spread across the map; B is A drawn three quarters of the way in toward the middle, so walks are shorter. **The owner kept A on Nov 15** (`DECISIONS.md`, "the showcase village's map is candidate A"): it is `examples/minds-village/map/village.map.json`, which the showcase will load and the editor will paint on.

**Mine, not asked (say if any should be otherwise):**
- **A plan is the assistant's working file, and the map is what it lays out.** The owner chose a written brief over a rule-based generator; a plan is how the assistant turns the brief into cells without a generator choosing for it. Every rectangle, line and patch in a plan is one the assistant placed.
- **The ragged edge of a patch** is two sine waves round the oval, by the engine's own sine so it comes out the same on every machine.
- **Colours in the small pictures** go by a ground's name (grass green, water blue, a path tan) and otherwise by its place in the list. They are not the village's art.
- **A building's walls in the small pictures** are a quarter of a cell's pixels thick, rounded down and at least one, drawn just inside its outline; its floor is the colour a ground called floor gets, whatever ground lies under it.
- **The plan reads an inside with the map document's own reader** (`engine_map::read_inside`) and checks its door with the map's own `Door::off_side`, so its refusals are the map document's; a test checks each against `Map::parse`. (First written with a copy of those rules, when the reader was private; made one at review.)
- **The status names a building with an inside as ", inside", and its door cell as ", door south".** A loose thing listed before a building on the same cell is named instead, as before.

## Not built

- **Typing a name.** A new place is `place_N` and a thing `kind_N`; a name is changed in the map's file. The engine's UI has a text field, which the panel does not use yet.
- **Doors and insides in the program** (map build 5): the Thing tool can't make a building with an inside or move its door, and the window draws one as a solid brown rectangle. Plans, the small pictures and the status line know them.
- **The far zoom has not been measured.** Zoomed all the way out the whole 256 by 192 map is tens of thousands of sprites.
- **Art.** Until the village's art exists the program draws plain coloured squares.

**Not run:** the `map-editor` binary in a real window. It builds, and its program is tested through `App` and rendered offscreen; nobody has yet clicked in it.

## Tests

Native, Nov 15, all 41 passing (five more since insides; each failed before its code: the editor's did not build, and the plans' and the status's map were refused, "inside" being a key a thing didn't have). `tests/editor.rs`, 11 (the eleventh: a building with an inside put down with its door, named or not, refused in another building and for a door off its side, and undone): the brush at each size and at the map's edge; a fill stopped by a wall of water and by corners; named places added and marked; things put down, named, moved and taken away; strokes undone and done again, and forgotten after a new stroke; saving; a region copied with its ground, places and the things inside it, pasted elsewhere and at the edge; layers hidden and shown; the view's scrolling, zooming and cell under a point, and the cells in view; and the minimap's size, frame and click.

`tests/plan.rs`, 15 since insides on maps of their own (a plan's entrance, and a building's inside on a map of its own carried through; each failed before its code); `tests/plan.rs`, 13 (three more: a thing with an inside, its door cell, walls and door, written and read back; eight problems in an inside, each at the step's path and each refused by a map's document at the same place; and a building with an inside drawn small, its floor, each wall on its outer edge only, and the gap at its door): a plan of only its fill; a rectangle and what falls off the map; a band through its points and a dab; a ragged patch the same for the same seed; later steps over earlier; named places and things; a thing given its own name; eight problems in one plan each at its path; a map drawn small; and a sheet of three.

`tests/village_plans.rs`, 7 since the kept insides (the seventh: each kept inside is its plan as laid out); 6 since the four insides (the sixth: each inside's plan lays out, its one named place its own and over all its floor, its entrance on its edge facing the way its building's door will, and all its floor walked to from it; it did not build before the plans existed); `tests/village_plans.rs`, 5, on the showcase village's two candidates and the kept map (the fifth since insides, Nov 15: the fifteen houses, the bakery and the grocer have an inside and the inn, farmhouse, almshouse and forge don't, and every inside's floor is walked into by its door from the green; the walking helper now honours thin walls; it failed before the plans had doors): the kept map is candidate A as laid out (until it is first painted on); each is 256 by 192 with the nine places, the nine things the minds know by name and fifteen houses; every thing and every place can be walked to from the farmhouse; and with the ford and the bridge both shut the east bank can't be reached, while either alone is a way across.

`tests/app.rs`, 13 (the twelfth: the status says "can't be seen through" of trees under the pointer; the thirteenth: it says ", inside" in a building with an inside and ", door south" on its door cell, and nothing more of a house without one), the program driven by pointer moves, presses, the wheel and keys, with the recording render backend: what a small map shows as it opens (a sprite a cell, the tint, the house, the grid, a button for everything, the status); a click and a held drag painting, undone as one; the brush by its keys and buttons; the fill tool; marking a place and adding one; a thing put down, dragged and erased; a region selected, copied and pasted at the pointer, and not from the panel; undo, redo and save from keys and buttons; dragging with the right button and zooming with the wheel, and not over the panel; a click on the minimap; and each layer hidden and shown, with the grid left off when zoomed far out.

They did not build before the code existed, except `tests/app.rs`: the program was written first and its tests second, and two faults found while writing the tests (a drag that jumped on the step the button went down, and Paste pasting under the panel) were fixed before the first run.

