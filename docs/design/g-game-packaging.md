# Track G: packaging a game that lives outside the engine (engine gap 2): design draft

**Status: Decided** (written Nov 15, 2026; the owner answered the questions in section 9 the same day: Q1 xtask learns an outside crate; Q2 both budgets, 50 MB in all and 20 MB first load; Q3 nothing to shrink the Wasm until a budget fails; Q4 the release pin stands, on a `release` branch with tags; Q5 the engine exposes its font; Q6 pack sizes from each pack's index; Q7 the release checklist enforced by the release build; Q8 upload with itch.io's `butler` tool, a new tool (rule 4) the owner chose). The answers are recorded in `DECISIONS.md`, "Track G, packaging a game that lives outside the engine". Nothing is built yet.

How to read it:
- File citations are paths on `phase-1-rust` at commit e248f9a (the engine) and on harvest-1621's `main` at 6e5d44b. Line numbers can drift.
- `DECISIONS.md` adds rows at the top, so rows are named by date and title. "harvest `DECISIONS.md`" means the game repo's file.
- **"Mine, not asked"** marks my own choices. None of them is a decision. Each is open to change.
- Facts about Cargo cite the Cargo book pages I opened today. Facts about itch.io cite the engine's earlier research, which opened itch.io's pages.

---

## 1. The gap

harvest-1621 ("Autumn 1621") goes public on itch.io on Nov 26, 2026. It runs in the web build only, on desktop and phone browsers (harvest `SPEC.md`, "Platforms, input and release"; harvest `DECISIONS.md`, 2026-11-09, "Release").

Today its web page is built by hand (harvest `docs/plan.md`, section 2, approved in harvest `DECISIONS.md`, 2026-11-13, "The build plan, before step 1", B):
1. `cargo build --lib --release --target wasm32-unknown-unknown`;
2. `wasm-bindgen --target web --no-typescript --out-dir target/web <the .wasm>`;
3. copy `web/index.html` beside it.

The engine's tools can't do this for it:
- `web::build_demo` builds only a package inside the engine workspace, and finds its page under `examples/<package>/web/` (`xtask/src/web.rs`, `demo_files`).
- `cargo xtask package-itch` packages only the look test (`xtask/src/web.rs`, `itch_files`, `package_itch`). That was the owner's choice: "Contents: the look test only" (`DECISIONS.md`, 2026-11-02, "3b-P gate, itch.io packaging").

The game's plan names this "gap 2": "The itch.io release needs an engine change, or a decision on how the game is packaged" (harvest `docs/plan.md`, section 1). Its step D52 is "The itch.io package (engine gap 2) and the release checklist". D50 (loading, title first, 50 MB) and D51 (phones, the iPhone storage test first) sit beside it.

---

## 2. What is already decided, and binding here

