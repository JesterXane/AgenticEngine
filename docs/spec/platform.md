# Platform (`engine/platform`, crate `engine-platform`)

Layer 1 of the architecture in `SPEC.md`: fixed-step loop, input, storage and size fitting, all headless. The window host that drives them, with winit and gilrs, is the separate `engine-host` crate (`docs/spec/host.md`).

## Timing (`timing`)

**Decided** (Oct 30): Phase 1 step 5.

- **`FixedStep::new(rate_hz, max_frame_ns, max_steps)`:**
    - The simulation steps by `dt() = 1 / rate_hz` seconds.
    - `advance(elapsed_ns)` returns `Frame { steps, alpha }`: run `steps` steps, then draw `alpha` (in [0, 1)) of the way toward the next step.
- **Integer time:** the accumulator holds `elapsed_ns × rate_hz` and takes one step per 1e9, which is exact for whole-number rates. An hour of 60 Hz frames gives exactly 216,000 steps; Meat Grinder's f64 version needed a 1e-9 fudge.
- **Stalls:**
    - Each frame's time is clamped to `max_frame_ns`, and the excess is dropped (Meat Grinder used 0.25 s).
    - At most `max_steps` steps run per frame. Extra whole steps are dropped; the fraction of a step is kept.
- **Elapsed time** is a u64: the host saturates a clock that goes backward to 0.
- **`FpsCounter::new(sample_ns)`:** `tick(elapsed_ns)` counts frames. `value()` is the last completed window's rate, rounded half up, and reads 0 until the first window ends (Meat Grinder's behavior).

- **`Clock`** (`now_ns()`): the host passes a real clock; tests pass the test kit's `FakeClock`.
- **`WallClock`** (`unix_ms()`, track G M14): wall time for records such as when a slot was saved; it can jump, so nothing ordered or replayed reads it. The host's is `HostWallClock`; tests pass the test kit's `FakeWallClock`.
- **`Pacer::new(FixedStep)`** (Phase 1 step 8): `frame(now_ns)` steps by the time since the previous frame. The first frame, and the first after `resume()`, step by nothing, so time spent paused is never caught up. While paused (`pause()`), frames run no steps and keep the draw fraction. A clock going backward counts as no time.

Tests: `tests/timing.rs`, which includes Meat Grinder's `tests/loop.test.js` cases converted to nanoseconds; `tests/pacer.rs`.

## Input (`input`)

**Decided** (Oct 30): Phase 1 step 6 (`DECISIONS.md`, "Input action map").

- **Engine-owned types:**
    - `Key`: the 154 W3C KeyboardEvent `code` values of sections 3.1 to 3.6, with `code()` and `from_code()` for data files.
    - `PadButton`: the W3C Standard Gamepad's 17 buttons, named by position. `PadAxis`, `Stick` and `PadSlot` (`Any` or `Index(n)`).
    - `MouseButton` and `PointerKind`.
    - The window host (step 8) translates winit, gilrs and Steam Input into these types.
- **`ActionMap<A>`**, for a game's own action enum:
    - `bind_button` takes a `Button` (a key, a mouse or pen button, touch, or a pad button).
    - `bind_axis` takes an `AxisSource`: a key pair, or a pad axis with a dead zone.
    - `bind_stick` takes a `StickSource`: four keys, or a pad stick with a dead zone.
    - `handle(InputEvent)` applies one host event; `take_step()` returns an `InputFrame`.
- **Buttons** follow Meat Grinder's rules:
    - An action is held while any bound source is held.
    - Every new source press counts, and auto-repeat doesn't, even after focus loss.
    - Releases are counted.
    - Focus loss releases everything, removes touches, and zeroes pad axes.
    - A pad disconnect releases that pad's buttons and axes.
- **Axes and sticks:**
    - The largest-magnitude source wins, and opposite keys cancel.
    - Diagonals of key sticks are scaled to length 1.
    - Pads use Sutphin's scaled radial dead zone (`dead_zone_2d`, `dead_zone_1d`), with a per-binding dead zone in [0, 1) (default `DEFAULT_DEAD_ZONE` = 0.25) and the output clamped to length 1.
