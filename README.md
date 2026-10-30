# AgenticEngine

An agentic engine for AI-assisted indie game development: AI agents build stylized, over-the-top 2D and 2.5D games and generate their assets under the owner's creative direction. Quality bar: Hollow Knight and Ori and the Blind Forest.

**Status:** specification only. No engine code yet. Built from Meat Grinder, the owner's shipped browser game, which is the reference implementation.

## Files

| File | What it is |
| --- | --- |
| `CLAUDE.md` | Working rules for every AI session in this repo |
| `SPEC.md` | What the engine is, with each part marked Decided, Proposed or Open |
| `DECISIONS.md` | Every owner decision with its date, and the open questions |
| `ROADMAP.md` | Proposed build phases and gates, and how to start the first session |
| `docs/research.md` | Condensed research findings and measurements |
| `docs/source-map.md` | Which Meat Grinder file each engine module ports from |
| `docs/spec/` | One file per system, added when that system is built |

Full research document: https://claude.ai/artifact/LYi2Ca6FxsTfThd6jrfVTU

## Tests

`node --test` (Node's built-in runner). There are no tests yet because there is no code yet; the first build phase starts with the test kit.
