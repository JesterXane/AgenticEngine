# Track G, wave 1: UI layer (M1), save slots (M14), asset loading (M16): design questions

**Status: Open.** Written Nov 9, 2026, for the owner to answer before any of these modules is built (`CLAUDE.md` rule 2). The plan is `docs/design/game-modules-plan.md` (Decided Nov 9). Nothing here is decided.

How to read it:
- File citations are `path:line` at commit afe0d08 plus the working tree of Nov 9.
- Web facts cite a page in the Sources list as [S*n*]. Anything I could not confirm says "not confirmed".
- "My judgment" marks my own ideas and recommendations.
- The motivating game is harvest-1621. Every module must also suit another game, such as the metroidvania, with only its settings passed in (`SPEC.md` principle 3; the plan's boundary test).

---

## M1 UI layer

### 1. What exists today

| Area | What is there | Where |
| --- | --- | --- |
| Screen pass | Nodes in logical viewport pixels, top-left origin, "for UI". | `engine/render/src/scene.rs:4-5`, `:91-96` |
| Draw order | By integer layer, then tree order. Hiding a node hides its subtree. | `engine/render/src/scene.rs:10-12` |
| Compositing | The screen pass draws last, onto the output, after the final pass. It is never fogged or lit. | `engine/render/src/renderer.rs:20-24`; `docs/spec/render.md:201`, `:226` |
| Visuals | Group, sprite (texture, source rect, size, anchor, tint), mesh, text. | `engine/render/src/scene.rs:56-89` |
| Baked text | MSDF fonts; layout with wrap, align, anchor, outline, shadow. Layout is headless and returns the box size. | `engine/render/src/text.rs:1-21`, `:236-262`, `:281-290`, `:344` |
| Runtime text | cosmic-text shaping, headless, returns the box size. On by default. | `engine/render/src/runtime_text.rs:41-46`, `:119`; `engine/render/Cargo.toml:10-12` |
| Text on the GPU | `set_text(id, spec)`; `text_layout(id)` shows baked layouts only. | `engine/render/src/renderer.rs:6898`, `:7681` |
| Dynamic text | The 3a decision registers every string in `load`; "a per-frame graphics hook for truly dynamic text is left for later". `Game::render` now gets `&mut Renderer` every frame, but no UI path uses it. | `DECISIONS.md`, "Sample game drawn"; `engine/host/src/game.rs:153`; `engine/host/src/display.rs:287` |
| UI resolution | The screen pass draws into the host's target at the render scale. Medium and Low use 0.75, so phone and WebGL2 UI is drawn at 0.75 and upscaled. | `engine/host/src/display.rs:267`, `:287-291`; `engine/host/src/quality.rs:15-18`, `:47-49` |
| Input | Buttons, axes, sticks, pointers with kind (mouse, pen, touch), wheel. No text-entry or IME event. No "last device used" signal. | `engine/platform/src/input/mod.rs:104-117`, `:153-205`, `:221-286` |
| Size fit | `Fit::Fixed` or `FixedHeight`, with bars; `to_logical`. No safe area in `Viewport`. | `engine/platform/src/viewport.rs:11-28`, `:39-51`, `:62-72` |
| Safe area (winit) | winit 0.31.0-beta.4 has `Window::safe_area()`. On the web it reads `env(safe-area-inset-*)` through a CSS custom property. It returns zero on Android, Windows, X11 and Wayland. There is no change event; redraw docs mention safe-area changes. The host never calls it. | winit-core `src/window.rs:950-987`; winit-web `src/web_sys/safe_area.rs:11-45`, `src/window.rs:177-203`; winit-core `src/event.rs:528-538` (cargo registry sources) |
| Web page | `width=device-width, initial-scale=1`, no `viewport-fit`. | `examples/look-test/web/index.html:5` |
| Test stand-ins | `RenderBackend::submit`; the test kit's `RecordingBackend` and `describe`. | `engine/render/src/backend.rs:6-9`; `engine/testkit/src/render.rs:12`, `:69` |
| Easing, timelines | Engine-core easing and timelines exist for UI motion. | `engine/core/src/ease.rs`, `engine/core/src/timeline.rs` |
| A UI crate | None. `SPEC.md`'s eight layers have no UI layer. | `SPEC.md:64-77` |

### 2. Research summary

| Approach | How it works | Fit for a deterministic, pad-navigable game UI |
| --- | --- | --- |
| Immediate mode, egui | The UI is rebuilt each frame from code. "Easier to use, but less powerful." Layout is its "main disadvantage": sizes can need a frame's delay, "producing occasional flickering". Styling "is not yet as powerful as say CSS" [S9]. | Weak for painted, animated game menus. A frame's delay clashes with exact goldens (my judgment). New dependency. |
| Immediate mode, Dear ImGui | "Dear ImGui is NOT designed to create a user interface for games" [S8]. It has keyboard and gamepad navigation flags [S8]. | A C++ library; not a candidate. Cited for the paradigm only. |
| Hybrid | A game UI is mostly "know at compile time or loading time", so "most advantages of immediate mode doesn't hold up" there. Vurtun suggests an immediate API inside a retained UI for lists [S7]. | Good fit (my judgment): retained screens, rebuilt lists. |
| Retained, flex layout | taffy implements CSS Block, Flexbox and Grid; Bevy, Servo, Slint and Zed use it; MIT [S10]. | Strong layout. New dependency. Possibly more than menus need (my judgment). |
| Retained, anchors and containers | Godot: anchors to the parent's start, centre or end, offsets from them, and containers that arrange children [S13]. | Simple and enough for menus, HUD and cards (my judgment). |
| Focus, explicit | Unity: None, Horizontal, Vertical, Automatic or Explicit per selectable [S12]. | Explicit is exact but laborious. |
| Focus, nearest with overrides | Godot: an unset neighbour gives "the closest Control" in that direction [S13]. Bevy's `bevy_input_focus` has directional and tab navigation [S11]. | Automatic plus overrides covers most screens (my judgment). |
| Text size | WCAG 1.4.4: text resizable "up to 200 percent" without loss [S23]. XAG 101: scale to 200%; mobile minimum 18 px at 100 DPI, "72 px at 400 DPI" [S24]. | Sets the range for M1-Q7. |
| Safe areas | `env(safe-area-inset-*)` is Baseline since January 2020 [S5]. `viewport-fit=cover` fills the display; use the insets with it [S6]. | Reachable through winit's `safe_area()` (above). |

### 3. Open questions

**M1-Q1. Retained or immediate mode?**

| Option | Trade-offs |
| --- | --- |
| A. Retained tree, our code | The game builds screens; the engine keeps layout, focus and animation state. Matches the retained scene graph (`DECISIONS.md`, "Render API"). More code to sync than immediate mode [S7]. |
| B. Immediate mode, our code | The game rebuilds the UI each step from its state; widget state keyed by ID. No sync [S7]. Layout needs an extra pass or a frame's delay [S9]. |
| C. egui | Ready widgets, wgpu and web support [S9]. Layout delay and flicker [S9]; CSS-weak styling [S9]; a new dependency; its draw path bypasses our screen pass (my judgment). |
| D. Hybrid | Retained screens, with an immediate-style builder for lists that change, as Vurtun suggests [S7]. |

My recommendation (judgment): **D**, retained at heart (A) with an immediate-style list builder. It keeps layouts exact for goldens.

**M1-Q2. Does the UI run in the fixed step, as part of the simulation?**

| Option | Trade-offs |
| --- | --- |
| A. In the fixed step | Fed by `InputFrame`, so replays reproduce menus exactly (`SPEC.md` principle 1). Animations step at the game rate and are blended by the scene's alpha, like other nodes. |
| B. Per frame | Smoother hover at high refresh rates. Not replayable; tests need a fake clock per frame. |

My recommendation (judgment): **A**. Whether UI state joins the replay hash is part of the question.

**M1-Q3. Which layout model?**

| Option | Trade-offs |
| --- | --- |
| A. Anchors and offsets only | Godot-style [S13]. Smallest. Lists and reflow by hand. |
| B. Anchors plus stacks and a grid | Rows and columns with spacing, alignment and fill; reflow for text size. Our code, no dependency. |
| C. Flex via taffy | Full CSS Flexbox and Grid [S10]. A new dependency (rule 4). |
| D. Our own flex subset | Flex-like without the crate. Risk of half-matching CSS (my judgment). |

My recommendation (judgment): **B**. Revisit C if a real screen can't be built.

**M1-Q4. Focus navigation rules for pads and keys.**

| Option | Trade-offs |
| --- | --- |
| A. Explicit neighbours only | Unity's Explicit [S12]. Exact, laborious, breaks when layout reflows. |
| B. Automatic nearest in each direction | Godot's fallback [S13]. No authoring. Odd jumps on irregular layouts. |
| C. Automatic with explicit overrides | B, plus per-widget overrides where it misjudges. |
| D. Linear order only | Tab order (next, previous) [S13]. Poor for grids. |

Sub-questions: wrap at edges? Remember focus per screen when returning? Which actions confirm and go back (game-bound actions passed in)? My recommendation (judgment): **C**, with a fixed tie-break, no wrap by default, and focus remembered per screen.

**M1-Q5. How do pointer, touch and pad focus coexist?**

| Option | Trade-offs |
| --- | --- |
| A. Hover moves focus | One highlight. A mouse resting over a list fights the pad. |
| B. Separate hover and focus, with a last-device mode | The focus ring shows only after a pad or key press; hover shows for the mouse. The mode also picks button prompts. Needs a "last device" signal (absent today, `input/mod.rs`). |
| C. No focus ring until a pad is connected | Simple. Keyboard-only players lose navigation. |

Touch: activate on release inside the widget, cancel on drag (my judgment). My recommendation (judgment): **B**. Prompt glyph art stays the game's.

**M1-Q6. Safe areas and notches.**

| Option | Trade-offs |
| --- | --- |
| A. Insets into the viewport, page uses `viewport-fit=cover` | The host reads `safe_area()` each frame (no change event) and maps it to logical pixels, clipped to the view rect. UI anchors to the safe rect; art fills the screen [S5][S6]. |
| B. Leave `viewport-fit=auto` | Whether Safari then keeps a landscape page clear of the notch is not confirmed. Bars may not match the game's bar colour. |
| C. Game-set margins only | No platform code. Wrong on most devices. |

My recommendation (judgment): **A**. Android Chrome's behaviour through winit-web is not confirmed: winit says only native Android is unimplemented.

**M1-Q7. What do "UI scale" and "text size" scale?**

| Option | Trade-offs |
| --- | --- |
| A. Two settings | UI scale grows everything; text size grows text only, and layouts reflow. Covers XAG's 200% text [S24] without huge panels. |
| B. UI scale only | Simplest. 200% text means 200% panels, which may not fit a phone (my judgment). |
| C. Text size only | Icons and glyphs should scale too, per XAG [S24]. |

Ranges proposed (judgment): text 0.75 to 2.0, UI 0.75 to 1.5. My recommendation (judgment): **A**.

**M1-Q8. Where does the UI scale setting live?**

| Option | Trade-offs |
| --- | --- |
| A. Passed in by the game; the game saves it | Principle 3. The game keeps it in its own save store under a settings key. |
| B. An engine settings namespace | Every game gets it free. The engine then owns a save format for settings. |

My recommendation (judgment): **A**, with a helper type the game can store.

**M1-Q9. Should the UI draw at display resolution?**

| Option | Trade-offs |
| --- | --- |
| A. Screen pass at display resolution | Crisp text on phones, where the scene runs at 0.75 (above). Changes render and host; more fill cost, not measured. |
| B. Keep the render scale | No change. Small text softens on Medium and Low and under dynamic resolution. |

My recommendation (judgment): **A**, built after the GI session no longer edits `renderer.rs`.

**M1-Q10. Is the UI styled from data?**

| Option | Trade-offs |
| --- | --- |
| A. Code only | Rust style structs passed in. Fast to build. Agents edit code to restyle. |
| B. A style data file now | A line-based text file, like the atlas layout. Fits the style bible (`SPEC.md`, "Assets"). M15 isn't designed yet. |
| C. Code now, data when M15 lands | No guessing at M15's format. One port later. |

My recommendation (judgment): **C**.

**M1-Q11. Which widgets come first?**

Proposed (judgment): panel (nine-slice from nine sprites, since there is no nine-slice visual), label, image, button, toggle, slider, choice (left and right), vertical scroll list, modal confirm, focus ring. Options: **A** this set; **B** a smaller set (label, button, panel, list) first; **C** the owner's own list. My recommendation (judgment): **A**.

**M1-Q12. Is text entry needed?**

| Option | Trade-offs |
| --- | --- |
| A. None | Slots named automatically (day, time). No IME work. |
| B. Our on-screen keyboard | Works with pads and touch. Real work; no IME. |
| C. An HTML input overlay on web | The phone's own keyboard. Web only; native needs winit's IME (not checked). |

My recommendation (judgment): **A** for this game.

**M1-Q13. How is it tested?**

| Option | Trade-offs |
| --- | --- |
| A. Logic, recorded draws and pixel goldens | Layout rects and focus moves headless; `describe` of recorded frames; exact goldens on WARP, lavapipe and SwiftShader, as `docs/spec/testkit.md` does today. |
| B. Logic and recorded draws only | Faster. Misses visual faults. |

My recommendation (judgment): **A**, plus a check that no text overflows its box at 200% text.

**M1-Q14. Is `engine-ui` a new architecture layer?**

| Option | Trade-offs |
| --- | --- |
| A. New crate `engine-ui`, a layer after rendering | As the plan proposes. Depends on render and platform, not host. `SPEC.md` gains a ninth layer. |
| B. A module inside `engine-render` | No new crate. Mixes input and focus into a GPU crate. |

My recommendation (judgment): **A**.

### 4. New dependencies the options imply

| Option | Dependency | Note |
| --- | --- | --- |
| M1-Q1 C | egui (and egui-wgpu) | Needs approval (rule 4). |
| M1-Q3 C | taffy | MIT [S10]. Needs approval. |
| All others | None | Our code on approved crates. |

### 5. Proposed steps (if the recommendations are taken)

Each step is one change, test-first. "Pixels" means exact goldens on WARP, lavapipe and SwiftShader.

| Step | Change | Tests |
| --- | --- | --- |
| 1 | `engine-ui` crate: the UI tree and anchor, stack and grid layout, text measured with `text::layout`. | Headless: rects for each anchor, stack, padding and fill; reflow at text 1, 1.5, 2; native and Wasm. |
| 2 | Sync the tree into screen-pass nodes (nine-slice panels, labels, images). | Recorded `describe` lines; pixels of a sample screen. |
| 3 | Pointer and touch: hover, press, release inside, cancel on drag. | Scripted `InputEvent`s through `ActionMap`; replay-hash golden. |
| 4 | Focus navigation: nearest in direction, overrides, tab order, memory per screen, last-device mode. | Grids, irregular layouts, disabled widgets, ties; replay golden. |
| 5 | Widgets: button, toggle, slider, choice, scroll list, modal. | Logic per widget; pixels per widget in each state. |
| 6 | UI scale and text size settings. | Reflow and no-overflow checks at the range ends; pixels at 1 and 2. |
| 7 | Safe area: host insets into the viewport; `viewport-fit=cover` in the page template. | Headless mapping with bars and insets; headless Chrome reads zero insets on desktop; device check on the iPhone. |
| 8 | UI at display resolution (if M1-Q9 A). | Pixels at render scale 0.75 with crisp UI; earlier goldens unchanged unless stated. |
| 9 | Demo document, native and web (rule 9), after `docs/demo-checklist.md` and an independent review. | — |

---

## M14 Save slots

### 1. What exists today

| Area | What is there | Where |
| --- | --- | --- |
| Store | `SaveStore` per namespace: keys to bytes, writes only on `flush`, migrations. | `engine/platform/src/storage/store.rs:63-261` |
| Backend | `load`, `store`, `set_aside`. No `list`, no `remove`. | `engine/platform/src/storage/store.rs:20-27` |
| Opening | Never fails: New, Loaded, Migrated, Newer (read-only), MigrationFailed (read-only), Corrupt, Unavailable. | `engine/platform/src/storage/store.rs:31-51`, `:106-144` |
| Corrupt saves | Set aside as `.corrupt-<n>`, then a fresh store; read-only if that fails. | `store.rs:130-142`; `engine/platform/src/storage/file.rs:59-67`; `engine/host/src/web_storage.rs:58-84` |
| Native writes | Temp file, `sync_all`, rename. Atomic replace on Windows not confirmed. | `engine/platform/src/storage/file.rs:1-57` |
| Web writes | One localStorage key per namespace; errors degrade. | `engine/host/src/web_storage.rs:1-56` |
| Format | `agentic-save 1 <namespace> <version>`, then `key<TAB>base64` lines. No length or checksum. | `docs/spec/platform.md`, "Saves" |
| Export, import | `export()` text; `import(text)` with migration. | `store.rs:224-248` |
| Clocks | Only monotonic `now_ns`; no wall clock for "saved at". | `engine/platform/src/timing.rs:108`; `engine/host/src/clock.rs:22`, `:44` |
| Thumbnails | GPU readback and PNG encode exist. | `engine/render/src/gpu.rs:489`; `engine/render/src/image.rs:84` |
| Other users | The GI level per GPU uses the same `Backend`. | `engine/host/src/gi_store.rs` |

Base64 makes each value about 4/3 its size (my arithmetic).

### 2. Research summary (browser storage)

| Fact | Source |
| --- | --- |
| Web Storage: "5 MiB of local storage ... per origin"; a full store throws `QuotaExceededError`. Whether that counts bytes or UTF-16 units is not confirmed. | [S1] |
| IndexedDB, Cache and OPFS share one quota: Chrome up to 60% of disk per origin; Safari 17+ browser apps about 60%. | [S1][S2] |
| Data is best-effort by default and evicted least-recently-used under pressure, all of an origin at once. | [S1] |
| `persist()` is decided automatically by Safari and Chromium, with no prompt. WebKit uses heuristics "like whether the website is opened as a Home Screen Web App". | [S1][S2][S18] |
| Safari deletes script-writable storage, including localStorage and IndexedDB, after seven days of use without interaction. Home Screen web apps are exempt. | [S3][S4][S1] |
| itch.io embeds the game in an iframe on its HTML CDN. | [S20]; `DECISIONS.md`, "3b-P gate, itch.io packaging" |
| Chrome 115+ keys third-party iframe localStorage and IndexedDB by top-level site. | [S22] |
| WebKit: "Third-party LocalStorage and IndexedDB are partitioned per first-party website and also made ephemeral." What this does to an itch.io embed on iOS 26 is not confirmed. | [S3] |
| A developer reports saves lost on every itch.io upload; others report no loss. No staff answer. Not confirmed. | [S21] |
| IndexedDB is asynchronous and transactional, for "significant amounts of structured data". | [S17] |

The risk (my judgment): on iPhones in the itch.io embed, saves may not last. A device test settles it.

### 3. Open questions

**M14-Q1. How are slots stored?**

| Option | Trade-offs |
| --- | --- |
| A. One namespace per slot | `<game>.slot-1`, `<game>.auto-1`: each its own `SaveStore`. A corrupt slot loses only itself. Backend needs `list` and `remove`. |
| B. One namespace, slot-prefixed keys | No backend change. Every save rewrites all slots; one corruption loses all. |
| C. A, plus a small metadata namespace per slot | The slot menu reads only metadata, not whole saves. Two writes per save, so order matters. |

My recommendation (judgment): **C**, writing data before metadata.

**M14-Q2. How many slots, and how does auto-save rotate?**

| Option | Trade-offs |
| --- | --- |
| A. One auto slot, overwritten each day | Least space. A bad day can't be undone. |
| B. Rolling auto slots (the last N days) | Recovers from a bad save. N times the space. |
| C. Counts passed in by the game | General: a metroidvania may save at benches. The engine fixes no number. |

My recommendation (judgment): **C**, with B's rotation built in. For harvest-1621, 3 autos and 3 manual (judgment; the game decides).

**M14-Q3. What metadata does a slot carry?**

| Option | Trade-offs |
| --- | --- |
| A. Fixed engine fields plus game bytes | Saved-at wall time, playtime, game build, save version; plus the game's own short bytes ("Day 4, the kitchen"). |
| B. Game bytes only | Most general. Every game re-does time and version. |

Wall time needs a host clock (SystemTime natively, `Date.now` on web; not built). My recommendation (judgment): **A**.

**M14-Q4. Does a slot have a picture?**

| Option | Trade-offs |
| --- | --- |
| A. No | Smallest, simplest. |
| B. A small PNG thumbnail | Readback and PNG encode exist (above). Size not measured; in localStorage it counts against 5 MiB [S1] after base64. |
| C. Optional, off by default | Games choose. Tests cover both. |

My recommendation (judgment): **C**; harvest-1621 turns it on only if M14-Q6's measurement fits.

**M14-Q5. How are corrupt saves recovered?**

| Option | Trade-offs |
| --- | --- |
| A. As today, per slot | Set aside, the slot shows "damaged", the player may delete it. Truncation at a line break isn't detected (no checksum). |
| B. Keep the last good copy | Write the new copy beside the old, then switch. Load falls back to the last good one. Twice the space per slot. |
| C. A checksum line | Detects truncated or altered saves. Changes the text format to version 2; version 1 must still load. The engine has xxh3 (`engine/core/src/xxh3.rs`). |
| D. B and C | Detects and recovers. Most work and space. |

My recommendation (judgment): **D**.

**M14-Q6. Which web backend, and what size limit?**

| Option | Trade-offs |
| --- | --- |
| A. Stay on localStorage, with a byte budget | Synchronous and built. 5 MiB per origin [S1], possibly shared with other itch.io games (not confirmed). Tests enforce a budget. |
| B. IndexedDB | Shares the large origin quota [S1][S2]. Asynchronous, so `flush` needs an async path. Same eviction rules [S1][S3]. |
| C. Both | Metadata in localStorage, saves and pictures in IndexedDB. Two failure modes. |

My recommendation (judgment): **A**, with all slots under 1 MiB total (judgment); measure a real save first. B if a game outgrows it.

**M14-Q7. How do web saves survive eviction and the iframe?**

| Option | Trade-offs |
| --- | --- |
| A. Export and import to a file | Uses `export()` and `import()` (built). Survives eviction and uploads. Needs a download and a file picker (web-sys features). |
| B. Ask `persist()` at the first save | No prompt in Safari or Chrome [S1]; often refused outside Home Screen apps [S2]. Cheap. |
| C. Tell the player in the itch.io embed | An honest note and "open in its own tab". Whether itch offers a first-party page is not confirmed. |
| D. Device test first | Save in the itch embed on the iPhone 15 and Galaxy S24; check after reload, a day, an upload. |

My recommendation (judgment): **D first**, then A and B together; C if D shows loss.

**M14-Q8. When does the auto-save write?**

| Option | Trade-offs |
| --- | --- |
| A. In the step that ends the day | Simple. localStorage writes are synchronous (web_storage.rs), so a hitch is possible, not measured. |
| B. The game marks it; the host flushes after presenting | Keeps the step pure (principle 1). One frame later. |

My recommendation (judgment): **B**.

### 4. New dependencies the options imply

| Option | Dependency | Note |
| --- | --- | --- |
| M14-Q6 B or C | None new: more web-sys features (`IdbFactory`, `IdbDatabase`, `IdbTransaction` exist in web-sys 0.3.107's `Cargo.toml`) | My judgment: record it in `DECISIONS.md` as a feature change. |
| M14-Q7 A | More web-sys features (Blob, URL, an anchor, a file input) | As above. |
| M14-Q3 A | None (`std::time::SystemTime`; js-sys `Date`, already a dependency) | — |

### 5. Proposed steps

| Step | Change | Tests |
| --- | --- | --- |
| 1 | `Backend` gains `list` and `remove`, in files, localStorage and the test kit's stand-ins. | Each backend natively; localStorage in headless Chrome; the failing stand-in degrades. |
| 2 | Save text version 2 with a checksum; version 1 still reads. | Truncated, altered and old saves; RFC vectors unchanged. |
| 3 | Slot manager: slots, metadata namespaces, auto rotation, counts passed in. | Memory backend: rotation, listing, delete, corrupt and newer slots, data-then-metadata order. |
| 4 | Last-good fallback. | A backend failing mid-save keeps the old copy. |
| 5 | Wall clock and playtime from the host. | A fake wall clock in the test kit. |
| 6 | Thumbnails (if chosen). | Pixels on WARP; a byte-budget test. |
| 7 | Web durability: `persist()`, export download, import. | Headless Chrome; device check on both phones. |
| 8 | Slot screen with M1's widgets. | M1's recorded draws and pixels; replay golden. |
| 9 | Demo document, native and web. | — |

---

## M16 Asset loading

### 1. What exists today

| Area | What is there | Where |
| --- | --- | --- |
| Assets | Compiled into the binary with `include_bytes!`. | `examples/look-test/src/lib.rs:77-95`; `examples/sample-game/src/draw.rs:48-49` |
| A loading seam | The packed-atlas loader takes a file lookup, `&dyn Fn(&str) -> Option<Vec<u8>>`. | `engine/render/src/renderer.rs:6661-6668` |
| Game load | `Game::load` is synchronous, called once the GPU is ready and after device loss. | `engine/host/src/game.rs:163-167`; `engine/host/src/app.rs:311-314` |
| Web start | The display starts in a spawned task; frames run without drawing until it's ready. | `engine/host/src/app.rs:217-272`; `docs/spec/host.md`, "Display" |
| Web page | A bare module script calling `init()`; nothing shows until the Wasm runs. | `examples/look-test/web/index.html` |
| wasm-bindgen loader | `init` accepts a URL, Request or Response, and uses `instantiateStreaming` for a Response. | `target/look-test-web/look_test.js:3476-3563` (generated by wasm-bindgen 0.2.130) |
| Sizes | Look test Wasm 7,328,853 bytes; its itch zip 7,501,183 bytes (local builds, Nov 2). | `target/look-test-web/`, `target/itch/` |
| Budgets | First load at most 20 MB; about 300 MB total on iOS 15–17. | `DECISIONS.md`, "Render foundation (Phase 3a)" |
| Startup budget | At most 2 s from renderer to first frame. | `DECISIONS.md`, "3b-P gate follow-ups" |
| Threads | Not chosen for the web build. | `DECISIONS.md`, "Older open questions answered" |
| Failure screen | A tested panel when no GPU starts. | `engine/host/src/unsupported.rs`; `docs/spec/host.md`, "Failure screen" |
| Packaging | `cargo xtask package-itch`: a stored zip of page, JS and Wasm. | `xtask/src/web.rs:202-241` |

### 2. Research summary

| Fact | Source |
| --- | --- |
| A fetch body reads as a stream of chunks, so bytes can be counted for progress. | [S14] |
| `instantiateStreaming` compiles while downloading; it needs `application/wasm`. | [S15] |
| Whether `Content-Length` is the gzipped or the unpacked size is not confirmed (MDN doesn't say). So a progress total may not match the bytes read. | [S19] |
| itch.io: at most 1,000 files, 500 MB unpacked, 200 MB per file. It gzips `html`, `js`, `css`, `svg`, `wasm`, `wav`, `glb`, `pck`; other extensions aren't. `.br` is taken as Brotli. | [S20] |
| The Cache API works in windows, not only service workers; entries "don't expire unless deleted"; HTTPS only. | [S16] |
| Cache API data shares the origin quota and eviction with saves. | [S1] |

### 3. Open questions

**M16-Q1. How are assets packaged?**

| Option | Trade-offs |
| --- | --- |
| A. All inside the Wasm, as today | One file, one progress bar. Static data likely stays in Wasm memory all run, beside decoded copies (my judgment, not measured). |
| B. Code plus one asset pack | Art downloads and caches apart from code. Needs a fetch path and a pack format. |
| C. Code plus per-scene packs | Loads only what a scene needs. Most work; needs per-scene lists. |
| D. B now, with a format that allows C | One pack today; the game may split later. |

My recommendation (judgment): **D**. Pack names should end in an extension itch.io gzips (for example `.pck`) or be pre-compressed [S20].

**M16-Q2. Preload everything, or load per scene?**

| Option | Trade-offs |
| --- | --- |
| A. Preload all before the title | Simple. Longest first wait. |
| B. Title assets first, the rest in the background | Plays sooner. Must block if the player outruns it. |
| C. Per scene, with a loading screen | Least memory. A wait at each scene change. |

The engine supports named groups; the game chooses. My recommendation (judgment): engine groups, with **B** for harvest-1621.

**M16-Q3. What does the progress screen show, and who draws it?**

| Option | Trade-offs |
| --- | --- |
| A. The page draws a bar for the Wasm; the engine draws pack loading | The page fetches the Wasm with a counting stream and hands the Response to `init` [S14][S15]. Two screens to match. |
| B. The engine only | One look. Black until Wasm and GPU are up. |
| C. The page only | The page fetches everything before starting the Wasm. Rust can't show it. |

Content (judgment): the game's title, a bar, and "x of y MB"; no tips. My recommendation (judgment): **A**.

**M16-Q4. What happens when a download fails?**

| Option | Trade-offs |
| --- | --- |
| A. Retry with backoff, then a Retry button | Rides out brief drops. Needs a message for offline. |
| B. A failure panel like the GPU one | Reuses `unsupported`. One failure ends the session. |
| C. Play on with missing art | Degrade, never crash (principle 6). Can look broken. |

Also (judgment): a hash per file in the pack's index, so a damaged download is caught. My recommendation (judgment): **A**, with C only for optional groups.

**M16-Q5. Are downloads cached across visits?**

| Option | Trade-offs |
| --- | --- |
| A. The browser's HTTP cache only | No code. itch.io's cache headers not confirmed. |
| B. The Cache API, keyed by content hash | Reliable repeat loads [S16]. Shares quota and eviction with saves [S1]. |
| C. A service worker | Offline play. More moving parts. |

My recommendation (judgment): **A** now; B if a measured repeat load is slow.

**M16-Q6. Which download budgets apply, and how are they counted?**

The Oct 30 budget is a 20 MB first load (`DECISIONS.md`). Questions: is that transfer size or unpacked size, and what is the total download?

| Option | Trade-offs |
| --- | --- |
| A. Transfer (gzipped) bytes | What the phone downloads. Known only after the CDN compresses. |
| B. Unpacked bytes | Stricter; known at build time; `xtask` can fail the build. |

My recommendation (judgment): **B**, checked by `cargo xtask package-itch`; total download set by the owner.

**M16-Q7. How is decoding kept from hitching?**

| Option | Trade-offs |
| --- | --- |
| A. Main thread, a time slice per frame | No threads. Load takes longer. Fits the 2 s startup budget only if measured. |
| B. Web workers | Real parallel decode. Threads weren't chosen; COOP and COEP headers on itch.io not confirmed. |
| C. Prefer GPU-compressed pages | KTX2 needs little decode (built, `packed.rs`). Doesn't cover audio. |

My recommendation (judgment): **A** with **C**.

**M16-Q8. Native builds: files or embedded?**

| Option | Trade-offs |
| --- | --- |
| A. The same pack files beside the executable | One format everywhere; patchable art. |
| B. Embedded, as today | Nothing to lose on disk. Differs from web. |

My recommendation (judgment): **A**.

### 4. New dependencies the options imply

| Option | Dependency | Note |
| --- | --- | --- |
| M16-Q1 B to D | None: our pack format; zstd decode via ruzstd, already approved (`engine/render/Cargo.toml`) | — |
| M16-Q3 A | None: page JavaScript in the template | My judgment: page JS is not a build step. |
| Web fetch | More web-sys features (`Response`, `ReadableStream` readers; `Cache` for Q5 B) | Feature change to record. |

### 5. Proposed steps

| Step | Change | Tests |
| --- | --- | --- |
| 1 | Pack format, headless: an index of names, sizes and hashes; `xtask` writes, the engine reads. | Round trip; damaged, short and unknown packs rejected; native and Wasm. |
| 2 | Loader state machine, headless: groups, queued, fetching, decoding, ready, failed, retries. | A fake clock and scripted fetch results; progress numbers; replay golden. |
| 3 | Fetchers: files natively, fetch with counted chunks on the web. | Native temp dir; headless Chrome (how the test runner serves a file is not confirmed). |
| 4 | Time-sliced decode into the renderer. | A fake clock bounds each frame's work; the bench's startup measure (trait 2). |
| 5 | Page loader: a bar from the streamed Wasm. | Headless Chrome reads the bar's DOM state and a started game. |
| 6 | Engine loading and failure screens with M1. | Pixels of each state; a missing file shows Retry. |
| 7 | Budget check in `package-itch`. | An over-budget pack fails the task. |
| 8 | Demo document, native and web. | — |

---

## Sources (pages opened Nov 9, 2026)

- [S1] MDN, "Storage quotas and eviction criteria": https://developer.mozilla.org/en-US/docs/Web/API/Storage_API/Storage_quotas_and_eviction_criteria
- [S2] WebKit blog, "Updates to Storage Policy": https://webkit.org/blog/14403/updates-to-storage-policy/
- [S3] WebKit, "Tracking Prevention in WebKit": https://webkit.org/tracking-prevention/
- [S4] WebKit blog, "Full Third-Party Cookie Blocking and More": https://webkit.org/blog/10218/full-third-party-cookie-blocking-and-more/
- [S5] MDN, `env()`: https://developer.mozilla.org/en-US/docs/Web/CSS/env
- [S6] MDN, `<meta name="viewport">`: https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/meta/name/viewport
- [S7] Dear ImGui wiki, "About the IMGUI paradigm": https://github.com/ocornut/imgui/wiki/About-the-IMGUI-paradigm
- [S8] Dear ImGui FAQ: https://github.com/ocornut/imgui/blob/master/docs/FAQ.md
- [S9] egui README: https://github.com/emilk/egui
- [S10] taffy README: https://github.com/DioxusLabs/taffy
- [S11] `bevy_input_focus` docs (0.20.1): https://docs.rs/bevy_input_focus
- [S12] Unity uGUI 2.0, "Navigation Options": https://docs.unity3d.com/Packages/com.unity.ugui@2.0/manual/script-SelectableNavigation.html
- [S13] Godot, `Control` class: https://docs.godotengine.org/en/stable/classes/class_control.html
- [S14] MDN, "Using readable streams": https://developer.mozilla.org/en-US/docs/Web/API/Streams_API/Using_readable_streams
- [S15] MDN, `WebAssembly.instantiateStreaming()`: https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/instantiateStreaming_static
- [S16] MDN, `Cache`: https://developer.mozilla.org/en-US/docs/Web/API/Cache
- [S17] MDN, IndexedDB API: https://developer.mozilla.org/en-US/docs/Web/API/IndexedDB_API
- [S18] MDN, `StorageManager.persist()`: https://developer.mozilla.org/en-US/docs/Web/API/StorageManager/persist
- [S19] MDN, `Content-Length`: https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Length
- [S20] itch.io, "Uploading HTML5 games": https://itch.io/docs/creators/html5
- [S21] itch.io forum, "html5 local storage is lost at every update": https://itch.io/t/2346400/html5-local-storage-is-lost-at-every-update
- [S22] Privacy Sandbox, "Storage partitioning": https://privacysandbox.google.com/3pcd/storage-partitioning
- [S23] W3C, "Understanding SC 1.4.4 Resize Text": https://www.w3.org/WAI/WCAG22/Understanding/resize-text.html
- [S24] Microsoft, "Xbox Accessibility Guideline 101": https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/101

Local sources: winit 0.31.0-beta.4, winit-core, winit-web and web-sys 0.3.107 in the Cargo registry (`~/.cargo/registry/src/index.crates.io-*/`); the generated `target/look-test-web/look_test.js`.
