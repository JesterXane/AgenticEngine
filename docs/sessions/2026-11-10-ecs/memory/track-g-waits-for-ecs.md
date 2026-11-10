---
name: track-g-waits-for-ecs
description: Track G resumed Nov 10 but builds nothing until ECS Phase 6 lands on phase-1-rust; resume list and what Phase 6 already covers
metadata:
  node_type: memory
  type: project
  originSessionId: d5892c4d-8c1b-45ad-95fe-c2f0c4b87e41
  modified: 2026-11-10T19:09:31.787Z
---

On 2026-11-09 the owner paused track G and harvest-1621 until the ECS was merged. On 2026-11-10 `ecs` was merged into `phase-1-rust` (64399ae) and the owner told track G to continue. The same day the owner chose: **track G builds nothing until ECS Phase 6 (the engine port) is on `phase-1-rust`**; until then only ask design questions and record answers. Phase 6 was on step 7 of 8 in the `ecs` worktree (`.claude/worktrees/ecs`) when asked.

**Why:** Phase 6 rewrites code track G builds on: the renderer's scene node id (`NodeId`), engine-ui, `ActorGrid<K>` in engine-physics, and the physics and behavior replay tests. Building wave 2 before it lands would collide.

**How to apply:**
- Before building any track G module, check Phase 6 has landed: `git log --oneline phase-1-rust..ecs` should be empty (or the owner says so).
- Before designing anything, check other branches and worktrees (`git branch -a`, `git worktree list`) for decisions not yet merged.
- Decided Nov 10 (DECISIONS.md, "Track G resumes after the ECS merge"): the style-bible crate keeps the name `engine-agent` (no rename to engine-assets); the general half of `engine/ecs/src/json.rs` moves to `engine_core::json`; track G's per-entity state becomes ECS components through wrapper components in a glue crate (its name and contents are still open).
- Already done by Phase 6, don't redo: old `Handle` uses in engine-physics and engine-ui, the replay tests' old worlds.
- M14 save slots already store byte values, so an ECS `World::save()` fits; only a round-trip test is owed.
- M15 wave 2's 26 questions were answered Nov 10 (DECISIONS.md, "Track G wave 2, M15 the asset pipeline"). Wave 2 design docs are docs/design/g-*.md.

See [[thanksgiving-game-brief]].
