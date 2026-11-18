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

## Still to build

- **P2:** pack manifests by name.
- **P3:** registration by name at runtime (atlases, shapes, sounds, data files).
- **P4:** lanternfold on names.
