# M15 wave 2: the asset pipeline, design questions

**Status: Open.** Written Nov 9, 2026 for track G's M15 wave 2 (`docs/design/game-modules-plan.md`, "M15 Agent asset pipeline"; `ROADMAP.md`, 3e). It covers recipes, the model-asset path to the owner's RTX 5090, critics, contact sheets, the provenance log and the generate-many-keep-few flow. Wave 1, the style bible, is built (`docs/spec/agent.md`). Nothing here is decided. Each question waits on the owner (`CLAUDE.md` rule 2). Answers go into `DECISIONS.md` with the date.

How to read this:
- Tags like [CU1] point to "Sources" at the end. Every page was opened on Nov 9, 2026 through a fetch tool that summarises. Quotes are as the tool returned them.
- **Not confirmed** means I couldn't find it on a page I opened.
- **My judgment** marks my own opinion or design idea. Every "My recommendation" is my judgment.
- The engine stays general. harvest-1621 is the first user and the glassworks the second (the boundary test, `docs/design/g-style-bible.md`, Q4).

## 1. What exists today, and what is already decided

### Code (wave 1 and the parts wave 2 can reuse)

| What | Where | Bearing on wave 2 |
| --- | --- | --- |
| Crate `engine-agent`, depends only on `engine-core` | `engine/agent/Cargo.toml:9-11` | Wave 2's home (decided Nov 9, "Track G working rules"). |
| Strict TOML-subset reader, writer, canonical form and xxh3 hash | `engine/agent/src/doc.rs:100` (`parse`), `:704` (`write`), `:821` (`canonical`), `:829` (`content_hash`) | Can carry recipes and provenance with no new dependency. |
| Bible types; `FORMAT_VERSION = 1`; `Metric::DeltaEOk` only; four `Style`s | `engine/agent/src/bible.rs:15`, `:163`, `:174` | Critics read these. A new metric is a versioned change. |
| Typed fields: `near`, `share_within`, `lightness_range`, `max_chroma`, `no_pure_black`, `no_pure_white`, `line_weight`, `canvas`, `feet_line`, `thumbnail_height`, `silhouette_fill`, `silhouette_overlap` | `engine/agent/src/bible.rs:288-311`, kinds at `:364` | The critics' inputs. There is no field for figure-ground contrast (Q26). |
| `Exemplar { path, sha256, role, owner_date }` | `engine/agent/src/bible.rs:547` | Images stay on the 5090 machine, listed by hash (decided Nov 9). |
| `Bible::content_hash` | `engine/agent/src/bible.rs:626` | Provenance records it (decided Nov 9). |
| `Bible::validate`, `check_decisions`, `check_text` | `engine/agent/src/check.rs:75`, `:111`, `:139` | `check_text` already reads briefs, prompts and asset names. |
| `TextItem { kind, text, citations }`, `TextKind::{Brief, Prompt, AssetName}` | `engine/agent/src/check.rs:58`; `bible.rs:239` | "How a brief carries its citations is wave 2's format" (`check.rs:55-56`). |
| Layer resolution (global, place, class, override) | `engine/agent/src/layers.rs:34` | A recipe names its place and class; critics use the resolved rules. |
| `Image`: straight-alpha sRGB RGBA8, `decode_png`, `encode_png` | `engine/render/src/image.rs:1-2`, `:34`, `:84` | The critics' input type, if `engine-agent` may depend on `engine-render` (Q20). |
| sRGB decode with `engine_core::math::pow` | `engine/render/src/color.rs:21-37` | OKLab conversion starts here. |
| `Edges::from_image` (opaque top and bottom per column) | `engine/render/src/lint.rs:42` | Silhouette and feet-line measures. |
| `Mask::from_image(image, max_side)`; `coverage` | `engine/render/src/coverage.rs:40`, `:51`, `:371` | A downscaled alpha mask: the thumbnail-readability measure. |
| `f64::cbrt` and `powf` banned; `engine_core::math::pow` wraps `libm` | `clippy.toml:7-33`; `engine/core/src/math.rs:76` | OKLab's cube root needs a deterministic path (Q25). |
| SHA-256 with no dependency | `xtask/src/sha256.rs:1`, `hex_digest` at `:58` | Output and input hashes. It is in xtask, not `engine-agent`. |
| Downloads by shelling out to `curl` | `xtask/src/tools.rs:112` | Precedent for HTTP with no new crate (Q19). |
| A static HTTP/1.1 server over `std::net` | `xtask/src/itch_page.rs:5-6`, `serve` at `:67` | Precedent for a local contact-sheet page (Q30). |
| Demo checklist; scene lint | `docs/demo-checklist.md`; `engine/render/src/lint.rs:1-14` | Item 8, "Readable", is the only style-like item. |
| harvest-1621 has only `CLAUDE.md`, `SPEC.md`, `DECISIONS.md` | `C:\Users\jgodowns\Desktop\harvest-1621` (read only) | No art folder exists yet (Q37). |

### Decisions that bind wave 2

