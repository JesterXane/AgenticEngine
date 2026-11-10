# Agent (`engine/agent`, crate `engine-agent`)

Layer 8 of the architecture in `SPEC.md`. Wave 1 is the style bible as data (track G, M15). Design: `docs/design/g-style-bible.md`. Recipes, critics, contact sheets and provenance come in wave 2.

## Style bible

**Decided** (Nov 9, `DECISIONS.md`, "Track G, M15 style bible, wave 1"):
- **Read by** tools and tests only, never at runtime.
- **Format:** our own strict TOML-subset parser (`doc`), with no dependency. Unknown keys are rejected with their line. The file starts with `format = 1`, and `Bible::content_hash()` is xxh3-64 over a canonical form (`doc::canonical`): keys sorted, no comments or spacing, and no record of whether a table was written inline. Numbers go by value (the owner, Nov 9): `1`, `1.0` and `1e0` hash the same, as do `0` and `-0.0`, and an integer too large for an exact f64 keeps every digit.
- **Domains:** palette, line_shape, characters and places are typed. Motion, sound and humor_tone hold structured notes. never_do and subjects hold text rules. ui is reserved, and any key in it is an error.
- **Rules:** each rule is a record of value, tolerance, status (`proposed`, `approved`, `pending`), check level (`exact`, `pixel`, `geometry`, `critic`, `owner`, `text`), rationale and source. An approved rule cites its decision with `decided = "YYYY-MM-DD"` and `decision = "<row title>"`.
- **Who can fail a check:** agents write only `proposed` or `pending` rules. Only `approved` rules fail a check; the rest report.
- **Colours:** sRGB `#rrggbb`. Colour rules name their metric, `deltaE_ok` (ΔEOK) by default. No colour maths is in wave 1.
- **Layers:** global, then place (`[places.<id>]`), then asset class (`[classes.<id>]`, which names a style the bible declares), then `[[override]]`. The last layer that sets a rule wins (`Bible::resolve`). An override names an asset, a rule and a non-blank reason, and the resolved rule carries that reason.
- **Exemplars:** `[[exemplar]]` with path, sha256, role and owner_date. Only the format is checked; the images stay on the owner's 5090 machine.
- **Forbidden works:** `[[forbidden_work]]` names, checked in every kind of text.
- **Wave 1 checks:**
    - `Bible::validate`: a subject rule needs a source, an approved rule needs a decision, and a pending rule reports.
    - `Bible::check_decisions(text)`: each cited decision is a row of `DECISIONS.md` (a line starting `| <date> |` that contains the title).
    - `Bible::check_text`: briefs, prompts and asset names, checked against forbidden terms, required citations and forbidden works. Terms are case-folded, and only listed plurals match. A term without punctuation matches whole words in a row ("war whooping" matches "War-whooping"). A term with punctuation (any character that is neither a letter, a digit nor whitespace) matches only with that punctuation (the owner, Nov 9): "How!" matches "How!" but not "how" or "somehow!". Whitespace inside it matches any run of whitespace.
- **Fixtures:** `tests/fixtures/minimal.toml` and `tests/fixtures/glassworks.toml`, with no approved rules.

**Decided** (Nov 9, the owner's answers to the builder's questions, accepting its readings):
- **Typed fields:**
    - palette: `near`, `share_within`, `lightness_range`, `max_chroma`, `no_pure_black`, `no_pure_white`.
    - line_shape: `line_weight`.
    - characters: `canvas`, `feet_line`, `thumbnail_height`, `silhouette_fill`, `silhouette_overlap`.
    - Each field has a fixed kind and range (`bible::Field`).
