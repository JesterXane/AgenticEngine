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
