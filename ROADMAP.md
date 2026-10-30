# Roadmap

Adapted from the research document's roadmap for a separate repo. In the research, Meat Grinder was the first customer; here it is a reference to port from (whether it later imports the engine is open). The **phase order is Decided** (Oct 30). Store builds are in scope for the first game, but where the wrapper work goes is **Open** (`DECISIONS.md`, question 3).

## Phase 0: Ship Meat Grinder (in its own repo)

Meat Grinder releases Oct 31, 2026. Items the research flagged for that launch are listed in the research doc's Open questions (iPhone audio session, the unprefixed `intro_seen` save key, itch.io's AI disclosure, and `structuredClone` on iOS below 15.4 if the physics deaths ship). They are Meat Grinder work, not this repo's.

## Phase 1: Foundations

**Open (Oct 30):** this list was written for a JavaScript port. The engine is now Rust with wgpu, so the test kit's stand-ins (recording render backend, recording audio sink), the old-Safari checks and the platform modules need re-planning with the owner. PCG32 is done (`docs/spec/core.md`).

- Test kit first: recording 2D context, fake AudioContext, browser stand-ins (EventTarget input, in-memory and throwing storage, fake fonts and clipboard), seeded PRNG, an old-Safari environment helper that also removes `structuredClone`.
- Deterministic math module: integer hash, seeded PRNG, easing, and trig built from exactly specified operations.
- Platform modules ported with settings passed in: fixed-step loop, canvas fit, font wait, share, storage (namespaced keys, versions, migrations), input as an action map.

**Gate:** each ported module has tests (ported from Meat Grinder's where they exist) and the full suite passes.

## Phase 2: Systems-first core

Fat-struct world, scheduler with declared reads and writes, event queues, timeline and tweens, scene stack, camera.

**Gate:** a small sample game runs entirely on systems, and a recorded input log replays to the same state hash.

## Phase 3: Look, juice, sound, and the agent pipeline

WebGL2 renderer with Canvas 2D fallback and context-loss handling; ink figures, hand-drawn pen, letters, lighting, post-processing; particles and the spectacle kit; audio mixer, synth kit, voices, sequencer; style bible, asset recipes, model-asset path, critics, contact sheets, provenance log.

**Gate:** palette and image checks pass, and the **bar test** scene (`SPEC.md`) passes the owner's side-by-side review.

## Phase 4: Physics and behavior

Port `engine/gore` (fix its README test command); platformer movement layer; hitboxes and hurtboxes; broadphase grid; decision systems and pathfinding; neural-net brain with offline training.

**Gate:** a trained NPC clears a test level.

## Phase 5: First new game

Genre open (`DECISIONS.md`, question 7). Built from engine modules plus its own content, `SPEC.md` and config, with the genre pack it needs.

## Starting the first build session

1. Read `CLAUDE.md`, `SPEC.md`, `DECISIONS.md`, this file.
2. Ask the owner to confirm or change the Open items needed for Phase 1 (questions 1, 3 and 10 were answered Oct 30; question 2, language, is still open).
3. Record the answers in `DECISIONS.md`, then start Phase 1 with its test kit, one change per request.
