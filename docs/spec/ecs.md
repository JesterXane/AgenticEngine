# ECS (`engine/ecs`, crate `engine-ecs`)

The engine's entity system, from the owner's plan (`docs/design/ecs.md`). **Decided** Nov 4 (`DECISIONS.md`, the "ECS" rows). Built in eight phases on branch `ecs`; this file says what exists so far. Anything labeled "my judgment" is an implementation choice the plan leaves open.

**Crate rules:** no window or GPU code. `unsafe` is denied across the crate and allowed only in the modules listed in `tests/unsafe_policy.rs`, each block with a SAFETY comment above it.

## Entities (`entity`, Phase 0 step 1)

- **`Entity`:** a `Copy` 64-bit handle, a 32-bit slot index plus a 32-bit generation. `to_bits` and `from_bits` convert it to one number (index low, generation high). Handles sort by index, then generation, which is the order commands are applied in deterministic mode.
- **`Location`:** the 8-byte record of an entity's archetype, chunk and row, packed as 20, 28 and 16 bits (my judgment). So one world holds at most 2^20 − 1 archetypes, each with at most 2^28 chunks of at most 2^16 rows. `Location::new` panics past those limits. `Location::UNPLACED` is the location of a handle with no row yet.
- **`Entities`:** the slots' generations, their locations and the free list.
    - `alloc` returns a new handle, reusing the most recently freed slot first (a stack, as `engine_core::world` does).
    - `free` bumps the slot's generation. A freed or stale handle then reads as gone, even after its slot is reused, and freeing it again does nothing.
    - `contains`, `location` and `set_location` take handles. `location` returns `None` for a stale handle, and `set_location` panics on one.
    - A slot whose generation reaches `u32::MAX` is retired rather than wrapped, so a new handle never equals an old one (my judgment, kept from `engine_core::world`).

Tests: `tests/entity.rs`, `tests/unsafe_policy.rs`.