| Decided | Row in `DECISIONS.md` |
| --- | --- |
| Local models only, on the owner's RTX 5090, on another machine. First style chosen after that test. | Nov 4, "Image and audio models, after the research" |
| Git LFS approved for shipped masters. Rejects and weights stay on the 5090 machine with a tracked manifest; that disk is their only copy until a Git host and backup exist. Assets are never regenerated at build time. | same |
| Provenance: a log beside each asset, with the owner's actions kept apart from agents'. | same |
| Human contribution: **selection only**. Thin copyright accepted. No legal review. | same |
| Palette: the per-style rule, thresholds set from what the owner approves in the test, logged overrides. | same |
| Disclosure on Steam and itch.io from the first build. No live generation in the first game. | same |
| Reference and training art is generated and chosen by the owner. Reference games are never references or training data. | same |
| Audio: local Stable Audio 3, plus code synthesis. | same |
| Bible: our own TOML-subset parser; **toml and serde not approved**. Only `approved` rules fail a check. Exemplars listed by hash; the 5090 test runs this week. | Nov 9, "Track G, M15 style bible, wave 1"; Nov 9, "Track G wave 1, the builders' questions" |
| Track G tests are written first but not run until 3b-GI is code complete; commits marked untested. | Nov 9, "Track G working rules" |
| Nothing runs on the 5090 machine yet except browser demos, "until there's a way to run things there". | Nov 5, "3b-GI M6, memory budgets and comparisons" |

`docs/research/asset-models.md` compared models, not runners. It names no local runner (searched for "comfy", "runner", "diffusers": no hits). Q17 is new.

## 2. What the research found

### The local runner

| Fact | Source |
| --- | --- |
| ComfyUI's server takes a workflow by `POST /prompt`, "validates the prompt and adds it to an execution queue", and returns a `prompt_id` or `error` and `node_errors`. `GET /history/{prompt_id}` returns that run's history. `GET /view` serves an image. `POST /upload/image`, `/queue`, `/interrupt`, `/object_info` and `/system_stats` (Python version, devices, VRAM) exist. `/ws` streams `status`, `executing`, `progress`, `executed` messages. | [CU1, CU2] |
| The official example posts `{"prompt": ...}` to `http://127.0.0.1:8188/prompt` after setting `prompt["3"]["inputs"]["seed"]` and `prompt["6"]["inputs"]["text"]`. The format comes from the UI's "File -> Export (API)". | [CU7] |
| The websocket example sends a `client_id`, waits for an `executing` message whose `node` is `None`, then reads `outputs` from `/history/{prompt_id}` and fetches each image from `/view` with `filename`, `subfolder` and `type`. | [CU8] |
| API format: node ids as string keys, each with `class_type` and `inputs`; links are `[node_id, output_index]`; UI metadata is omitted. | [CU4] |
| Saved PNGs carry `tEXt` entries named `prompt` (the execution graph) and `workflow` (the UI graph), as JSON. | [CU5] |
| `--listen` defaults to `127.0.0.1`; `--port` to 8188. TLS needs `--tls-keyfile` and `--tls-certfile`. `--deterministic` "does not guarantee identical images in all cases". The flags page lists no authentication option. Whether ComfyUI has any authentication is **not confirmed**. | [CU3] |
| ComfyUI is GPL-3.0. Its README offers "a local API for integrating workflows into applications". | [CU6] |
| diffusers is an Apache-2.0 Python "modular toolbox", used by import; no server is mentioned. | [DF1] |
| PyTorch: "Completely reproducible results are not guaranteed across PyTorch releases, individual commits, or different platforms", nor between CPU and GPU "even when using identical seeds". | [PT1] |
| OpenSSH (`ssh`, `sshd`, `scp`, `sftp`) is a Windows feature on demand from Windows 10 build 1809. | [SSH1] |

### Colour and image metrics

| Fact | Source |
| --- | --- |
| ΔEOK is the Euclidean distance in Oklab. ΔEOK "under-estimates differences in colorfulness, compared to differences in lightness". Scaling a and b by 2 "greatly increased the predictive accuracy" against ΔE2000: that is ΔEOK2. ΔEOKr2 adds a lightness toe and "agrees significantly better with ΔE2000"; performance-sensitive implementations "are encouraged to use ΔEOKr2". | [CSS1] §20.3-20.5 |
| ΔE2000 is "the most widely used formula"; "implementations are often incorrect". | [CSS1] §20.2 |
| Sharma's CIEDE2000 page gives test data, MATLAB and Excel code, for "personal or research use" with citation; it gives no other license. | [SH1] |
| OKLab's sRGB path: linear RGB times a matrix, a cube root, then a second matrix. It aims at "predicting perceived lightness, chroma and hue". | [OK1] |
| SSIM (Wang, Bovik, Sheikh, Simoncelli, IEEE TIP 13(4), 2004) is full-reference: it scores an image against a reference. The authors' page suggests downsampling by F = max(1, round(N/256)) first; it converted RGB to grey for its database results. | [SS1] |
| WCAG 2.2 contrast ratio is (L1 + 0.05) / (L2 + 0.05); text needs 4.5:1 (1.4.3) and non-text UI 3:1 (1.4.11). | [WC1] |
| CSD extracts "style descriptors that can be used to attribute style of a generated image"; code at github.com/learn2phoenix/CSD. Its code license is **not confirmed**. | [CSD1] |
| I found no published silhouette-readability metric; search returned only practitioner articles. This matches wave 1's finding (`g-style-bible.md`, section 2). | (search, no page to cite) |

### Stores and copyright

