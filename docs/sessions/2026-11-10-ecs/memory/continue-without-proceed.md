---
name: continue-without-proceed
description: "During 3b-GI, keep moving through milestones and commits without waiting for \"proceed\"; only stop for design questions"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 57f54b00-6c8e-4c24-9885-7d4fcdbf3eba
  modified: 2026-11-03T15:13:03.916Z
---

Keep working through the rest of the 3b-GI sub-phase (M3d onward, to its gate) without asking the owner to say "proceed" between steps. Stop only for design questions, which still go through AskUserQuestion and get recorded in `DECISIONS.md`.

**Why:** the owner said on 2026-11-03: "proceed with rest of sub-phase without me having to type proceed everytime. I only answer design related questions that come up."

**How to apply:** after finishing a step, commit it and start the next one in the same turn. Don't end a turn with "say proceed". CLAUDE.md rule 2 is unchanged: design decisions still go to the owner. Goldens are still eyeballed before recording, and bars are still the owner's to change. Things only the owner can do (device runs, uploads) get listed for them, then work continues on whatever doesn't depend on them.
