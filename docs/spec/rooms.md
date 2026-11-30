# Side-on rooms (`engine/rooms`, crate `engine-rooms`)

Track E (`DECISIONS.md`, 2026-11-18, "Track E, side-on rooms as data", "Track E's steps" and
"Track E step 1, the room format").

## Step 1: the room format

**Decided:**
- **The format:** TOML read with `engine_agent::doc`, in world units, y growing downward, from the room's own top-left.
- **Authoring:** rooms are hand-placed data. The plan form comes in step 6.
- **`Room::read(text)`** reads these sections:
    - `[room]`: `name` (a `kind/name`), `chapter`, `size`.
    - `[camera]`: `bounds`.
    - `[[region]]`: as `engine_core::camera::Region`.
    - `[sound]`: `music`, `ambience`.
    - `[[card]]`: picture, depth, position, scale, mirror, crop, and the pop-up fields `hinge` and `folds`.
    - `[[solid]]`, `[[ground]]` and `[tiles]`.
    - `[[entity]]`: a `kind` and `at`, every other key kept as a property (`Props`) for the game's spawner.
    - `[[trigger]]`: a box, a circle or a polygon.
    - `[[exit]]`: `to`, `edge`, `span`.
- **Errors:** every error names its line, and each item keeps its line.

**My own judgments, as built:**
- **Tile characters:** `.` empty, `#` solid, `r` and `f` the 45° rise and fall, `a` and `b` the 1-in-2 rise's low and high tiles, `c` and `d` the 1-in-2 fall's high and low.
- **Defaults:** cards default to scale 1, no mirror, no crop and no fold; solids and ground lines to layer 1; regions to priority 0.
- **Unknown sections and keys** are errors, except an entity's, whose extra keys are its properties.
- **Ground lines** must go left to right.
- **One-way and moving platforms** wait for tracks B2 and B3.

Tests: `tests/format.rs` (2): a room with every section, and the errors, each naming its line and what is wrong. Run natively and on WebAssembly in Node on 2026-11-19, all passing.

## Step 2: the lint

