---
name: miri-at-phase-end
description: "On the ECS track, run Miri once at the end of each phase, not before each commit"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 5a2ac29a-f82d-4daa-a0ec-49f84f3de9ea
  modified: 2026-11-06T16:42:17.557Z
---

On the ECS track, finish the entire phase before running Miri. Commits within a phase run `cargo xtask check-ecs` (format, clippy, native and Wasm tests) without it, and `cargo xtask miri-ecs` runs at the phase's gate.

**Why:** the owner said on 2026-11-04, "from now on, finish entire phase before miri." Miri took about 13 minutes per commit and held up the next step.

**How to apply:** don't run Miri between steps, and say in commit messages that it didn't run. Run it before reporting a gate, and fix what it finds before asking for sign-off. Related: [[targeted-tests]].

At Phase 1's gate (2026-11-05), Miri was stopped twice for the machine's low memory, and the owner answered "skip miri": the rest of that gate went ahead with 10 of the 19 test files that run under Miri checked. A shell stopped for memory can leave Miri's processes running; check for them before calling a run dead. That was for Phase 1 only; still run Miri at later gates unless told otherwise.
