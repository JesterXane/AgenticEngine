# M15 wave 1: the style bible as data, design questions

**Status: Open.** Written Nov 9, 2026 for track G's M15 (`docs/design/game-modules-plan.md`), wave 1 part only: the style bible as data (`ROADMAP.md`, 3e). Nothing here is decided. Each question below waits on the owner (`CLAUDE.md` rule 2). Answers go into `DECISIONS.md` with the date.

How to read this:
- Tags like [W1] point to "Sources" at the end. Every page was opened on Nov 9, 2026, mostly through a fetch tool that summarises. Where a page refused the fetch, the fact comes from a secondary page, and the text says so.
- **Not confirmed** means I couldn't find it on a page I opened.
- **My judgment** marks my own opinion or design idea.

Wave 2 adds recipes, the model-asset path, critics, contact sheets and the provenance log. So this bible is designed for those parts to check against it. Wave 1 doesn't build them.

## 1. What exists today, and the constraints

### In this repo

| What | Where | Bearing on the bible |
| --- | --- | --- |
| The bible, described | `SPEC.md`, "Assets": "split by domain (palette and light, line and shape, characters, places, motion, sound, humor and tone, a 'never do' list), written as checkable values, not adjectives" | **Proposed**, not decided. Q2 asks. |
| Generate many, keep few; critics; provenance log per asset | `SPEC.md`, "Assets" | **Proposed**. They're wave 2, but they read the bible. |
| Machine-checkable work | `SPEC.md`, principle 7 | **Decided** Oct 30. The bible is what makes "off-style" checkable. |
| Settings passed in, never imported | `SPEC.md`, principle 3 | **Decided**. The game passes its bible to engine code. |
| Agent layer, "style bible as data" first | `SPEC.md`, "Architecture", layer 8 | **Decided** as a layer. No crate exists for it. |
| Model test, palette rule, provenance, disclosure | `DECISIONS.md`, 2026-11-04, "Image and audio models, after the research" | **Decided**. Local models only, on the owner's RTX 5090. The first style is chosen after that test. The palette uses the report's per-style rule, "with thresholds set from what the owner approves in the test, and logged overrides". The provenance log keeps the owner's actions apart from the agents'. Disclosure goes on Steam and itch.io from the first build. Reference games are never used as references or training data. |
| Per-style palette table | `docs/research/asset-models.md`, section 6 | Adopted by the row above. Pixel art is hard: every opaque pixel in the palette. Vector or ink is hard for fills. Hand-painted is "soft, measured, never quantized": the share of pixels near the area's colour script, plus value-range and saturation limits. 3D-rendered is hard-ish on albedo. The report also says "check the master, before engine lighting". |
| Painted art | `DECISIONS.md`, 2026-11-04, "Older open questions answered", "Painted art (5)" | **Decided**. Code-painted art and models are both allowed, and the bar test decides per asset. |
| Track G working rules | `DECISIONS.md`, 2026-11-09, "Track G working rules" | **Decided**. Tests are written first but not run until 3b-GI is code complete, and commits are marked untested. Same branch, each commit staging only its own files. |
| Scene lint | `engine/render/src/lint.rs` | Built. Intent is declared per scene in a `LintSpec`. It checks grounding, crossings and burial. A finding fails unless accepted "with a written reason". `Edges::from_image` gives each texture's opaque top and bottom per column. That is the start of a silhouette measure. |
| Coverage report | `engine/render/src/coverage.rs` | Built. It rasterizes a frame on the CPU at a quarter of the viewport, with alpha `Mask`s per texture and each item's visual impact. That gives per-item masks for figure-ground contrast checks later. |
| Colour | `engine/render/src/color.rs` | Linear light, premultiplied alpha. Conversion to and from sRGB bytes uses IEC 61966-2-1's curve. There is no CIELAB, OKLab or colour-difference code. |
| Demo checklist | `docs/demo-checklist.md` | Composition and light items checked by eye and by the lint. "Readable" (item 8) is the nearest to style. It has no palette or style items. |
| Own parsers, a precedent | `.cube` LUTs (`DECISIONS.md`, "Final pass (Phase 3b step 6)", "our own parser"); the save text format (`engine/platform/src/storage/text.rs`, a magic word plus a format version) | The engine has written its own small formats before, rather than taking a dependency. |
| Proof level | `docs/design/gi-proof-level.md` | The drowned glassworks. Its art is made in code first and painted art replaces it piece by piece later. It is a second, non-harvest user that a general bible should fit (the boundary test). |
| M1 UI asks | `docs/design/game-modules-plan.md`, M1: "Is it styled from data (a UI part of the style bible)?" | A UI domain depends on M1's answer. |

