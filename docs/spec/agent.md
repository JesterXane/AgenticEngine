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
- **Seeds fit:** a seed is any `u64` here, and ComfyUI's built-in sampler takes that whole range (see "ComfyUI's replies").

## ComfyUI's replies (`comfy`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q17 and Q19): ComfyUI's HTTP API, with completion found by polling the history route and outputs checked, not just an entry. This module reads and writes the API's text; xtask's runner will do the network.
- **Source:** real replies from ComfyUI v0.44.0 on the dev box, recorded Nov 10 and kept byte for byte in `tests/fixtures/comfy/` with `record.ps1`, the script that made them, and a `README.md` listing each request. The job was a blank image into a save node; no model ran.
- **`prompt_request(workflow)`:** the body of `POST /prompt`, `{"prompt": <workflow>}`.
- **`queued(status, body)`:** the job's `prompt_id` from a 200 reply. A reply with an `error` or any `node_errors` is `RunError::Refused` with ComfyUI's own words in one line: the error's message and details, then each node's id, class and errors. A reply that isn't JSON (a non-JSON body got HTTP 500 and plain text) or has no id is `RunError::Transport`.
- **`progress(body, prompt_id)`:** `Pending` when the history has no entry for the job (an unknown id answers `{}`) or the entry isn't `completed`. `Done` for `status_str` `success`, with the files of ComfyUI's `output` type as `FileRef`s and the seconds from the `execution_start` message to `execution_success` (timestamps in milliseconds). Any other status is `RunError::Failed`.
- **`view_path(file)`:** `/view?filename=..&subfolder=..&type=..`, percent-encoded.
- **`describe(system_stats)`:** one line for provenance: ComfyUI's version, its Python and PyTorch, and its first device.
- **What the recording showed:**
    - A PNG saved through the API is 8-bit RGB with a `prompt` text chunk and **no `workflow` chunk**, so provenance must not rely on `workflow` (`docs/design/g-asset-pipeline.md`, Q21, expected both). The session that installed ComfyUI saw the same.
    - The first history poll, sent straight after queuing, already held the finished entry; the job took 12 ms, so whether an entry can appear before a job ends is still not confirmed. `progress` reads `completed` either way.
    - `GET /view` for a missing file answered 404 with an empty body.
