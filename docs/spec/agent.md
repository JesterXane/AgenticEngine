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