### In the game repo (read only)

- `harvest-1621/SPEC.md`, "Look and sound (Decided)": hand-painted at the engine's bar-test level, lit by GI. A mix of code-drawn and model-generated assets, "with the bar deciding per asset". Music and sound effects, no voices.
- `harvest-1621/CLAUDE.md`, rule 8, "Portraying the Wampanoag": portrayal from published sources, cited. Plimoth Patuxet's guidance applies: no "war whooping", no "How!", no "squaw" or "chief", no tepees, and specific Nation names. Never generate or invent Wôpanâak words. Rule 7 says every depicted item cites its source, or is marked period-plausible.
- `harvest-1621/CLAUDE.md`, rule 5: no engine code in the game repo. So the schema and checks are engine code, and harvest-1621's values are game content.

### Data parsers in the workspace (read from `Cargo.lock` only)

No workspace crate depends directly on serde, a TOML crate, RON or JSON. Every manifest under `engine/`, `xtask/` and `examples/` was read.

Some of these crates are in the lock file only as other crates' dependencies:
- `serde` 1.0.229, `serde_derive` and `serde_core`, pulled by `codespan-reporting` and `keyboard-types` (from naga and winit-core).
- `serde_json` 1.0.154, pulled only by `wasm-bindgen-test`.
- `toml_edit` 0.25.17, `toml_parser` 1.1.5, `toml_datetime` 1.1.2, `winnow` and `indexmap`, pulled by `proc-macro-crate` (from `num_enum_derive`), a build-time macro helper.

The `toml` crate itself (1.2.1 on docs.rs [F3]), `serde_spanned`, `toml_writer` and `ron` are not in the lock. Any of these used directly is a new dependency under rule 4. That holds even where the crate is already compiled for another reason.

## 2. What the research found

### What art bibles contain in practice

| Source | What it fixes as values |
| --- | --- |
| Battle for Wesnoth, "Creating Unit Art" [B1] (opened) | A canvas of "72 x 72 pixels". Feet "around 55 pixel down from the top edge". Light "from the artist's (not the unit's!) upper right". Outlines "a darker shade" of the local colour, and "pure black (RGB #000000) should never be used". Attacks have "at least 4 frames, about 6 frames is optimal". |
| Liberated Pixel Cup style guide [B2] (its page refused the fetch, so this comes from a secondary review [B3]) | A camera at about 60 degrees. A 32×32 grid, with characters in 32×48. A drop shadow of #322125 at 60%. Shadows shift to purple and highlights to yellow. Light from above, biased left. |
| 0 A.D. Art Design Document (its page refused the fetch, so this comes from [B3]) | Texture sizes go by gameplay importance: 512 for heroes, 256 for typical units. "Gameplay trumps Realism." |
| Riot, League of Legends VFX style guide (its own pages redirect, so this comes from a secondary summary [B4]) | Avoid "0% pure black or 100% pure white". VFX get "a wider, higher saturation ceiling" than environment art. An effect's look matches its importance tier. Clarity comes before complexity. |
| Valve, "Illustrative Rendering in Team Fortress 2" (from the TF2 wiki's transcript [B5]; the PDF came back as binary I couldn't read) | Characters have "distinct silhouettes that can be easily identified even with no lighting cues". The environment palette keeps "muted colours dominating and small areas of saturation". |
| Colour scripts [B6] | Per-area colour planning tied to story beats. In *Beast Breaker*, yellow means "safe" throughout, and a clashing magenta marks corruption. |
| Moon Studios, "The Art of Ori and the Will of the Wisps", GDC 2021 [B7] | The session page lists "artistic goals and processes" and "art style". I opened only the description, not the talk, so its contents are **not confirmed**. |

