# Story: the tutorial page (track L)

`engine-story` holds track L's two halves:
- **The pictured tutorial page:** built now.
- **The cutscene sequencer:** later in the track order.

Decided in `DECISIONS.md` on 2026-11-19:
- "Track L, the tutorial page":
    - the figure is the game's own rig;
    - glyphs are the game's pictures, with an engine fallback;
    - the crate is new;
    - four steps.
- "Track L step 1, the page as data".

## Step 1: the page as data

A page is one TOML file, read with engine-agent's reader. Its names follow engine-assets' rules, and its places are fractions of the card.

| Table | Key | What it is |
| --- | --- | --- |
| `[page]` | `name` | the page's name |
| | `card` | the card's picture, by name |
| | `size` | the card's size in screen units |
| `[figure]` | `name` | a figure the game registers |
| | `clip` | the clip it loops |
| | `at` | where its feet stand on the card |
| | `scale` | its scale |
| `[glyph]` | `action` | the action whose button is shown (drawn from step 2) |
| | `at` | where the glyph sits on the card |
| | `size` | the glyph's size |

`PageDoc::read` reads a file. A missing key, an unknown key or table, a bad name or a bad value is reported with its line or table.

**Building a page.** `Page::build` puts a page in the screen pass:
- **Its node:** a group node, a sort root, at the card's bottom middle.
- **The card:** a sprite of its picture, found by name in an engine-assets registry and anchored at its bottom edge.
- **The figure:** made by the game, under the card's node, at the page's feet point and scale.

The game registers figures in `Figures`, as functions that make a cutout `Figure` playing a given clip. A figure the game didn't register, a clip it lacks, or a card picture missing from the registry names the page's line; a missing picture also lists its near names.

**Opening and closing.** `open` and `close` fold the page up from flat, or back:
- the fold takes `FOLD_TIME`, 0.25 s;
- the page's height is scaled about its bottom edge, eased with a smoothstep;
- folded, the page isn't drawn and its figure doesn't step.

`step` moves both the fold and the figure's clip.

**Mine, not asked:**
- the smoothstep easing;
- the figure not stepping while folded;
- the card's texels taken whole (no crop key).

Tests: `tests/page.rs`, 4, native and wasm.

## Step 2: glyphs

**Decided** (`DECISIONS.md`, 2026-11-19, "Track L step 2, glyphs"). `engine_story::glyph`:
- **`glyph_name(button)`:** `glyph/keyboard/<key>` or `glyph/pad/<button>`, made from the key's W3C code or the Standard Gamepad position, with a dash before each capital after the first. So `space`, `key-a`, `arrow-left`, `digit1`, `south` and `d-pad-up`. Every key's name is a valid asset name (tested).
- **`button_for(map, action, device)`:** of the action's bindings, the first bound on the device. It reads engine-platform's new `ActionMap::buttons_of`, the buttons in bound order.
- **`fallback(button, size)`:** the engine's paper cap, centred, with its width and height. A key gets its name in cut-paper capitals, the cap widening to fit; arrows get arrow shapes. A face button is a diamond of four circles with its own filled, and the d-pad a cross with its arm filled, each on the same cap (so they read on a dark board and on a cream card alike; added after track L's demo review, mine); other pad buttons a labelled cap. Mouse, touch and virtual buttons have none.

`Page::show_button` puts a button's glyph at the page's glyph place, replacing any before:
- **the game's picture,** when its registry and sizes have the name, `size` tall at its own aspect;
- **otherwise the fallback,** drawn as a mesh id the game chooses, with the shape handed back for the game to load into its renderer.

**Mine, not asked:**
- the key labels (sides dropped; CTRL, ESC, BKSP);
- the pad labels (LB, RB, LT, RT, LS, RS, SELECT, START, HOME);
- the cap's colours, corner and edge;
- the letters at 0.42 of the glyph's size.

Tests: `tests/glyph.rs`, 3, and `tests/page.rs`, 5 (one new), native and wasm.

## Step 3: device changes

**Decided** (`DECISIONS.md`, 2026-11-19, "Track L step 3, device changes"). `Page::follow` takes the step's `InputFrame::last_device`, and a function giving the button for a device (usually `button_for` on the game's map and action):
- **A keyboard or a pad used last:** its glyph shows at once, through `show_button`. The fallback shape comes back when there is one to load.
- **The mouse, a pen or touch:** the glyph showing stays.
- **Before any input:** the keyboard's glyph shows.
- **While the device stays the same:** nothing changes and nothing comes back.

The fallback is drawn as mesh `mesh_of(device)`, a mesh id per device, so a game can load each device's shape once, at load (mine, from lanternfold's integration: its renderer is reached only at load).

Track L's done-when, "the tutorial page shows the right glyph when the device changes", is `tests/device.rs`. It drives real input events through an `ActionMap` and checks four things: the keyboard's picture before input, the pad's cap once a pad button is pressed, the pad's cap still after the mouse moves and clicks, and the keyboard again after a key.

## Step 4: lanternfold's first page

**Decided** (`DECISIONS.md`, 2026-11-19, "Track L step 4, lanternfold's first page"); lanternfold 32f0a2d, `src/pages.rs`. It is the double jump's page:
- **The page file:** `data/pages/double-jump.page.toml`.
- **The card:** painted in code as `page/paper`.
- **The figure:** the wanderer, looping a double jump.
- **The button:** jump's, as the engine's caps. Both are loaded at load as their own meshes, through `follow`'s per-device mesh.

With every power on, the page folds up at room 1's start and folds away at the first double jump.

**The clip:** the live wanderer has no clips, so lanternfold samples its own per-step pose through a real double jump (the engine's controller, the game's tuning, the clothes swinging) into a looping bone clip. Its rise is lowered to fit the card.

**Goldens:** the card renumbered lanternfold's textures and repacked its atlas, so its parity and room-pixel goldens were re-recorded:
- the walk changed only in texture ids, shown by hashing with the ids blanked;
- room 1's picture moved one pixel by one level.

## Still to build

- Nothing for the tutorial page: its demo document is linked in `ROADMAP.md`.
- **Later, asked when IM Fell is baked:** lanternfold's painted blank buttons with the label in its font, as a glyph style.
- **Later in the track order:** L's cutscene sequencer.
