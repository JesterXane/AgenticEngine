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

## Still to build

- **Step 2:** glyphs. An action's binding, looked up from the `ActionMap` for a device; its glyph by name, or the engine's fallback.
- **Step 3:** device changes. The glyph follows the input's last device.
- **Step 4:** lanternfold's lost page for one power uses the page. Then the demo document.