| Fact | Source |
| --- | --- |
| itch.io: tag generative-AI content "by utilizing the AI Disclosure section on your project's edit page". Excessive content includes projects "predominantly created by algorithms or AI with minimal human intervention" and "Multiple iterations of essentially the same content". AI use should add "substantial value". "Self-contained algorithms without external large datasets" need no disclosure. "Failure to tag these pages may result in delisting." | [IT1] |
| itch.io's form asks the kinds: Graphics, Sound, Text & Dialog, Code, each a sub-tag; "no" gives a No AI tag. Posted by the admin leafo, "1 year ago". | [IT2] |
| Steam: pre-generated content is "evaluate[d] ... the same way we evaluate all non-AI content". The survey "will require you to describe that implementation in detail". "Efficiency gains ... is not the focus." Live generation adds guardrails. | [ST1] |
| A secondary study saw a store section headed "AI Generated Content Disclosure" on Oct 23, 2026, with a median of 32 words, 80% about visuals. | [ST2] (secondary) |
| The U.S. Copyright Office's Part 2, Copyrightability, is dated Jan 29, 2025; the registration guidance is 88 Fed. Reg. 16,190 (Mar 16, 2023). | [CO1] |
| Part 2's conclusions (prompts alone are not enough; "creative selection, coordination, or arrangement" and "creative modifications" can be protected; case by case) are quoted in `docs/research/asset-models.md` section 5 from the Nov 4 reading. Today the PDF came back as binary, so I did **not** reconfirm them. | [CO1]; asset-models [C2] |
| IPTC digital source types: `trainedAlgorithmicMedia` ("created using Generative AI"), `compositeWithTrainedAlgorithmicMedia` (inpainting, outpainting), `algorithmicMedia` ("not based on any sampled training data"), `digitalCreation`, `humanEdits`, `compositeSynthetic`. | [IP1] |
| C2PA: a manifest is assertions plus a signed claim; "Only X.509 certificates may be used for signing"; a hard binding is a cryptographic hash of the asset; PNG is listed as embeddable. | [C2PA1] |

## 3. Open questions

### Recipes

#### M15-Q14. Recipe format and home

A recipe is a brief as data: what to make, the route, the seed, the prompt, the bible constraints.

| Option | Trade-offs |
| --- | --- |
| **A. One TOML-subset file per asset** (`<id>.recipe.toml`), read by `doc.rs` | No dependency; strict, line-numbered errors; hashable with `doc::content_hash`. The game's recipes live in the game repo as content. |
| **B. Rust code in the game crate** | Type-checked. Tools must link the game crate; agents edit code to change a brief. |
| **C. One file per asset class**, many recipes inside | Fewer files. Merges get noisy, and one asset's hash moves when a neighbour changes (my judgment). |

**My recommendation:** A, with a `format = 1` line like the bible's.

#### M15-Q15. What does a recipe hold, and how does a model recipe name its call?

Common fields (my judgment): `id`, `class`, `place`, `route` (`model` or `code`), `brief`, `citations` (fed to `TextItem::citations`), `variants`, `seed`, and the bible rules it must pass (resolved by `layers.rs`, never copied).

| Option for the model call | Trade-offs |
| --- | --- |
| **A. A workflow template plus named slots.** The owner exports an API-format workflow [CU4, CU7]; the recipe names it by path and SHA-256 and maps slots (`prompt`, `negative`, `seed`, `width`, `height`, `reference`) to `node id + input name`, as the official example sets `"3".inputs.seed` [CU7]. | The engine never needs to know node classes. A model change is a new template, so its hash records it. Templates break if node ids shift; a test checks every slot resolves. |
| **B. Engine-level parameters** (model, sampler, steps, cfg) and an adapter builds the graph | Recipes are runner-neutral. The adapter must track ComfyUI's node classes, a moving target (my judgment). |
| **C. Free text for an agent to run by hand** | No code. Nothing is reproducible or checkable. |

**My recommendation:** A. Every prompt and brief goes through `check_text` before submission, and a failure stops the job (my judgment; the text check exists, its use as a gate is new).

#### M15-Q16. Which images may a recipe pass to a model as input?

The decided rules: reference art is generated and chosen by the owner; reference games are never references.

| Option | Trade-offs |
| --- | --- |
| **A. Only the bible's exemplars, by SHA-256** | A test can prove it: every input hash is in `Bible::exemplars`. Owner sketches must be added as exemplars first. |
| **B. A, plus earlier kept assets of the same game** (for consistency across a cast) | Helps a set match. A kept asset becomes an input only once the owner has selected it. |
| **C. Any file, with a logged reason** | Flexible. Nothing stops a reference-game still from slipping in. |

**My recommendation:** B, checked by hash against exemplars and owner-selected keepers.

### The model-asset path

#### M15-Q17. The local runner

| Option | Trade-offs |
| --- | --- |
| **A. ComfyUI's HTTP API** | Documented routes and examples [CU1, CU7, CU8]. Runs any model the owner installs. GPL-3.0 [CU6]: nothing of ComfyUI ships and the engine speaks HTTP to it, so my judgment is no obligation follows, but that is not confirmed and not legal advice. Python and its own node packs on the 5090. |
| **B. Our own Python script on diffusers** (Apache-2.0 [DF1]) | A smaller surface, under our control. A new language and tool in the project (rule 4), and per-model code to write. |
| **C. A job folder**: the engine writes job files and an adapter on the 5090 runs them | Runner-neutral; works with A or B behind it. One more moving part. |
| **D. The owner runs jobs by hand and drops files in** | No integration. Slow, and the provenance must be typed in. |

