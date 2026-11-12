# Sample game

Phase 2's gate (`ROADMAP.md`): an original tiny side-scroller running entirely on engine systems (`DECISIONS.md`, "Sample game").

- **Play:** run with the arrows, A and D, or the d-pad. Jump with Space, Up, W or the bottom face button. Escape or Start pauses. Collect sparks, avoid the two patrolling enemies (a hit costs a life, with a hit-stop and a second of safety), and reach the exit.
- **Engine parts:**
    - `World` with `PLAYER`, `SPARK` and `ENEMY` flags;
    - one `Schedule` per scene (play, paused, win, over), with checked declarations (`Sim::plan()`);
    - the `collects` and `hits` queues and a `sounds` outbox;
    - `ScaledClock` hit-stops;
    - a `Playhead` for the safe time after a hit;
    - `SceneStack` and `Director`;
    - `Camera` (window, push zone and spring on x; window, platform snapping and lerp on y; level edges).
- **Pausing:** a scene's inbox keeps the press that opens the pause scene from also closing it, and the press that closes it from also reopening it.
- **Movement:** box-versus-tile movement is the game's own (engine physics is Phase 4).
- **Run it:** `cargo run -p sample-game` opens a blank window and prints sounds and scene changes. Nothing is drawn until Phase 3. Losing focus pauses play.
- **Tests:**
    - `tests/sim.rs`: the rules.
    - `tests/host.rs`: the game in the host's runner.
    - `tests/replay.rs`: the gate, a scripted playthrough that collects two sparks, pauses and resumes, takes a hit and wins, with golden checkpoints on native and WebAssembly.
    - `tests/characters.rs` and `tests/characters_gpu.rs`: 3c-A's gate (`src/characters.rs`, checklist trait 19). A cut-out villager rig walks, crossfades into idle, blinks by a keyed sprite swap, keeps its boots planted on the ground (its hips shifted after the clip), holds its musket in both hands (a second two-bone IK puts the back hand on the stock) and raises it by two-bone IK, beside a flipbook turkey pecking. Its renders went through four independent reviews against `docs/demo-checklist.md` before the goldens were recorded. The replay golden checkpoints hold on native and WebAssembly, and pixel goldens on WARP and lavapipe cover the walk, the blend (twice, plus once between two steps) and the IK. The characters have their own scene, so the game's own goldens (the WebGPU ones were recorded on the pinned Intel GPU) don't move.
