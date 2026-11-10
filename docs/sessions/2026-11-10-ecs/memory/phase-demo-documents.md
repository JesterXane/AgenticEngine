---
name: phase-demo-documents
description: "Every finished phase/sub-phase of AgenticEngine needs a Claude document demoing its features with real screenshots, checked against the demo checklist with an independent review"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 57f54b00-6c8e-4c24-9885-7d4fcdbf3eba
  modified: 2026-11-01T18:19:17.596Z
---

When any roadmap phase or sub-phase is finished (from 3b on, Nov 1, 2026), make a Claude document
showcasing every feature it added, with screenshots: before/after where it matters, at minimum each
feature shown working. Screenshots must be real engine renders (test rasterizers or a real window),
never mockups; every claim sourced or measured. Link it from ROADMAP.md. Also in CLAUDE.md rule 9.

Before a demo scene's goldens are recorded: check the renders against `docs/demo-checklist.md`,
then have an independent agent (not the builder) review them against it; once the scene lint
(roadmap 3b-lint) exists, its tests must pass too. The owner did not ask for a sign-off step.

**Why:** the owner wants visible proof of each phase's results, with no assumptions or guessing; the
3b diorama shipped floating grass, grass crossing a cart and floating arch feet that my own review
missed, and the owner noticed.

**How to apply:** treat the demo document as part of finishing a phase/sub-phase; never rely on my
own look alone for composition. Related: [[quality-over-lineage]].
