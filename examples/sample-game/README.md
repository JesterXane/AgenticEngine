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
