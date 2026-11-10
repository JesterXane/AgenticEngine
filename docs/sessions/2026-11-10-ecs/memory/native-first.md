---
name: native-first
description: "Plan features for native's full quality first, then say what fits on web; web and native may differ"
metadata:
  node_type: memory
  type: project
  originSessionId: 57f54b00-6c8e-4c24-9885-7d4fcdbf3eba
  modified: 2026-11-04T22:50:03.543Z
---

Since 2026-11-04, each feature is designed for native's full quality first, and its plan then says what fits on web. Web still has to run the game, including the 4 ms phone GI budget and the WebGL2 baseline. Web and native may differ in both visuals and simulation, but each build must reproduce its own replays, and the deterministic math lint stays in every crate.

**Why:** the owner said "Web and Native do not have to be byte identical now and the native PC games actually should look better", and chose "Native first, web scales down" over the recommended tier on top of a web baseline.

**How to apply:** every feature plan from 3b-GI M6 on has a native section and a web section. GI presets: the RTX 3060 floor stays 2.0 ms with High, and an Ultra preset serves stronger GPUs. Compute waits for the owner's RTX 5090 machine. Recorded in `DECISIONS.md`, "Native comes first". Related: [[quality-over-lineage]].
