# Particles

`engine_render::particles` (`DECISIONS.md`, "Particles"). Pulled forward from 3c for the
glassworks proof level. Particles are closed form: each one's place, size, colour and age come
from its emitter's seed, its slot and the scene's time, with no stored state. The GPU evaluates
them in the vertex shader on every backend; `particle_at` is the same formula on the CPU, the
reference the shader is checked against. Visual effects may differ slightly between GPUs
(checkpoint answer 12).

## The model (step 1)

- **`Emitter`** (`Emitter::new(seed, rate, life)`; `check()`): `seed`; `spawn` (`Spawn::Point`,
  `Line { length }` along x, `Box { size }`, centred on the emitter's origin); `rate` births a
  second; `life` seconds varied by up to `life_spread` of itself; `velocity` turned at random by up
  to `spread` radians either way, its speed varied by up to `speed_spread`; `gravity` (down is
  positive y); `drag`, an exponential decay rate; `wobble` (amplitude, cycles a second) across the
  initial direction; `size` and `color` (straight, alpha included) at birth and death; `art`
  (`ParticleArt::Dot`, a soft round dot, or `Sprite { texture, source }`); `glow` (added over
  what's behind rather than blended); `streak` (stretched along the motion by speed × `streak`
  seconds); `gi` (a glowing particle's emission into GI, × its colour).
- **Slots:** `slots()` = ⌈rate × life × (1 + life_spread)⌉, at least 1, at most `MAX_PARTICLES`
  (8192). Slot `i` gives birth at `i / rate` and then every `slots / rate` seconds, so the emitter
  has always been running (no start-up); a life shorter than that period leaves the slot empty
  until its next birth. Each birth's randomness is `random(seed, slot, generation, k)`, from
  `hash`, a 32-bit integer mix the shader copies.
- **Motion** (`particle_at(emitter, slot, time)`): with drag k, a unit initial velocity carries
  F = (1 − e^(−k·age)) / k and a unit gravity G = (age − F) / k (without drag, age and age² / 2);
  position = born + v0·F + g·G, plus the wobble across v0 (across x when still); velocity =
  v0·e^(−k·age) + g·F. Size and colour mix linearly over life (0 at birth, 1 at death).
- **Space:** particles live in their emitter's space and move with its node (world-space trails
  would need state).

My details within the owner's choices: the parameter names and ranges above, the hash, the
always-running slots, and particles in their emitter's space.

## Tests

`tests/particles.rs` (written, not yet run, by the owner's rule): slots and the cap, the checks,
the hash, slot births and lives, motion in closed form with and without drag, spread and speed
bounds, spawn areas, size and colour over life, the wobble's sway, and the same seed and time
giving the same particles.