**My recommendation:** A, behind a small `Runner` trait so B could replace it. **For the owner:** is ComfyUI what the 5090 test this week uses?

#### M15-Q18. How the dev machine reaches the 5090, and where variants live

Rejects must stay on the 5090 machine (Nov 4).

| Option | Trade-offs |
| --- | --- |
| **A. ComfyUI on the LAN** (`--listen`) over plain HTTP | Simplest. The flags page lists no authentication [CU3], so anyone on the network could queue jobs or read outputs (my judgment). |
| **B. An SSH tunnel.** ComfyUI stays on `127.0.0.1` [CU3]; the dev machine forwards a port with OpenSSH [SSH1]. Variants are pulled into a git-ignored cache and purged after selection | Encrypted and authenticated by SSH keys. Needs `sshd` enabled on the 5090. The cache is a second, temporary copy of rejects. |
| **C. Run the tooling on the 5090 machine itself** | No network exposure, GPU critics next to the files, rejects never leave. Needs a Rust toolchain there, and today nothing runs there (Nov 5). |
| **D. A shared folder (SMB)** | Familiar on Windows. File transfer only; jobs still need A, B or C. |

**My recommendation:** B now, C later if agents can run on the 5090. **For the owner:** the 5090 machine's OS, and whether it may run `sshd`.

#### M15-Q19. HTTP and JSON with no new dependency

serde was refused for the bible, so I assume it is refused here unless the owner says otherwise.

| Option | Trade-offs |
| --- | --- |
| **A. Shell out to `curl`** (as `tools.rs:112` does) plus our own strict JSON module in `engine-agent` | No crate. JSON is needed both ways: template slots in, `/history` out. A JSON reader is smaller than the TOML subset (my judgment). |
| **B. Our own HTTP/1.1 client over `std::net`** (the reverse of `itch_page.rs:67`) plus our own JSON | No external program. More code for chunked replies and errors. |
| **C. `ureq` and `serde_json`** | Least code. Two new dependencies under rule 4, against the Nov 9 direction. |

Completion: poll `GET /history/{prompt_id}` instead of a websocket [CU8], so no websocket client is needed. That a history entry appears only once a run finishes is **not confirmed**; the test runner checks for outputs, not just an entry (my judgment).

**My recommendation:** A, polling.

#### M15-Q20. What goes in `engine-agent` and what in xtask, and how critics get pixels

`engine-render` always pulls `wgpu` (`engine/render/Cargo.toml`, native and wasm target sections).

| Option | Trade-offs |
| --- | --- |
| **A. `engine-agent` depends on `engine-render`** for `Image`, `Edges` and `Mask` | Reuses the lint's measures directly. Compiles wgpu into every agent test. |
| **B. `engine-agent` takes RGBA8 buffers**; xtask decodes PNGs with `engine_render::Image::decode_png` and runs the network and files | `engine-agent` stays pure, headless and fast to test. Silhouette code can't call `Edges` and must repeat a little of it, or `Edges` moves to a shared crate. |
| **C. A new crate for critics** | Clean split. A ninth-plus crate to justify. |

**My recommendation:** B. Recipes, JSON, provenance, critics and sheet layout in `engine-agent`; curl, files, SHA-256 and the sheet server in xtask.

#### M15-Q21. Master format, alpha and metadata

| Option | Trade-offs |
| --- | --- |
| **A. RGBA PNG made on the 5090** (a transparency model such as LayerDiffuse, Apache-2.0 per asset-models [L1], or a removal node), kept byte for byte as received | The master's SHA-256 is what the runner wrote. Needs an alpha-halo critic (asset-models section 6). |
| **B. RGB PNG plus a separate mask PNG** | Easier to repaint the mask. Two files to keep in step. |
| **C. RGB PNG; the engine keys the background** | No 5090 setup. Keying painted soft edges is hard (my judgment). |

Metadata: ComfyUI's PNGs carry `prompt` and `workflow` JSON [CU5]. **My judgment:** keep them in the master (they are evidence), copy their hashes into provenance, and confirm the KTX2 bake copies no text chunks (not checked). Whether `Image::decode_png` accepts 16-bit PNGs is not checked either; intake would reject them with a clear error.

**My recommendation:** A, raw bytes kept.

#### M15-Q22. Is audio in wave 2?

| Option | Trade-offs |
| --- | --- |
| **A. Images only** | The 5090 test and the bar are about art first. Audio waits. |
| **B. Images, plus the audio recipe and provenance schema** (Stable Audio 3, WAV masters), no audio critics | One schema for both; no loudness critic yet. |
| **C. Both, with a level critic** | Matches `SPEC.md`'s "sound level" critic. Overlaps M3's audio work. |

**My recommendation:** B.

### Critics

#### M15-Q23. Which critics in wave 2, and where they run

