# Rough: what is still rough in a game (track Q)

`cargo xtask rough <game folder>` says what in a game is still placeholder, reused or untested. It reads the game's own files by the conventions below.

Decided in `DECISIONS.md`, 2026-11-30, "Track D+Q step 6, the agent tools and the rough report": the report reads a game's manifests and tests. The conventions are mine; nothing more was asked.

## The conventions

| Part | File | Rough when |
| --- | --- | --- |
| Placeholder art | `art/manifest.toml`: `[[asset]]` with `id` and `status` | its `status` isn't `kept` |
| Reused sounds | `data/sounds.toml`: `[[sound]]` with `name` and `uses = [...]` | it has more than one use |
| Untested modules | `src/<module>.rs`, and every `.rs` in `tests/` | no test file names it as `<crate>::<module>` (the crate's name from `Cargo.toml`, its dashes as underscores; `lib` and `main` aren't counted) |

A file a game doesn't have is reported as missing, not an error. A file that doesn't read, such as one with a key given twice, fails the command, naming the file and line.

## The report

```
<game>: what is still rough
art not yet kept: <n>
  <status> (<count>): <ids>
sounds reused: <n>
  <name>: <uses>
untested modules: <n>
  <modules>
```

Statuses are grouped in the manifest's order.

**lanternfold, 2026-11-30.** Its art manifest has two assets with `status` given twice (pickups, lines 311 and 314; wicks, 334 and 337), so the command refuses it. On a copy with the earlier line of each dropped, it reports:
- 22 assets not yet kept: 21 planned and 1 filled;
- 2 sounds reused: jump, used 5 ways, and land, used 5 ways;
- 3 untested modules: `paper`, `shots` and `sound`.

Tests: xtask's `rough::tests`, 1.