**Packaging (the look test's, which this design extends):** `DECISIONS.md`, 2026-11-02, "3b-P gate, itch.io packaging":
- A `cargo xtask` task builds the web build and packs it for itch.io.
- The zip is written by xtask itself, "an uncompressed ('stored') zip", with no new dependency. "itch.io's docs say its CDN gzips `.wasm` and `.js` when they're uploaded uncompressed."

**Loading (M16):** `DECISIONS.md`, 2026-11-09, "Track G, M1 UI, M14 save slots, M16 loading, M4 depth and M6 animation":
- "Code plus one asset pack now, in a format ready for per-scene packs."
- "Named groups. harvest-1621 loads its title first and the rest in the background."
- "The page draws the Wasm download bar; the engine draws pack loading."
- "Each file has a hash." "The HTTP cache only."
- "Counted in unpacked bytes and checked by `package-itch`. harvest-1621's phone download budget is **50 MB unpacked**."
- "New dependencies: none; only web-sys features."

**The bar check and the 20 MB number:** `DECISIONS.md`, 2026-11-09, "Track G wave 1, the builders' questions":
- "The page's Wasm download bar is a loader `.js` file in `itch_files`. A headless Chrome test serves the page from a local server and checks the bar reaches 100%."
- "package-itch checks the look test against 20 MB (10^6 bytes), unpacked."
- The 20 MB is the engine's iOS first-load budget: "first load at most 20 MB" (`DECISIONS.md`, 2026-10-30, "Render foundation (Phase 3a)", iOS budgets).

**The art gate (M15):**
- "`package-itch` fails on a shipped model asset with no log or no owner `selected` event. Code assets need the log but not the pick" (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q35).
- "Code-route assets stay rendered at load" (same row, Q36).
- "xtask drafts the disclosure text from the logs; the owner edits and approves it" (same row, Q37).
- "Packaging for a store refuses each of these once it reads the game's art" (`DECISIONS.md`, 2026-11-12, "Track G, M15 checking code-drawn assets").
- "A model asset without the owner's pick can't be packaged" (harvest `DECISIONS.md`, 2026-11-10, "Art layout and the asset pipeline").
- "A release-checklist line stops the game's art shipping until the owner confirms" the Stability AI registration (`DECISIONS.md`, 2026-11-12, "Track G, M15 and harvest-1621, the owner's open questions answered"; harvest `SPEC.md`, "Before release (checklist)").

**Packed art:** shipped art is packed offline by `cargo xtask pack-atlas <manifest> <out dir>`: BC7 and ASTC 4x4 KTX2 pages, zstd per level, plus PNG fallbacks (`DECISIONS.md`, 2026-11-01, "Texture compression (Phase 3b step 12)").

**Sound:** "effects ship as their FLAC masters"; music's format waits for real sizes against the download budget (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format").

**The engine reference:**
- "A path dependency (`../AgenticEngine`, the two repos side by side) while both are being built, and a git dependency pinned to an engine commit for the release build. The engine's working branch is `phase-1-rust`" (harvest `DECISIONS.md`, 2026-11-10, "Engine reference").
- Nov 12 confirmed the path dependency: "so the game always builds against the engine as it is on disk" (`DECISIONS.md`, 2026-11-12, "Track G, integration and the modules' first test runs"). That row lists "a git dependency pinned to a commit" as "offered and not chosen". It does not mention the release build. harvest `SPEC.md` reads both rows together: "a git dependency pinned to an engine commit for the release build (Decided Nov 10 and Nov 12)". This draft follows `SPEC.md`. Question Q4 asks the owner to confirm it.

**The game repo:** "No new build tool and no xtask in this repo" (harvest `docs/plan.md`, section 2, approved Nov 13, B). "No engine code in this repo" (harvest `CLAUDE.md`, rule 5).

**Rules:** no new dependency or build step without asking (`CLAUDE.md` rule 4). Tests are written with the code, and run only when the owner says (`CLAUDE.md` rule 5).

---

## 3. What exists today

| Piece | What it does | Where |
| --- | --- | --- |
| `build_demo` | Checks the wasm-bindgen CLI is 0.2.130, builds `--package <p> --lib --release` for wasm32, runs wasm-bindgen, copies the page. Engine workspace only. | `xtask/src/web.rs` |
| Safari 26 gate | Validates a final `.wasm` with binaryen's `wasm-opt` against Safari 26's features. It never rewrites or optimizes the module. | `xtask/src/safari.rs`; used in `main.rs` (`Action::WebDemo`) |
| `check_budget` | Sums unpacked bytes and fails over a budget, listing files largest first. Only `FIRST_LOAD_BUDGET` (20 MB) exists. | `xtask/src/web.rs` |
| Bar check | Serves the upload from a `std::net` server, loads `?look` in Chrome for Testing 156 with `--dump-dom`, reads `data-progress` of `id="loader"`. The query is fixed to `?look`. | `xtask/src/itch_page.rs` |
| `loader.js` | The page's Wasm download bar. Lives in the look test's folder. | `examples/look-test/web/loader.js` |
| Stored zip | Own CRC-32, fixed dates, itch.io's 1,000-file and 240-character limits. | `xtask/src/zip.rs` |
| Pack format | `AGNTPACK`, index first with sizes and XXH3 hashes. `write_pack` exists. No xtask command writes packs yet. | `engine/host/src/pack.rs` |
| Loader | Groups, retries, time-sliced decode. Each `PackSpec` carries its size "known when it is built". Nothing uses it yet: not the examples, not harvest. | `engine/host/src/loader.rs`, `web_fetch.rs` |
| Ship gate | `cargo xtask asset-ship-check <art>`: everything `asset-check` fails on, plus the code-asset findings; writes `disclosure.draft.md` when clean. | `xtask/src/asset.rs`, `ship_check` |
| Release profile | Neither repo sets `[profile.release]`. | both `Cargo.toml` files |

What harvest has today:
- `web/index.html`: a bare module script calling `init()`. No download bar.
- Its art is drawn in code at load (`src/art.rs`, `ground.rs`, `bow_look.rs`). `art/` holds only the model-test recipes and exemplars. There is no `art/masters/` yet.
- `src/draw.rs` reads the engine's baked font through a sibling path: `include_bytes!("../../AgenticEngine/assets/fonts/noto-sans-0.msdf.png")` and its `.msdf.txt`. Section 6 says why this matters for the pinned build.
- Its `.cargo/config.toml` (SIMD on, the Node workarounds) and `rust-toolchain.toml` (1.99.1) are copies of the engine's.
- No web build output is on this box, so its `.wasm` size is not measured in this draft.

Tools already installed on the dev box: wasm-bindgen-cli 0.2.130, wasm-opt 133, Chrome for Testing (memory note "GPU machine setup", Nov 10). The design needs nothing else.

---

## 4. How the game gets its build: three options

**A. xtask learns to build an outside crate, given its folder.** A new task, `cargo xtask package-game <game folder> [--release]`, run from the engine checkout. It reuses every piece in section 3.
- Good: no new dependency, no new tool, nothing added to the game repo but data (its page and a package file). One copy of the build, budget, bar check, ship gate and zip. The look test's own task stays as it is.
- Cost: the owner types the command from the engine folder (or `cargo run --manifest-path ../AgenticEngine/Cargo.toml -p xtask -- package-game .` from the game's).

**B. A small engine-provided tool the game calls.** A separate binary crate in the engine (say `tools/package`), which the game installs (`cargo install --git ... --rev <pin>`) or runs by manifest path.
- Good: the game runs one named tool. It can be pinned with the engine commit.
- Cost: a second home for the code xtask already has, or a crate split out of xtask. Installing a tool is a new build step for the game (`CLAUDE.md` rule 4). It adds nothing A can't do.

**C. A template the game copies.** The engine ships a script or a small xtask that the game copies into its repo.
- Cost: it conflicts with the approved crate shape, "no new build tool and no xtask in this repo" (harvest `docs/plan.md`, section 2). Copies drift from the engine. It breaks harvest `CLAUDE.md` rule 5 in spirit, since packaging is something a second game uses unchanged.

**My recommendation: A** (question Q1). This draft is the rule 4 ask. A adds one xtask task and no dependency or install.

### How A builds the outside crate (Mine, not asked)

- **Run Cargo in the game's folder.** Cargo "looks for configuration files in the current directory and all parent directories" ([Cargo book, Configuration, "Hierarchical structure"](https://doc.rust-lang.org/cargo/reference/config.html)). So xtask runs `cargo build --lib --release --target wasm32-unknown-unknown` with its working directory set to the game. That way the game's `.cargo/config.toml` (SIMD) applies, not the engine's. rustup also picks the toolchain from the working directory's `rust-toolchain.toml` (my reading of rustup; not confirmed today).
- **Output in the game's `target/`:** `target/<package>-web/` for wasm-bindgen's files and `target/itch/<package>.zip`.
- **The package name** comes from the game's `Cargo.toml`.
- **Version checks before building:** the wasm-bindgen crate in the game's `Cargo.lock` equals the CLI (0.2.130, as `WASM_BINDGEN_VERSION`). The game's toolchain channel equals the engine's. Each mismatch stops the build with a clear message.
- **The page and its files** come from the game's `web/` folder, listed in a package file (section 5).

---

## 5. What the package holds, and how each check fits

### The package file (Mine, not asked)

One file in the game, `web/package.toml`, read with the engine's TOML-subset reader in `engine-agent` (already a dependency of xtask, and harvest's content files already use it: harvest `Cargo.toml`). It names:
- the page (`web/index.html`) and any other page files;
- the art folder (`art`) for the ship gate;
- the packs: each pack's file name (ending `.pck`), its group (`title` or `world`), and what goes in it (atlas manifests for `pack-atlas`, sound masters, other files);
- the two budgets (question Q2).

### The upload's files

| File | From | In the first load? |
| --- | --- | --- |
| `index.html` | the game's `web/index.html` | yes |
| `loader.js` | the engine's one copy of the bar script (step 1 moves it out of the look test's folder) | yes |
| `<package>.js` | wasm-bindgen | yes |
| `<package>_bg.wasm` | wasm-bindgen | yes |
| `title.pck` | packed by xtask: the title screen's art and sound | yes |
| `world.pck` | packed by xtask: everything else, loaded in the background | no |

