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

## Still to build

- **E2:** the lint.
- **E3:** the loader.
- **E4:** chapters.
- **E5:** lanternfold's room 1 as data.
- **E6:** the plan form.
- Then the demo.