- **Pointers:**
    - Positions are logical, top-left origin, y down; stick up is −1 to match.
    - A mouse pointer stays after its button lifts; a finger is removed when lifted.
    - Pointers are listed by id, and the wheel accumulates per step.
- **`InputFrame<A>`:** one per simulation step, implementing `StateHash` so replays can record it. Presses since the last step go to the first step of a frame.

- **Last device and pointer presses** (track G, M1 input; `DECISIONS.md`, "Track G wave 1, the builders' questions", Nov 9):
    - `InputFrame::last_device()`: `Device::{Keyboard, Mouse, Pen, Touch, Gamepad}` of the latest key or pad press, pointer move or press, wheel turn, or pad stick pushed past `DEFAULT_DEAD_ZONE`; releases don't count. It stays until another device is used; `None` until one is. For button prompts.
    - `InputFrame::pointer_presses()`: each pointer button pressed or released during the step, in order, with where (`PointerPress`), so a tap shorter than one step still shows. A pointer gone without lifting lists no release.
    - Both are in the frame's `StateHash`, so the 600-step golden is re-recorded on its next run.

Tests: `tests/input.rs` ports Meat Grinder's `tests/input.test.js` button cases, and covers axes, dead zones, pointers, gamepads, and a 600-step golden.

## Virtual sources and deltas (`input`, track G M2)