The secondary review notes that none of its four bibles addresses generated art, or keeping palette and silhouette consistent across many generated assets [B3].

**My judgment:** published bibles mix three kinds of rule:
- **exact values** (sizes, hex colours, frame counts, light direction);
- **bounded tendencies** (avoid extremes, a saturation ceiling per role);
- **judgments** (read hierarchy, mood).

A bible as data needs all three. Each rule should say how it is checked, not only what it is.

### Measurable style properties

| Property | How it can be measured | Source |
| --- | --- | --- |
| Colour distance | **CIEDE2000** on CIELAB. CSS Color 4 calls it "the most widely used formula for standard dynamic range colors", and warns that "implementations are often incorrect" [C1]. Sharma, Wu and Dalal publish implementation notes and test pairs [C2]. It is discontinuous, by usually under 4% of ΔE [C3]. | [C1, C2, C3] |
| | **ΔEOK**: "simply the Euclidean distance in Oklab" [C1]. OKLab aims to "predict lightness, chroma and hue well" [C4]. Its author's CIEDE2000-measured errors are lower than CIELAB's, on test data generated with CAM16, not from human experiments [C4]. | [C1, C4] |
| | Just-noticeable difference: CIE ΔE was designed so 1.0 is one JND [C3]. CSS Color 4's changelog says one JND for Oklab "is 0.02, not 2" [C1]. That explanation itself didn't come through, so the reasoning behind 0.02 is **not confirmed**. | [C1, C3] |
| Value structure | "The arrangement of values in a design", from shapes of similar value grouping together. Keys are high, low, middle and high contrast [V1]. As numbers: OKLab L percentiles and a histogram (**my judgment**). | [V1] |
| Saturation limits | OKLCh chroma per role, for example a lower ceiling for the environment than for FX [B4, B5]. | [B4, B5] |
| Silhouette readability | Practice: "identified even with no lighting cues" [B5]. I found **no published metric**. **My judgment:** from the alpha (`Edges`, `Mask`) take the fill ratio, whether the silhouette reads at a thumbnail height, and the overlap (IoU) of normalized silhouettes across a cast, as a distinctness measure. | [B5] |
| Line weight | The stroke width transform "seeks to find the value of stroke width for each image pixel" [L1]. For code-drawn vector art, widths are exact data (`Stroke` in `docs/spec/render.md`). | [L1] |
| Light direction, mood, humour | No pixel metric found (**not confirmed**). These go to a model critic or the owner's eye. | |

### Data formats

| Format | Facts | New dependency |
| --- | --- | --- |
| TOML 1.1.0 | It "aims to be a minimal configuration file format that's easy to read due to obvious semantics" and "map[s] unambiguously to a hash table". It has comments. Its types are strings, integers, floats, booleans, dates, arrays and tables. Published 12/18/2025 [F1]. | `toml` and `serde` with derive [F3]. Several sub-crates are already in the lock (above). |
| RON | "Looks similar to Rust syntax". It supports "all of Serde's data model", including enums. Its spec is a "very basic, work in progress specification", and it "does not yet make any guarantees about roundtrips" through `ron::Value` [F2]. | `ron` and `serde`. |
| JSON | `serde_json` is in the lock only through `wasm-bindgen-test`. JSON has no comments (my knowledge; not reopened today). | `serde_json` and `serde`. |
| Our own text format | There's precedent in `.cube` and the save format (section 1). No dependency, but a parser to write and test. | None. |
| Rust code in the game crate | Type-checked by the compiler, no parser. Tools in another repo would have to link the game crate to read it. | None. |

### Store disclosure, for the provenance fields

- **Steam** [S1] (no date on the page). The survey covers "Any kind of content that ships with your game and is consumed by players".
  - Pre-generated content is made with AI tools during development. Live-generated content is made while the game runs and needs stated guardrails.
  - The developer gives a detailed description.
  - "Efficiency gains through the use of these tools is not the focus of this section."
  - A Jan 17, 2026 report says the form also covers store-page marketing material [S2].