| Option | Trade-offs |
| --- | --- |
| **A. CPU critics in Rust, on the dev machine:** palette share (`near`, `share_within`), OKLab lightness range, OKLCh chroma ceiling, pure black and white, alpha halo, silhouette fill, thumbnail readability, cast overlap, canvas and feet line | Deterministic and testable with `cargo test`. Every one maps to a bible field (`bible.rs:288-311`). |
| **B. A, plus a GPU style critic on the 5090** (CSD style descriptors against the exemplars [CSD1]), report-only | Measures "looks like the exemplars", which pixel stats can't. CSD's code license is not confirmed; its scores aren't deterministic [PT1]. |
| **C. A, plus a near-duplicate check among kept assets** (SSIM [SS1] on grey thumbnails) | Guards itch.io's "Multiple iterations of essentially the same content" [IT1]. Cheap on the CPU. |
| **D. Text checks only, as now** | No calibration needed. Nothing judges images. |

Text checks (`check_text`) run on every brief and prompt in every option.

**My recommendation:** A and C now. B after the 5090 test, report-only, once its license is read.

#### M15-Q24. Which ΔEOK?

ΔEOK is decided as the default, with the metric named per rule. CSS Color 4 now also defines ΔEOK2 and ΔEOKr2, which track ΔE2000 better [CSS1].

| Option | Trade-offs |
| --- | --- |
| **A. ΔEOK only** | As decided. Under-estimates chroma differences [CSS1], which matter for painted palettes (my judgment). |
| **B. Add ΔEOK2 as a second `Metric`** | One extra factor of 2; a bible format change. |
| **C. Add ΔEOKr2** | Recommended by the spec for speed and accuracy [CSS1]. The toe adds code to test. |
| **D. A for checks; the 5090 calibration report shows all three** | The owner picks the metric with numbers in hand. |

**My recommendation:** D.

#### M15-Q25. OKLab maths under the trig ban

OKLab needs a cube root [OK1]; `f64::cbrt` is banned (`clippy.toml`).

| Option | Trade-offs |
| --- | --- |
| **A. `engine_core::math::pow(x, 1.0 / 3.0)`** | Exists (`math.rs:76`). Slightly less exact than a cube root (my judgment). |
| **B. Add `engine_core::math::cbrt`**, wrapping `libm` as `pow` does | Same determinism, exact intent, no new dependency (libm is already there). A change to `engine-core`. |
| **C. Opt out per function** with `#[expect(clippy::disallowed_methods)]` | Allowed for tools. Critic results could differ between machines, and they go into provenance. |

Plus a 256-entry sRGB-to-linear table for 8-bit input (my judgment).

**My recommendation:** B.

#### M15-Q26. Value and contrast

| Option | Trade-offs |
| --- | --- |
| **A. Lightness range only** (`lightness_range`, existing) | No bible change. Says nothing about a figure against its ground. |
| **B. Add a figure-ground field**: minimum OKLab ΔL between an asset's mask and the place's backdrop | Matches "reads at a glance" (`docs/demo-checklist.md` item 8). A new bible field, so a format change. Needs a backdrop per place. |
| **C. WCAG contrast ratio** [WC1] | Published thresholds. Written for text and UI, not painted figures (my judgment). |

**My recommendation:** A now; B after the test; C only in M1's UI domain.

#### M15-Q27. Silhouette and line weight on raster art

No published silhouette metric was found. The fields exist; the algorithms are mine.

| Option | Trade-offs |
| --- | --- |
| **A. Alpha-only geometry** (my judgment): fill = alpha-covered share of the bounding box; readability = IoU between the mask at `thumbnail_height` (via `Mask`-style downscaling) scaled back up and the full mask; distinctness = IoU of cast silhouettes normalised to height and `feet_line` | Exact and testable. Nothing about interior lines. |
| **B. A, plus raster line weight** by a distance transform on an "ink" mask (pixels below a lightness) | Fills `line_weight` for raster. The ink threshold is another guess; stroke width transform was the literature hit in wave 1 (`g-style-bible.md` [L1], not reopened). |
| **C. A, and line weight only for code-drawn art**, from `Stroke` widths (`docs/spec/render.md`) | Exact where data exists. Raster line weight goes to the owner. |

**My recommendation:** C, with B report-only later if the test shows it is needed.

#### M15-Q28. Pixel statistics: alpha

| Option | Trade-offs |
| --- | --- |
| **A. Weight each pixel by its alpha** | Soft painted edges count a little; no cut-off to choose. |
| **B. Only pixels at or above an alpha cut-off**, unweighted | Simple. A new number per bible. |
| **C. Composite over a neutral ground first** | Matches how it looks on screen. The ground's colour biases every stat. |

The halo critic is separate: it looks at the alpha-edge band only (my judgment).

**My recommendation:** A.

#### M15-Q29. Calibrating thresholds from the 5090 test

Only approved rules fail. The values wait on the test.

| Option | Trade-offs |
| --- | --- |
| **A. Envelope:** the tool measures the owner's approved exemplars and proposes the worst approved value as the threshold | Reproducible; "set from what the owner approves" (Nov 4). One odd exemplar loosens the rule. |
| **B. Envelope with a margin**, e.g. 10% (my number, a guess) | Tolerates noise. The margin is another number to approve. |
| **C. The owner sets numbers by eye** from a report of measures | Full control. Slower. |

