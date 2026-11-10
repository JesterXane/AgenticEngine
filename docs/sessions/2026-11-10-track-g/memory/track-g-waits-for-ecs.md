---
name: track-g-waits-for-ecs
description: "Track G may build wave 2 since ECS Phase 6 landed on phase-1-rust (494a81a, Nov 10); what Phase 6 already covers and the Nov 10 resume decisions"
metadata:
  node_type: memory
  type: project
  originSessionId: d5892c4d-8c1b-45ad-95fe-c2f0c4b87e41
  modified: 2026-11-10T19:35:46.292Z
---

On 2026-11-09 the owner paused track G and harvest-1621 until the ECS was merged. On 2026-11-10 `ecs` was merged into `phase-1-rust` (64399ae), the owner told track G to continue, and chose that track G builds nothing until ECS Phase 6 (the engine port) is on `phase-1-rust`. Phase 6 landed later that day (merge commit 494a81a), so wave 2 may be built. No wave 2 code existed as of that evening.

**Why:** Phase 6 rewrote code track G builds on: the renderer's scene node id (`NodeId`), engine-ui, `ActorGrid<K>` in engine-physics, the physics and behavior replay tests, and it deleted `engine_core::world` and `schedule`.

**How to apply:**
- Reread the ported code before building a track G module; wave 2's design docs (docs/design/g-*.md) were written against the old world.
- Before designing anything, check other branches and worktrees (`git branch -a`, `git worktree list`) for decisions not yet merged.
- Decided Nov 10 (DECISIONS.md, "Track G resumes after the ECS merge"): the style-bible crate keeps the name `engine-agent`; the general half of `engine/ecs/src/json.rs` moves to `engine_core::json`; track G's per-entity state becomes ECS components through wrapper components in a glue crate (its name and contents are still open).
- Already done by Phase 6, don't redo: old `Handle` uses in engine-physics and engine-ui, the replay tests' old worlds.
- M14 save slots already store byte values, so an ECS `World::save()` fits; only a round-trip test is owed.
- M15 wave 2's 26 questions were answered Nov 10 (DECISIONS.md, "Track G wave 2, M15 the asset pipeline").
- Another session built particles on phase-1-rust on Nov 10; check it against track G's M7 before starting M7.
- The handoff for the move to the RTX 5090 box is docs/sessions/2026-11-10-track-g/ in the repo.

See [[thanksgiving-game-brief]].