- **Lists:** `[[palette.color]]` holds the named palette entries, and `script` in `[places.<id>]` the colour script. Notes are `[[<domain>.note]]` and text rules `[[never_do.rule]]` or `[[subjects.rule]]`, with `applies_to`, `forbid` and `cite_when`.
- **Overrides and ids:** only typed fields can be layered or overridden, and a later layer replaces the whole rule (fields aren't merged). Ids are lowercase letters, digits, `-` and `_`. They are unique per domain and never a field name.
- **Citations:** a text item's citations are passed in by the caller (`TextItem::citations`), because the brief format is wave 2's.

**Open:**
- **Q8 C exact check:** the test that the glassworks' code colours are all in its bible. It needs a test in `examples/glassworks` and a rule for how linear and HDR code colours compare with 8-bit hex entries.
- **Exemplar storage:** Git LFS, or the 5090 machine's store.
- **The UI domain's contents:** these wait on M1's styling from data.

Tests: `tests/bible_types.rs`, `tests/toml_subset.rs`, `tests/validate.rs`, `tests/layers.rs`, `tests/text_check.rs`, `tests/content_hash.rs`, `tests/fixtures.rs`. Written first and not yet run (track G working rules, Nov 9).

## Recipes (`recipe`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q14 to Q16, and "Track G, M15 recipes"). Design: `docs/design/g-asset-pipeline.md`.
- **What it is:** the brief for one asset, as data: what to make, by which route, its seed, and its class and place in the bible. Bible rules are never copied in; `Recipe::target()` gives what `Bible::resolve` resolves them for.
- **File:** one per asset, `<id>.recipe.toml` (`Recipe::file_name()`), in the game repo, in the TOML subset `doc` reads. It starts with `format = 1`. An unknown key is an error that names its line. `Recipe::content_hash()` is the document's xxh3-64, for provenance.
- **Top level:** `id`, `kind`, `class`, `route` (`model` or `code`), `brief` and `seed` (0 or more) are needed. `place`, `citations` and `gpu_seconds` may be left out.
- **Kind:** `image` or `audio`. An audio recipe is refused with "audio recipes aren't built yet" until the audio step.
- **Model route:** `[model]` holds `workflow` (a `.json` path relative to the game's art folder, `/` separators, no `.` or `..` parts), `workflow_sha256`, `prompt`, and optionally `negative`, `width`, `height` and `reference` (one image by SHA-256). `[model.slots]` maps the fixed names `prompt`, `negative`, `seed`, `width`, `height` and `reference` to `{ node, input }`.
- **Code route:** `[code]` holds `function` and an optional `params` table, kept as `Param` values in key order.
- **Slots and values:** the `prompt` and `seed` slots are always needed; the engine fills the seed. Every other slot is needed exactly when the recipe gives its value, and two slots can't set the same input.
- **Against the bible:** `Recipe::problems(bible, keepers)` lists what stops a recipe, in words: a class or place the bible lacks; a reference that is neither a bible exemplar nor one of `keepers` (the SHA-256s of earlier assets the owner selected); and every text finding of an approved rule. `Recipe::check_text(bible)` is the full report: the brief, the prompt and the negative prompt (both as prompts, so a forbidden term in a negative prompt counts), and the id as an asset name, all with the recipe's citations.
- **Against the workflow:** `Recipe::workflow_problems(workflow)` takes the template as `engine_core::json::Json`. The template must be an object of nodes by id, each an object with `inputs`, with no id twice; a fault in that shape is reported alone. Each slot must then name a node the workflow has and an input that node has, holding a value and not a wire (`[node id, output index]`). The shape is ComfyUI's API format as `docs/design/g-asset-pipeline.md` cites it (sources CU4, CU7).
- **My details within the owner's answers:** `place` and `citations` optional; which slots are needed; the wire check; the recipe's citations standing for its prompts too; `Param`; the error wording.
- **Not here yet:** checking the template file's real SHA-256 and the recipe's file name (xtask does files); filling slots and running jobs (the runner step); seeds per variant.

## Pipeline settings (`pipeline`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G, M15 recipes"): how many variants a recipe gets is set by a GPU-time budget per asset class, which a recipe may override.
- **File:** `pipeline.toml` in the game's art folder: `format = 1`, then `[gpu_seconds]` with one whole number of seconds (1 or more) per class id. The file's name and layout are my details.
- **Budget:** `Pipeline::gpu_seconds(recipe)` is the recipe's own `gpu_seconds`, else its class's; with neither it is an error that says where to give one. `Pipeline::unknown_classes(bible)` lists budgets for classes the bible lacks.
- **Open:** the budgets' values, set after the model test on the dev box.

## Jobs and the runner (`job`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q17 and Q30, and "Track G, M15 recipes").
- **Seeds:** `variant_seed(recipe, n)` is xxh3-64 of the recipe's id, seeded with the recipe's seed plus `n` (wrapping). A rerun asks for the same seeds; the saved bytes stay the asset.
- **Filling:** `fill(recipe, workflow, seed, reference)` returns a copy of the template with each slot set: the prompt and negative prompt as strings, the seed, width and height as numbers, and the reference under the name the runner gave it. Nothing else changes, and members keep their order, so the text sent is the template's with those values.
- **`Runner`:** `describe()` (its name and version, for provenance), `upload(name, bytes)` (an input image; it answers the name a workflow should use) and `run(job)` (one job to its end, answering its output files byte for byte and the seconds it ran). `RunError` is `Transport`, `Refused`, `Failed` or `NoOutputs`.
- **`Plan`:** a recipe, the bible, the pipeline settings, the keepers' hashes, the parsed workflow and its file's SHA-256, and the reference image with its SHA-256. The caller reads files and hashes them; this crate doesn't. `Plan::problems()` lists everything that stops a run: the recipe's own problems, a workflow file whose hash isn't the one the recipe names, a slot that misses, a reference that is missing, different or unasked for, a missing budget, and a code recipe.
- **`run_recipe(runner, plan)`:** with any problem it fails with all of them and the runner is never called. Otherwise it asks the runner to describe itself, uploads the reference once as `<sha256>.png`, then makes variants from 0 up. Variant 0 is always made; another starts while the GPU time spent is under the budget, so a run may go over by at most one job. A job that fails or makes no file ends the run: `Run::error` says why, and the variants made before it are kept.
- **`Recording`:** a runner that runs nothing and records what it was asked, for tests; replies can be queued.
- **My details within the owner's answers:** the loop's rule (start another while under budget); `MAX_VARIANTS = 256`, a cap so a runner that reports no time can't run for ever; a job's files all belonging to one variant; the upload's name.
- **Not confirmed:** the largest seed ComfyUI's sampler nodes take. A seed is any `u64` here; the runner step reads the node's limit from `/object_info`.

## Facts from the dev box's ComfyUI (Nov 10)

Another session installed ComfyUI v0.44.0 (portable, commit `2c75dc1b`) beside the repos on Nov 10 and ran a model-free workflow through `/system_stats`, `POST /prompt`, `/history/{id}` and `/view` on `127.0.0.1:8188`; all answered. A PNG queued through the API carried a `prompt` text chunk but **no `workflow` chunk**, so provenance must not rely on `workflow` being there (`docs/design/g-asset-pipeline.md`, Q21, expected both). Source: that session's report to the owner; not rerun here.

Tests: `tests/recipes.rs` and `tests/jobs.rs`, with fixtures in `tests/fixtures/recipes/` (two recipes for the minimal bible, a hand-written workflow template, pipeline settings). Not yet run (the owner's rule). `tests/jobs.rs` was written after `job.rs`, not before it.
