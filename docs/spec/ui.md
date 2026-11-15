# UI (`engine/ui`, crate `engine-ui`)

A ninth layer after rendering (track G, M1): retained screens, layout, focus and widgets, drawn in the scene's screen pass. Design questions and sources: `docs/design/g-ui-saves-loading.md` (M1-Q1 to Q14).

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading, M4 depth and M6 animation". Written test-first; first run 2026-11-13 (see Tests below).

## Screens and the step (`Ui`)

**Decided:** retained screens, an immediate-style builder for lists, run in the fixed step so menus replay.
- `Ui::new(UiConfig { theme, layer, texts }, UiSettings)`: the look, the screen-pass layer it draws from, and the text ids it may use.
- `add_screen(ScreenSpec { backdrop, wrap, default_focus })`, then `add(parent, Spec)` under `root(screen)`. `open` pushes a screen and `close` pops it; the top one takes input, and the ones below still draw.
- `step(&InputFrame, &UiBindings, &Fonts)` lays out, applies pointers and the game's bound actions (up, down, left, right, confirm, back, optional next and previous), and returns `UiEvent`s: `Activated`, `Toggled`, `SliderChanged`, `ChoiceChanged`, `FocusMoved`, `Back(screen)`.
- `set_list(list, Vec<Spec>)`: the list builder. Children whose `key` matches keep their widget (focus, hover); others are made or removed.
- `StateHash` covers mode, focus, hover, press, the stack, remembered focus, values, rects, settings and the ring.

## Layout

**Decided:** anchors, stacks and grid. The builder's details below were accepted as built (`DECISIONS.md`, "Track G wave 1, the builders' questions", Nov 9):
- `Place::At { anchor, offset }` (the widget's anchor point on the parent's) or `Place::Fill { margins }`, in free parents.
- `Arrange::Stack { axis, spacing, align, cross }` and `Arrange::Grid { columns, spacing }`; `Length::Px`, `Fit` or `Fill` (an equal share along a stack).
- `Kind::List`: a vertical scroll list; children not wholly inside aren't drawn or hit, but keys can focus them, which scrolls them in.
- Screens lay out in the viewport's safe rectangle (`Ui::set_viewport`); hidden widgets take no space.
- Text is measured with the renderer's own `text::layout` (`Fonts`), so layout is exact headless.

## Settings

**Decided:** text size 0.75 to 2.0 and UI scale 0.75 to 1.5, passed in and saved by the game. `UiSettings::new` clamps; `to_bytes` and `from_bytes` are what the game stores. UI scale multiplies every length; text sizes are also multiplied by the text size. `Ui::overflows` lists widgets whose text or box doesn't fit (the 200%-text check).
- **Mine, not asked** (2026-11-13, first test run): a text "fits" by its glyphs' advances, the same measure a fitted box is sized by. The glyph quads, which reach about 1.3 px past the advance at 16 px (half the font's 8 px distance range, plus a glyph's own overhang of about 0.1 px), are not counted, so a fitted label is never its own overflow; a word longer than the wrap width still is.

## Focus and pointers

**Decided:** automatic pad focus with overrides, a fixed tie-break, no wrap, focus remembered per screen; hover and focus separate, with a last-device mode. These details were accepted as built (Nov 9, same row) (`focus.rs`):
- A move goes to a candidate whose centre is past the current one that way; ones overlapping across come first, then the least edge gap plus twice the distance across, then the earlier in tree order.
- `Spec::neighbour(direction, Neighbour::To(id) | Stop)` overrides. `next`/`previous` follow tree order. A screen with `wrap` wraps both.
- `InputMode`: `Navigate` after a key or pad press (the first press only reveals focus), `Pointer` when the mouse moves or presses, `Touch` when a finger lands. The ring shows only in `Navigate`, gliding over `ring_steps` steps.
- Pointers act on the step's presses and releases in order (`InputFrame::pointer_presses`), so a tap or click shorter than one step still activates. A press activates on release inside; a press moving more than `drag_cancel` cancels (and drags a list); sliders follow their press; a pointer gone without lifting (a cancelled touch) cancels; the wheel scrolls the list under the mouse.
- **Held-direction repeat** (Decided Nov 9, "Track G wave 1, the builders' questions"): a game setting, `UiConfig::repeat` (`Repeat { delay, every }`, by default 0.4 s then every 0.1 s), timed by `UiConfig::step_seconds` and rounded to whole steps. A held direction repeats its focus move, slider step or choice step; a new press restarts the delay.
- **Prompts:** the game reads `InputFrame::last_device()` (keyboard, mouse, pen, touch or gamepad) to pick its button glyphs (Decided Nov 9).

