# Living Minds (`engine/minds`, `engine/minds-nn`)

Layer 7 of the architecture in `SPEC.md`: the neural-net brain. Track G. The design is the Claude Doc [Living Minds: Neural NPC System — Design Spec](https://claude.ai/artifact/W8QSgYd3GyWzWKi18WDSZr); this file says what is built so far. Anything labeled "my judgment" is an implementation choice the spec and the owner's answers leave open.

**Decided** (Nov 10): `DECISIONS.md`, "Living Minds joins track G", "Living Minds Phase 0 plan" and "Living Minds, Burn's home and commits". The modules are written test-first. Their tests haven't run yet: tests run when the owner says.

## Crates (Phase 0 step 1)

**Decided:**
- **`engine-minds`** holds the data contract, components, systems and the hand-written reference mind. It has no neural network and never compiles Burn. It depends on engine-ecs directly, an exception to track G's ECS-free module crates.
- **`engine-minds-nn`** holds the networks, their training and dialogue. It is the only crate that names Burn, pinned at `=0.22.1`.
- Both are members of the main workspace.

## Parts (`engine-minds`, `part`, Phase 0 step 1)

**Decided:** Living Minds is not all or nothing. Each part is its own component (or few) and its own named system set. A game adds the sets it wants and spawns NPCs with only those components.

`Part` lists the ten, in the order decided, and `Part::ALL` holds them:

| Part | Holds | Set name |
| --- | --- | --- |
| `Feelings` | drives, moods and traits, with decay | `minds.feelings` |
| `PlaceFeelings` | one feeling per region | `minds.place_feelings` |
| `Relationships` | trust, affection and fear toward other NPCs | `minds.relationships` |
| `KnownEntities` | what an NPC has heard of | `minds.known_entities` |
| `Episodes` | salient memories and the salience net | `minds.episodes` |
| `Gossip` | feelings and knowledge passing between NPCs | `minds.gossip` |
| `Decisions` | the reference mind, later the neural policy | `minds.decisions` |
| `InnerWeather` | inner weather and impulses | `minds.inner_weather` |
| `Planner` | turning a goal into steps | `minds.planner` |
| `Dialogue` | speech generated from state | `minds.dialogue` |

- **`Part::set_name()`** is the name a schedule uses with `in_set`, `after` and `before`. The `minds.` prefix and the wording are my judgment.
- **Not built yet:** every part's components and systems, each in its own step, and the report of a missing part when a schedule is built.

Tests: `engine/minds/tests/parts.rs`.

## Burn (`engine-minds-nn`, Phase 0 step 1)

**Decided:** Burn `=0.22.1`, with default features off.

- **Features on** (my judgment, the fewest that run a network): `std` and `flex`, the pure-Rust CPU backend. The training features (`autodiff`, `train`, `rl` and the rest) wait for the step that trains.
- **The `gpu` feature** of `engine-minds-nn`, off by default, turns on Burn's `wgpu` backend (`DECISIONS.md`, "Living Minds, Burn's GPU behind a feature"). The GPU steps build and test with `--features gpu`. Nothing uses it yet.
- **`cpu()`** returns the device that runs a network on the CPU on every target, Burn's Flex backend. It names Flex because Burn's default device is the first backend compiled in, GPU ones first, so it would change with a build's cargo features (`burn-tensor` 0.22.1, the docs on `Device` in `src/device.rs`).
- **Burn 0.22's shape** (read from the downloaded source, `burn-tensor` 0.22.1): a tensor is `Tensor<const D, K = Float>` with no backend type parameter. The device it was made on says where it runs: `Device::flex()`, `Device::wgpu(kind)`.

**The web.** Burn's `rand` uses `getrandom` 0.4.3, which refuses to build for `wasm32-unknown-unknown` until a crate turns on its `wasm_js` feature (getrandom 0.4.3's README, "WebAssembly support"). `engine-minds-nn` turns it on for wasm32 (my judgment: the README allows a library to do so when it already relies on wasm-bindgen there, as the engine's web builds do).

**What Burn changed in the build** (`cargo tree`, Nov 10):
- **`Cargo.lock`** grew from 413 packages to 871. It lists every optional backend's packages; without `gpu`, `engine-minds-nn` itself builds 137 natively and 156 for wasm32, and with it 259 and 238. One package that was already locked moved: `toml_datetime` from 1.1.2 to 1.1.3.
- **With `gpu` off,** wgpu's features in a workspace-wide build are the same as before Burn, natively and for wasm32. The renderer's are `dx12, metal, parking_lot, std, vulkan, wgsl` natively.
- **With `gpu` on,** a workspace-wide build (`--workspace`, as `cargo xtask check` uses) unifies features, so wgpu also gets what Burn's `cubecl-wgpu` asks for. Native gains `default, fragile-send-sync-non-atomic-wasm, gles, web, webgpu`; wasm32 gains `default, dx12, fragile-send-sync-non-atomic-wasm, gles, metal, parking_lot, vulkan`. A package built on its own (`-p engine-render`, `-p sample-game`) keeps the renderer's features either way.
- **Not confirmed:** whether those extra features change any render test's result. The tests and the host name their backends (`engine/testkit/src/pixels.rs`, `engine/host/src/gpu_choice.rs`, `hdr_output.rs`), which suggests not, but no test has run. This is why `gpu` is off by default.
- **Compile checks passed** (compile only, no tests): `cargo check --tests` on `engine-minds-nn` with and without `gpu`, and `cargo clippy --all-targets -D warnings` on both crates, each natively and for wasm32. A first native check with Burn's wgpu took 45 s.

Tests: `engine/minds-nn/tests/cpu.rs`.

## Open

- **The GPU device:** which adapter Burn uses, and sharing the renderer's device and queue (`WgpuSetup`). Steps 13 and 14.
- Everything listed as still open in `DECISIONS.md`, "Living Minds joins track G".
