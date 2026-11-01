# AgenticEngine: working rules

1. **Read `SPEC.md` first**, at the start of every session and before any change. It is the source of truth for what the engine is. Read `DECISIONS.md` next: it says what is decided and what is still open. Read the system file under `docs/spec/` for whatever you are about to touch.
2. **Never make design decisions on your own.** If something isn't covered by `SPEC.md` and `DECISIONS.md`, or is marked **Proposed** or **Open**, ask me before building it. Don't guess, assume, or fill gaps with your own design choices. When I answer, record the decision in `DECISIONS.md` with the date.
3. **One change per request.** Do only what the request asks. Don't bundle in extra fixes, refactors, or features.
4. **No new dependency or build step without asking.** There is no blanket ban, but adding a library, a package manager, a bundler, a transpiler or any build step is a design decision: ask first and record it in `DECISIONS.md`.
5. **Use TDD. Minimizing bugs as we go is paramount.**
   - **I should never have to ask for tests.** Everything you create or edit gets tests as part of that same change. A change without tests isn't done.
   - **Red, green, refactor:** for every feature or bug fix, write a failing test first, then the code to pass it, then clean up. A bug fix starts with a test that reproduces the bug.
   - **Logic tests** run with `cargo test`. Engine logic stays in plain crates that run headless, with no window or GPU, so it can be tested directly.
   - **Drawing and audio tests** use stand-ins: a recording render backend that logs draw commands, and a recording audio sink. Pixel-level checks render offscreen, natively and in headless Chrome for the web build.
   - **Replay test:** the native and WebAssembly builds must reach identical state hashes from the same inputs.
   - **Golden hashes** live as constants in test code. Changing one means simulation behavior changed: the commit message must say what changed and why.
   - During development, run only the test files affected by the change. Run the full suite (`cargo xtask check`) before every commit. Never skip, weaken, or delete a test to get a pass.
6. **Facts need sources.** When you state a fact about a browser, an API, another engine or a paper, cite the page you opened. If you couldn't confirm it, say "not confirmed". Label your own design ideas and judgments as such.
7. **Meat Grinder is the reference, not this repo.** Its code lives at `C:\Users\jgodowns\Desktop\MeatGrinder` (gore-engine branch, with uncommitted work) and `C:\Users\jgodowns\Desktop\MeatGrinder-reuse-research` (master). Read it freely to port modules (see `docs/source-map.md`); never modify it from a session in this repo.
8. **Keep instruction files short.** This file stays under 200 lines. Put each system's detail in its own `docs/spec/<system>.md`, created when that system is first built, rather than growing `SPEC.md`.
9. **Every finished phase and sub-phase gets a demo document.** When a phase or sub-phase (for example 3b) is finished, make a Claude document that showcases each feature it added, with screenshots: before and after where it matters, and at minimum every feature shown working. Screenshots must be real renders from the engine (the test rasterizers or a real window), never mockups. Every claim in it follows rule 6. Applies from Nov 1, 2026 on (3b is the first); link the document in `ROADMAP.md`.
