# Demo scene checklist

Every demo scene (a phase or sub-phase gate, and the renders in its demo document) is checked
against this list before its goldens are recorded (`CLAUDE.md` rule 9; `DECISIONS.md`, "Demo
safeguards"). Each item is checked on the real render, not the code. Once the scene lint exists
(`ROADMAP.md`), the measurable items are also enforced by tests.

## Composition

1. **Grounding.** Everything that stands on something touches it: no gap between a base and the
   surface under it (feet, pillars, roots, wheels), and nothing sinks further than the art allows.
2. **Layering.** Nothing crosses something it should sit wholly in front of or behind (grass
   through a cart, a prop half inside a wall). Overlaps that are meant are named in the scene.
3. **Hidden art.** Nothing is drawn where it can't be seen (behind an opaque object, buried under
   a surface, off screen for no reason). The coverage report's prune list must hold only entries
   the scene explains.
4. **Seams.** No visible steps where tiled or repeated sprites meet, and no tiling that reads as a
   pattern (a fence of identical tufts).
5. **Scale and placement.** Sizes are plausible next to each other; repeated things vary in size,
   spacing and timing; nothing is cut off at the frame edge unintentionally.

## Light and colour

6. **Lights read.** Every light visibly lights what it should (a light whose effect can't be seen
   is a hidden feature).
7. **No clipping or black holes.** No large areas blown out to white or crushed to black unless
   meant; no NaN or black frames.
8. **Readable.** The subject and any text read at a glance at the target size.

## Demo panels (off and on comparisons)

9. **One difference.** Each pair differs only by its feature, and the difference is visible at
   the size it is shown. A feature a device lacks says so in its label.
10. **Labels.** Every panel's label is visible and accurate (including the format or tier shown).

## Process

11. The builder checks the renders against this list, then an independent agent (one that did not
    build the scene) reviews them against it and reports every problem with where it is.
12. Every problem is fixed or recorded as a known limit in the demo document before goldens are
    recorded.
