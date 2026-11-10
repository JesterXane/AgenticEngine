# Track G handoff, Nov 10, 2026

Saved at the owner's request before moving work to the RTX 5090 dev box. It covers two Claude Code sessions: the Thanksgiving game's pre-production and track G's wave 1 (session 1), and track G's resume after the ECS merge (session 2).

Read `CLAUDE.md`, `SPEC.md` and `DECISIONS.md` first, as always. This note only says where track G stands and what did not travel with the repo.

## Where track G stands

- **Free to build wave 2.** The owner chose on Nov 10 that track G builds nothing until ECS Phase 6 (the engine port) is on `phase-1-rust` (`DECISIONS.md`, "Track G resumes after the ECS merge"). Phase 6 landed later the same day, in merge commit 494a81a, so that condition is met. No wave 2 code has been written yet.
- **Start by rereading the ported code:** Phase 6 changed the renderer's node id to `NodeId`, made `ActorGrid<K>` generic, added `engine-extract` and deleted the old `engine_core::world` and `schedule`.
- **Another session built particles** on `phase-1-rust` on Nov 10 (commits "particles step 1" and "step 2"). Check it against track G's M7 before starting M7.
- **Wave 1** (M1, M3 part A, M4, M6 steps 1 and 5, M8, M11, M12, M14, M15 wave 1, M16) is committed on `phase-1-rust`, every commit marked untested. Golden constants set to 0 are owed a first run.
- **Wave 2** is designed and answered, not built: M2, M5, M3 parts C and E with music loops, the rest of M6, M7, M9, M13 and M15 wave 2. The design documents are `docs/design/g-*.md`; the answers are the Nov 9 and Nov 10 track G rows in `DECISIONS.md`.

## Decided on Nov 10 (session 2)

- The style-bible crate keeps the name `engine-agent`.
- The general half of `engine/ecs/src/json.rs` moves to `engine_core::json`; the asset pipeline uses it.
- Track G's per-entity state becomes ECS components through wrapper components in a glue crate. Its name and contents are still open.
- All 26 asset-pipeline questions (M15-Q14 to Q39) are answered. Six answers differ from the document's recommendations: the tools run on the 5090 machine itself, our own HTTP client, audio with a level critic, the GPU style critic now, a figure-ground field now, and a GPU-time budget per recipe.

## Still open or owed

- **Open design points:** the glue crate; the audio level measure; the figure-ground field's spelling and the bible's format version; how sessions or agents run on the 5090 machine; the game's title; how harvest-1621 references the engine; scent and wind as animal senses.
- **Owed by the owner:** approval of the CSD style critic's code licence before it is installed; the iPhone audio prototype (`prototypes/p10-audio-worklet/`) and storage test (`docs/device-tests/itch-storage/`); the RTX 5090 model test.
- **Owed tests:** an ECS world save round-tripping through a save slot; every wave 1 test run.

## What did not travel with this commit

- **The game repo:** `harvest-1621` is a separate repo beside this one, pushed as its own private GitHub repo. It holds only `CLAUDE.md`, `SPEC.md` and `DECISIONS.md` so far; no game code exists yet.
- **Meat Grinder:** the two reference checkouts named in `CLAUDE.md` rule 7.
- **Claude's memory notes** live outside the repo. Copies are in `memory/` here. To restore them, copy those files into the `memory` folder Claude Code keeps for this repo under `~/.claude/projects/` on the new machine. One note about an unrelated project was left out.

## Files here

- `transcript-1-thanksgiving-game.md`: session 1, readable export.
- `transcript-2-track-g-resume.md`: session 2, readable export, up to the point this was saved.
- `memory/`: the project's memory notes and their index, `MEMORY.md`.

The exports hold the messages, the owner's answers to question dialogs, and tool calls shortened to one line. Tool outputs are left out. The brief for the game is [Thanksgiving Game: Pre-production Design Brief](https://claude.ai/artifact/N9wiNUHVd1bgW6t4RfKUin).
