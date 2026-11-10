---
name: tests-only-when-told
description: "Run tests only when the owner says so; never on my own initiative, not even targeted ones (owner, 2026-11-09)"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 57f54b00-6c8e-4c24-9885-7d4fcdbf3eba
  modified: 2026-11-09T19:40:07.130Z
---

Run no tests of any kind (cargo test, xtask test or check, browser tests, look gates) unless the owner says to in that moment. When they do, run only the tests relevant to the work ([[targeted-tests]]). Keep writing tests with the code (CLAUDE.md rule 5); just don't run them unasked.

**Why:** on 2026-11-09, while I had started a background run of every GI GPU test on WARP to check an optimisation, the owner said "cancel the run. and I want to add a rule to never run as a shell and only run tests if I say so." Earlier runs had been slow and repeatedly stopped for low memory. Replaces the narrower "no tests until GI is complete" rule.

**How to apply:** compiling and linting (`cargo check`, `cargo clippy`, `cargo fmt --check`) and running the level's shots or measurement binaries aren't test runs; if unsure whether something counts, ask. A bug fix's red/green run waits for the owner's say-so, so note which tests are owed a run. Commit messages say the tests weren't run. Also see [[no-background-shells]].

**ECS track, 2026-11-09:** the owner said "go through the entire ECS implementation still following guide lines but run no checks or tests yet. I need implementation to be faster." So on the ECS track, don't run `cargo xtask check-ecs`, clippy, fmt checks, builds or tests either until they say so. Keep writing tests, asking design questions and recording decisions; commits say nothing was built or run, and which tests are owed a run. Later that day the owner added: still create the showcase documents along the way. So building and running a showcase's render binaries (native shots, the web renders) to make its demo doc is allowed; tests and checks still wait.
