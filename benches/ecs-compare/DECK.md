# Running the ECS benchmarks on a Steam Deck

ECS Phase 7 measures the handheld tier on a Steam Deck (`DECISIONS.md`, "ECS Phase 7, scale and platform proof"). The run is ready, but no Deck has run it yet, so every Deck result is **unverified** until it has. The limits report says so in its Deck column.

## What you need

- A Steam Deck in Desktop Mode, with this repository copied or cloned onto it.
- Rust, installed for your user with rustup, which needs no root (https://rustup.rs). The toolchain version is pinned in `rust-toolchain.toml` at the repository root, and rustup picks it up.
- A C compiler, because `flecs_ecs` compiles Flecs's C source with the `cc` crate. Whether SteamOS ships one, and how best to add one (for example, inside a distrobox container), is **not confirmed**. Check `cc --version` first.

## Running it

From the repository root, in Konsole:

```
cargo xtask bench-ecs --device steam-deck --save
cargo xtask bench-ecs --device steam-deck --scheduling
cargo xtask bench-ecs --device steam-deck --relations
cargo xtask bench-ecs --device steam-deck --snapshots
cargo xtask bench-ecs --device steam-deck --budgets
```

- **The first command** runs the main comparison at 10K, 100K and 1M entities and saves `benches/ecs-compare/baselines/steam-deck--native.txt`, the Deck's baseline. After that, use `--check` instead of `--save` to judge a change against it.
- **The other four** print their own gates.
- **Power:** keep the Deck on its charger, since battery power can lower clocks (not confirmed for the Deck).
- **Results:** save each command's output to a file, for example `... > deck-main.txt`, and bring the files back. The limits report (step 8) reads them.

## After the run

- Commit the baseline.
- Bring the output files back for the limits report.
- Record in `DECISIONS.md` the date, the Deck model (LCD or OLED) and the SteamOS version. Until then, the Deck stays unverified.