The proposed values land as `proposed` rules; the owner approves them into `DECISIONS.md` (wave 1's Q10).

**My recommendation:** A.

### Generate many, keep few

#### M15-Q30. How many variants, and seeds

asset-models.md used about 20 variants per asset for the test and ten per kept image for its estimate (section 7).

| Option | Trade-offs |
| --- | --- |
| **A. A fixed count per class** | Predictable GPU time. Wastes runs on easy assets. |
| **B. Batches until K pass the critics**, capped at N | Spends GPU where needed. The cap stops runaways. |
| **C. A GPU-time budget per recipe** | Ties to the 5090's real speed, measured in the test. |

Seeds: variant `i` uses `xxh3_64_with_seed(recipe id, recipe seed + i)` (`engine/core/src/xxh3.rs:43`), so a rerun asks for the same seeds. The outputs still may differ [PT1, CU3], so the bytes stay the asset (decided Nov 4).

**My recommendation:** B, with K and N set after the test.

#### M15-Q31. What the owner sees on the contact sheet

| Option | Trade-offs |
| --- | --- |
| **A. Only variants that pass the critics** | Less to look at. An agent's filter decides what the owner never sees; agent rejection is not human selection (asset-models section 5). |
| **B. Passing variants first, critic rejects dimmed below**, each tile labelled with its findings | The owner can rescue a reject; rescues are calibration data. |
| **C. Blind: all variants mixed, no critic labels** | Fair scoring, as asset-models recommended for the test. Slow for production. |

**My recommendation:** C for the 5090 test, B in production.

#### M15-Q32. The contact sheet's form, and how the owner's pick is recorded

| Option | Trade-offs |
| --- | --- |
| **A. A PNG grid** made by xtask; the owner types selections into a file | No server. Typing ids is error-prone, and an agent could write the same file. |
| **B. A local page** served by xtask (the `itch_page::serve` precedent) on the machine that holds the variants; keep, reject and a note per tile are posted back and written as owner events | Owner clicks become records. Process guard only: the server is the one writer of owner events, and a code test checks no other module constructs one (my judgment, like `lint_ban.rs`). |
| **C. A Claude Artifact** with a stored record | Viewable anywhere. Variants leave both machines for claude.ai; the decision keeps rejects on the 5090 disk. |

A PNG of each sheet is kept with the provenance, so the choice can be seen later (my judgment).

**My recommendation:** B.

#### M15-Q33. Sensitive subjects

harvest-1621 rule 8 sets the portrayal rules; text checks catch words, not images. A model can draw a tepee from an innocent prompt (my judgment).

| Option | Trade-offs |
| --- | --- |
| **A. Text checks only** | Already built. Images aren't checked. |
| **B. Recipes whose class or brief touches a bible `subjects` rule need an owner review**, with the rule's cited sources shown beside the tiles on the sheet | General: the engine knows only "subject rule", not the subject. Adds owner time per such asset. |
| **C. B, plus a model critic** for listed forbidden items | Could catch some. Unproven and not deterministic; a false pass looks like safety (my judgment). |

**My recommendation:** B.

### Provenance

#### M15-Q34. Provenance format and place

| Option | Trade-offs |
| --- | --- |
| **A. One TOML-subset file beside each master** (`<id>.prov.toml`), append-only `[[event]]` tables | Decided "a log beside each asset". Readable in a diff. No dependency. |
| **B. One log per class or folder** | Fewer files. Two assets' histories interleave. |
| **C. A C2PA manifest embedded in the master** | An industry format with a hash binding. Signing needs X.509 certificates [C2PA1]; heavy for now. |
| **D. A, with a C2PA export later** | Keeps the door open. |

**My recommendation:** A, using IPTC's digital-source-type names [IP1] for the source field; D only if a store asks.

#### M15-Q35. Provenance fields, and what blocks shipping

Proposed fields (my judgment, from asset-models section 6, the stores and the bible):

| Group | Fields | Actor |
| --- | --- | --- |
| Identity | asset id, output SHA-256, master path, recipe content hash | tool |
| Rules | bible name, format, `content_hash`; resolved overrides with reasons | tool |
| Model route | runner and version (`/system_stats` [CU1]), template SHA-256, model name, weights SHA-256, license name and the date it was read, seed, slots, prompt, negative, input hashes, the PNG's `prompt` chunk hash [CU5], machine, date | tool |
| Code route | recipe function, parameters, seed, source commit | tool |
| Critics | per rule: measure, threshold, status, outcome; critic version | agent |
| Events | generated, rejected by critic, shown on sheet | agent |
| Owner | selected, rejected, note, override with reason, changed (before and after hashes) | owner |
| Disclosure | itch.io kind (Graphics, Sound, Text & Dialog, Code [IT2]); Steam pre-generated [ST1]; IPTC source type [IP1] | tool |

| Option for what blocks a ship | Trade-offs |
| --- | --- |
| **A. A shipped asset with no log, or no owner `selected` event, fails `package-itch`** | Enforces "the owner selected it", the decided human contribution. |
| **B. Missing log fails; a missing owner event warns** | Lets code assets ship without a pick. Weakens the selection record. |
| **C. Report only** | No friction. The disclosure text can be wrong. |

**My recommendation:** A for model assets; for code assets, the log is required but the owner event is not (Q36).

#### M15-Q36. Code-route assets

| Option | Trade-offs |
| --- | --- |
| **A. Rendered at load as today**; provenance records recipe, seed and source commit; critics run on the test rasterizer's render | Matches `SPEC.md` ("rendered at load"). Code changes move the asset, caught by its golden. |
| **B. Baked to PNG masters** and treated like model assets | One pipeline. Loses the size and resolution freedom of code art (my judgment). |

Disclosure: itch.io exempts "self-contained algorithms without external large datasets" [IT1], but agents wrote the code; asset-models.md called that unsettled and advised ticking Code.

**My recommendation:** A, with the disclosure field set to Code.

#### M15-Q37. The disclosure text

| Option | Trade-offs |
| --- | --- |
| **A. xtask drafts it from the logs** (counts per kind, models, the owner's selection role); the owner edits and approves | Accurate and current. Steam wants detail [ST1]; itch.io wants it "clearly" stated [IT1]. |
| **B. The owner writes it by hand** | Full voice. Drifts from the logs. |

**My recommendation:** A.

### Where the art lives

#### M15-Q38. harvest-1621's art layout

Decided: masters in Git LFS; rejects and weights on the 5090 with a tracked manifest; the bible's values in the game repo.

| Option | Trade-offs |
| --- | --- |
| **A. `art/` in the game repo**: `recipes/<class>/<id>.recipe.toml`, `masters/<class>/<id>.png` (LFS), the `.prov.toml` beside each master, `templates/` for workflows, `rejects.manifest` (SHA-256 list of what the 5090 holds) | One tree per asset class; the bake reads `masters/`. LFS needs a Git host, pending the GitHub CLI (Nov 9). |
| **B. Masters on the 5090 store until shipped**, only manifests in Git | Small repo. Against the decision that masters go in LFS. |
| **C. A separate art repo** | Splits code and art history. One more repo to set up. |

The exact paths are the game session's call. The engine keeps fixtures under `engine/agent/tests/fixtures/` and the glassworks' own set.

**My recommendation:** A.

### Demo

#### M15-Q39. The rule 9 demo for wave 2

| Option | Trade-offs |
| --- | --- |
| **A. Real variants from the 5090**: a contact sheet, critic labels, one reject and why, one provenance file, and the kept asset in a scene rendered natively and on the web | Shows the whole path. Waits on the 5090 test and on running things there. |
| **B. Code-route variants only** (glassworks art with seeds) through the same sheet and critics, both builds | Doable now. Doesn't show the model path. |
| **C. B now, A as an addendum** after the test | Honest about what ran. Two passes. |

**My recommendation:** C.

## 4. Dependencies (each needs the owner's approval)

| # | What | Status |
| --- | --- | --- |
| 1 | ComfyUI (GPL-3.0, Python) on the 5090 (Q17) | New external program, not linked or shipped. |
| 2 | OpenSSH server on the 5090 (Q18) | Windows feature on demand [SSH1]. |
| 3 | `curl` on PATH (Q19) | Already used by `fetch-tools`. |
| 4 | Our own JSON module (Q19) | No crate. **toml and serde were refused** for the bible; `serde_json` and `ureq` are not proposed. |
| 5 | `engine_core::math::cbrt` over `libm` (Q25) | No new crate. |
| 6 | A CSD model on the 5090 (Q23 B) | Later; code license not confirmed. |
| 7 | Git LFS and a Git host (Q38) | LFS approved Nov 4; the host waits on the GitHub CLI. |
| 8 | Model weights and licenses | Reread before use (Nov 4). |
| 9 | Nothing new in `engine-agent`'s manifest under Q20 B | xtask already has `engine-render` and `png`. |

## 5. Steps (if the recommendations are taken)

Each step is one change, test-first. Per the track G rule, tests are written and committed untested until 3b-GI is code complete. `docs/spec/agent.md` grows with each step.

| Step | Change | Tests, written first |
| --- | --- | --- |
| 1 | Recipe types and parsing (Q14, Q15, Q16) | Fixtures round-trip; unknown keys name their line; every slot resolves in its template; an input hash not in exemplars or keepers is rejected; a failing `check_text` stops the recipe. |
| 2 | JSON module (Q19) | RFC escapes, nesting, numbers by value, duplicate keys rejected, a recorded `/history` reply parses, a template with slots filled serialises byte-exact. |
| 3 | `Runner` trait and a recording stand-in (Q17) | Jobs in order; seeds per Q30; outputs read from a recorded history; a `node_errors` reply becomes a clear error. No network in tests. |
| 4 | xtask's ComfyUI runner over curl and the tunnel (Q18, Q19) | Command lines built right (unit); a local fake server from `std::net` answers `/prompt`, `/history`, `/view`. |
| 5 | Intake: hash, decode, cache, purge (Q21) | Bytes kept as received; 16-bit or bad PNGs rejected; purge leaves only keepers. |
| 6 | OKLab and ΔEOK (Q24, Q25) | Values worked by hand from Ottosson's published constants [OK1]; white and black; grey has zero chroma; golden constants. |
| 7 | Pixel critics (Q23 A, Q28) | One synthetic image per field: on and off palette, lightness edges, chroma ceiling, pure black and white, halo; pending rules report and never fail. |
| 8 | Geometry critics (Q27) | Disc vs. comb silhouettes at thumbnail size; IoU of identical and distinct casts; feet line; code-art stroke widths. |
| 9 | Near-duplicate check (Q23 C) | Identical, shifted and distinct images; SSIM of an image with itself is 1; a small case worked by hand. The authors' page gives no reference values I could use (not confirmed that any exist). |
| 10 | Calibration report (Q29) | Envelope from a fixture set; proposals written only as `proposed`. |
| 11 | Contact sheet layout and page (Q31, Q32, Q33) | Recorded draws or a pixel golden of the grid; dimmed rejects; subject-rule sources shown; a POST writes an owner event; a code test that only the server builds owner events. |
| 12 | Provenance write and check (Q34, Q35) | Append-only; actor kept; `package-itch` fails on a missing log or missing owner pick; content hash golden. |
| 13 | Disclosure draft (Q37) | Counts per kind from fixture logs. |
| 14 | Demo (Q39), after the checklist and an independent review | Native and web renders of the sheet and the scene. |

## 6. Risks

| Risk | Mitigation (my judgment) |
| --- | --- |
| Seeds don't reproduce [PT1, CU3]. | Bytes are the asset (decided); seeds recorded for audit only. |
| ComfyUI's API changes; the routes page sends `/view`'s options to `server.py` [CU1], so not everything is documented. | Pin the version in provenance; recorded-reply tests catch shape changes. |
| ComfyUI on a LAN has no listed authentication [CU3]. | Q18 B. |
| Critics reject good art, and agent filtering stands in for owner taste. | Q31 B; only approved rules fail. |
| itch.io's "minimal human intervention" and repeats lines [IT1]. | Owner selection required to ship (Q35 A); near-duplicate check (Q23 C); honest disclosure (Q37). |
| Copyright is thin with selection only (accepted Nov 4); the Part 2 quotes were not reconfirmed today. | The selection record is the evidence; keep it complete. |
| The 5090 disk is the only copy of rejects and exemplars (accepted Nov 4). | A backup once a host exists; manifests in Git list what is lost if it fails. |
| Images of the Wampanoag can be wrong with clean prompts. | Q33 B; harvest-1621 rule 8 sources beside each tile. |
| Prompts in PNG text chunks ship by accident. | Confirm the bake strips them (Q21); a test on a packed fixture. |
| Thresholds and counts are unknown until the 5090 test. | Rules stay `pending`; calibration step 10 proposes values. |
| Model or CSD licenses forbid a use. | Reread before use (decided); license and read date in provenance. |

## Sources

All opened Nov 9, 2026.

- [CU1] ComfyUI docs, "Routes": https://docs.comfy.org/development/comfyui-server/comms_routes
- [CU2] ComfyUI docs, "Messages": https://docs.comfy.org/development/comfyui-server/comms_messages
- [CU3] ComfyUI docs, "Startup flags": https://docs.comfy.org/development/comfyui-server/startup-flags
- [CU4] ComfyUI docs, "Workflow API format": https://docs.comfy.org/development/api-development/workflow-api-format
- [CU5] ComfyUI docs, "Workflow metadata": https://docs.comfy.org/development/api-development/workflow-metadata
- [CU6] ComfyUI repository and README: https://github.com/Comfy-Org/ComfyUI
- [CU7] ComfyUI, `script_examples/basic_api_example.py`: https://github.com/Comfy-Org/ComfyUI/blob/master/script_examples/basic_api_example.py
- [CU8] ComfyUI, `script_examples/websockets_api_example.py`: https://github.com/Comfy-Org/ComfyUI/blob/master/script_examples/websockets_api_example.py
- [DF1] Hugging Face diffusers: https://github.com/huggingface/diffusers
- [PT1] PyTorch 2.15, "Reproducibility": https://docs.pytorch.org/docs/2.15/notes/randomness.html
- [SSH1] Microsoft Learn, "OpenSSH for Windows overview": https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_overview
- [CSS1] W3C, CSS Color Module Level 4, section 20: https://www.w3.org/TR/css-color-4/
- [OK1] Björn Ottosson, "A perceptual color space for image processing": https://bottosson.github.io/posts/oklab/
- [SH1] G. Sharma, "The CIEDE2000 Color-Difference Formula": https://hajim.rochester.edu/ece/sites/gsharma/ciede2000/
- [SS1] Wang et al., "The SSIM Index for Image Quality Assessment": https://www.cns.nyu.edu/~lcv/ssim/
- [WC1] W3C, WCAG 2.2: https://www.w3.org/TR/WCAG22/
- [CSD1] Somepalli et al., "Measuring Style Similarity in Diffusion Models", arXiv 2404.01292: https://arxiv.org/abs/2404.01292
- [IT1] itch.io, "Quality guidelines": https://itch.io/docs/creators/quality-guidelines
- [IT2] itch.io, leafo (admin), "Generative AI Disclosure tagging": https://itch.io/post/11412333
- [ST1] Steamworks, "Content Survey": https://partner.steamgames.com/doc/gettingstarted/contentsurvey
- [ST2] Steam Page Analyzer Team, Oct 30, 2026 (secondary): https://www.steampageanalyzer.com/blog/steam-ai-disclosure-what-developers-wrote
- [CO1] U.S. Copyright Office, "Copyright and Artificial Intelligence": https://www.copyright.gov/ai/ (the Part 2 PDF, https://www.copyright.gov/ai/Copyright-and-Artificial-Intelligence-Part-2-Copyrightability-Report.pdf, came back as binary)
- [IP1] IPTC NewsCodes, "Digital Source Type": https://cv.iptc.org/newscodes/digitalsourcetype/
- [C2PA1] C2PA Technical Specification 2.2: https://spec.c2pa.org/specifications/specifications/2.2/specs/C2PA_Specification.html
