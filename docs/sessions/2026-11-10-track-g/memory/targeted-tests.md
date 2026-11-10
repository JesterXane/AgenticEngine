---
name: targeted-tests
description: "Never run the entire test suite; run only the tests relevant to the current work. Develop a whole step, then run its tests in parallel with the demo, then review the demo"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 57f54b00-6c8e-4c24-9885-7d4fcdbf3eba
  modified: 2026-11-08T01:49:55.237Z
---

Workflow for each step, sub-phase and phase, in the owner's order:
1. Do all the development for it.
2. At its end, create the demo proof of implementation; its tests run when the owner says so ([[tests-only-when-told]]), in the foreground ([[no-background-shells]]).
3. Review the demo for visual issues.

The demo runs and checks both a native and a web version, and the artifact holds both (owner, Nov 4).

**Never run the entire suite** (`cargo xtask check`, `cargo xtask test --workspace`, or an unfiltered `cargo test`). Run only the tests relevant to what is being worked on. This overrides CLAUDE.md rule 5's "run the full suite before every commit", and the earlier "full suite once all phases are complete", until the owner says otherwise.

**Why:** the owner said on 2026-11-04, "to increase speed only run tests that are for whatever has been changed", and on 2026-11-07, after a whole-workspace run was started to measure test speed, "never run entire suite just the tests that are relevant to what you are working on". A full native run had reached about 22 minutes (later 73+ minutes for the GPU file alone), with browsers more.

**How to apply:** tests are still written with the code (CLAUDE.md rule 5: a change without tests isn't done), and bug fixes still get a test that's seen to fail. Pick filters by the change, such as `--test gpu -- gi_` for GI shader work, and don't rerun what passed on the same code. Even to measure the runner's speed, time a relevant subset, not everything. Commit messages say which tests ran and that the full suite didn't. Design questions still stop work ([[continue-without-proceed]]). Demo renders are real engine renders ([[phase-demo-documents]]).