- **itch.io** [S3] (© 2026, "continually updated").
  - Creators tag AI content through "the AI Disclosure section on your project's edit page".
  - Content "predominantly created by algorithms or AI with minimal human intervention" is not allowed.
  - "Projects using self-contained algorithms without external large datasets don't require an AI disclosure."
  - Failing to tag asset and soundtrack pages "may result in delisting".
  - An admin's post, undated ("1 year ago"), lists the form's types: Graphics, Sound, Text & Dialog, and Code [S4].
- **Copyright**: not reopened today. `docs/research/asset-models.md` section 5 holds the U.S. Copyright Office quotes, among them that prompts alone are not enough.

**My judgment, for the bible:**
- Provenance (wave 2) should record which bible version an asset was checked against.
- It should record each asset's disclosure category in both stores' terms: Steam's pre-generated or live-generated, and itch.io's type.
- The bible is not the place for disclosure itself.

## 3. Open questions

### M15-Q1. Which domains does the bible have, and how many are typed in wave 1?

`SPEC.md` proposes eight. M1 asks about a UI part. harvest-1621's rule 8 needs subject rules with sources.

| Option | Trade-offs |
| --- | --- |
| **A. All eight, fully typed now** | Complete. But motion and sound have nothing to check against until M6 and M3 exist, so their fields would be guesses. |
| **B. All eight as sections, typed where a check can exist soon; the rest held as structured notes** | Typed now: palette and light, line and shape, places (colour scripts), characters (silhouette and size), and never-do. Held as notes, each a rule with id, text, status and source but no metric yet: motion, sound, humour and tone. Wave 2 or M3 and M6 add types without changing the file's shape. |
| **C. B plus a "subjects" domain for sensitive portrayal, and a UI domain** | Covers harvest-1621's rule 8 as general data: "a depiction of X requires a cited source; these terms are forbidden". The UI domain waits on M1's answer. |
| **D. Open-ended domains a game names itself** | The most flexible, but critics can't rely on any field existing. |

**My recommendation:** C. Make "subjects" its own domain, not part of never-do, because its rules need sources and apply to text as well as images (**my judgment**). Keep a reserved place for UI, filled when M1 answers its question.

### M15-Q2. What shape does a rule take?

