---
name: thanksgiving-game-brief
description: "Owner's 1621 Thanksgiving hunt+cook game (answered Nov 9, 2026): brief link, key answers, what is still open"
metadata:
  node_type: memory
  type: project
  originSessionId: a6d6dcd9-7cb3-4563-a659-26ef89113a41
  modified: 2026-11-09T19:38:18.586Z
---

Cozy Thanksgiving game, set at the 1621 Plymouth harvest and historically grounded. It comes before the metroidvania. Public release target is Nov 26, 2026, on web and phone browsers only, single player. Play is split like Dave the Diver: a gathering round (2.5D diorama first-person hunting with free roam, fishing, foraging), then an Overcooked-style cook round. Endless days with no game over. Hand-painted at the engine's bar-test level, lit by GI. The game lives in its own new repo; game-specific systems stay in the game. Brief with the full decision log: https://claude.ai/artifact/N9wiNUHVd1bgW6t4RfKUin. Engine-level answers are in DECISIONS.md (2026-11-09 row).

**Why:** the owner answered every question on 2026-11-09. 3b-GI continues. The owner wants the other needed modules planned as general engine modules, which they run in other sessions.

**How to apply:** the owner chose no cuts. The 1621 research and the owner's picks are in the brief: its "1621 research" tab and its decision log. The engine module plan (M1–M16) is in docs/design/game-modules-plan.md and as ROADMAP track "G, first-game modules", beside 3b-GI. The owner continued despite the feasibility concern. The plan, with its three-wave order, was approved as proposed on Nov 9. Track G rules (Nov 9): write tests but don't run them until 3b-GI is code complete, and commit marked untested. Work in the same tree as the GI session and stage only your own files, because that session leaves uncommitted edits, sometimes in DECISIONS.md. Wave 1 design-question docs are docs/design/g-*.md. Each module's own design questions are still asked in the session that builds it. The game repo is C:\Users\jgodowns\Desktop\harvest-1621 (git init, docs only, uncommitted). Still open: the title, how the engine dependency is referenced, and scent/wind. Never generate Wôpanâak text (English only, plus names already printed in the sources). Never fill these gaps with assumptions; see [[phase-demo-documents]].