Nothing from `art/` goes in as it is. Only files the package file names, after packing (Mine, not asked). So exemplars, variants, recipes and logs can't ship by accident.

Pack names end in `.pck`, which itch.io gzips in transit (engine `engine/host/src/pack.rs`, header; M16 research row [S20] in `docs/design/g-ui-saves-loading.md`).

### The budgets

- The whole upload, unpacked, must fit **50 MB** (harvest's phone download budget, M16 row, Nov 9).
- The first load (page, `loader.js`, JS, Wasm and the title group's packs) must fit **20 MB** (the engine's iOS first-load budget, Oct 30).
- Both use the existing `check_budget`, which already counts unpacked bytes and lists the largest files.
- That both apply to harvest is my reading. No row says how the two numbers relate (question Q2).

### The download-bar check

- The game's page gets the bar the look test's page has: an element `id="loader"` with `data-progress`, filled by `loader.js` (harvest step G1). The same page serves local runs and itch.io, since the game needs no start menu (Mine, not asked).
- `itch_page::check_page` gains the page's query as an argument. The look test passes `?look`; the game passes none (step 2).
- It runs inside `package-game`, before the zip is written, as in `package_itch`.
- Still not confirmed: that `--virtual-time-budget` makes Chrome wait for the fetch (`docs/spec/host.md`, "The page's Wasm download bar"). The first real run settles it.

### wasm-opt and compression

- **wasm-opt:** the engine uses it only to validate against Safari 26. It never optimizes (`xtask/src/safari.rs`). `package-game` runs the same validation on the game's final `.wasm`.
- **Compression:** the engine compresses nothing at packaging. The zip is stored. itch.io's CDN gzips `.wasm`, `.js` and `.pck` (Nov 2 row; [S20]). KTX2 pages are already zstd-compressed inside (Nov 1 row).
- **Making the Wasm smaller** would be new: either `wasm-opt -O` as a build step (rule 4), or release-profile settings in the game's `Cargo.toml`. A `wasm-opt` rewrite "can change the encoding" (`xtask/src/safari.rs`, header), so the Safari check would have to run after it. Question Q3. My recommendation: nothing until the budget check fails.

### The loading screen

- The page's bar covers the Wasm download (M16, Nov 9).
- Then the engine's loader takes over: the `title` group first, and the title screen shows when it is in. The `world` group loads behind it. M1's loading screen draws pack progress (harvest `docs/plan.md`, M1 row). That wiring is game step G3 (D50).
- The loader needs each pack's size for progress (`PackSpec.size`). The game can't know a size before the packager writes the pack. Question Q6 asks how it learns it.

### The art packing

- Code-drawn art stays drawn at load, in the Wasm (Q36, Nov 10). That is all of harvest's art today, so **the first package needs no packs at all.**
- Kept masters go through `pack-atlas` (BC7, ASTC, PNG pages and a layout), then into a `.pck` with `write_pack`. Effects go in as their FLAC masters (Nov 11 row).
- `pack-atlas` writes each PNG page fresh from the packed image (`xtask/src/pack.rs`). My reading is that no ComfyUI text chunk from a master survives into a page. That is not tested. The M15 design lists it as a risk ("Confirm the bake strips them", `docs/design/g-asset-pipeline.md`), so step 6 adds a test on a packed fixture.

### The ship gate

- `package-game` calls `asset::ship_check` on the game's art folder first, every run. Any finding stops packaging. This is what Q35 and the Nov 12 row ask of "packaging for a store".
- When clean, the gate writes `art/disclosure.draft.md`. The owner edits and approves it (Q37). itch.io's AI disclosure is entered on itch.io's page by hand. It is not in the zip (Mine, not asked).
- **A known limit:** the gate sees only art that has a recipe. Placeholder art drawn in code without a recipe (harvest's `src/art.rs` today) is invisible to it. The art steps (D-steps) give shipped code art its recipes. The packager can't enforce that.
- The release checklist (Stability AI, licences reread, CSD credited) needs a way to "stop the game's art shipping until the owner confirms". Question Q7.

---

## 6. Switching the release to a pinned git dependency

### What Cargo does (sources)

- A git dependency names the repo and at most one of `branch`, `tag` or `rev`. "Cargo fetches the git repository at that location and traverses the file tree to find `Cargo.toml` file for the requested crate anywhere inside the git repository." So each engine crate is `engine-core = { git = "https://github.com/JesterXane/AgenticEngine.git", rev = "<full sha>" }` ([Cargo book, Specifying dependencies](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html)).
- "git and path cannot be used at the same time" in one entry (same page).
- The engine repo is private (checked with `gh repo view` today). Cargo's HTTPS fetch "requires the `credential.helper` mechanism", and `net.git-fetch-with-cli` makes Cargo run the `git` program instead ([Cargo book, Git Authentication](https://doc.rust-lang.org/cargo/appendix/git-authentication.html)). Git here uses `wincred`. Whether it holds a GitHub login Cargo can use is not confirmed. The fallback is `--config net.git-fetch-with-cli=true` on the build.
- Cargo config files may also hold a `[patch]` table, "the format is identical to the one used in `Cargo.toml`" ([Cargo book, Configuration](https://doc.rust-lang.org/cargo/reference/config.html)). That allows the other layout in Q4 (b).
- No engine crate harvest uses reads a Git LFS file (only `examples/*/art/masters` are in LFS: `.gitattributes`, `git lfs ls-files`). So a Cargo git checkout, which does not fetch LFS (my reading; not confirmed), is enough.

### What must change in harvest for the pin

1. Each `path = "../AgenticEngine/engine/<crate>"` line in `Cargo.toml` (10 crates, plus `engine-testkit` under dev-dependencies) becomes the git line with one `rev`.
2. **The font path.** `src/draw.rs` reads `../../AgenticEngine/assets/fonts/...` by a file path, not through Cargo. Under the pin, it would still read whatever engine sits beside the game, not the pinned commit. On a box without the sibling, it fails to build. Question Q5.
3. `Cargo.lock` records the pinned commit. `cargo update` alone moves it (the dependencies page).

### What `package-game --release` checks (Mine, not asked)

- The game's `Cargo.lock` names the engine by git, at one commit, for every engine crate.
- The engine checkout xtask runs from is at that same commit, with a clean tree. So the packager, its budgets and its checks are the pinned engine's own.
- No `../AgenticEngine` path is left in the game's `Cargo.toml`, `src/` or `web/`.
- The release checklist is confirmed (Q7).
- The game's tree is clean, and the zip's name carries the game's short commit.

Both builds run from clean worktrees, never the shared folders other sessions edit (memory note "GPU machine setup", Nov 10).

---

## 7. What can be tested, and how

All tests are written with the code. They run only when the owner says (`CLAUDE.md` rule 5).

- **xtask unit tests (headless, fast):** reading `web/package.toml`; the upload's file list for a game folder; which files count as the first load; both budgets; Cargo's arguments and working directory for an outside crate; the version checks (wasm-bindgen in a game's `Cargo.lock`, the toolchain); the release checks on fixture text (a `Cargo.lock` with a git source, a stray `../AgenticEngine` path); the bar check's URL with and without a query; the ship gate stopping packaging (with M15's existing art fixtures).
- **Packs:** a fixture pack built by the new code reads back with `Pack::parse`, every hash checks, and no PNG page carries a text chunk.
- **A fixture outside game:** a tiny crate under `xtask/tests/fixtures/outside-game` with its own `[workspace]` table, kept out of the engine workspace like `benches/ecs-compare`. `cargo xtask package-game` on it builds, checks the bar in Chrome, and zips. It is slow, so it runs by hand, not in `cargo xtask check` (Mine, not asked).
- **The real thing:** `cargo xtask package-game ../harvest-1621`. Then the zip is unpacked and its list checked against the package file.
- **On itch.io (the owner):** upload to a restricted draft project, as the look test was. Play in the embed on desktop Chrome, then on the iPhone 15 and the Galaxy S24. The iPhone storage test (`docs/device-tests/itch-storage/README.md`) comes first, as M14's decision says (D51).

What can't be tested here: itch.io's CDN behaviour (gzip, cache headers), real phone download times, and whether Content-Length is the gzipped size (not confirmed, `loader.js` header).

---

## 8. Steps

Small steps. Each is one change with its own tests. "E" steps are engine sessions; "G" steps are harvest sessions.

**The shortest path to a first package** is E1, E2, E3, E4, E5, E7, E8: a zip of the page and the Wasm, budget-checked, bar-checked, ship-gated. harvest's art is all code-drawn today, so it needs no packs yet (Mine, not asked).

| # | Step | Tests |
| --- | --- | --- |
| E1 | Move `loader.js` to one engine home, `engine/host/web/loader.js`. `itch_files` points there. | The look test's `itch_files` test, updated. |
| E2 | `itch_page::check_page` takes the page's query. The look test passes `?look`. | The URL with and without a query. |
| E3 | Two budgets: the first-load set and the whole upload, both through `check_budget`. The look test keeps its one 20 MB check. | Which files are the first load; each budget passing and failing. |
| E4 | Read `web/package.toml`: page, art folder, packs and their groups, budgets. | Good and bad fixture files. |
| E5 | Build an outside crate: Cargo run in the game's folder, wasm-bindgen into the game's `target/`, the version checks, the Safari gate on the result. | Arguments, working directory, paths, each check's refusal. No real build. |
| E6 | Write packs: `pack-atlas` outputs, sounds and files into `.pck` files with `write_pack`. | Round trip through `Pack::parse`; no text chunks in pages; bad names refused. |
| E7 | The ship gate first: `package-game` calls `ship_check` on the game's art, and stops on any finding. | With M15's fixtures: a clean folder passes, a missing pick stops it. |
| E8 | `cargo xtask package-game <game folder>`: gate, build, packs, budgets, bar check, stored zip into `<game>/target/itch/`. | The order of the steps; the zip's list. |
| E9 | `--release`: the pin checks in section 6, and the checklist (Q7). | Fixture `Cargo.lock` and source text, each refusal. |
| E10 | The fixture outside game, run by hand end to end. | The run itself, when the owner says. |
| E11 | If Q5 is (a): the engine exposes its baked default font. | The bytes match `assets/fonts`. |
| E12 | If Q6 is (a): the loader learns a pack's size from its index. | Progress before and after the index arrives, natively and as Wasm. |
| G1 | harvest's `web/index.html` gains the bar and `loader.js` (D50). | The bar check in E8's run. |
| G2 | harvest's `web/package.toml`: budgets, art folder, and later the title and world packs (D50). | E4's reader on the real file. |
| G3 | The game uses the loader: title group first, the rest in the background (D50). | Loader replay with the game's groups. |
| G4 | First package, a draft upload, the owner plays it in the embed; then the iPhone storage test and phones (D51, D52). | Owner's device runs. |
| G5 | The release: pin the engine (Q4, Q5), confirm the checklist, `package-game --release`, upload, go public on Nov 26 (D52). | The release checks. |

---

## 9. Questions for the owner

Only where no row settles it. Each has a recommendation.

**Q1. How does a game outside the engine get its web build and itch.io zip?**
- (a) xtask learns to build an outside crate from its folder: `cargo xtask package-game <folder>`. No new dependency or install.
- (b) A separate engine tool the game installs or runs. A new build step for the game.
- (c) A template the game copies. Conflicts with "no xtask in this repo" (harvest plan, section 2).
- **Recommendation: (a).** One copy of the checks, nothing new to install. This is the rule 4 ask for one new xtask task.

**Q2. Which budgets does harvest's package check?**
- (a) Both: the whole upload at most 50 MB, and the first load (page, Wasm, title packs) at most 20 MB.
- (b) Only the 50 MB, for everything.
- (c) The 50 MB, plus a first-load number set for this game.
- **Recommendation: (a).** The 20 MB is the engine's iOS first-load rule (Oct 30), and title-first loading (Nov 9) is what keeps the first load small.

**Q3. Making the Wasm smaller.** The engine uses `wasm-opt` only to check, never to optimize, and sets no release profile.
- (a) Nothing now. Measure the first package. Ask again only if a budget fails.
- (b) Release-profile settings in the game's `Cargo.toml` (for example LTO, size optimization). No new tool. Whether they change replay hashes is not confirmed.
- (c) `wasm-opt -O` as a package step. A new build step, and the Safari check must run after it.
- **Recommendation: (a).** The look test's Wasm was 7.3 MB (Nov 2, `docs/design/g-ui-saves-loading.md`), well under 20 MB. harvest's size isn't measured yet.

**Q4. How is the pinned release laid out?** First, does Nov 10's "git dependency pinned to an engine commit for the release build" still stand after Nov 12? `SPEC.md` says yes.
- (a) A `release` branch in harvest whose `Cargo.toml` names the engine by git at one `rev`. `main` keeps the path dependency. Each repo gets a tag at the release commit.
- (b) `Cargo.toml` always names the engine by git and `rev`, and a committed `.cargo/config.toml` `[patch]` points it at `../AgenticEngine` for development. Daily work is unchanged, but the `rev` in `Cargo.toml` goes stale between releases.
- (c) `main` switches to git for the release commit, then switches back.
- **Recommendation: (a).** `main` stays as Nov 12 chose. Fixes after Nov 26 go on the branch, with a new pin.

**Q5. The font under the pin.** harvest reads the engine's baked font by a sibling file path, which the pin doesn't cover.
- (a) The engine exposes its baked default font from a crate (for example `engine-render`). The font follows the pinned commit.
- (b) harvest keeps its own copy of the baked font files.
- **Recommendation: (a).** The bake's format is tied to the engine's text code (xtask's stale-bake test), and a second game would use it unchanged.

**Q6. How does the loader learn each pack's size, for progress?** `PackSpec` wants a size "known when it is built", but the game is compiled before the packs are made.
- (a) The loader takes the size from the pack's own index as its first bytes arrive (the format puts the index first for this). A small engine change.
- (b) The packager writes a sizes list into the upload, and the game fetches it first. A new fetch path.
- (c) The packager writes the sizes into a Rust file the game compiles. A generated-code build step (rule 4).
- **Recommendation: (a).** The index's sizes are unpacked bytes, which is also what the body stream counts. That the stream gives unpacked bytes after gzip is my reading, not confirmed.

**Q7. How does the release checklist stop shipping?** The Nov 12 row says a checklist line stops the art shipping until the owner confirms. It doesn't say how.
- (a) A checklist file in harvest (`release-checklist.toml`): each item with the date the owner confirmed it, written only from the owner's answer. `package-game --release` refuses while any is unconfirmed, and while `disclosure.draft.md` has no approved copy. Draft packages only warn.
- (b) A checklist in the plan that the session reads before uploading. Nothing enforced.
- **Recommendation: (a).** It enforces the decision the way Q35 enforces picks.

**Q8. Uploading to itch.io.**
- (a) By hand on itch.io's site, as for the look test ("upload it to the Draft project").
- (b) itch.io's `butler` command-line uploader. A new tool (rule 4).
- **Recommendation: (a).** A handful of uploads before Nov 26 doesn't need a tool.

### Mine, not asked (collected)

- The task name `package-game`, and running Cargo in the game's folder.
- `web/package.toml` and its contents, read with engine-agent's TOML subset.
- Output in the game's `target/<package>-web/` and `target/itch/<package>.zip`.
- One page for local runs and itch.io.
- `loader.js` moved to `engine/host/web/`.
- Only named, packed files go into the zip.
- The release checks in section 6, and the zip name carrying the game's commit.
- The fixture outside game, run by hand.
- The shortest path in section 8.