- **`upload_request(name, bytes)` and `uploaded(status, body)`:** the `multipart/form-data` body of `POST /upload/image` (one field, `image`, under a plain file name; the boundary is lengthened until it doesn't occur in the image), and the name the reply says to load the image by.
- **Seeds, confirmed:** ComfyUI's built-in sampler takes a seed from 0 to 18446744073709551615 (`object_info.KSampler.json`), so any seed `variant_seed` gives fits. Other sampler nodes aren't checked.
- **Not confirmed:** how a failed run looks in the history, since none was recorded. Reading `exception_message` from a message whose name contains `error` is my guess at it.
- **My details:** only `output`-type files count as a job's files (a preview is `temp`); the wording of a refusal; the upload's `application/octet-stream` part type.

## The ComfyUI runner (`xtask/src/comfy_runner.rs`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q17 and Q19, and "Track G, M15 the runner on the dev box").
- **`ComfyRunner`:** `engine_agent::job::Runner` over the HTTP client. `describe` reads `/system_stats`. `upload` posts the image to `/upload/image`. `run` posts the job to `/prompt`, looks at `/history/<id>` every half second until the job is done, then fetches each saved file from `/view`. A job's time is ComfyUI's own (start to success) when the history gives it, else the time from sending the job to reading its result.
- **Errors:** a refused job isn't followed. A job with no result after 30 minutes is given up on, and the message says it may still be running in ComfyUI. A file that can't be fetched fails the job.
- **`Server::ensure(client, root, log, wait)`:** if a ComfyUI already answers, it is used and left running. Otherwise the Windows portable build in `root` is started with `python_embeded\python.exe -s ComfyUI\main.py --windows-standalone-build --disable-auto-launch`, its output going to a log file, and `/system_stats` is awaited. Dropping the `Server` stops ComfyUI only if this process started it.
- **My details:** the half-second poll, the 30-minute limit, and that only the Windows portable layout is started.
- **Tests:** in the file, against a stand-in server from `std::net` that replays the recorded replies. They don't start ComfyUI. Written after the code. Run Nov 10, at the owner's word: all pass.
- **Used by:** the asset commands, below.

## The asset commands (`xtask/src/asset.rs`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G, M15 a game's art folder", "Track G, M15 the runner on the dev box", and "Track G wave 2, M15 the asset pipeline", Q20 and Q21).
- **A game's art folder:** `bible.toml`, `pipeline.toml`, `rejects.manifest`, `templates/<name>.api.json`, `recipes/<class>/<id>.recipe.toml`, `masters/<class>/<id>-<number>.png` with `<id>.prov.toml` beside them, `sheets/<id>.sheet.toml`, and `variants/<id>/`, which the game's `.gitignore` lists.
- **`cargo xtask asset-check <art> [--exemplars <folder>]`:** checks the folder and sends nothing anywhere. It reads the bible, the settings, every recipe and every master; reports a recipe that isn't named `<id>.recipe.toml`, sits outside its class's folder, or reuses an id; reports a PNG under `masters/` that isn't a master the owner kept ("The masters check" below); reports the bible's own failures and budgets for classes it lacks; and for each recipe reports everything that would stop its run, each line starting with the recipe's id.
- **`cargo xtask asset-sheet <art> [--port <n>] [--no-open]`:** serves the folder's contact sheets; see "The contact sheet's server" below.
- **`cargo xtask asset-critic <art> [<recipe id>]`** (decided Nov 11, `DECISIONS.md`, "Track G, M15 measuring variants"): measures every variant file with the pixel critics and adds a `critic` event for each to its recipe's log. With a recipe's id it does only that recipe.
- **`cargo xtask asset-run <art> <recipe id> [--comfy <url>] [--comfy-root <folder>] [--exemplars <folder>]`:** runs one model recipe. Every check comes first, before ComfyUI is contacted or started. Then it uses the ComfyUI at `--comfy` (default `http://127.0.0.1:8188`) or starts the one in `--comfy-root` (or the `COMFYUI_ROOT` environment variable), runs the recipe's variants until its budget is spent, and saves each file in `variants/<id>/` byte for byte as ComfyUI gave it, named `v000.png` and up, with the run's record beside them. ComfyUI's own output goes to `target/comfyui.log`.
- **Intake:** a file that isn't a PNG, or has 16 bits a channel, isn't saved, and the command says so. **Reruns add** (decided Nov 10, "Track G, M15 the model test's setup, picks and pushing"): variants already in the folder are left as they are, and a run's numbers carry on one past the highest there, so its seeds are new ones too. Each run has its own budget.
- **The masters check** (decided Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q35, and "Track G, M15 the masters check"). A PNG under `masters/` is a master the owner kept only if all of this holds: it is `masters/<class>/<id>-<number>.png`; `<id>.prov.toml` beside it reads as that asset's log; the log has a `selected` event naming the file; and the file still hashes to what a `generated` event of the kept variant recorded. Any other PNG there is a fault of the folder, reported with its file.
  - **What it stops:** the check is in `load`, which `asset-check`, `asset-run` and `asset-sheet` all call first, so each of them stops and names the file until it is removed or restored (the owner's choice). `package-itch` doesn't package a game's art yet; when it does it uses the same loader.
  - **Messages:** a file under another name or outside a class's folder; no log beside it; no keep naming it; not the file that was kept (with both hashes); and a Git LFS pointer where the image should be, with `git lfs pull` as the fix. A log that doesn't parse, or is another asset's, is reported once however many masters sit beside it.
  - **What it doesn't prove:** the log is a text file, so a keep written into it by hand with a matching hash passes. **Not checked:** a keep whose master file is gone, files that aren't PNGs, and whether the log's recipe still exists.
  - **Mine, not asked:** the messages; the LFS pointer message; treating `.PNG` in any case as an image; accepting any generated file of the kept variant; reporting a faulty log once.
  - **Seen working** (Nov 10): harvest-1621's art folder, which has no masters yet, passes (20 recipes, no problems). On a throwaway copy with one variant copied in as `test-deer-klein-base-1.png` and again as `my-turkey.png`, `asset-check` and `asset-sheet` both stopped and named the two files.
- **Kept assets:** every master that passes the check counts as an asset the owner kept, so a recipe may name it as its reference. A reference that is a bible exemplar is read from the exemplar store given by `--exemplars`, since where that store lives is still **Open**.
- **The log:** each saved file gets a `generated` event in the asset's provenance log, `variants/<id>/<id>.prov.toml` (see "Provenance" below). The log is started on a recipe's first run and added to by every later one. It replaced a stopgap run record on Nov 10.
- **Weights:** every model file a recipe's workflow loads must be in `templates/weights.toml` with its SHA-256 and licence; one that isn't stops the recipe, in `asset-check` and before `asset-run` contacts ComfyUI.
- **Run for real on Nov 10:** on the dev box, against ComfyUI v0.44.0 with no model, on a throwaway art folder: a blank image into a save node, with the prompt in the save node's file name prefix and the seed in a noise node nothing reads. `asset-check` passed. `asset-run` started ComfyUI, ran 228 jobs to spend a 1-second budget (about 4 ms each by ComfyUI's clock), saved 228 files of 32 by 48 pixels as the recipe's `width` and `height` asked, wrote `run.toml`, and stopped ComfyUI. It took 130 seconds, most of it the half-second wait when a job isn't done at the first look. All 228 files differed, yet ComfyUI's own output folder held one file with that prefix afterwards; why is not confirmed.
- **My details:** the commands' names and flags; file names `v<number>.png`; masters as the kept assets.
- **Measuring:** `asset-run` measures each file it saves, after the run's `generated` events, and its summary says how many passed, reported and failed. A file that can't be decoded is still saved and recorded, and the summary names it. `asset-critic` measures a file only if the log has its `generated` event and the file still hashes to what that event recorded. A file with an alpha channel is also measured by the halo critic. It skips a critic the log already has an event from for the same file hash, version and bible hash, so a second pass adds nothing and a changed bible measures everything again, beside the old results. Whatever can be measured is written before the problems with the rest are returned. Each file is measured against the rules for its recipe's place, class and id.
- **Run for real on Nov 11:** `asset-critic` on harvest-1621's art folder measured the model test's 289 variant files (about a megapixel each) in 2 minutes 47 seconds with an unoptimised build, and a second pass added nothing. Every outcome was `report`, since every look rule there is pending. What the numbers showed is in "The model test's run" below.
- **Tests:** in the file, on temp folders and against the stand-in server. Run after each step that touches them (`DECISIONS.md`, "Track G, the model test's content, M15's tests, and three of the game's open points"); 24 pass as of the halo step. The four tests of the masters check and the four of measuring were written and seen failing before their code was.
- **Not here yet:** critic results on the contact sheet. The contact sheet, the owner's pick, numbered masters and `rejects.manifest` are in "The contact sheet's server" below.

## Provenance (`provenance`, wave 2)

**Decided** (`DECISIONS.md`: Nov 4, "Image and audio models, after the research"; Nov 10, "Track G wave 2, M15 the asset pipeline", Q34 and Q35, and "Track G, M15 provenance layout, and the model test's look and size", where the owner accepted the layout as drawn).
- **One log per asset,** `<id>.prov.toml`, shared by all of a recipe's keeps. It starts in the variants folder when the recipe first runs; copying it beside the masters comes with the pick step.
- **It only grows.** `header(recipe, bible)` writes its start, and `append(log, event)` returns the log with one more event, keeping what was there byte for byte. Nothing rewrites a log.
- **Start:** `format = 1`, `asset`, `recipe_hash`, `route` (`model` or `code`), `source_type` (IPTC's `trainedAlgorithmicMedia` for a model image, `algorithmicMedia` for code art; the names are the ones `docs/design/g-asset-pipeline.md` cites) and `disclosure` (`graphics`, or `code`), then `[bible]` with `name`, `format` and `hash`.
- **Events:** `[[event]]` tables, each with `kind`, `actor` and `date`. Each kind belongs to one actor, and `Log::parse` refuses any other: `generated` and `shown` are a tool's, `critic` an agent's, and `selected`, `rejected`, `note`, `override` and `changed` the owner's.
- **`Generated`:** a file a model job made: the variant's number, file and SHA-256, its seed (as text, since a seed can be above the format's integers), GPU seconds, the runner's description, the workflow's SHA-256, the prompt, the negative prompt and reference when there are any, each weights file's line, and the PNG's size, bit depth and colour type.
- **The weights list** (`WeightsList`, a game's `art/templates/weights.toml`): each model file's path under ComfyUI's `models` folder, its SHA-256, its licence, the day the licence was read, and where it came from. `model_files(workflow)` finds the model files a workflow names (text inputs ending `.safetensors`, `.gguf`, `.ckpt`, `.pt`, `.pth`, `.sft` or `.bin`), and `for_workflow` gives their entries or says which are unlisted.
- **Declared, not re-hashed:** a log records the weights' hashes as the list declares them. Nothing re-hashes the files on disk at run time; they were checked once, at download.
- **Not here yet:** `shown` and the owner's events are read but nothing writes them until the contact sheet; the rule that only the sheet's server writes an owner event, and the test for it, come with the sheet. Code-route events and the PNG's `prompt` chunk hash are not built. The check Q35 asks of `package-itch` is built in the folder's loader ("The masters check" above), but `package-itch` doesn't package a game's art yet.
- **My details:** the weights list's name and keys; which endings mark a model file; dates without times; `critic` as the agent's kind.
- **`CriticEvent`** (Nov 11): what a critic measured in one of a variant's files. It carries the variant, the `file` and its `sha256`, the `critic`'s name and `version`, the `bible_hash` the file was measured against, an `outcome` (`pass`, `report` or `fail`), one key per measure, and `findings`, a list with one line per finding: `fail` or `report`, the rule's key, and a message giving the measure and the rule's value. `Event::number` reads a measure and `Event::texts` a list. Q35's "per rule: measure, threshold, status, outcome" is carried in those lines, not as a table per rule; that is my choice.
- **Tests:** `tests/provenance.rs`, written before the code: 15 pass.

## Contact sheets (`sheet`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q31 and Q32, and "Track G, M15 the model test's contact sheet, and the cut-out choice put off").
- **A sheet's file,** `<id>.sheet.toml`: `format = 1`, `id`, `title`, `recipes` (the recipes whose variants it shows), and optionally `blind`, `score_only` and `per_recipe`. The file and its keys are my details.
- **Tiles:** `tiles(sheet, variants)` takes each recipe's lowest-numbered variants, at most `per_recipe`, one file each. A blind sheet orders them by a hash of the sheet's id with each tile's recipe and number: the same order every time, and nothing in it says which recipe a tile came from. Any other sheet keeps recipe order, then variant number.
- **Marks:** `read_marks(body, token, stamp, tiles)` reads what the page posts when the owner finishes: for each tile `keep`, `reject` or nothing, and a note of up to 500 characters. A post without the page's token, a tile out of range or marked twice, or an unknown mark is refused in words.
- **Tally:** `tally(sheet, tiles, marks)` counts shown, kept and rejected per recipe, in the sheet's order.
- **The page:** `page(sheet, tiles, token, finished)` is one self-contained HTML page: a grid of tiles with Keep and Reject buttons and a note each (K and R do the same for the tile under the pointer), a count, full-size view on click, and a Finish button that posts every mark at once after a confirm. Marks wait in the browser until then, so a reload loses nothing and the logs get one event a tile. A blind sheet's page names no recipe; the tally that comes back after Finish is the first place a recipe appears. `index_page` lists every sheet and whether it is scored.
- **Events:** `provenance::Shown` (a tool's: the variant, its place on the sheet, the sheet's id) and `provenance::OwnerMark` (the owner's `selected`, `rejected` or `note`, with the sheet, the note, and the master's name when a keep is real). Only xtask's sheet server may build an `OwnerMark`.
- **Rounds** (Nov 10, `DECISIONS.md`, "Track G, M15 real keeps, and the model test's logs"): `unseen(tiles, seen)` drops the variants a sheet has already shown, so a finished sheet whose recipes gain variants shows only the new ones. `stamp(sheet, tiles)` is 16 hex digits naming exactly which tiles a page shows and in what order. The page keeps its waiting marks under the stamp and posts it back, and `read_marks` refuses marks made on another set of tiles: marks are by place, so they would land on the wrong variants. The stamp is my detail.
- **Recipe groups:** on a sheet that isn't blind, `groups(tiles, about)` gives one group per recipe, and the page shows the recipe's id, its brief and its citations above its tiles. A blind sheet's page drops any groups it is given. Text put into the page's script has every `<` escaped, so a brief can't close the script.
- **The index** shows what waits and what was scored before: "to score", "scored", "4 new, 12 scored before", or "no variants yet".
- **Tests:** `tests/sheets.rs`, 19 pass. They include a check that a blind sheet's page contains no recipe id and no model's name, with or without groups and a tally given.
- **Not here:** files, thumbnails, the server and the command, which are xtask's (next section).

## The contact sheet's server (`xtask/src/sheet.rs`, wave 2)

**Decided** (Nov 10, the same two rows as the section above). What is built:
- **`cargo xtask asset-sheet <art> [--port <n>] [--no-open]`:** reads the art folder and every `sheets/<id>.sheet.toml` in it, listens on `127.0.0.1` only, opens the index of sheets in the default browser, and answers until the index page's Stop button is pressed or no page has asked for anything for 30 minutes. An open page asks for `ping` twice a minute, so the server outlives its last open tab by that long and then ends by itself.
- **Routes:** `/` the index; `/sheet/<id>/` a sheet's page; `/sheet/<id>/tile/<n>.png` a tile's thumbnail (512 pixels on its long side, made on first asking, kept as PNG bytes); `/sheet/<id>/full/<n>.png` the variant's file byte for byte; `POST /sheet/<id>/finish` the marks; `POST /stop`. Tiles are addressed by place, never by recipe.
- **Finishing a round of a sheet:** the marks are read with the page's token and stamp, a picture of the round is saved in the variants folder (`<sheet id>.sheet.png`, then `<sheet id>.sheet-2.png` and up; every tile in its place over white), and then each recipe's log gains a `shown` event for every tile, with the owner's `selected`, `rejected` or `note` event after it for each tile marked. A `shown` event from round 2 on carries `round`. Everything is read, checked and built before anything is written. Tiles a sheet has already shown can't be finished again.
- **Real keeps** (decided Nov 10: "M15 the model test's setup, picks and pushing", "M15 a game's art folder", "M15 real keeps, and the model test's logs"). On a sheet that isn't score-only, finishing also carries the marks out:
  - **A keep** copies the variant's file byte for byte to `masters/<class>/<id>-<n>.png`, numbered on from the highest master the folder or the log already has, and the `selected` event names it. A variant that already has a master (kept on another sheet) keeps that one; nothing is copied again.
  - **A reject** adds a line to `rejects.manifest`: the file's SHA-256, two spaces, and its path under the art folder, the form `sha256sum` writes and checks. The file stays in the variants folder. A line already there isn't repeated.
  - **An unmarked tile** is recorded as shown and nothing else, so it can still be kept on a later sheet.
  - **The log beside the masters:** each recipe that has masters gets its whole working log written to `masters/<class>/<id>.prov.toml`. The copy there must be the start of the working log; if it isn't, one of them was changed by hand and the round is refused. `asset-run` on a machine with the masters but no variants folder starts the working log from that copy.
  - **Integrity:** a file that is kept or rejected must still hash to what its `generated` event recorded. A changed file, or a variant the log never recorded, stops the whole round with nothing written.
  - **Order of writing:** masters first, each as a new file (if one fails, those made in the call are removed and no log has changed), then the logs, then the manifest. A failure while writing logs can leave masters whose keep isn't recorded; the masters check then reports them, and every asset command stops until they are removed.
  - **Mine, not asked:** the manifest's line form; reusing a master for a variant kept twice; the hash check; the start-of-log rule; that only a variant's first file is kept.
- **The owner's events:** `finish` in this file is the only place an `OwnerMark` is built. The test `only_this_server_writes_an_owners_event` reads every `.rs` file under `engine/`, `xtask/` and `examples/`, up to its test module, and fails if any but this file and `provenance.rs` names `OwnerMark`, `Actor::Owner` or the text `actor = "owner"`. That guards the code. It does not prove who clicked: anyone at this machine's browser can mark a sheet, and a person can still edit a log by hand.
- **What keeps other pages out:** the server answers only requests whose `Host` is `127.0.0.1:<port>` or `localhost:<port>`, and a post must carry the token of this run's pages. Both are my choices; no outside source was read for them.
- **My details, open to change:** the `sheets/` folder and the sheet file's keys; the port 8621 (fixed, so marks waiting in the browser survive a restart); the 30 minutes; the thumbnail and picture sizes; the picture living in the git-ignored variants folder. **Decided** (Nov 11, `DECISIONS.md`, "Track G, M15 open points"): a production sheet's picture is kept beside the masters it made, in Git LFS. Not built yet.
- **Tests:** 20 in the file, on a made-up art folder and a real loopback socket (one checks that the server doesn't start over a PNG put among the masters by hand, and the real-keeps test checks that the masters the sheet makes pass the masters check): reading sheets and their faults, shrinking (with alpha-weighted colour), the kept picture, finishing a score-only sheet (events, places, tally, refusal of a second pass), a master's name, the manifest, real keeps (masters byte for byte, their numbers, the events, the manifest line, the logs beside the masters, nothing moved), a second round after a rerun, a variant kept on two sheets, a changed file and an unrecorded variant, an edited log beside the masters, the server end to end on a blind sheet (stale token, stale stamp, wrong `Host`) and on an open one (groups on the page, masters in the reply), stopping when idle, and the guard on the owner's events. `asset.rs` has a test that a run carries on from the log beside the masters. The command's parsing is tested in `main.rs`.
- **Seen working** (Nov 10): served harvest-1621's five model-test sheets, 204 tiles; a headless Chrome screenshot of the index and of the turkey sheet showed the grid, the counts and the buttons as designed. No mark was posted in that run. The server held 31 MB after making 48 thumbnails (an unoptimised build).
- **Seen working, real keeps** (Nov 10): an open sheet over a throwaway copy of two of the test's recipes was served and screenshotted in headless Chrome; each recipe's id, brief and citations showed above its tiles. No mark was posted in that run, and no real master exists in harvest-1621 yet.
- **Not built:** critic notes on tiles, flagging the recipes that touch a subject rule for the owner's review (Q33; the page shows every recipe's own citations, not the rule's), changing a finished round, and seeing new variants without restarting the server.

## OKLab and ΔEOK (`color`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q24 and Q25): checks use ΔEOK; the cube root is a new `engine_core::math::cbrt` over libm; 8-bit input goes through a 256-entry sRGB-to-linear table.
- **`Oklab { l, a, b }`**, in f64. `Oklab::from_linear(r, g, b)` takes linear-light sRGB; `Oklab::from_srgb8(colour)` takes the bible's `Srgb8`. `chroma()` is the length of `a` and `b`.
- **The constants** are the ones in `linear_srgb_to_oklab` on Björn Ottosson's page, digit for digit (https://bottosson.github.io/posts/oklab/, read Nov 10). The page says its matrices were updated on 2021-01-25, and offers the code as public domain or under MIT.
- **`linear(byte)`** is one 8-bit sRGB channel as linear light: the IEC 61966-2-1 transfer function as `engine/render/src/color.rs` has it, from a table built once with `engine_core::math::pow`.
- **`delta_e_ok(one, other)`** is the straight-line distance in OKLab. `Metric::distance(one, other)` measures two `Srgb8` colours in a rule's metric; ΔEOK is the only metric so far.
- **Same bits everywhere, by design:** every step is libm or exact arithmetic. A golden hash over 4,096 colours was recorded from the native build; the WebAssembly run that would compare the two builds has not been made.
- **My details:** the module's name and its function names; f64 throughout; building the table at first use and not as numbers in the source; the test tolerances.
- **Tests:** `tests/oklab.rs`, written before the code and seen failing: 9 pass. They check the table against the transfer function bit for bit; white, black and every grey (Ottosson's table has D65 white at L 1.000, a 0.000, b 0.000); six colours against values worked in Node from the same constants, to 1e-11 (a second implementation, not a published table); blue's and yellow's lightness and chroma against CSS Color 4's `oklch(0.452 0.313 264.1)` and `oklch(0.968 0.211 109.8)`, which came from a summary of that page and are not confirmed word for word; the distance on a worked triangle; and the golden hash.
- **`Metric::between(one, other)`** is the same distance for two colours already in OKLab, so a critic converts each colour once.
- **Not here yet:** ΔEOK2 and ΔEOKr2 (they come with the calibration report, Q24).

## The pixel critics (`critic`, wave 2)

**Decided** (`DECISIONS.md`: Nov 10, "Track G wave 2, M15 the asset pipeline", Q23, Q24 and Q28; Nov 11, "Track G, M15 the pixel critics").
- **Input:** RGBA8 bytes with straight alpha, as a PNG holds them. Every pixel counts by its alpha (Q28), added up as whole numbers, so a clear pixel counts for nothing whatever colour is under it.
- **`pixel_stats(rgba)`** gives `PixelStats`: how much is visible (`weight`), `lightness_low` and `lightness_high` (OKLab lightness), `chroma_high`, and `pure_black` and `pure_white` (the share that is exactly `#000000` or `#ffffff`). `None` if nothing is visible.
- **The extreme 1% is left out** of the lightness range and the chroma ceiling (the owner, Nov 11; `TRIM_PERCENT`). An end of the range is the first value at which more than 1% of what is visible has been passed, so strays that add up to exactly 1% are left out and anything more counts. The 1% is the builder's guess.
- **`share_near(rgba, palette, near, metric)`** is the share of what is visible within `near` of any palette colour.
- **`pixel_report(bible, target, rgba)`** measures an image and checks it against the rules that apply to `target` (its place, class and asset, through `Bible::resolve`): `share_within` with `near`, `lightness_range`, `max_chroma`, `no_pure_black` and `no_pure_white`. It returns the stats, the palette share if it could be measured, and a `check::Report`: a finding for every rule the image breaks and for every pending rule, in the bible's line order. Only an approved rule's finding fails.
- **My details:**
    - A tolerance widens its rule by that much: the share may be that far under, the lightness that far outside either end, the chroma that far over.
    - The palette share is measured against the place's colour script when it has colours, and against the bible's palette otherwise.
    - Pure black and white are exact matches and any visible amount counts, with no trim; a yes/no rule takes no tolerance (wave 1's loader).
    - A pending rule reports what the image measured. A share rule with no `near` distance, or with no colours to measure against, reports that it wasn't measured and doesn't fail.
    - Each distinct colour is converted to OKLab once.
- **For the log:** `PixelReading::outcome()`, `measures()` (by the keys a `critic` event writes them under) and `finding_lines()`. The critic's name is `pixel` and its version 1 (`PIXEL`, `PIXEL_VERSION`); the version goes up when what it measures changes.
- **Tests:** `tests/pixel_critics.rs`, 16 pass, on made-up images of a few flat colours. The first 15 were written before the code and seen failing (the module didn't exist), but the code was written before that first run.
- **Run on real images** (Nov 11): the model test's 289 files, through `asset-critic`.
- **The halo critic** (Nov 11, `DECISIONS.md`, "Track G, M15 the pixel critics": its own step, measuring and reporting only). `halo_stats(rgba, size)` gives `HaloStats` for a cut-out, or `None` if no pixel is fully clear or no edge pixel has an inside within reach:
    - **The edge** is every soft pixel (alpha from 1 to 239) and every solid pixel (alpha 240 and up, `HALO_SOLID`) with a fully clear pixel directly above, below, left or right of it. The picture's own border is not an edge.
    - **The inside** of an edge pixel is the solid pixels that aren't edge within 3 pixels of it each way (`HALO_REACH`), averaged in OKLab.
    - **Measures**, averaged by alpha: `lightness` (the edge's OKLab lightness less its inside's; above 0 is a light fringe), `distance` (ΔEOK between them), `edge_share` (how much of what is visible is edge) and `compared` (how much of the edge had an inside).
    - **In the log** it is the critic `halo`, version 1. It has no rule, so its outcome is always `pass` and it has no findings. xtask runs it only on a file whose `generated` event recorded an alpha channel (`rgba` or `grey-alpha`); where nothing was cut out, its event has no measures and says only that it looked.
    - **Mine, not asked:** every definition and number here. No published measure was found for this. The first definition (edge is any alpha under 255) was wrong on real cut-outs and was changed before anything was recorded: BiRefNet leaves a subject's body at alpha 250 to 254, so nearly every pixel counted as edge.
    - **Seen on real cut-outs** (Nov 11, a throwaway copy of `examples/pixel-camera/art`, 16 variants of the lamplighter and the street lantern, 1024 by 1024, cut out with BiRefNet): the edge was 1.5% to 4.3% of what is visible, and 66% to 100% of it had an inside. **Every one of the 16 has a light fringe:** the edge is 0.14 to 0.41 lighter than its inside (lightness runs from 0 to 1), and the two kept ones measure 0.19 and 0.23. That fits the pale ground the images were generated on staying in the soft pixels' colour. I have not looked at the fringe by eye, and an outline or a pale rim that belongs to the drawing would measure the same way. Nothing was written to that example's own logs.
    - **Tests:** `tests/halo_critic.rs`, written before the code and seen failing: 10 pass, on made-up squares with and without a fringe.
- **Not here yet:** a halo rule in the bible, the geometry critics,

## Models on the dev box (Nov 10)

**Decided** (Nov 10, `DECISIONS.md`, "Track G, M15 the model test's setup, picks and pushing"): FLUX.2 klein 4B and Stable Diffusion 3.5 for the model test, fetched by the session where no account is needed, with templates written from ComfyUI's bundled examples and proven by a run.
- **Files**, in ComfyUI's `models` folder, each downloaded from Hugging Face without an account and matching the SHA-256 published there:

| File | Size | SHA-256 |
| --- | --- | --- |
| `diffusion_models/flux-2-klein-base-4b.safetensors` | 7.75 GB | `9c5fed22b76baea749d88fc2abe3ad53245e7b21a0d353a762665eea00043b92` |
| `diffusion_models/flux-2-klein-4b.safetensors` (distilled) | 7.75 GB | `ec3d4e733a771f61c052fb4856c48b336c55eaf2c65487c2a1faeb9bbda7a343` |
| `text_encoders/qwen_3_4b.safetensors` | 8.04 GB | `6c671498573ac2f7a5501502ccce8d2b08ea6ca2f661c458e708f36b36edfc5a` |
| `vae/flux2-vae.safetensors` | 0.34 GB | `868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3` |
| `checkpoints/sd3.5_large_fp8_scaled.safetensors` | 14.93 GB | `5ad94d6f951556b1ab6b75930fd4effbafaf3130fe9df440e7f2d05a220dd1be` |
| `checkpoints/sd3.5_medium_incl_clips_t5xxlfp8scaled.safetensors` | 11.64 GB | `1778e8857679042c176c21cd8a0da7b29bded68be018557477f84419df79bacf` |

- **Sources and licences:** the first four are from `Comfy-Org/flux2-klein` (Apache 2.0; Black Forest Labs' own repositories carry the Apache 2.0 text); the last two are from `Comfy-Org/stable-diffusion-3.5-fp8` (Stability AI Community License, read in `stabilityai/stable-diffusion-3.5-large`, dated July 5, 2024). The licence notes, and why the VAE was not taken from the repository ComfyUI's example names, are in harvest-1621's `art/templates/README.md`.
- **Templates:** four, in harvest-1621's `art/templates/`, one per model file. Each made a 1024 by 1024 image through `asset-run` on the RTX 5070 Ti: klein base in 20.8 s, klein distilled in 8.3 s, SD 3.5 Large in 18.6 s, SD 3.5 Medium in 11.8 s (ComfyUI's own times, each including the model's first load). So all four fit in 16 GB for plain text-to-image at that size. Training a style on any of them has not been tried.
- **For the owner:** using Stable Diffusion 3.5 commercially requires registering with Stability AI, and its outputs must not be used to train another maker's model. Both are in the licence notes.
- **Not done:** transparent backgrounds (every image so far is opaque RGB, and Q21 wants RGBA masters), a `reference` slot in any template, and anything for audio.

## The model test's run (Nov 10)

**Decided** (Nov 10, `DECISIONS.md`, "Track G, the model test's content, M15's tests, and three of the game's open points" and "Track G, M15 provenance layout, and the model test's look and size"): five subjects with no people, the storybook watercolour look, about 12 variants of each subject on each model.
- **What ran:** harvest-1621's twenty test recipes (a turkey, a deer, a kettle over a fire, a trencher with roast fowl and an autumn woodland, each on FLUX.2 klein base, klein distilled, SD 3.5 Large and SD 3.5 Medium), each through `cargo xtask asset-run` on the dev box. Every run exited cleanly, and ComfyUI was started and stopped by each.
- **What it made:** 284 opaque PNGs in `art/variants/`, 467 MB, none committed (the folder is ignored). Every recipe's folder has its provenance log with one `generated` event per file.
- **Counts:** the turkey recipes ran on first-guess budgets and made 15, 49, 18 and 21 variants. The other sixteen ran on budgets of twelve times the measured time per image and made 9 to 12 each.
- **Measured speed at about one megapixel, after the model is loaded:** klein base about 17 s an image, klein distilled about 2 s, SD 3.5 Large about 12.5 s, SD 3.5 Medium about 6.7 s. Each run's first image also pays the model's load.
- **Scored** (Nov 10): the owner scored all five blind sheets with `cargo xtask asset-sheet`, 204 tiles, 51 from each model. The marks are in the twenty provenance logs, 204 `shown` events and 200 of the owner's (56 keeps, 144 rejects); no notes were written. Kept of shown, read back from the logs:

  | Subject (shown per model) | klein base | klein distilled | SD 3.5 Large | SD 3.5 Medium |
  | --- | --- | --- | --- | --- |
  | Turkey (12) | 0 | 0 | 3 | 1 |
  | Deer (10) | 0 | 9 | 10 | 0 |
  | Kettle (9) | 2 | 3 | 3 | 0 |
  | Trencher (10) | 0 | 1 | 1 | 2 |
  | Woods (10) | 7 | 5 | 2 | 7 |
  | **All (51)** | **9** | **18** | **19** | **10** |

  Rejected of 51: 41, 32, 32, 39. Left unmarked: 1, 1, 0, 2.
- **What the numbers can carry** (my reading): with 9 to 12 tiles a cell, a gap of one or two keeps is noise. The gaps that are not noise are the deer (19 of 20 kept from klein distilled and SD 3.5 Large, none of 20 from the other two), the turkey (none of 24 kept from either klein model) and the woods (SD 3.5 Large kept least). Only 4 of 40 trenchers and 8 of 36 kettles were kept from any model, which points at those prompts or subjects more than at a model. The scores say which images the owner liked, not why: no notes were written.
- **Two caveats:** two first variants of the turkey were shown to the owner with their models named before the blind sheet existed, and both were on the turkey sheet. And a builder's screenshot of the turkey sheet was taken before scoring; the page names no model.
- **Chosen:** SD 3.5 Large for everything (Nov 11, `DECISIONS.md`, "Track G, M15 one model, cut-out edges, and the critics on the sheet"). The Nov 10 choice had FLUX.2 klein base for backdrops; the owner dropped it after seeing the two together (below). SD 3.5 output can't ship until the owner registers with Stability AI.
- **What the scored images measured** (Nov 11, 56 kept and 144 rejected, from the `critic` events beside the owner's marks; lowest, middle and highest of each group):
    - Lightness, low end: kept 0.058, 0.188, 0.429; rejected 0.000, 0.167, 0.485.
    - Lightness, high end: kept 0.965, 0.985, 0.999; rejected 0.954, 0.990, 0.999. Every test image is opaque with a pale paper ground, so the high end is the paper.
    - Chroma: kept 0.095, 0.132, 0.193; rejected 0.070, 0.138, 0.216.
    - Pure black: kept up to 0.62% of an image, rejected up to 1.51%; the middle of both is 0.01%. Pure white: kept up to 0.04%, rejected up to 0.06%.
    - **My reading:** these measures don't separate the owner's keeps from the rejects, which fits what they are: they guard a palette, and say nothing of how well a thing is drawn. The one gap is the deer's chroma (kept 0.096 to 0.166, rejected 0.160 to 0.216), and there the keeps and rejects came from different models, so it may be the model and not the owner's eye. The palette share wasn't measured: the bible has no palette colours and no `near` distance yet.
    - **A finding for the rules:** most kept images hold a little pure black, so `no_pure_black` as a yes/no rule with no tolerance would fail them once approved. **Decided** (Nov 11, `DECISIONS.md`, "Track G, M15 open points"): `no_pure_black` and `no_pure_white` become rules with a largest allowed share of the image, the number pending until the calibration report proposes one and the owner approves it. Not built yet: today both are still yes or no.
- **People** (Nov 11, the owner's answer): no separate model test; they use the one model. The weak test prompts (trencher, kettle, turkey) are left as they are; the test's job was choosing models.
- **Two models in one scene** (Nov 11, throwaway pages opened in Chrome, nothing an asset): the kept deer (SD 3.5 Large, variant 0) was cut out after the fact with the cut-out templates' BiRefNet nodes and laid over the kept woods (klein base, variant 4) by the browser. BiRefNet took the paint wash the deer stood on away with the paper. **The owner said the styles clash.** A second page showed four pairings from the owner's keeps: a klein distilled deer (variant 0) on the klein base woods, the same deer on a klein distilled woods (variant 1), the SD 3.5 Large deer on an SD 3.5 Large woods (variant 2), and the clash. The owner chose SD 3.5 Large for both. My reading of what the pages showed: the klein models draw in ink line and flat wash, SD 3.5 Large paints more realistically, and each sits with its own kind.
- **Mine, not asked:** the owner kept 2 of 10 of SD 3.5 Large's woods in the test, so backdrop prompts will need work.
- The owner's marks are in harvest-1621's twenty committed test logs.

## Transparent masters: what was found and tried (Nov 10)

**Decided** (Nov 10, `DECISIONS.md`, "Track G, the model test's content, M15's tests, and three of the game's open points"): the session researches, proves and shows; the owner chooses. **The choice is still open.**
- **Sources:** a research helper read ComfyUI v0.44.0's local source and bundled examples and Hugging Face's public metadata, and reported with links. This session then checked the node names and inputs in the local source, checked the three model files' licence tags and hashes against Hugging Face, and ran them. Anything below not marked as run or checked rests on that report.
- **Cutting the background out works with nodes ComfyUI ships** (checked in `comfy_extras/nodes_bg_removal.py`, `nodes_mask.py` and `nodes_compositing.py`): `LoadBackgroundRemovalModel` (`bg_removal_name`), `RemoveBackground` (`bg_removal_model`, `image`; gives a soft mask where 1 is the subject), `InvertMask`, `JoinImageWithAlpha` (`image`, `alpha`), then `SaveImage`, which writes an RGBA PNG. `JoinImageWithAlpha` only attaches the alpha: the colour under half-transparent edge pixels is still the old backdrop's.
- **Models tried, all MIT by their Hugging Face tags, none behind an account, each matching its published SHA-256**, in ComfyUI's `models/background_removal/`: `birefnet.safetensors` (444 MB, `9ab37426…56a154`) and `lucida.safetensors` (885 MB, `a43e3dd8…bd2f408`) from `Comfy-Org/BiRefNet`, and `birefnet_hr_matting.safetensors` (444 MB, `a5a4de69…3cef55`, saved under that name from `ZhengPeng7/BiRefNet_HR-matting`). The report notes Lucida's own README lists research-only training sets and tells commercial users to make their own assessment.
- **Run for real:** each of the three on the three opaque test jugs (klein base, klein distilled, SD 3.5 Large), through `asset-run` with the jug as the recipe's reference, which also proved the reference upload path against the real ComfyUI. Every run gave an RGBA PNG in about a second. Seen laid over flat teal at half size: all three give a clean edge, keep the hole in the jug's handle, and drop the cast shadow. The three differ very little at that size; Lucida keeps a little more soft fringe on the thick-paint jug.
- **Run on the test's animals** (the owner's ask, "Track G, M15 the model test's contact sheet, and the cut-out choice put off"): the three models on two turkeys and two deer from the model test, painted on a pale backdrop. Of the six previews this session looked at (one turkey and one deer, all three models): BiRefNet general gave a firm cut, kept the deer's white throat and belly solid, dropped the wash of ground, and left a thin pale ring round the turkey. Lucida made the deer's white throat, belly and ear partly see-through and kept part of the ground wash on both. HR-matting sat between: some see-through in the deer's white parts, faint ground left. So on a pale backdrop the two softer models take pale parts of the subject for backdrop. The other six previews went to the owner unreviewed by this session. Painting on a mid-tone backdrop instead of a pale one is untried.
- **Known weakness, from the report:** ComfyUI's node feeds these models un-normalised pixels at a fixed 1024, where the models' authors normalise; an open change request upstream says the masks are less accurate than the models can give. Not measured here.
- **Painting transparency directly:** the report found nothing for Stable Diffusion 3.5. For FLUX.2 klein base 4B it found one Apache 2.0 extractor (`trmz/flux2-klein-alpha`) that claims to keep shadows and soft edges, but ComfyUI v0.44.0 can't load its 4-channel VAE without a third-party node pack that has no licence. Not tried.
- **Ruled out by licence, per the report:** BRIA's RMBG models (non-commercial), Qwen-Image 2.1 (non-commercial), and ComfyUI's hosted removal nodes (need an account and paid API).
- **Chosen** (Nov 10, `DECISIONS.md`, "Track G, M15 transparent masters are cut out with BiRefNet"): the general BiRefNet model. harvest-1621's `art/templates/` now has a `-cutout` twin of each of the four templates, with the removal step between the decode and the save, and `birefnet.safetensors` is in its weights list. Each twin made one RGBA turkey at 1024 by 1024 through `asset-run`: klein base in 25.7 s, klein distilled in 8.4 s, SD 3.5 Large in 20.5 s, SD 3.5 Medium in 12.9 s, each including its first load.
- **Not done:** edge colour clean-up, painting on a mid-tone backdrop, and adding a shadow back in the engine are untried. The model test's 284 variants are opaque; they were made before the twins existed.

## What real cut-outs' alpha looks like (Nov 11)

Read from four of the pixel-camera example's variants (lamplighter v001 and v003, street lantern v000 and v003; 1024 by 1024, BiRefNet general through the `-cutout` template), with a throwaway script.
- **Fully clear** (alpha 0): 74% to 92% of each picture.
- **The subject's body is not fully opaque:** 5% to 25% of each picture is at alpha 250 to 254, and only 0.2% to 1.5% at 255.
- **The soft edge** (alpha 1 to 249) is 0.5% to 1.6% of each picture.
- **Decided** (Nov 11, `DECISIONS.md`, "Track G, M15 one model, cut-out edges, and the critics on the sheet"): cut-outs are fine as they are. The owner looked at the SD 3.5 Large deer and the pixel-camera example's two kept cut-outs over dark, green and pale grounds, whole and enlarged three times. Nothing makes a cut-out's body fully opaque or takes the old background's colour out of its soft edge, and the halo critic's measures are recorded and not acted on.

## The HTTP client (`xtask/src/http.rs`, wave 2)

**Decided** (Nov 10, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q19): our own HTTP/1.1 client over Rust's standard networking, not `curl`. It lives in xtask, which does the pipeline's network and files (Q20).
- **Does:** plain `http://host:port` (`Client::new`), `get(path)` and `post(path, content_type, body)`, one request per connection with `Connection: close`, and a `Reply` of status, content type and body. A body is read by its `Content-Length`, by chunks, or to the end of the connection. `is_up()` says whether anything accepts a connection.
- **Limits:** a 30-second timeout for connecting and for each read and write (a field); 64 KiB of headers and 512 MiB of body.
- **Doesn't:** TLS, redirects, compression, keep-alive, proxies. ComfyUI is on this machine (`DECISIONS.md`, "Track G, M15 the runner on the dev box").
- **Not confirmed:** the framing rules follow RFC 9112 as I know it; the RFC wasn't opened for this change. ComfyUI's recorded replies all had a `Content-Length`.
- **My details:** the limits and the timeout.
- **Tests:** in the file, against in-memory replies and a local server from `std::net`. Written after the code. Run Nov 10, at the owner's word: all pass.
- **Not used yet:** the ComfyUI runner, the next step, is its first user.

Tests: `tests/recipes.rs`, `tests/jobs.rs` and `tests/comfy.rs`, with fixtures in `tests/fixtures/recipes/` (two recipes for the minimal bible, a hand-written workflow template, pipeline settings) and `tests/fixtures/comfy/`. `tests/jobs.rs` and `tests/comfy.rs` were written after their code, not before it. Run natively on Nov 10, at the owner's word: 74 pass here, and 38 in xtask (the HTTP client, the runner, the asset commands and their parsing). The wave 1 tests above are still owed their first run, and none of these has run for WebAssembly.
