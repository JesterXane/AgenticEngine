# engine-popup: the paper and pop-up kit (track F)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track F, the paper and pop-up kit" and "Track F: the plan"):
- The paper look moves out of bar-test's and lanternfold's game code into this crate, reversing Nov 16.
- The spring's default overshoot is lanternfold's.
- Each step keeps both games' frames identical.

## The pop-up primitive (step 1)

- A `Piece` is a box (x, y, width, height; y down), a `Motion`, a `Curve` and whether it trembles.
- **Motions:**
  - `Stand` rises from its foot, drawn from its bottom left corner. Folded, it keeps a sliver of `FLAT` (0.02).
  - `Swing(1)` or `Swing(-1)` stands upright at a hinge at its left or right end and swings down flat. A right-hinged piece is drawn mirrored.
  - `Slide(dx, dy)` slides by an offset.
  - `Page` opens like a page hinged at its left edge, down to a tenth of its width.
- **Curves:**
  - `Curve::POP` is lanternfold's ease-out-back of strength 1.4, about 8% past.
  - `Curve::Smooth` is a smoothstep, as lanternfold's doors use.
- **`Piece::pose(up, trembling, time)`** gives the card's transform, using lanternfold's arithmetic operation for operation. A trembling piece shakes by `TREMBLE`: 0.025 rad at 52 rad/s.
- **`read_pieces`** reads `[[piece]]` entries:
  - `box`, `motion` (`stand`, `swing` with `hinge`, `slide` with `by`, or `page`);
  - optional `curve` (`pop` by default, or `smooth`) and `tremble`.
  - Errors name their line.

**Mine, not asked:**
- the motions' names and the TOML keys;
- `Slide` (lanternfold has none yet);
- the state of a piece (how far up, its timers) staying with the game, which knows what makes it rise.

Tests: `tests/piece.rs`, 6:
- the curves equal lanternfold's, bit for bit;
- each motion's pose equals lanternfold's;
- the tremble;
- the TOML entry and its errors.

## Paper art made at load (step 2)

`engine_popup::art`, moved unchanged out of bar-test's and lanternfold's `cutout.rs`:
- `paper(image, r)`: the picture painted on cream paper (`PAPER`), cut round its silhouette grown by `r` pixels;
- `rim(image, r)`: that grown silhouette in white, to be tinted and drawn behind the picture;
- `shadow(image)`: a soft white silhouette at half size, blurred, to be tinted dark.

The silhouette is the paint at least half opaque (`SILHOUETTE`). It is grown round by true distance, using Felzenszwalb and Huttenlocher's distance transform.

Each game keeps the code that adds the art to its atlas, by number in bar-test and by name in lanternfold.

Tests: `tests/art.rs`, 4:
- a rim is grown round;
- paper is paint on cream, cut away beyond the rim;
- a shadow is half size and soft;
- the bytes of all three against a golden.
bar-test's stills are byte-identical before and after the move.

## Fold-up cards (step 3)

`engine_popup::fold`, moved unchanged out of both games' `vignette.rs`:
- **`FoldUp::new(view_width)`** sets a band of 300 screen pixels and a sliver of 0.02.
  - `standing_at(x, half)` says how far up a piece hinged at screen x stands. It rises over the band in from either edge, with its own half width counted, eased by `Curve::Smooth`, and is never flatter than the sliver.
  - `standing(x, half, cx)` does the same for a world x against the view's middle.
- **`card_pose(at, scale, mirror, up)`** gives a card's transform.
- **`shadow_of(at, offset, card)`** gives its shadow's transform, moved by `CARD_SHADOW` (26, 18) or `FIGURE_SHADOW` (12, 8) screen pixels.

Tests: `tests/fold.rs`, 2: standing and the poses, bit for bit against the games' arithmetic. bar-test's stills are byte-identical, and lanternfold's parity and pixel tests pass.

## The book's pictures (step 4)

`engine_popup::book`, moved unchanged out of both games' `vignette.rs`, makes the book's pictures at load:
- `grain(size)`: the paper's grain, a fine tooth over a broad mottling, mostly clear;
- `pages(width)`: the page edge, cream ruled with page lines;
- `gutter()`: the gutter's shadow, deepening toward the crease;
- `facing(paper)`: the facing page, rising out of the crease's dark.

`GRAIN_SIZE`, `PAGE_EDGE` and `FACING_PAPER` are the games' values, and `noise` and `smooth` are the hashes the pictures use. Where each picture goes in the scene stays the game's.

Tests: `tests/book.rs`, 5:
- the grain is mostly clear;
- the page edge is ruled;
- the gutter deepens;
- the facing page rises to its paper;
- every picture's bytes against a golden.
