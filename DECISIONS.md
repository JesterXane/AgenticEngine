# Decisions

Every design decision the owner makes is recorded here with its date. Anything not listed under "Decided" needs the owner's answer before it is built (CLAUDE.md rule 2).

## Decided

| Date | Decision |
| --- | --- |
| 2026-10-30 | **Goal:** an agentic engine for AI-assisted indie game development; AI agents build the games and generate their assets, with the owner's creative direction going into asset generation so the results don't feel generic or AI-generated. |
| 2026-10-30 | **Focus:** stylized 2D and 2.5D games, over-the-top fun. |
| 2026-10-30 | **Quality bar:** assets and games at the level of Hollow Knight and Ori and the Blind Forest; those games should be not only doable but surpassable in this engine. |
| 2026-10-30 | **Differentiation:** the engine should have things Unity and Godot don't, giving a reason to use it over them. |
| 2026-10-30 | **Entity system:** fat-struct based and systems-based, not entity-based. |
| 2026-10-30 | **Repo:** `C:\Users\jgodowns\Desktop\AgenticEngine`, a new local git repository separate from Meat Grinder; no remote for now. |
| 2026-10-30 | **Assets:** code-generated assets and model-generated assets (raster images, generated or recorded audio) are both allowed. |
| 2026-10-30 | **Working rules carried over from Meat Grinder:** TDD with tests in every change; never make design decisions without asking; one change per request. |
| 2026-10-30 | **Libraries and build steps:** Meat Grinder's "no libraries, no build step" rule is not carried over; each dependency or build step needs the owner's approval first. |

## Open

Proposed answers come from the research document; none is decided.

| # | Question | Proposed in the research |
| --- | --- | --- |
| 1 | Confirm the Proposed principles and architecture in `SPEC.md`, or change them | As written in `SPEC.md` |
| 2 | Language: plain JavaScript, JavaScript with `// @ts-check` and JSDoc, or TypeScript (which would need a build step for browsers) | Plain JS, optionally `@ts-check` |
| 3 | Targets: minimum iOS Safari version; whether app-store builds are in scope for the first game | Inherit Meat Grinder's (itch.io HTML5, older iOS Safari); wrappers later |
| 4 | Image and audio models: which services; how generated files are stored and versioned; whether a palette rule applies to raster assets | Provenance log per asset (see `SPEC.md`) |
| 5 | Painted-quality art: how much comes from code that paints at load time versus image models | Both allowed; the bar test decides |
| 6 | Should Meat Grinder later import this engine, or stay a reference only | Not decided |
| 7 | Which genre is the first game built on the engine | Not decided |
| 8 | Engine license | Not discussed |
| 9 | Deterministic math scope: all gameplay, or only games with replays or netcode | All gameplay math deterministic |
| 10 | Order of the roadmap phases and their gates | As in `ROADMAP.md` |