**Decided** (`DECISIONS.md`, 2026-11-19, "Track E step 2, the room lint"): the lint returns findings (`Finding { room, line, rule, message }`). Loading doesn't refuse a room; a game's test asserts there are none.
- **`lint_room(room, textures)`** finds:
    - solid boxes and solid tiles whose areas overlap by any amount (touching is fine; ground lines aren't counted);
    - entities outside the room;
    - cards whose picture isn't in the texture registry, the message listing near names.
- **`lint_rooms(rooms)`** finds each exit that leads to a room that isn't there, or whose room has no exit back on the opposite edge over the same span.

**My own judgments, as built:**
- **Inside the room** means the entity's `at` is within `[0, size]`.
- **Matching exits** must have equal spans.
- **Only `#` tiles count** as solid areas; slope tiles aren't whole boxes.

Tests: `tests/lint.rs` (3): a clean room; an overlap, an entity outside and missing art; matched, mismatched and missing exits. Run natively and on WebAssembly in Node on 2026-11-19, all passing.

## Step 3: the loader

**Decided** (`DECISIONS.md`, 2026-11-19, "Track E step 3, the room loader"). engine-rooms depends on engine-physics and engine-render (default features off). Each function moves what it loads by the room's offset.
- **`solids(room, offset)`** builds the physics' `Solids`: boxes, a `TileMap` (`#` solid, the slope letters as slope tiles) and ground lines.
- **`add_cards(room, scene, textures, sizes, layer_of, offset)`** adds each card as a world sprite. It returns what it placed (`Placed`).
    - The texture comes by name from the registry; its size in texels comes from the game's `sizes`; the scene layer comes from the game's `layer_of(depth)`.
    - The sprite is cropped if given, scaled, and mirrored by the transform.
    - A card with a hinge sits at the hinge, anchored there; one without sits at its corner.
    - A picture missing from either source is an error naming the line.
- **`Spawners<C>`** maps an entity kind to `fn(&mut C, &Entity, offset) -> Result`. `spawn(room, ctx, offset)` spawns in file order. A kind with no spawner, or a spawner's error, is an error naming the line.

**Two card keys** (`DECISIONS.md`, 2026-11-19, "Track E step 5, two card keys"), found moving lanternfold's room 1:
- **`layer`:** an optional whole number, the scene layer, overriding the game's depth function.
- **`size = [w, h]`:** optional; it overrides crop times scale, so a card can stretch.
- **`tint = [r, g, b, a]`:** optional, linear; white when left out.
- **`anchor = [ax, ay]`** (`DECISIONS.md`, 2026-11-19, "Track E step 5, a card's anchor"): optional, in fractions of the card. When given, the node sits at `at` with the sprite anchored there exactly; `hinge` stays the base point for folding. Without it, (hinge − at) / size can't always give an exact anchor.

**My own judgments, as built:**
- **`at` is the card's top-left;** the hinge is a point in the room.
- **The physics grid's cell** is 64.
- **Tiles go on layer 1.**

Tests: `tests/load.rs` (3): solids moved by the offset, with slope tiles and a ground line; cards as sprites (layer, texture by name, size, hinge anchor, mirror, crop, and a missing size); spawners, an unknown kind and a spawner's error. Run natively and on WebAssembly in Node on 2026-11-19, all passing.

## Step 4: chapters

**Decided** (`DECISIONS.md`, 2026-11-19, "Track E step 4, chapters"):
- **`Chapter::read(text, read_file)`** reads `[chapter]` with `name`, `first` and `rooms` (files read through the game's `read_file`).
    - It places the first room at (0, 0) and walks matching exits to place the rest (right: beside; left: before; bottom: below; top: above).
    - A room placed two ways, a room no exit reaches, or a missing file is an error.
- **`chapter_solids(chapter)`** builds one `Solids` for the chapter:
    - every room's boxes and ground lines, offset into place;
    - solid tiles as boxes, each row's run merged;
    - slope tiles as two-point ground lines along their top edge.
- **`camera(chapter)`** gives the union of the rooms' camera bounds (a room's size where it gives none), and every room's regions, offset into place.
- **Loading whole:** the whole chapter is loaded at once, by the owner's choice. Cards and entities are loaded per room with E3's functions, at each room's offset.

**My own judgment, as built:** an exit to a room not in the chapter is skipped when placing (the lint reports it).

Tests: `tests/chapter.rs` (3): placement by exits, with an unreached room and a missing file refused; one `Solids` with tiles as boxes and a slope as a line; the camera's union and an offset region. Run natively and on WebAssembly in Node on 2026-11-19, all passing.

## Step 5: lanternfold's room 1 as data

**Decided** (`DECISIONS.md`, 2026-11-19, "Track E step 5, lanternfold's room 1 as data", "two card keys" and "a card's anchor"). lanternfold commits, in order:
- **b48f845:** room 1's WARP pixel golden, recorded before anything moved.
- **415a053:** the backdrop as placements.
- **02cf8ea:** `data/rooms/room-1.room.toml`, dumped once from the code and checked to read back exactly.
- **532951a and 7b15cfb:** room 1 loads from the file; the placing code is gone. 532951a by mistake held only the dump's removal; 7b15cfb holds the code.

The file holds 41 cards (each with its own `layer` and `anchor`), the walls, the ceiling and the ground line, plus entities through lanternfold's spawners: the hero's start, the beetle, and the try-out folds and door.

**The done-when holds:** the parity goldens are unchanged, and room 1's WARP picture is byte for byte the same.

**My own judgment, as built:** the ground the creatures walk on stays traced from the mound's picture, a game rule; the file's ground line is that ground rounded every 8 units.

**Known findings:** the lint, run over room 1, would report:
- the walls overlapping the ceiling;
- the try-out door starting at the ceiling, above the room's top.

Both carry over from the room as it was.

## Step 6: room plans

**Decided** (`DECISIONS.md`, 2026-11-19, "Track E step 6, room plans"); built in 8d43069 (`src/plan.rs`, `src/bin/room-plan.rs`).

A plan is the assistant's working file; the room is what it lays out. It is TOML: `[plan]` with `name`, `chapter`, `size` and `seed`, then `[[step]]`s laid in order, each one of:
- `floor = [x0, x1]`, `at`, optional `depth` (200): a solid box.
- `gap = [x0, x1]`: cuts the floors laid so far.
- `ledge = [x, y]`, `width`, optional `thick` (20): a solid box.
- `wall = x`, `from`, `to`, optional `thick` (20): a solid box.
- `slope = [[x, y], ...]`: a ground line.
- `row = [pictures]`, `depth`, `span`, `feet`, `spacing`, optional `scale` (1), `layer`, `folds`: cards every `spacing` from half a spacing in, the pictures in turn, anchored at their bottom middle on `feet`, each mirrored or not by the seed (the same for the same seed).
- `place = kind`, `at`, and any other keys as the entity's properties.
- `exit = room`, `edge`, `span`.

**What it gives:**
- `lay_out(plan)`: the room's text, or every problem at its step.
- `write_room(room)`: any room as text; it reads back the same, and writing again is a fixed point.
- `picture(room, scale)`: the room drawn small (solids, ground lines, cards as ticks shaded by depth, entities red, exits green).
- `sheet(pictures, gap)`: pictures side by side.
- **`cargo run -p engine-rooms --bin room-plan -- <out> <plan.toml>...`** writes `<name>.room.toml`, `<name>.png` and `sheet.png`, or reports every problem and writes nothing.

**Mine, not asked:** the defaults above, a row starting half a spacing in, and the picture's colours.

## Track D: areas and ways

**Decided** (`DECISIONS.md`, 2026-11-19, "Track D's crate, gates and steps" and "Track D step 2, areas and ways"). Two more tables, for the reachability checker (`docs/spec/reach.md`):
- **`[[area]]`:** `name` and `box = [x, y, w, h]`.
- **`[[way]]`:** `from` (an area), `to` (an area, or an exit as `exit:<room>`), `needs` (move names), an optional `with` (the moves already held when it is reached) and an optional `held = true` (accepted as crossed only by a held jump; track D step 3).

`Room::read` reads them, refusing a bad `to` or a bad move list at its line. `write_room` writes them back.

The lint reports a way from or to an area the room doesn't have (listing the areas it does), and a way to an exit the room doesn't have.

Tests: `tests/ways.rs`, 4.

## Still to build

- Nothing: track E is done (demo document linked in `ROADMAP.md`).

## One-way solids in room files (track B2b)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan").

- `one_way = true` on a `[[solid]]` makes it one-way (`Solid::one_way`; false by default). `write_room` writes it back.
- `=` in a tile row is a one-way solid tile.
- `solids()` and `chapter_solids()` both keep them one-way. In a chapter, `=` runs become one-way boxes.

**Mine, not asked:** the `=` character.

Tests: `tests/one_way.rs`, 4:
- read and loaded;
- written back;
- a bad value refused, naming `one_way`;
- a chapter keeps them.
