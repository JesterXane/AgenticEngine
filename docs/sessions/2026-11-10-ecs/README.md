# ECS handoff, Nov 10, 2026

Saved at the owner's request before moving to the GPU machine. It covers one long Claude Code session, transcript 4 here. That session ran the ECS track: Phases 3 to 5's showcases and demo documents, Phase 7 (scale and platform proof), the merge of `ecs` into `phase-1-rust`, and most of Phase 6, the engine port.

Read `CLAUDE.md`, `SPEC.md` and `DECISIONS.md` first, as always. This note only says where the ECS stands and what's next.

## Where it stands

- **Everything is on `phase-1-rust`.** Merge commit 494a81a brought in Phase 6 (the merge itself was 64399ae). The `ecs` branch and its worktree (`.claude/worktrees/ecs`) hold nothing that isn't on `phase-1-rust`.
- **Nothing in this session's work has been tested**, at the owner's choice ("run no checks or tests yet"). Only showcase binaries were built and run. Every commit says which tests it owes.
- **The merged tree was not built after the final merge.** The owner stopped the build before the move. Build it first on the new machine.

## Phases

| Phase | Code | Demo document | Owed |
| --- | --- | --- | --- |
| 3, reflection and snapshots | Done | Linked in `ROADMAP.md` | Gate: tests, `check-ecs`, Miri, goldens, sign-off |
| 4, the agent API (`engine-ecs-agent`) | Done | Linked in `ROADMAP.md` | Gate; a decision on two preview frames over 16.7 ms |
| 5, hot reload (`engine-reload`) | Done | [ECS Phase 5: hot reload](https://claude.ai/artifact/CKNh8M2wAv4EY7grawHo7q) | Gate; time the window's real relaunch and a 100K warm restart |
| 7, scale and platform proof | Done | [ECS Phase 7: scale and platform proof](https://claude.ai/artifact/FK7ieR7e3cVwYMHYe6hqAn) | The suite's runs and baselines per platform, the limits report with causes, the Deck run, the gate |
| 6, the engine port | Steps 1 to 7 done; step 8 (showcase) part done | Not made yet | See below |

Phase 7 was done before Phase 6 at the owner's choice.

## Phase 6, where to pick up

The answers and step plan are in `DECISIONS.md`, "ECS Phase 6, the engine port" and "ECS Phase 6 step 5, extraction". The inventory is `docs/design/ecs-port-inventory.md`.

**Done, built:**
1. The renderer's own `NodeId` and node store.
2. `ActorGrid<K>`.
3. The generic scene stack (`Director::run` takes the game's runner).
4. The sample game on the ECS, with `tests/parity.rs` against the old world's recording (`tests/fixtures/old-world-trace.txt`).
5. `engine-extract`.
6. The behavior and physics replay tests on ECS worlds.
7. `engine_core::world` and `::schedule` deleted, and `cargo xtask check` bans them.

**Step 8, the showcase "Old scenes, new engine":**
- **Done:** stills tools `sample-game-shots` and `look-test-shots`.
- **Native result:**
  - all six sample-game checkpoints and both look-test images are byte-identical between the old engine (b26f387) and the port;
  - 13 of the GI level's 15 stills are identical;
  - `lantern-no-gi` and `overview-no-gi` differ by 15 and 3 pixels, but they also differ between two runs of the same binary, old and new alike. That's existing nondeterminism in the GI level's GI-off renders, cause not found. Tell the GI session.
- **Last commit, unbuilt** (0989d6d): the sample game's scripted web mode (`?stop=<step>`), its page, and `cargo xtask web-sample <folder>` for the web stills.

**Next, in order:**
1. Build the merged tree.
2. Build the sample game for wasm32.
3. Run `cargo xtask web-sample <folder>` for the web stills.
4. Re-render the native stills (the scratch copies didn't travel).
5. Have an independent agent review them against `docs/demo-checklist.md`.
6. Make the Phase 6 demo document and link it in `ROADMAP.md`.

**Phase 6's owed tests:**
- the parity test, which is the port's proof;
- the sample game's replay goldens, recorded again because its state hash changed;
- the three replay goldens, never recorded (`[0; 11]`);
- the renderer and sample-game drawn goldens (expected unchanged);
- `engine-extract`'s tests, `xtask`'s, `check-ecs` and Miri.

## Other sessions

- **Track G** waits for Phase 6 on `phase-1-rust` before building (its memory note, and `DECISIONS.md`, "Track G resumes after the ECS merge"). `git log --oneline phase-1-rust..ecs` is now empty, so it can build. Tell that session.
- **3b-GI's** uncommitted `engine/render/src/sort.rs` and its own handoff (`docs/sessions/2026-11-10-3b-gi/`) were left as they were.

## What did not travel

- **Scratch renders:** the stills and logs in the session's temp scratchpad, and the Phase 5 and 7 stills, which are in the demo documents.
- **Untracked folders:** `still_references/` and `engine_plan_docs/`.
- **Claude's memory notes** live outside the repo. Copies are in `memory/` here. To restore them, copy those files into the `memory` folder Claude Code keeps for this repo under `~/.claude/projects/` on the new machine. One note about an unrelated project was left out.

## Files here

- `transcript-4-ecs-phases-3-to-7-and-port.md`: the session, as a readable export. It holds the messages, the owner's answers to question dialogs, and tool calls shortened to one line. Tool outputs and the session's context summaries are left out.
- `memory/`: the project's memory notes and their index, `MEMORY.md`.