**Decided** (Nov 9): `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13" (virtual sources at event time, with the logic in engine-platform and the drawing in engine-ui; a delta action kind shared with mouse look). Design: `docs/design/g-controls-fpview.md`, M2-Q1 and M2-Q4. Written test-first; first run 2026-11-12, natively and as Wasm in Node: all pass (the 600-step golden recorded then).

Step 1 of the design's plan:
- **Virtual sources:** `Button::Virtual(id)` and `StickSource::Virtual(id)`, driven by `InputEvent::VirtualDown { id }`, `VirtualUp { id }` and `VirtualStick { id, x, y }`.
    - A virtual button counts presses, holds and releases like a key, so it also works inside `AxisSource::Keys` and `StickSource::Keys`.
    - A virtual stick keeps its value until the next event. The largest stick still wins across virtual, pad and key sources.
- **Deltas:** a fourth action kind. `bind_delta(action, DeltaSource)` with `DeltaSource::Virtual(id)` (`InputEvent::VirtualDelta { id, dx, dy }`) or `DeltaSource::MouseMotion` (`InputEvent::MouseMotion { dx, dy }`). `InputFrame::delta(action)` is the step's motion in logical pixels: an action's sources add together, and the total restarts each step, like the wheel.
- **Focus loss** releases virtual buttons and zeroes virtual sticks.
- **Hash:** `InputFrame` hashes its deltas and taps, so the 600-step input golden moves. That golden was already a placeholder waiting for its first run since M1's change, and its script now also feeds virtual sources.

Mine, not asked:
- **Taps:** `InputEvent::VirtualTap { id, x, y }` becomes `InputFrame::taps()` (`Tap { id, x, y }`, in order, each step's own), so the decided "tap event with its position" is in the frame that replays hash.
- **`InputEvent::DeviceUsed { device }`** sets the last device. Virtual events name no device themselves; whatever feeds them says which device it was. On-screen controls send it for the fingers they claim, whose pointer events never reach the map.
- **`MouseMotion`** counts as using the mouse. Nothing sends it yet: the host's pointer lock is M5 step 5.
- **Clamping:** a virtual stick longer than 1 is scaled to length 1. A stick value or a delta that isn't finite is dropped.
- **Focus loss also drops the step's pending deltas,** so motion from before a pause isn't played on return. (The wheel is not dropped, as before.)
- **A delta source bound twice** to one action counts once.

Tests: `tests/input.rs`, the cases from `virtual_presses_count_like_keys` on. First run 2026-11-12, natively and as Wasm in Node: all pass once the 600-step golden was recorded (`0x628a6d3d84950718`, the same on both builds).

## Text input (`input`, track G)

**Decided** (2026-11-15): `DECISIONS.md`, "Track G, text input": an engine step adds text input for any game, typed characters and input-method composition natively from winit, and on the web a hidden input so a phone shows its own keyboard; the game's own rules (such as harvest-1621's name rules) stay in the game. The host's half is in `docs/spec/host.md` ("Text input"), the text field in `docs/spec/ui.md`.

Step 1, the events and the frame:
- **`InputEvent::Text { ch }`:** a character typed, or committed by the input method. Control characters (`char::is_control`, such as Enter's carriage return, Tab, and the characters some systems give Backspace and Delete) are dropped by the map.
- **`InputEvent::Edit { edit: TextEdit }`:** an editing key: `Backspace`, `Delete`, `Left`, `Right`, `Home`, `End`.
- **The composition** (what the input method is composing, not yet typed) arrives as `ComposeClear`, then a `ComposeChar { ch }` per character, then `ComposeCaret { start, end }` (in characters) if it shows a caret, each time it changes. That keeps `InputEvent` `Copy`, which games rely on (harvest-1621's `map.handle(event); match event`).
- **`InputFrame::text()`:** the step's `TextInput::Char(ch)` and `TextInput::Edit(edit)`, in order, each step its own (like taps).
- **`InputFrame::composition()`:** a `Composition { text, caret }` at the end of the step, empty when nothing is being composed. It stays until it changes, like a stick's value.
- **Replays:** both are in the frame's `StateHash`, so a typed name replays to the same hashes.
- **`TextArea { x, y, width, height }`** (step 2): where a field being edited is, in logical pixels, which a game gives the host while it wants text (`Game::text_input`).

Mine, not asked:
- **Text presses no button and names no device,** so typing on a phone's keyboard never reads as a hardware keyboard (on-screen controls hide by the last device) and never triggers a bound action. Keeping the game's keys out of a text field is the host's (`docs/spec/host.md`).
- **Committed text ends the composition,** with or without a `ComposeClear` first (winit's `Ime::Commit` "clears the preedit", winit-core 0.31.0-beta.4 `src/event.rs`).
- **A composition caret** is put in order and held within the composition's length.
- **Focus loss** ends the composition; text already typed in the step stays in its frame.
- **Hashing only when there is text:** a frame with no text and no composition hashes exactly as before, so the 600-step input golden, the touch goldens and every game's replay goldens hold. A frame with either adds them after the taps.

Tests: `tests/input.rs`, the cases from `typed_characters_and_edits_are_listed_in_order_for_their_step` on (written first). Run 2026-11-15, natively (72 of 72) and as Wasm in Node (70 of 70): all pass, the 600-step golden unchanged.

## On-screen controls (`input::touch`, track G M2)

**Decided** (Nov 9): the same row and design (M2-Q1 to Q6): fingers belong first to the UI, then the controls, the look zone, then the world; a floating stick by default; drag to look; named layouts as Rust values; sizes in points. Written test-first; first run 2026-11-12, natively and as Wasm in Node: all pass (the two goldens recorded then).

Step 2 of the design's plan: `TouchControls`, a filter between the host's events and the `ActionMap`.
- **Use:** `TouchControls::new(TouchConfig)`, `set_view(view, safe)` (or `set_viewport`), `add_layout(name, TouchLayout)` and `set_layout(name)`.
    - Every host event goes through `handle(event, &mut out)` (or `feed(event, &mut map)`), and what the map should hear comes out.
    - The game calls `step()` once per fixed step.
    - With no layout, every event passes unchanged.
- **Layouts:** a `TouchLayout` lists `Control::Button(ButtonSpec)`, `Control::Stick(StickSpec)` and `Control::Look(LookSpec)`. Each carries the virtual id the game binds (`Button::Virtual`, `StickSource::Virtual`, `DeltaSource::Virtual`), so the game's bindings and remap screen cover touch too.
    - A `Place { anchor, offset }` puts a button or a stick's resting base on the view's **safe rectangle**, with the offset and all sizes in **points**.
    - A `Span` (fractions of the **whole view**) says where a floating stick or a look zone takes fingers.
- **Who gets a new finger:** a reserved area (`set_reserved`, the UI's), then buttons, then sticks, then look zones, each in layout order; else the world. It stays with what it landed on until it lifts.
- **Claimed fingers never reach the map:** they are not in `pointers()` or `pointer_presses()` and never match `Button::Touch`. The map gets `DeviceUsed { Touch }` for their landings and moves, so `last_device` is still Touch.
- **Buttons** press on touch-down and release on lift, wherever the finger has slid. `Hold::Toggle`: one touch on, the next off. `slide_on` (off by default): the button is also pressed by a finger sliding over it, for as long as it is over it. Two fingers on one button are one press, held until both lift.
- **Sticks:** `StickMode::Floating` (the default constructor; the base appears where the thumb lands in the zone), `Fixed` (a touch inside the radius, measured from the base's centre) or `Following` (the base is dragged along past the radius). The value is the offset over the radius through `dead_zone_2d`, sent only when it changes. One thumb per stick.
- **Look zones:** each move is a `VirtualDelta` in logical pixels. A touch that lifts within `tap_seconds` without straying more than `tap_slop` points is also a `VirtualTap`.
- **Cancelled fingers** (`PointerGone` without a lift) release what they held, without a tap. **Focus loss** releases everything, toggles included, and fingers still down do nothing more until they lift.
- **`area(index)`** gives a control's place in logical pixels, and **`claim(finger)`** what a finger belongs to (`Claim`).

Accepted as built by the owner on 2026-11-11 (`DECISIONS.md`, "Track G, M2 on-screen controls as built"), to be revisited on a phone:
- **A layout switch mid-touch:** a finger keeps its control if the new layout has one of the same kind and id (a held stick stays held through "walk" to "aim"). Otherwise what it held is released and the finger does nothing more until it lifts. A toggle left on is released if the new layout has no such toggle.
- **Which fingers slide onto a `slide_on` button:** a button's finger and the world's finger. A stick's thumb, a look finger and the UI's finger never do.
- **Defaults:** tap time 0.3 s (`TouchConfig::TAP_SECONDS`), tap slop 10 points (`TAP_SLOP`), stick dead zone 0.25 of the radius (`DEFAULT_DEAD_ZONE`, the pads' value). No source was opened for the tap values: not confirmed against any platform's own.
- **What the UI reserves** is listed in `docs/spec/ui.md`.

Mine, not asked:
- **Buttons before sticks before look zones,** whatever their order in the layout; within a kind, the earlier one wins an overlap.
- **Hit shapes:** a button is its rectangle (edges as in M1: left and top in, right and bottom out); a fixed stick is a circle of its radius.
- **A floating base** is exactly where the thumb landed, even at the view's edge.
- **Look motion starts at once,** with no dead zone, so a tap can turn the view by up to the tap slop.
- **A tap is reported where the finger landed,** when it lifts. Taps come only from look zones.
- **Tap time counts fixed steps** (`step()` calls) since landing, so a tap replays the same. The limit is `tap_seconds` rounded to whole steps.
- **Mice and pens pass through:** only fingers are claimed.
- **Releases from a layout switch** wait inside the controls and go out ahead of the next event, or on `flush`.
- **`set_point` and `set_scale`:** a value that isn't above 0 and finite counts as 1. A layout with a stick radius or a button size that isn't above 0, or a dead zone outside [0, 1), panics.
- **A `PointerGone` after a claimed finger's lift** passes through (the host reports a lift as up, then gone); the map ignores it.
- **A claim tells the map the pointer is gone** (found Nov 11 while writing the host's lost-touch test): the host reports a touch entering as a move before its press, so the map already had the pointer. Without this a claimed finger stayed in `pointers()` at the place it entered, for good if the touch was then cancelled.

Step 4 of the design's plan, hiding (M2-Q8: by last device, fading at rest, and by game context):
- **By last device:** the controls are hidden while the last device used is a gamepad, the keyboard or a mouse (`hidden()`, `last_device()`), and return with the next touch. Hidden controls still claim fingers, so the touch that brings them back also acts.
- **At rest:** a stick nobody holds, and buttons once no finger has been on the screen for `idle_seconds`, are drawn at `rest_opacity`; a held stick and buttons in use are at full.
- **By game context:** `set_enabled(false)` turns the whole set off: everything held is released, nothing is claimed (fingers go to the UI or the world) and the controls fade out, keeping their layout. `set_enabled(true)` brings them back. Named layouts change which controls there are.
- **Fades** move in `step()`, by whole fixed steps, and `drawn()` reports each control's opacity (the whole set's `visibility()` times the control's own level).
- **`StateHash`** for `TouchControls`: the layout's name, the switch, the last device, the fades, the view and scales, every finger and what it holds, pressed buttons, toggles and held sticks.

Accepted as built by the owner on 2026-11-11 (`DECISIONS.md`, "Track G, M2 on-screen controls as built"), to be revisited on a phone:
- **`Fade` defaults:** `rest_opacity` 0.5, `idle_seconds` 3, `fade_seconds` 0.25 (`Fade::DEFAULT`), all game settings in `TouchConfig::fade`. No source gives numbers; Apple's guideline says only that a resting thumbstick fades (design M2.2).
- **Before any input** the controls are shown.
- **A pen** neither hides the controls nor is claimed by them: the decision lists gamepad, keyboard and mouse.
- **The game's switch is the whole set.** Turning single controls on and off by state is done with another named layout.

Mine, not asked (hiding):
- **Fades are linear** and take `fade_seconds` from nothing to full, rounded to whole steps; 0 switches at once. Showing fades in the same way as hiding fades out.
- **"Idle" means no finger down anywhere,** claimed or not; any finger landing or moving restarts it, a tap shorter than a step included.
- **The controls track the last device themselves** from the events passed through them, with the map's own rules (a release or a drifting pad stick is no use).
- **A stick kept across a layout switch** keeps its opacity.

Step 5 of the design's plan, sizes in points (M2-Q9: points with a 44 pt floor, times M1's UI scale):
- **The mapping:** `Viewport::point` is how many logical pixels a point is (see "Size fit"), and `TouchControls::set_viewport` takes it along with the view and its safe rectangle. So a 44 point button covers 44 points of screen at any fit and any logical size.
- **The floors** (**Decided** 2026-11-11, `DECISIONS.md`, "Track G, M2 on-screen controls as built": the 44 pt floor holds after the UI scale too, and occasional controls get a 28 pt floor): `MIN_FREQUENT_POINTS` is 44 and `MIN_OCCASIONAL_POINTS` is 28. Buttons and sticks are frequent unless marked `.occasional()`.
    - **As written:** `TouchLayout::too_small()` lists the controls under their floor either way (a stick's size is its diameter), each with the floor it is under, and `add_layout` refuses a layout that has any, with a panic that names them.
    - **As drawn and hit:** a control's size is its written size times the player's size factor times the UI scale, held up so it is never under its floor in points. At UI scale 0.75 a 44 point control stays 44 points; an 80 point one becomes 60. Offsets still follow the UI scale.

Mine, not asked (the floors after the UI scale):
- **The floor holds the size, not the player's choice:** a size factor the floor overrides is kept as the player set it, and shows again at a larger UI scale.
- **A stick's radius is held with its box,** so what is drawn, what is hit and how far the knob travels stay the same thing.

Mine, not asked (points):
- **Refusing is a panic in `add_layout`,** like its other checks of a layout's values; `too_small()` lets a tool or a test ask first.
- **`set_viewport` replaces a point set by hand** with the viewport's.

Step 6 of the design's plan, the player's own layout (M2-Q7: move, resize, opacity, a left-handed mirror, reset; saved as bytes the game stores). The logic is here; the edit screen is `engine_ui::touch` (`docs/spec/ui.md`).
- **`TouchPrefs`:** a mirror flag, the whole set's opacity, and per control a move in points and a size factor. `to_bytes` and `from_bytes` are what the game stores, as with `UiSettings`; `from_bytes` refuses anything else and clamps values out of range.
- **`TouchControls::set_prefs`, `prefs`, `reset_prefs`:** the prefs change where controls are drawn and where they are hit, both at once.
- **`move_control(index, dx, dy)`** moves a button or a stick's resting place by logical pixels on screen, and **`resize_control(index, scale)`** sets its size factor (a stick's radius with it).
- **The mirror** swaps left and right: anchors, offsets, and the zones of sticks and look zones.
- **`set_editing(true)`** is for the edit screen: everything held is released, nothing is claimed, and every control is drawn in full. **`control_at(point)`** finds the button or stick under a point.

Accepted as built by the owner on 2026-11-11 (`DECISIONS.md`, "Track G, M2 on-screen controls as built"), to be revisited on a phone:
- **A control's changes follow it into every layout:** prefs are kept by kind and virtual id, not per layout, so a stick moved in "walk" is moved in "aim" too.
- **Ranges:** size factor 0.5 to 2 (`TouchPrefs::SCALE`), opacity 0.25 to 1 (`TouchPrefs::OPACITY`, never invisible).
- **The floors hold against the player's resizing:** a control can't be made smaller than its floor (44 points, or 28 for an occasional one) as written, and a saved size below that is held at it. The floors also hold after the UI scale (step 5).

Mine, not asked (prefs):
- **A moved control's box stays inside the whole view** (not just the safe rectangle).
- **A resized control grows about its anchor point.**
- **Moves are stored unmirrored,** so a mirrored control dragged right moves right, and un-mirroring puts everything back.
- **The bytes** are text: a `touch-prefs 1 <mirror> <opacity>` line, then a `<stick|button> <id> <dx> <dy> <scale>` line per changed control. Another version number is refused.
- **Prefs are settings, not state:** `StateHash` doesn't cover them, as it doesn't cover layouts.
- **Look zones** can't be moved or resized; they mirror.

**The host's half** (built Nov 11 after the owner's answers, `docs/spec/host.md`): `Game::input` passes every event through the game's controls, the runner flushes them before each step, and the window's scale factor reaches `Viewport::point`. The example pages set `touch-action: none` on the canvas.

Tests: `tests/touch.rs` (logic through the `ActionMap`'s frames; what is drawn; hiding and fading; and two 600-step goldens, `golden_hash_of_a_scripted_two_thumb_session` and `golden_hash_of_hiding_and_fading`, recorded on their first run, 2026-11-12, the same natively and as Wasm in Node; points and the 44 point check; the player's prefs, their bytes and editing). First run 2026-11-12, natively and as Wasm in Node: all pass.

## Saves (`storage`)

**Decided** (Oct 30): Phase 1 step 7 (`DECISIONS.md`, "Saves").

- **`SaveStore::open(backend, namespace, version, migrations)`:**
    - One game namespace of keys mapped to raw bytes: `get`, `set`, `remove`, `keys`.
    - Changes are written only by `flush()`. A failed flush keeps the changes for the next one.
    - `migrations[i]` upgrades version `i + 1` to `i + 2`.
- **Opening never fails.** The `Opened` result says what was found:
    - `New`, `Loaded`, or `Migrated { from }` (the upgrade is saved on the next flush).
    - `Newer { found }` or `MigrationFailed`: the store is empty and read-only, so the save is never overwritten.
    - `Corrupt`: the file is set aside as `<namespace>.corrupt-<n>.save` and the store starts fresh. If it can't be set aside, the store is read-only.
    - `Unavailable`: storage can't be read; the store is empty and keeps trying on each flush.
    - A save claiming version 0, or naming another namespace, counts as corrupt.
- **Export and import:** `export()` is the save text. `import(text)` replaces every value, migrating older backups; rejected or newer text changes nothing.
- **Text format** (`text`): `agentic-save 2 <namespace> <version>`, then sorted `key<TAB>base64` lines, then `checksum <16 hex digits>`.
    - Format 2 (track G, M14, Nov 9): the checksum is the XXH3-64 of every line before it, each ending in `\n` (so `\r\n` still reads). A save cut short, altered, or with text after its checksum is rejected (corrupt). Format 1, the same without the checksum line, still reads; saves are always written as format 2.
    - Keys escape `\`, `\t`, `\n` and `\r`; `\r\n` is accepted.
    - Namespaces use ASCII letters, digits, `.`, `_` and `-`, and don't start with `.`.
    - `base64` follows RFC 4648 with the standard alphabet and padding, and decodes strictly.
- **The last good copy** (track G, M14): `SaveStore::open_keeping_last_good` writes the save being replaced to `<namespace>.last-good` before each new one. An unreadable save is set aside as usual and the last good copy loads instead (`Opened::Recovered`, saved again on the next flush; read-only if the bad save couldn't be set aside). A write failing midway leaves the old save.
- **`Backend`:** `load`, `store`, `set_aside`, plus `list` (every namespace saved, sorted, without set-aside `<namespace>.corrupt-<n>` copies, `is_set_aside`) and `remove` (nothing saved is not an error). A `&mut` backend is a backend, so several stores take turns with one.
- **`FileBackend::new(dir)`** (native only): `<namespace>.save`, replaced by writing a temp file, syncing it, then renaming. Whether that rename is atomic on Windows is not confirmed. The browser's localStorage backend is in `engine-host` (`docs/spec/host.md`).

Tests: `tests/save_text.rs` (RFC 4648 vectors, format), `tests/save_store.rs`, `tests/file_backend.rs`.

## Save slots (`storage::slots`)

**Decided** (Nov 9): track G, M14 (`DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading ..."; design `docs/design/g-ui-saves-loading.md`, M14-Q1 to Q8). Written test-first; first run 2026-11-13 (see Tests below). The builder's details (namespaces, metadata keys, save order, roll order) were accepted as built (Nov 9, "Track G wave 1, the builders' questions").
- **`Slots::new(backend, SlotConfig { game, manual, auto, version, migrations, build }, wall_clock)`:** the counts are the game's. Slots are `Slot::Manual(n)` and `Slot::Auto(n)` from 1.
- **Namespaces:** `<game>.slot-<n>` or `<game>.auto-<n>` for the data, plus `<namespace>.meta`; each keeps its last good copy and is written in format 2. Data is written before metadata, and deleted after it, so a listed slot always has its data.
- **Metadata:** saved-at (Unix ms from the wall clock), playtime (ms, from the game), build, save version, a save order (`sequence`), the game's own bytes, and an optional thumbnail (`None` by default). Stored as text values (decimal numbers).
- **`list()`** reads metadata only and never writes: `Empty`, `Saved(meta)`, `Damaged` (neither the metadata nor its last good copy reads) or `Newer` (a newer game's; never overwritten).
- **`load(slot)`** gives the values (`Opened::Recovered` from the last good copy where needed); **`save(slot, values, info)`** replaces every value; **`delete(slot)`**.
- **Auto saves roll:** `next_auto()` picks an empty auto slot, then a damaged one, then the oldest by save order (not the wall clock, which the player can change). The game marks one in its step (`mark_auto_save`) and the host's `Game::after_present` writes it (`flush_pending`); a failed write keeps the mark.
- **`bytes()`:** every slot's text with metadata and copies, for the web's "all slots under 1 MiB, measured first". `over_budget(WEB_BUDGET)` (1 MiB, 1,048,576 bytes) gives the total when it is over, for the game to report; saves over it are still written (Decided Nov 9, "Track G wave 1, the builders' questions").

The slot screen is `engine_ui::slot_screen` (`docs/spec/ui.md`).

Tests: `tests/save_slots.rs`; first run 2026-11-13, natively and as Wasm in Node: 24 of 24 pass. `tests/save_store.rs` (31, 29 in Wasm, which has no `should_panic`), `tests/save_text.rs` (13) and `tests/file_backend.rs` (11, native only), which M14 changed, pass the same day. The itch.io embed device test (`docs/device-tests/itch-storage/`) is prepared but not run (it needs the owner's iPhone); export/import and `persist()` come after it. **Owed:** a test that an ECS `World::save()` fits a slot round trip (none exists yet; M14 slots store bytes, so it should).

## Size fit (`viewport`)

**Decided** (Oct 30): Phase 1 step 8 (`DECISIONS.md`, "Window host").

- **`fit(Fit, surface_width, surface_height)`** takes the surface (the whole window or canvas) in device pixels and returns a `Viewport`. Each game picks a `Fit`:
    - `Fixed { width, height, max_scale }`: a fixed logical size, with the aspect kept by bars (Meat Grinder's `src/display.js`).
    - `FixedHeight { height, min_aspect, max_aspect, max_scale }`: the width follows the surface's aspect, between the limits; past them, bars appear.
    - `Integer { width, height, fill }` (3b-C step 1, `DECISIONS.md`, "3b-C step 1"): pixel art. The largest whole scale `k` at which the logical size fits; display and render scale are both `k`, with no cap, so each logical pixel is a whole `k`×`k` block.
        - `IntegerFill::Bars` keeps the logical size and letterboxes the rest. For example, 320×180 in 1920×1200 is 6×, drawn 1920×1080 with 60 px bars.
        - `IntegerFill::Expand` grows the view by whole logical pixels to cover the surface, so 320×180 in 1920×1200 becomes a 320×200 view. Less than one scale step of bars remains on each axis.
        - A surface smaller than the logical size has no whole scale. It is fitted as `Fixed` with `max_scale` 1.
- **`Viewport`:** the logical `width` and `height`; `rect`, where the view is drawn (centered, with an odd leftover pixel after the image); `display_scale`, device pixels per logical pixel on screen.
- **Render size:** `render_scale` is the display scale capped at `max_scale`, so the render is crisp at the device pixels it covers but never larger. `render_size()` is at least 1x1. Past the cap, the render is stretched to fill `rect`, as in Meat Grinder.
- **Coordinates:** `to_logical(x, y)` maps device pixels to logical coordinates (top-left origin, y down). Points on a bar fall outside the view and are not clamped. `length_to_logical` scales lengths, such as wheel deltas. An empty surface maps everything to 0 instead of NaN.
- **Safe area** (track G, M1): `with_safe_area(surface, SafeArea)` takes the window's unobstructed insets in device pixels from the surface's edges and keeps, in `Viewport::safe` (logical `Insets`), the part reaching into the view past any bar, never more than the view. `safe_rect()` is where UI goes; art fills the view.
- **Points** (track G, M2 step 5; `DECISIONS.md`, "Track G wave 2: M2 ...", sizes in points): `with_scale_factor(scale_factor)` takes the window's scale factor (device pixels per point: the browser's `devicePixelRatio`, winit's scale factor) and keeps, in `Viewport::point`, how many logical pixels a point is: `scale_factor / display_scale`. It is 1 until the host gives a factor, and stays 1 for a factor that isn't above 0 and finite or for an empty surface. Written test-first; first run 2026-11-12 (`tests/viewport.rs`, natively and as Wasm in Node): passes. The host reads it each frame and the runner fits it (`docs/spec/host.md`, `Runner::set_scale_factor`).

Tests: `tests/viewport.rs`, including Meat Grinder's `tests/display.test.js` cases, the safe area and points.