## Widgets and drawing

**Decided:** the full proposed set, styled in code (`Theme`) until M15; no text entry (Nov 9; a text field was added on 2026-11-15, see "Text field" below). Panel (a group with a nine-slice background), label, image, button, toggle, slider, choice, scroll list, modal confirm (`modal::confirm`, focus on "no"), focus ring.
- `Ui::sync(&mut Scene, &Fonts)` adds or updates screen-pass nodes: nine-slices as nine unit sprites scaled by their transforms (so the scene blends them), and texts whose specs it returns in `TextChanges` for `Renderer::set_text` and `remove_text`. Each open screen draws on two layers up from the config's, the ring above the top screen.
- `loading::LoadingScreen` (track G, M16): the title, a bar and "x of y MB", or the error and a Retry button.
- `slot_screen::SlotScreen` (track G, M14): a title, a scroll list with a button per slot from `Slots::list` (worded by the game; disabled where loading or saving can't use it, and a newer game's slot never), and Back; `slot_of` maps an activated button to its slot.

## Text field (`text_field`, track G)

**Decided** (2026-11-15): `DECISIONS.md`, "Track G, text input": an M1 text field that uses the engine's text input, with focus, a caret, editing keys, a max length and a game-supplied character filter; the game's own rules (harvest-1621's name rules) stay in the game. The input it reads is engine-platform's (`docs/spec/platform.md`, "Text input"); the host's half is in `docs/spec/host.md`.

Step 3:
- **`Spec::text_field(TextFieldLook, max_len)`**, with `.text(start)` (cut to the max length) and `.filter(fn(char) -> bool)` (`CharFilter`). `Kind::TextField { text, max_len, filter, look }` is interactive, so it focuses, navigates and is listed in `pointer_areas` like a button.
- **Starting:** activating it starts editing (`UiEvent::TextStarted`), the caret at the end: a click or tap released on it, or confirm while it is focused (after the first press reveals the focus, as for any widget). `Ui::start_editing(id)` does the same from the game, with no event.
- **While editing:** each step's `InputFrame::text()` applies at the caret in order: a character goes in if the field has room and the filter takes it; Backspace, Delete, left, right, Home and End edit and move the caret (counted in characters). A step whose text changed reports `UiEvent::TextChanged` once. The field takes the step's confirm, back and sideways actions.
- **Ending** (`UiEvent::TextEnded(id, TextEnd)`), the text kept in every case: `Confirm` on the confirm action; `Back` on the back action (and the screen's `Back` isn't reported); `Away` when up, down, next or previous move focus on (they go on to move it), when a press lands outside the field, or when it is hidden, disabled, covered by another screen or loses focus. A removed field ends silently. `Ui::stop_editing()` ends it from the game.
- **Reading it:** `Ui::field_text(id)`, `Ui::editing()`, `Ui::caret()`, `Ui::composition()` (the frame's, while editing), and `Ui::set_text(id, text)`, which also sets a field's text (cut to its max length, the caret held inside it).
- **The host:** `Ui::text_input()` is the edited field's rectangle as a `TextArea`, `None` otherwise; the game returns it from `Game::text_input`, so the host types keys as text only while a field is edited.
- **Drawing:** the field's panel is its `Spec::background`; its text is drawn left-aligned in its content box in `look.text`; the caret is `look.caret` stretched to `caret_width` by one line's height, just after the text before it, shown only while the field is edited (always one scene piece, so editing never rebuilds the screen).
- **Replays:** each field's text is in the UI's `StateHash`, and the edited field, its caret and the composition while one is edited, so a scripted name replays to the same hashes. A UI with no text field, never edited, hashes as before (the three M1 replay goldens held, run 2026-11-15).

Step 5, the composition (**Decided** 2026-11-15, `DECISIONS.md`, "Track G, text input as built, and the web keyboard", answer 3: inline at the caret, underlined, like native fields; the field's behaviours of step 3 confirmed as built, answer 4):
- **Shown inline:** while a field is edited, what the input method is composing is drawn in its text at the caret (the text node's string is the text before the caret, the composition, then the rest), and is not in `Ui::field_text` until it is committed.
- **Underlined:** `TextFieldLook` gains `underline` (a sprite) and `underline_height`; the underline is stretched from the composition's start to its end, its bottom on the line's bottom.
- **The caret** sits inside the composition where the input method puts it (its caret's start), and is hidden while the input method hides it (winit's `Ime::Preedit` with no cursor, "the cursor should be hidden", winit-core 0.31.0-beta.4 `src/event.rs`).
- Natively on Windows this is the only place a composition shows: winit hides the system's own composition window (winit-win32 0.31.0-beta.4, `src/event_loop.rs`, `WM_IME_SETCONTEXT` clears `ISC_SHOWUICOMPOSITIONWINDOW`).

Step 6, the fields' areas ahead of time (**Decided** 2026-11-15, same row, answer 2): `Ui::text_field_areas()` lists the top screen's shown, enabled text fields as `TextArea`s, as last laid out, in tree order: where a tap could start editing. The game returns them from `Game::text_field_areas` every frame, so on the web the canvas's tap handler can focus the hidden input inside the tap (`docs/spec/host.md`). Test: `the_fields_a_tap_could_start_are_listed_ahead_of_time` (written first; 27 of 27 natively and in Node, 2026-11-15).

Mine, not asked:
- **The underline is always a second scene piece,** shown only while something is composed, so composing never rebuilds the screen.
- **The look comes with the field** (`TextFieldLook { text, caret, caret_width, underline, underline_height }`), not in `Theme`, so the themes games already build (harvest-1621's, minds-village's) don't change.
- **The caret starts at the end** on a click or tap, wherever it lands; it doesn't move to the pressed character.
- **Editing ends on any press outside the field,** on the press, not the release; the press goes on to what it landed on.
- **Fitted size:** a fitted field is as wide as its text plus the caret and one line tall; a game gives it a width.
- **A changed text is reported once a step,** not per character, and moving the caret alone reports nothing.
- **The caret is solid:** it doesn't blink.

Not built:
- A placeholder, selection, clipboard, scrolling text wider than the field (`Ui::overflows` lists it), a blinking caret.

Tests: `tests/text_field.rs` (22, written first): focus and starting by click, tap and confirm; typing at the caret, the editing keys, the max length and the filter; text ignored when not editing; each way editing ends; the game's start, stop and set; the composition; the hash and a scripted replay; the caret drawn only while editing, at the text's start and end; the caret in `Ui::sources`. Run 2026-11-15, natively and as Wasm in Node: 22 of 22. Run the same day to check nothing moved: `navigation.rs` 24, `pointer.rs` 16, `slot_screen.rs` 6 (natively and in Node, the three replay goldens unchanged), and natively `widgets.rs` 10, `draw.rs` 10, `layout.rs` 18, `loading.rs` 4, `touch.rs` 17, `gutter.rs` 6. `pixels.rs` and `browser.rs` were not run (no text field is in them). Step 5 added four cases (the composition drawn inline at the caret and underlined, its caret inside it or hidden, the underline at the line's bottom, nothing drawn for a field not being edited, the underline in `Ui::sources`), written first; run 2026-11-15 natively and as Wasm in Node: 26 of 26. The composition's drawing touches no pixel scene, so `pixels.rs` was not run for it.

## On-screen touch controls (track G, M2)

**Decided** (Nov 9): `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13": the controls' logic is in engine-platform (`docs/spec/platform.md`, "On-screen controls") and their drawing is here. Written test-first; first run 2026-11-12 (see Tests below).

- **The UI gets a finger first** (step 2): `Ui::pointer_areas()` lists where a finger landing would be the UI's, as last laid out. The game passes it to `TouchControls::set_reserved` after each `Ui::step`, so the controls leave those fingers alone. The areas are one step old when a finger lands.
    - **Decided** (2026-11-11, `DECISIONS.md`, "Track G, M2 on-screen controls as built": "the UI first" covers the top screen's enabled widgets and lists only): the areas are the top screen's shown, enabled, interactive widgets and its shown lists, which is exactly what a press can start on in M1. A finger beside them goes to the controls, even under a screen with a backdrop; the game turns the controls off under a menu with its own context (step 4).

- **Drawing** (step 3, `touch`): `TouchDraw::new(TouchLook, layer)` and `sync(&mut Scene, &TouchControls)` once per fixed step draw what `TouchControls::drawn()` reports as screen-pass sprites on the game's layer: each stick's base and knob, and each button's panel (its pressed look while a finger is on it, or while a toggle is on) with its icon. Look zones draw nothing, and no layout draws nothing. The screen pass is never lit, so GI doesn't see the controls.

Mine, not asked (drawing):
- **`TouchLook`:** sprites from the game's atlas, styled in code like the rest of M1: `stick_base` stretched over the square around the base circle, `stick_knob` at `knob_scale` of the base's width, `button` and `button_pressed` stretched over the button, and `icons` by virtual id at `icon_scale` of the button's shorter side. Buttons have no text.
- **One layer** for every control, passed in by the game (below the UI's layers, so menus cover the controls).
- **Blending:** pieces move with `set_transform`, so the scene blends the knob between steps. A stick picked up or let go, a piece that was hidden, and another layout's controls jump into place instead of gliding.
- **Opacity** multiplies a piece's tint; a piece at 0 isn't drawn (its node waits, hidden). The opacity comes from the controls' hiding and fading (step 4, `docs/spec/platform.md`).
- **`TouchControls::drawn()`** (engine-platform): `Drawn::Button { id, area, pressed, opacity }` and `Drawn::Stick { id, base, knob, radius, held, opacity }` in logical pixels, in layout order. A held stick's knob never leaves its radius.

- **The edit screen** (step 6, `touch::TouchEditor`): where a player arranges the controls (design M2-Q7: move, resize, opacity, a left-handed mirror, reset). The prefs and their bytes are engine-platform's `TouchPrefs`.
    - `TouchEditor::new(&mut Ui, &EditLook, &EditText)` builds the screen from M1 widgets; `open` puts the controls in editing (they claim nothing and are drawn in full) and `close` gives them back.
    - `step(&mut Ui, &events, &InputFrame, &mut TouchControls)` runs after each `Ui::step` and returns `Edited { changed, done }`. The game saves `controls.prefs().to_bytes()` when it likes, and closes the screen on `done` (the Done button or the back action).
    - A press on a control selects it and takes hold; dragging moves it, with a finger or the mouse. The size slider resizes the selected control, the opacity slider fades the whole set, the toggle mirrors it, and Reset returns to the game's layout.

Accepted as built by the owner on 2026-11-11 (`DECISIONS.md`, "Track G, M2 on-screen controls as built"), to be revisited on a phone (the design gives the edit screen's arrangement one sentence):
- **The arrangement:** one panel at the top centre of the safe rectangle with, top to bottom, a title, "size" and its slider, "opacity" and its slider, the left-handed toggle, Reset and Done. The controls stay where they are in play, and a frame (`EditLook::selected`) sits over the selected one.
- **Only the current layout's controls can be edited.** A control that appears only in another layout is reached by the game switching layouts while the screen is open; the screen has no layout picker.
- **Sliders move in steps of 0.05.**

Mine, not asked (the edit screen):
- **The words are the game's** (`EditText`), like the slot screen's.
- **A dragged control stays under the finger at the point it was taken by,** and stops at the view's edge.
- **A press on the panel never grabs a control under it.** One drag at a time; a pointer gone without lifting lets go.
- **The size slider shows the size the control ended at** (after the range and the 44 point floor), and is disabled until a control is selected.

Tests: `tests/touch.rs` (the UI's areas; recorded draws at rest, held, pressed, scaled, and across layout switches; the edit screen's drags and widgets), `tests/pixels.rs` (`touch_controls_at_16_9`, `touch_controls_at_19_5_9_inside_the_safe_area` and `the_touch_edit_screen_with_a_control_selected`, on WARP and lavapipe; there is no browser golden of the edit screen) and `tests/browser.rs` (the same two on SwiftShader and WebGPU). First run 2026-11-12:
- **`tests/touch.rs`:** natively and as Wasm in Node, 17 of 17 after a test fix (five step 3 drawing cases expected a resting stick with no tint; step 4 draws it at the resting opacity).
- **`tests/pixels.rs`, the three touch cases:** on lavapipe each passes every check before the golden (the background corner, Fire's middle and, on the edit screen, the panel) and stops at its placeholder golden. They render untoned (tone map and dither off, `common::untoned`), as engine-render's feature tests do: with the default finish the cleared background came out (19, 23, 31) on lavapipe, not (20, 24, 32). On WARP none can run yet: creating the renderer fails, because FXC cannot compile engine-render's `particles` vertex shader (D3DCompile "Unspecified error"), which is engine-render's to fix.
- **`tests/browser.rs`, the two touch cases:** on SwiftShader each reaches its placeholder golden, the pictures matching lavapipe's by eye; on WebGPU (this box's RTX 5070 Ti, not the pinned adapter) they pass with the goldens skipped, as the test kit does off the pin.
- **The pixel goldens stay placeholders,** recorded with the demo review (`CLAUDE.md` rule 9).
- **The test art padded** (2026-11-12, `DECISIONS.md`, "Track G, M2's demo: bleed between packed pieces"): the tests' atlas (`tests/common`, `atlas_image`) is now 72x72, each 16x16 cell one texel inside an 18x18 slot whose border repeats the cell's edge texels; `cell(col, row)` gives the moved source. The cells' own texels are unchanged. Every test in this crate draws from it, so the menu, loading and slot screen renders lose the same bleed; none of their goldens was recorded either. Run the same day with the new art: `tests/touch.rs` 17 of 17 natively and in Node; `tests/gutter.rs` 6 of 6 natively and in Node; the three touch cases of `tests/pixels.rs` on lavapipe and now on WARP (FXC compiles the particles shader again), and the two of `tests/browser.rs` on SwiftShader, each passes every check and stops at its placeholder golden. At the columns M2's demo measured (16:9, x = 79 at row 100; Jump's 240 and 269 and Fire's 280 at row 155; Fire's row 169) every one now reads what the demo's padded atlas gave, on all three rasterizers.

## Gutters

**Decided** (2026-11-12, `DECISIONS.md`, "Track G, M2's demo: bleed between packed pieces"): M2's demo found a faint line at the touch controls' edges, the next cell of the tests' atlas read by smooth sampling at a cell's last texel. The engine warns about a sub-rectangle with no gutter and doesn't change how it draws or packs; the check is engine-render's gutter lint (`docs/spec/render.md`, "The gutter lint").

- **What the UI lists:** `Theme::sources()` (the button's four panels, the toggle's boxes, the slider's track, fill and knob, the choice's arrows, the focus ring), `TouchLook::sources()` (the stick's base and knob, the button and its pressed look, each icon) and `Ui::sources()` (its theme's, each screen's backdrop, then each widget's image and background, hidden ones too). Each is a `(TextureId, Rect)` pair.
- **When it warns:** the game, or its test, checks them once at load against the atlas it built: `atlas.gutter_lints(ui.sources())` and `atlas.gutter_lints(look.sources())`, after building its screens. The lines are for agents and tools; nothing prints or fails.
- **Mine, not asked:** a nine-slice counts as its whole source, since its nine pieces are meant to meet; the order of the lists; that hidden widgets count, as they may show later.
- **Tests:** `tests/gutter.rs` (6): the touch look's and the theme's lists, a UI's list (theme, backdrop, panel, a hidden image), and looks over touching cells named at load while a nine-slice over both isn't; and for the tests' own art, that every piece of the touch look, the sample menu, the edit screen and the loading screen has a gutter (it named three cells before the art was padded), and that each cell's texels are as before. Run on 2026-11-12 natively and in Node: 6 of 6 pass, the first four after failing to build without the code.

## Tests

`tests/layout.rs`, `navigation.rs`, `pointer.rs`, `widgets.rs`, `draw.rs` (recorded draws through the test kit's `describe`), `loading.rs`, `slot_screen.rs` (`navigation.rs` and `pointer.rs` also cover repeat and taps within a step); `pixels.rs` (WARP, lavapipe) and `browser.rs` (SwiftShader, WebGPU) with goldens to record.

**First run of the M1 files, 2026-11-13**, natively and as Wasm in Node: `layout.rs` 18, `navigation.rs` 24, `pointer.rs` 16, `widgets.rs` 10, `draw.rs` 10, `loading.rs` 4 and `slot_screen.rs` 6 pass. Four failed first, all on `Ui::overflows` calling a fitted text its own overflow (the glyph quads were measured, not the advances; fixed in `fonts.rs`, see Settings). The three replay goldens, `NAVIGATION_GOLDEN`, `POINTER_GOLDEN` and `SLOT_SCREEN_GOLDEN`, were placeholders and were recorded then, the same on both builds.

**The M1 pixel cases, first run 2026-11-13:** `tests/pixels.rs`'s seven (the menu at text size 1 and 2, hovered, pressed, the focus ring, and the loading screen a quarter through and after a failure) on lavapipe and WARP, and `tests/browser.rs`'s two menu cases on SwiftShader, each pass every check and stop at their placeholder goldens; on WebGPU (this box's RTX 5070 Ti, off the pin) the two pass with the goldens skipped. Two test fixes first: the scenes render untoned (`common::untoned`, as the touch cases since Nov 12; the corner read (19, 23, 31) on lavapipe, the dither's work; WARP was first run with the fix in), the browser's menu too so the builds draw the same scene; and the loading screen's full backdrop dims the corner, so its blank-render guard expects the corner darker than the background and something drawn over it. **These goldens stay placeholders,** for the demo review (`CLAUDE.md` rule 9). Seen in the renders, for that review: the test theme's focus ring is a solid cell, so it hides the focused widget (the slider, the Retry button's label).

## Open

- **UI at display resolution** (Decided, not built): it changes `renderer.rs`, which waits for the GI session's edits.
- Demo document (rule 9).

## The text reveal (3d step 5, Nov 12)

`engine/ui/src/reveal.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q6: a text reveal in engine-ui drives the voice); checklist trait 28.

- **`Reveal::new(text, RevealStyle, start)`:** a line revealed from `start` simulation seconds. `RevealStyle { letters_per_second, comma_pause, stop_pause }` defaults to 30 letters a second, 0.15 s after `,` `;` `:` and 0.35 s after `.` `!` `?` `…`; a pause counts only before more text. A rate that isn't finite and above 0 shows the whole line at once.
- **Syllables:** one starts at the first letter of each vowel group in a word (words are runs of letters, with apostrophes inside them). `y` is a vowel except at a word's start; a lone `e` ending a word that has another vowel group is silent ("make"); a word with no vowels is one syllable at its first letter. Accented vowels count. Each `SyllableMark { index, letter, at, word, first_in_word, before_pause, question }` fires at the moment its letter is drawn; `before_pause` and `question` (the line's next pause is a `?`) are there for intonation in step 6.
- **Reading it:** `shown(t)` and `shown_text(t)` give what shows; `done(t)` and `ends_at()` say when it's all shown; `between(from, to)` and `in_step(step, dt)` give the syllables starting in a span or a fixed step, each exactly once.
- **Skipping:** `skip(t)` shows the whole line from `t`, and no syllable at or after `t` fires (the game hushes the speaker then). A second skip keeps the first.
- **Tests:** `engine/ui/tests/reveal.rs` (written, not run): syllable rules over sample words, letter times with pauses, each syllable firing as its letter is drawn (trait 28), each firing in exactly one step, skipping, the word, pause and question flags, and the same line giving the same syllables.

## The line table (3d step 7, Nov 12)

`engine/ui/src/lines.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q8) and "3d step 7, the line table's format and budget"; checklist trait 26.

- **Format:** plain text, shipped as is; one dialogue line per text line, `id | speaker | audio | text`. Fields are trimmed; `audio` may be empty; the text is everything after the third unescaped bar, with `\|` for a bar and `\` for a backslash. Blank lines and `#` comments are skipped.
- **`LineTable::parse(source)`** gives the table or a `LinesError` naming the file line (from 1): `MissingField`, `BadId` (empty, or with whitespace or a backslash), `EmptySpeaker`, `DuplicateId { line, first }`, `BadEscape`.
- **Reading it:** `get(id)`, `lines()` in file order, `len()`. Each `Line { id, speaker, audio, text }` has `key()`, the xxh3 of its id: the seed `engine_audio::VoiceDesc::syllable` hashes from, so a line sounds the same wherever it sits in the file.
- **The budget (trait 26):** a 20,000-line script with an audio id on every line is under 2 MB and parses in under 50 ms (the best of three runs), natively and as wasm in Node; the test asserts both. Native tests build unoptimized by default, so the native figure is the stricter one.
- **`engine_testkit::clock::now_ms()`** (new): a real millisecond clock for timing tests, `Instant` natively and `Date.now()` in wasm.
- **Tests:** `engine/ui/tests/lines.rs` (written, not run): fields, escapes and order; bars in the text; each error with its line; keys from ids alone; the 20,000-line load.
