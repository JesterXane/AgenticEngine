# Assets by name (`engine/assets`, crate `engine-assets`)

Track P (`DECISIONS.md`, 2026-11-18, "Track P, the asset registry by name", "Track P's registry
steps" and "Track P step 1, the name rules and lookups").

## Step 1: names, handles and the registry

**Decided:**
- **`Name`** is `kind/name`: at least two segments joined by `/`. The first is a kind folder, and any word works (`prop`, `creature`, `ui`). Each segment holds `a`-`z`, `0`-`9` and `-`, is non-empty, and has no leading, trailing or doubled `-`. `Name::new` gives a `NameError` naming the name and the rule it breaks.
- **Kinds:** `Texture`, `Shape`, `Sound` and `Data`, each a type. **`Handle<K>`** is one asset of kind `K`; a texture's handle can't stand for a sound's.
- **`Registry<K>`:**
    - Ids follow sorted name order, so the same names always give the same ids.
    - `get(name)` returns the handle or a `Missing` error. `Missing` lists up to three near names: closest first by edit distance, the same kind folder first, within half the name's length.
    - It also offers `name(handle)`, `len()` and `iter()` (in id order).
- **Building one:**
    - `RegistryBuilder<K>::add(name, origin)` rejects a bad name, or a duplicate naming both origins, as it comes.
    - `finish()` gives the registry.
    - `Registry::build(pairs)` lists every problem at once.

**My own judgments, as built:** near names are taken within half the name's length (at least 2 edits), and ties are broken by name. The crate has no dependencies.

Tests: `tests/registry.rs` (4), run natively and on WebAssembly in Node on 2026-11-18, all passing. They cover:
- good names, and why bad ones are bad;
- ids in sorted order whatever the order added;
- duplicates naming both origins, and every problem listed at once;
- near names, same kind first.

## Step 2: pack manifests by name

**Decided** (`DECISIONS.md`, 2026-11-18, "Track P's registry steps"):
- **Named entries:** a pack manifest's `image` and `lit` lines may name their images `kind/name`. `xtask/src/pack_names.rs`'s `number` gives each name its id from a `Registry<Texture>` (sorted name order), and rewrites the lines with the ids for the pack tool's own reader.
- **Errors:** a duplicate is an error naming both lines, and a bad name an error naming its line and rule.
- **Names in the layout:** `AtlasLayout` gains `names`, written as `name <id> <kind/name>` lines. A numbered manifest is unchanged and writes no names, so the committed fixture's files are byte for byte the same.
- **Another session's edits:** `pack.rs` only calls the new file, because another session had uncommitted edits in it; only this step's lines were committed.

**My own judgment, as built:** a manifest names its images or numbers them, not both. Mixing them is an error naming the first numbered line.

Tests:
- xtask `pack_names` (4): ids in sorted name order, comments and `lit` lines kept; a numbered manifest unchanged; duplicate, bad and mixed manifests refused; a named raw manifest packed end to end, with its names in the layout.
- engine-render `tests/packed.rs` (9, one new): names round-trip through the layout text, and a nameless layout writes no `name` lines.
- All run natively on 2026-11-18, all passing, along with the 71 pack tests.

## Step 3: names at runtime

**Decided** (`DECISIONS.md`, 2026-11-18, "Track P step 3, names at runtime"): collect, then number. Each named builder rejects a duplicate as it is added. `finish` sorts the names, numbers them, and hands each item to the existing id API, which stays for code still using numbers.
- **engine-assets:**
    - `RegistryBuilder::finish_at(base)` numbers from a base, and `Registry::base()` reports it.
    - `DataFiles` holds data files by name: `builder().add(name, origin, text)`, then `finish()`, `get(name)`, `text(handle)` and `registry()`.
- **engine-render** (`named`):
    - `NamedAtlas::new(base)`, with `add` and `add_lit`, then `finish(&mut AtlasBuilder)`. That returns the registry, or refuses a named id already numbered in the atlas (naming it), adding nothing.
    - `NamedShapes::new(base)`, with `add`, then `finish(taken)`. That returns the registry and each `(MeshId, Shape)` for `Renderer::add_shape`, refusing a taken id.
    - New for the clash checks: `AtlasBuilder::has(id)` and `Renderer::has_shape(id)`.
- **engine-audio** (`named`): `NamedSounds`, with `add` and `add_stereo`, then `finish(&mut Graph)`. That adds each sound to the graph in sorted name order and gives a `SoundBank`: `get(name)` or `pcm(handle)` returns the graph's `PcmId`.

**My own judgments, as built:**
- **Sounds have no base:** the graph numbers its own buffers, so the sound registry is numbered from 0 and maps to them.
- **Shapes come back for the renderer to add,** so `finish` doesn't hold the renderer twice.

Tests, run natively and on WebAssembly in Node on 2026-11-18, all passing:
- engine-assets `tests/runtime.rs` (2): a base, and data files by name;
- engine-render `tests/named.rs` (3): an atlas by name, a clash refused with nothing added, and shapes by name;
- engine-audio `tests/named.rs` (1): sounds by name, in sorted order.

## Step 4, engine half: rigs by name

**Decided** (`DECISIONS.md`, 2026-11-18, "Track P step 4, rigs and derived textures by name"):
- **`Rig::texture_names()`** gives each picture's name, in add order: `<rig>/<part>` for the parts, then `<rig>/<slot>-<name>` for the alternates.
- **`Rig::add_named(&mut NamedAtlas)`** adds the pictures by those names.
- **`Rig::use_names(&Registry<Texture>)`** takes each picture's id from the registry. The skin and `add_to` then use those ids in place of the numeric base, or the call fails with the first missing name.
- **Numbered rigs** (base plus place) work as before, for games not yet on names, such as bar-test.
- **Derived textures** are named from their source, `<name>-rim` and `<name>-shadow`. Those are made by the game (lanternfold's paper cut-out), so they move to names with lanternfold.

Tests: engine-cutout `tests/cutout.rs` (20, one new: a rig's names, its pictures added by name, its skin's ids from the registry in draw order, and a missing name named). Run natively on 2026-11-18, all passing.

## Step 4, lanternfold's half: no hand-numbered ids

lanternfold 12d5cb1 (`DECISIONS.md`, 2026-11-18, "Track P step 4, lanternfold on names"):
- **Textures:** every texture has a `kind/name`, numbered from 1000 in sorted name order (`src/textures.rs`).
    - Rig pictures are `<rig>/<part>`, plus `-rim` and `-shadow`; backdrop pieces are named for their art; then `book/...`, `effect/ring` and the cards.
    - The atlas loads through `NamedAtlas` and is checked against the registry. Rims and shadows are found by name.
- **Sound:** the bed's reserved buffer takes its id from a one-entry registry, `music/bed`.
- **Data files:** five, through `DataFiles`.
- **Parity goldens re-recorded:** before and after, the frames hash identically with every texture id blanked, so only the ids changed.
- **Its new test** checks that only `src/textures.rs` makes a `TextureId`.

The done-when "lanternfold loads with no hand-numbered ids" is met. Hot reload of art, the recipes and the models are the rest of track P, later in the order.
