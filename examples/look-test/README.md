# Look test

Phase 3b's gate (`ROADMAP.md`; `DECISIONS.md`, "3b gate plan", "Host render hook" and "3b gate budgets"): two scenes using every 3b look feature, natively and on the web (WebGL2).

- **Run it:** `cargo run -p look-test` opens a window on the diorama; its camera pans on its own, and the arrow keys push it. Space switches to the feature grid and back. The web build (`cargo xtask check`, step "look test web") lands in `target/look-test-web/`.
- **Diorama** (`src/lib.rs`, `diorama`): a stone arch at dusk, 960×540 logical, centred on the origin. A still sky gradient; far hills in a half-scale, blurred, fogged layer group; the middle with ground, a lit rock arch with six-way light maps, a torch (point light, a hot core in its glow, heat haze) with glowing coals whose shape lights light the ground, a spot light and a dusty light ray through the arch, a hand-drawn cart and swaying grass; a blurred near group; a cut-paper title on the screen pass; bloom, the final pass (exposure, tone mapping, a dusk LUT made in code, vignette, dither) and motion blur from the camera's pan.
- **Feature grid** (`src/grid.rs`): fifteen panels, each feature off (left) and on (right), each side its own 320×180 frame with its own groups and settings, composed into 1920×1080 under a title row. The window shows it through the host's `Game::render`.
- **Art:** painted in code by `cargo xtask gen-look-art` (`xtask/src/look_art.rs`) into `art/`, and packed by `pack-atlas` into compressed pages in `assets/`; a test checks both match a fresh run.
- **Tests:**
    - `tests/look_gate.rs` (WARP, lavapipe) and `tests/look_browser.rs` (SwiftShader): both scenes at 1920×1080 with exact goldens, after sanity checks (`tests/common`): the flame is bright, the title is intact, the frame isn't black, the panning frame differs from the still one only where motion blur exists, each grid panel's halves differ (except motion blur without it, and compression without compressed formats).
    - `tests/look_budget.rs` (WARP): the coverage report (at most 2.75 layers a pixel, peak 8, only the 3 known prune entries) and the pass cost with and without motion blur.