| Option | Trade-offs |
| --- | --- |
| **A. Plain typed fields per domain** (`palette: Vec<Color>`, `max_chroma: f32`) | Simplest. But nowhere to say whether a value is approved, how it's checked, or why. |
| **B. A generic rule list** (`id, metric, op, threshold`) | Uniform for critics. Loses typing, so a palette and a frame count look alike, and errors show late. |
| **C. Typed domains whose fields each wrap a rule record** | Each rule carries: id, value, tolerance, status (proposed, approved or pending), check level (exact, pixel metric, geometry, model critic, owner's eye), rationale, and source. Both typed and auditable. More schema to write. |

**My recommendation:** C. The check level makes the three kinds of published rule (section 2) explicit, and tells wave 2 which critic owns each rule. An illustrative shape (**my design**, not a format choice):

```toml
[palette.hand_painted]
metric = "deltaE_ok"            # Q6
share_within = { value = 0.9, tolerance = 0.04, status = "pending", check = "pixel" }

[[subjects.rule]]
id = "no-tepees"
applies_to = ["brief", "prompt", "asset-name"]
forbid = ["tepee", "teepee", "tipi"]
source = "harvest-1621 CLAUDE.md rule 8; Plimoth Patuxet guidance"
status = "approved"
```

### M15-Q3. Data format

| Option | Trade-offs |
| --- | --- |
| **A. TOML** with the `toml` crate and `serde` derive | Comments for rationale. Easy for the owner to read in a diff [F1]. Unknown keys can be rejected. Enums are awkward: tagged tables. New direct dependencies [F3]. |
| **B. RON** | Rust-like enums fit typed rules. Its spec is a work in progress, and it gives no roundtrip guarantees [F2]. Less familiar to read. |
| **C. JSON** | Universal for tools and web pages, such as a review page. No comments, so rationale moves into strings. Noisy diffs. |
| **D. Our own small format** | No dependency, after the `.cube` and save-text precedent. A parser and its tests to write and maintain, and a format agents don't already know. |
| **E. Rust code in the game crate** | No parser and fully type-checked. Tools in the engine repo (xtask critics) would have to link the game crate across repos, and the owner reads Rust. |

**My recommendation:** A. The owner will review values in diffs, and comments hold the rationale. Rule 4 still applies: approving `toml` and `serde` (with derive) is the owner's call. If the owner wants no new dependency, D, kept to a strict subset of TOML so it could move to A later.

### M15-Q4. Where does it live?

| Option | Trade-offs |
| --- | --- |
| **A. A new crate for the agent layer** (name to choose, for example `engine-pipeline`), with the bible as its first module | Wave 2's recipes, critics and provenance land beside it, with no new crate each time. Headless, no GPU, so `cargo test` runs it directly (rule 5). It is a new crate, so it's a decision. |
| **B. A small crate only for the bible** (`engine-style`) | The tightest scope. Wave 2 may need a second crate. |
| **C. Inside `engine-render`** | Next to `Color`, `Edges` and `Mask`. But it makes the renderer own agent-layer data and its parser dependency. |
| **D. Inside `xtask` only** | Tools only. Games can't read the bible in tests without depending on xtask. |

The values are a separate question:
- **Values:** harvest-1621's bible lives in the game repo (rule 5 there: content, not engine code).
- **Path:** for example `art/style-bible.toml`. The exact path is the game session's call.
- **Fixtures:** the engine keeps a minimal test bible, and a second bible for the glassworks.

**My recommendation:** A for the schema. Make the glassworks the second user, so the boundary test ("a second game could use it unchanged") is shown, not claimed. One prerequisite is how harvest-1621 references the engine, which is **Open** in its `SPEC.md`.

### M15-Q5. Which properties are machine-checkable in wave 1?

The plan puts critics in wave 2, so wave 1 checks the bible itself.

| Option | Trade-offs |
| --- | --- |
| **A. Only the bible's own validity** | Well-formed. Unique ids. Colours parse. Tolerances in range. Every rule has a status and a check level. Every subject rule has a source. Every approved rule names its decision. The smallest wave 1. |
| **B. A, plus colour maths and measures on an `Image`** | Measures: ΔE, the share of pixels within ΔE of a palette, OKLab L percentiles, OKLCh chroma ceiling, alpha-edge halos. Real checks early, but these are critics, so wave 2's work moves forward. |
| **C. B, plus silhouette and line-weight measures** | The most coverage. Silhouette has no published metric to follow (section 2), so its thresholds would be my guesses until the owner approves examples. |
| **D. A, plus text checks for subjects and never-do** | Text checks on briefs, prompts and asset names: forbidden terms, required citations, named games or living artists. Real checks with no thresholds to calibrate. harvest-1621 needs them before any model-generated art. |

**My recommendation:** D. Text rules need no calibration and protect rule 8 from day one. Pixel and geometry measures go to wave 2, behind the 5090 test (Q11). The table below gives every property's check level, for wave 2 to pick up (**my judgment**, from section 2):

| Property | Check level |
| --- | --- |
| Palette (pixel art, vector fills), canvas size, feet line, frame counts | Exact |
| Palette share (hand-painted), value key and range, chroma ceiling, figure-ground contrast, alpha halos | Pixel metric |
| Silhouette readability and distinctness, line weight | Geometry (`Edges`, `Mask`, stroke width) |
| Light direction in painted raster, shape language | Model critic (not confirmed to work) |
| Humour and tone, mood, the bar test | Owner's eye |
| Subjects, never-do, references | Text |

### M15-Q6. Colour storage and the distance metric

Storage, **my recommendation**: sRGB hex, as editors and `Color::srgb8` use. Converted on load.

| Option | Trade-offs |
| --- | --- |
| **A. CIEDE2000** | The standard [C1]. Published test pairs make TDD direct [C2]. Complex, and "implementations are often incorrect" [C1]. |
| **B. ΔEOK** | A Euclidean distance, little to get wrong [C1]. OKLab suits hue and chroma limits too [C4]. Its validation data is model-generated [C4]. Thresholds aren't comparable to published ΔE2000 tolerances. |
| **C. Both, named per rule** | The most flexible. Two implementations to keep correct. |

**My recommendation:** B as the default, with the metric named in the bible, so a rule can switch to A later as a versioned change. Thresholds come from what the owner approves (`DECISIONS.md`, Nov 4), not from published tolerances. So comparability matters less than having fewer bugs (rule 5). The license of Sharma's test data, if A is chosen, is **not confirmed**.

### M15-Q7. Layers and overrides

| Option | Trade-offs |
| --- | --- |
| **A. One global set of values** | Simple. But it can't express a colour script per place [B6], or VFX's higher ceiling [B4]. |
| **B. Global, then place (colour script), then asset class** (character, prop, environment, FX, UI) | Matches what bibles do [B1, B4, B6]. Resolution order needs tests. |
| **C. B, plus per-asset overrides that carry a reason and are logged** | Matches the decided "logged overrides" (Nov 4). The scene lint's "accepted with a written reason" pattern is a precedent. |

**My recommendation:** C, with overrides kept in the bible beside the asset id, so wave 2's provenance log can cite them.

### M15-Q8. Styles and routes: which rule applies to a code-drawn asset in a painted game?

The per-style table is decided. harvest-1621 mixes code-drawn and model-generated art, all hand-painted.

| Option | Trade-offs |
| --- | --- |
| **A. The look's rule** (hand-painted, soft) for every asset in that style | One standard for the bar to judge. It wastes the exactness code assets could have. |
| **B. The route's rule** (code assets hard, generated soft) | Exact checks where possible. But two standards in one look. |
| **C. The look's rule for all, plus an exact check for code assets** | Code assets name palette entries, so a test asserts every colour they use is in the bible. Both guarantees. Code assets must reference the bible's names. |

**My recommendation:** C. A bible declares the styles it uses. Each asset class names its style.

### M15-Q9. Is the bible read at runtime?

| Option | Trade-offs |
| --- | --- |
| **A. Tools and tests only** (native) | The web build doesn't change size or parse anything. Code assets keep their colours in code, and tests check them against the bible (Q8). |
| **B. At runtime too** (code assets read named colours) | No duplicated values. The parser ships to web and phones, which adds Wasm bytes (size not measured). |
| **C. Generated Rust constants at build time** | No runtime parser and no duplication. It is a build step, so a rule 4 decision. |

**My recommendation:** A for wave 1. Look again when M1 answers whether UI is styled from data.

### M15-Q10. How does the owner approve values?

The decided provenance rule keeps owner actions apart from agent actions. Agents write commits, so a commit is not proof of approval.

| Option | Trade-offs |
| --- | --- |
| **A. A status per rule** (`proposed`, `approved` with a date), where each approved value cites a `DECISIONS.md` row in the game repo, and a test fails if the row is missing | Reuses rule 2's record. Cheap. An agent could still write a false entry. There's no technical guard, only process. |
| **B. Approval by example** | The owner picks exemplar images on a contact sheet. A tool measures them, and those measures become the approved values, with the exemplars' hashes recorded. Matches "thresholds set from what the owner approves in the test". Needs wave 2's measures and contact sheets. |
| **C. A review page** with approve and reject per value (an Artifact with a stored record) | The owner's clicks are recorded apart from agents. A new tool, and a dependency on the artifact runtime. |

**My recommendation:** A now. B for measured thresholds once wave 2's measures exist. Agents may only write `proposed`, and only `approved` rules can fail a check. Unapproved ones report without failing.

### M15-Q11. What are the values before the local model test?

The first style and the thresholds wait on the 5090 test (`DECISIONS.md`, Nov 4). harvest-1621's look is decided as hand-painted, but its numbers aren't.

| Option | Trade-offs |
| --- | --- |
| **A. Wait for the test** before writing any values | Clean. Blocks wave 2's calibration and the game's art until the test happens. Nov 26 is fixed. |
| **B. Write rules now with `pending` thresholds**, approved after the test | Text rules (Q5 D) and exact rules (sizes, names) can be approved now. Unblocks the structure. |
| **C. Seed proposed values** from published guides (no pure black or white [B1, B4]) and from code-drawn renders the owner approves (the glassworks) | Gives critics something to report against early. Risks anchoring the owner on my picks. |

**My recommendation:** B. C only for the guide-backed rules, each marked `proposed` with its source. **For the owner:** when does the 5090 test run, relative to Nov 26?

### M15-Q12. Exemplars and forbidden references

The decided rules:
- Reference games are never references or training data.
- Reference and training art is generated and chosen by the owner.
- Separately, the proof level's review uses reference stills from both games, chosen by the owner, for judging only.

| Option | Trade-offs |
| --- | --- |
| **A. The bible lists no images** | Simple. Critics and models have no approved targets. |
| **B. An exemplar list** (path, SHA-256, role, owner selection date) plus a forbidden-works list for the text check | Gives wave 2 its targets. Forbidden works include the reference games and living artists (`docs/research/asset-models.md`, section 6). The bar-test comparison stills stay outside the bible, so they can never feed a model. |
| **C. B, with the images stored in Git LFS** | LFS is approved for shipped masters (Nov 4). Whether exemplars count as masters is not decided. |

**My recommendation:** B, with exemplars added after the 5090 test. Ask whether exemplars go in LFS (C) or on the 5090 machine's store with the tracked manifest.

### M15-Q13. Versioning

| Option | Trade-offs |
| --- | --- |
| **A. Git history only** | No work. Provenance can't say which values an asset passed under. |
| **B. A format version in the file, plus a content hash** | The format version follows the save format's precedent. The content hash is xxh3, already in `engine-core`, over a canonical form. Provenance (wave 2) records the hash. A golden hash constant in tests catches unintended changes (rule 5). |
| **C. B, plus migrations between format versions** | Follows the save format's migrations. Needed only once a bible exists in more than one repo at different versions. |

There's a further question: when an approved value changes, are the kept assets grandfathered, or re-checked and flagged?

**My recommendation:** B. Re-check and flag, never auto-reject: the owner decides per asset, logged as an override.

## 4. Dependencies implied (each needs the owner's approval)

1. **A new engine crate** for the agent layer, and its name (Q4).
2. **`toml` and `serde` with derive** as direct dependencies (rule 4), or our own format (Q3).
3. **How harvest-1621 references the engine** (path or git): **Open** in its `SPEC.md`. Without it, the game's bible test can't run.
4. **The 5090 model test** and its date: the source of thresholds and the first style's numbers (Q11).
5. **M1's answer** on whether UI is styled from data, for the UI domain (Q1, Q9).
6. **Exemplar storage**: Git LFS or the 5090 machine's store (Q12).
7. **Track G's test rule**: wave 1's tests are written first but not run until 3b-GI is code complete, and commits are marked untested (`DECISIONS.md`, Nov 9).
8. **Rule 9 demo**: the bible has no render of its own. **My judgment:** the demo shows the engine rendering a swatch and rule sheet from the bible, natively and on the web, plus the validator's and text checker's reports. The owner should confirm that counts.

## 5. Proposed steps (if the recommendations are taken)

Each step is one change, test-first. Per the track G rule, each step's tests are written and committed untested until 3b-GI is code complete.

| Step | Change | Tests, written first |
| --- | --- | --- |
| 1 | Create the crate and `docs/spec/<name>.md` (rule 8). Add bible types in memory: domains (Q1 C), the rule record (Q2 C), sRGB hex colours. | Building each domain. Bad hex rejected. Ids unique per domain. Tolerances in range. Missing status or check level rejected. |
| 2 | Parse from the chosen format (Q3). Check the format version. Reject unknown keys. | Fixture files round-trip. A wrong format version gives a clear error. An unknown key names its line. Comments are kept out of the values. |
| 3 | Validation report: subject rules need a source. Approved rules need a decision date. Pending thresholds are report-only (Q10, Q11). | One fixture per failure. A clean fixture passes. Pending rules never fail. |
| 4 | Layer resolution: global, then place, then asset class, then override with a reason (Q7). | Precedence table tests. An override without a reason is rejected. Resolution is the same regardless of file order. |
| 5 | The text checker for subjects and never-do (Q5 D), over briefs, prompts and asset names. | Forbidden terms by word, case-folded, with plurals listed. A required citation is missing. A named forbidden work in a prompt. No false hit on a substring ("chiefly" in a brief, under a rule forbidding "chief"). |
| 6 | Content hash and version (Q13). | The hash is stable under key reordering, changes when a value changes, and matches a golden constant (rule 5). |
| 7 | Engine fixtures: a minimal bible and the glassworks bible (boundary test, Q4). | Both load and validate. The glassworks code art's colours are all in its bible (Q8 C). |
| 8 | harvest-1621's bible values, in the game repo by a game-repo session, after the owner approves them. | The game's test loads and validates its bible. Rule 8's terms are present as subject rules with sources. |
| 9 | The demo document (rule 9), after the checklist and an independent review. | The swatch sheet renders as pixel goldens on the native and web rasterizers. |

Wave 2 then adds measures and critics against the check-level table in Q5, calibrated from owner-approved exemplars (Q10 B).

## Sources

All opened Nov 9, 2026.

- [B1] Battle for Wesnoth wiki, "Creating Unit Art": https://wiki.wesnoth.org/Creating_Unit_Art
- [B2] Liberated Pixel Cup style guide: https://lpc.opengameart.org/static/lpc-style-guide/styleguide.html (HTTP 403; content via [B3])
- [B3] Makko, "What Four Public Game Art Bibles Actually Say", Sep 3, 2026, a secondary review that links none of the originals: https://blog.makko.ai/what-public-game-art-bibles-say/. The 0 A.D. document's own page (https://trac.wildfiregames.com/wiki/ArtDesignDocument) returned a bot block.
- [B4] VFX Apprentice, "10 Design Tips from the League of Legends VFX Style Guide", Oct 22, 2026, secondary, crediting Riot art director Jin Ho Yang: https://www.vfxapprentice.com/blog/10-league-of-legends-vfx-design-tips. Riot's own post and PDF redirect to leagueoflegends.com.
- [B5] Team Fortress Wiki, "Artstyle" (transcript of Valve's NPAR 2007 video): https://wiki.teamfortress.com/wiki/Artstyle. The paper PDF (https://www.cs.princeton.edu/courses/archive/fall07/cos597B/papers/mitchell-team-fortress.pdf) came back as binary I couldn't read.
- [B6] Holly Green, "How color scripting conveyed the emotional arcs of Beast Breaker", Game Developer, Apr 29, 2022: https://www.gamedeveloper.com/art/how-color-scripting-conveyed-the-emotional-arcs-of-beast-breaker
- [B7] GDC Vault, "The Art of 'Ori and the Will of the Wisps'", GDC 2021 (description only): https://www.gdcvault.com/play/1027375/
- [C1] W3C, CSS Color Module Level 4, Candidate Recommendation Draft, Nov 3, 2026, sections 20.2 and 20.3 and the changelog: https://www.w3.org/TR/css-color-4/
- [C2] G. Sharma, "The CIEDE2000 Color-Difference Formula" (Sharma, Wu, Dalal, *Color Research and Application* 30(1), 2005; test data): https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/
- [C3] Wikipedia, "Color difference": https://en.wikipedia.org/wiki/Color_difference
- [C4] Björn Ottosson, "A perceptual color space for image processing", Dec 23, 2020: https://bottosson.github.io/posts/oklab/
- [V1] Grand Valley State University, "Value structure": https://faculty.gvsu.edu/KEISTERD/design_principles_art/value_structure.html
- [L1] Epshtein, Ofek, Wexler, "Detecting Text in Natural Scenes with Stroke Width Transform", CVPR 2010: https://mlanthology.org/cvpr/2010/epshtein2010cvpr-detecting
- [F1] TOML v1.1.0: https://toml.io/en/v1.1.0
- [F2] RON: https://github.com/ron-rs/ron
- [F3] docs.rs, `toml` crate: https://docs.rs/toml/latest/toml/
- [S1] Steamworks, "Content Survey": https://partner.steamgames.com/doc/gettingstarted/contentsurvey
- [S2] GamingOnLinux, "Valve tweak Steam AI disclosure form...", Jan 17, 2026: https://www.gamingonlinux.com/2026/01/valve-tweak-steam-ai-disclosure-form-for-developers-to-clarify-its-for-content-consumed-by-players
- [S3] itch.io, "Quality guidelines": https://itch.io/docs/creators/quality-guidelines
- [S4] itch.io, leafo (admin), "1 year ago": https://itch.io/post/11412333
