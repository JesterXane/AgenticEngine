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
  initial direction; `size` and `color` (a `Color`, linear and premultiplied) at birth and death; `art`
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

## Sub-emitters (3c step 3)

`DECISIONS.md`, "3c step 3, sub-emitters".

- **`Emitter::burst: Option<Burst>`:** `Burst { trigger: Trigger::Birth | Trigger::Death, count,
  inherit_velocity, inherit_color }` (`check()`: count at least 1, inherited velocity 0 to 1). A
  burst emitter is a scene child of its parent emitter's node. Its particles come in bursts of
  `count` where each parent particle is born or dies, and its own rate is ignored. A child starts
  at the parent's place then, plus its own spawn area. Its velocity is its own plus
  `inherit_velocity` of the parent's; the parent's velocity there leaves out the wobble's sway.
  With `inherit_color`, its colours are multiplied by the parent's colour then.
- **Chains and levels:** `plan(chain)` takes the drawn emitter, then its ancestors nearest first;
  the last must be a rate emitter and the others bursts, at most `MAX_DEPTH` (8) of them. It gives
  each a `Level`:
  - **Rate emitter:** its slots, copies 1, spacing `slots / rate`.
  - **Burst:** `copies = ceil((longest life + jitter) / parent spacing)`, at least 1, where jitter
    is the parent's longest life less its shortest for a death trigger and 0 for a birth. Its
    slots are `count × the parent's slots × copies`, at most `MAX_PARTICLES` or the plan is
    refused. Its spacing is `copies × parent spacing − jitter`, which is at least its longest
    life, so one slot's lives never overlap.
- **Lives:** a burst's slot `j` is child `j mod count` of parent slot `(j / count) mod parent
  slots`, covering the parent's lives `c, c + copies, …` with `c = j / count / parent slots`. Its
  life `n` follows the parent's life `c + copies × n`. Each life draws its randomness from the
  burst emitter's seed, its slot and `n`, as a rate emitter's generation does. Going up the
  chain, life `n` is root generation `residue + modulus × n`.
- **`particle_in(chain, levels, slot, time)`:** starts from the newest root generation born by
  `time` and steps back, at most `LIFE_SEARCH` (10: one per level, plus two) lives, to the newest life born by then. The
  slot is in that life if it hasn't ended. `particle_at(emitter, slot, time)` is the chain of one
  rate emitter, with the same arithmetic as before.
- **Drawing:**
  - **The scene:** a burst emitter node's `DrawItem` carries its `ancestors`: its parent node's
    emitter, then on up while each is a burst, up to and including the first that isn't. It draws
    with its parent's transform. A burst whose chain breaks (a node above it that isn't an
    emitter, or no rate emitter at the top) has none.
  - **Batching:** batching checks every emitter in the chain and plans it. A failed check or plan
    skips the item, counted. The instance's slots are its level's. Its row holds every level's
    settings, with each level's slots and copies, its burst's trigger, count, inherited velocity
    and colour (`emitter_texels(emitter, level)`).
  - **The shader:** the vertex shader mirrors `particle_in` with loops. It goes up the chain to
    the root's slot and residue, steps back from the newest root generation, and builds a life
    down from the root (`leaf_life`), then the particle (`particle_state`).
  - **Plain emitters:** they take the same path with no levels above. Their arithmetic is the
    same as before, but the reorganised shader rounds differently at a life's edge: in the
    glassworks one ember moved, and the GI it lights changed by up to 2 levels.
- **Checked on the GPU:** `examples/juice`'s `juice-shots` renders a firework (shells, sparks
  bursting where shells die, embers where sparks die) and compares each particle with the CPU
  reference.

## Collision and splats (3c step 4)

`DECISIONS.md`, "3c step 4, collision and splats".

- **`Emitter::collide: Option<Collide>`:** `Collide { point, normal, response, splat }`, a line
  through `point` facing `normal` (any length but 0) in the emitter's space, so it moves with the
  node. `Collide::floor(y)` faces up (normal (0, −1)), stops, and splats by 0.02 s. `check()`:
  finite, a normal that isn't 0, a splat of at least 0, and a bounce's fractions 0 to 1.
- **Who hits:** a particle born on the plane's front, or less than `HIT_SLACK` (0.001) behind it,
  clamped onto it; one born further behind never hits. The wobble's sway is left out of the hit
  and stops there.
- **The first hit** (`first_hit`): the plane distance is d(t) = d0 + a·F + b·G (a the speed
  towards the normal, b the gravity along it, F and G the motion's terms). Without drag it's
  the smallest positive root of d0 + a t + b t² / 2, its two roots found without cancelling.
  With drag, d's slope changes sign at most once, so the root is bracketed where d falls and
  found by `HIT_STEPS` (24) halvings, the same on the CPU and in the shader. A hit past the
  life's end is none.
- **`Response::Stop`:** the particle is pinned where it hit, moved exactly onto the plane, with
  no velocity and a `Splat` for the rest of its life. **`Response::Bounce { restitution,
  friction }`:** the speed into the plane is reversed × restitution and the speed along it ×
  (1 − friction); it flies on from the hit, and its next hit stops it.
- **The splat** (`Particle::splat`): `along` the plane, the way it slid (the plane's own
  direction when it hit straight on), and `stretch`, its impact speed × `splat`.
  `Splat::extent(size)` is its length, size + stretch, and its width, size² over the length, so
  its area stays. Size and colour keep changing over its life.
- **`Trigger::Hit`:** a burst where the parent first hits (its bounce, for a bouncer), with the
  velocity it leaves with (none for a stop). Its plan treats the hit like a death that can come
  anywhere in the parent's life: jitter is the parent's longest life. A parent life with no hit
  leaves its children's life absent: the slot is empty then, and the absent life keeps its
  parent's birth so the search still finds lives in order.
- **Drawing:** the row's texel 8 carries the plane's response (0 none, 1 stop, 2 bounce) and
  splat, texel 9 its point and normal (made unit length by batching), texel 10 a bounce's
  restitution and friction; a hit burst's trigger is 3. The shader mirrors `first_hit`,
  `launch`, `motion` and the stop or bounce in `particle_state`, and the hit trigger and absent
  lives in `leaf_life`. A splat's quad lies along `along`, `Splat::extent` long and wide; it
  has no streak (it's still).
- **Checked on the GPU:** `juice-shots` adds rain to the juice scene (drops that bounce once on
  a floor, lie there as splats, and splash at their first hit) and compares each drop and
  splash with the CPU reference, as for the firework. The glassworks renders are byte-identical
  to step 3's: an emitter with no plane draws as before.

## Ribbons (3c step 5)

`DECISIONS.md`, "3c step 5, ribbons, trails and smears".

- **`Emitter::ribbon: Option<Ribbon>`:** `Ribbon { kind, width: (head, tail), fade, texture }`
  draws the emitter's particles as a ribbon instead of dots. Another emitter with the same seed
  and settings draws the same particles, so it can add the heads. `check()`: widths at least 0,
  fade 0 to 1, a tile above 0, and a trail's seconds above 0 and points 2 to
  `MAX_TRAIL_POINTS` (16).
- **`RibbonKind::Trail { seconds, points }`:** behind each particle, its own closed-form path
  sampled at `points` ages evenly spaced over the last `seconds`, none before its birth (a
  young particle's last points sit at its birth place). It follows stops and bounces too.
- **`RibbonKind::Rope`:** a link from each particle to the next born: a rate emitter's next
  slot (the next generation's slot 0 after the last), if that slot's life is the one born next;
  a burst's next child of the same burst, the last joined to the first when there are 3 or more
  (a ring).
- **Taper and look** (`ribbon_in(chain, levels, slot, time)`, `RibbonPoint { position, width,
  color, u }`): each point has an `f` along the ribbon, a trail's k / (points − 1) and a rope
  end's age through its life. Its width runs from head to tail by `f`, and its colour (the
  particle's then) is × (1 − fade × f). `RibbonTexture::Stretch`: u is f.
  `RibbonTexture::Tile { length }`: a trail's u is the distance back from its head over the
  length; a rope link's is 0 at its older end and, at the other, the whole number of repeats
  nearest its length over the tile length, at least 1, so links meet at whole repeats.
- **Drawing:** texel 10 adds the ribbon's kind (0 none, 1 trail, 2 rope) and a trail's points,
  texel 11 its seconds, widths and fade, texel 12 its tile length (0 to stretch). An instance
  draws `quads_per_slot` quads a slot (a trail's points − 1, else 1), so the draw's count is
  slots × that, and the vertex shader splits its quad into the slot and the segment; the life
  search is its own function (`find_life`), used twice for a rope link. A trail quad joins two
  of its points, each edge across its path there (from its neighbours, so quads meet at their
  joints); a rope link is a quad across the line between its ends, with no mitre at the joints
  (a sharp bend shows a small notch: my choice, to keep a link one quad). A soft dot ribbon is
  soft across only; a sprite runs along by u, clamped when stretched and repeating when tiled.
  Ribbons write no velocity and draw at their width in GI too (no smallest size).
- **Checked on the GPU:** `juice-shots` adds comet tails (the shells' own particles, same seed,
  as trails) and a rope of smoke, and checks each segment's middle against `ribbon_in`: every
  one drawn, 0 stray pixels, at four times, but for one smoke link at 3.75 s whose newer end is
  born exactly then (45 / 12 s): in f64 the CPU counts it born, the GPU's f32 just before
  (checkpoint answer 12). The glassworks renders are byte-identical to step 4's.

My details within the owner's choices: the 16-point cap, a rope's links and rings, a burst ring
only from 3 children, whole repeats a rope link, and a ribbon emitter drawing no heads.

## Fire lights (3c step 6)

`DECISIONS.md`, "3c step 6, fire lights".

- **The flicker prototype** (research prototype 2; `examples/juice`, `juice-flicker`): 1,000
  glowing particles (a fire, GI strength 0.2) in front of a wall that takes GI's light but
  neither blocks nor gives any (`GiNode::none`), in one GI domain at `GiPreset::Auto`, with a
  near-dark ambient, under a pan of exactly one device pixel a frame at 60 frames a second. It
  renders to HDR output (linear `Rgba16Float`, so no 8-bit steps), lets GI settle for 30
  frames, then follows each wall point across 120 frames and takes its jump at each frame,
  |Lₜ − (Lₜ₋₁ + Lₜ₊₁) / 2| / Lₜ, which a smooth change (the fire's real drift) doesn't make.
  Points within 14 device pixels plus a particle's size of any particle in the three frames, or
  under 0.02 of paper white, are left out. The fire is kept under paper white on the wall (0.07
  to 0.92, median 0.16) so HDR output's highlight roll-off can't hide a flicker.
- **Result on the RTX 5070 Ti** (Nov 11): 57,334,833 samples, median 0.000%, 99th percentile
  0.728%, worst 2.980%, against the bars of 1% and 3%: **pass**, so the injection stays as it is
  (no smoothing over time, no larger splats). The median is 0 because most frame-to-frame
  changes are under a 16-bit float's step (about 0.1%). Not measured on other GPUs or WebGL2.
- **Fire lights** (`Emitter::lights: Option<FireLights { count, strength, radius }>`, checked:
  1 to `MAX_FIRE_LIGHTS` (4), strength at least 0, radius above 0): `fire_lights(chain,
  levels, time)` takes the emitter's live particles, orders them along the axis they spread
  most on (ties by slot), and splits them into `count` runs as near equal in size as can be
  (fewer with fewer particles). Each run gives a `FireLight` at its particles' centre weighted
  by their glow (their colour's luminance), its colour their colours summed × the strength. The
  flicker is the fire's own. Batching turns each into a `PointLight` (core `FIRE_LIGHT_CORE`,
  0.25, of the radius) at its place in the emitter's space, on the emitter's layer, marked
  direct only: the light tuple (`ItemLight`) gains that flag and GI skips such lights, taking
  the fire's glow from its particles. My details: the runs along the wider axis, the luminance
  weighting, and the core.
- **Checked on the RTX 5070 Ti:** `juice-shots` renders `juice::fire_scene` (a campfire of 160
  flames a second with 3 lights over a grey wall in a dark room) with and without its lights;
  the particles are the same in both, so the difference is the lights' alone. In a square
  about the CPU's brightness-weighted centre of its lights, fitted in the image, the wall's
  brightening centres within 0.5 px of it at four times; a far corner is untouched. The
  glassworks renders are byte-identical to step 5d's.

## One-shot emitters (3c step 7)

`DECISIONS.md`, "3c step 7, spectacle presets" (my detail, for the presets' one-off effects).

- **`Emitter::window: Option<Window { start, duration }>`** (checked: finite, duration above 0):
  the emitter has `rate × duration` slots (at least 1, at most `MAX_PARTICLES`), and slot `s`
  is born once, at `start + s / rate`: its later generations are absent lives, so it lives one
  life and is gone; the life search starts no later than generation 0 (a later one would be an
  absent life "born" by then, though generation 0, living longer than the period, still lives).
  Bursts under it happen once: its level's spacing is infinite, so they need
  one copy each, and an absent parent life leaves its children absent.
- **Drawing:** texel 12 carries the window's start and duration (0 for none); the shader adds
  the start to the root's first birth and marks a windowed root's later lives absent. In the
  glassworks, the skylight hall's one knife-edge particle (the same 375 pixels, by up to 52
  levels, as in 3c step 3) flipped back with the changed sum; the other scenes are
  byte-identical.

## Spectacle presets (3c step 7)

`DECISIONS.md`, "3c step 7, spectacle presets"; `engine_render::spectacle`.

- **One call** adds an effect's nodes under a group root at a `Place { pass, parent, layer, at }`
  and returns a `Spectacle { nodes, kick, ends }`: its nodes (the root first, to move or
  remove), its `Kick { trauma, flash: ScreenFlash, hitstop, node_flash }` for the game to apply
  this step, and the scene time its last particle is gone (none for one that loops).
- **`explosion(scene, place, now, &Explosion)`:** a one-shot hot core (with fire lights), a
  ring of streaking sparks, embers that bounce once on a floor below it and splat, and smoke;
  trauma, a screen flash in its hot colour and a short hitstop.
- **`impact(scene, place, now, &Impact)`:** a small one-shot spark burst off the struck
  surface (along its normal), which splat when they fall back onto it; a white flash for the
  struck node (`Kick::node_flash`), a little trauma and a tiny hitstop.
- **`fire(scene, place, &Fire)`:** looping flames (with fire lights), rising embers and smoke
  behind; no kicks, no end.
- **`puff(scene, place, now, &Puff)`:** a cartoon puff (track G, below: "The cartoon puff preset").
- **`magic(scene, place, &Magic)`:** a glowing orb (soft particles) with a node trail on its
  root, and sparkles bursting from the glow's particles (a birth burst), each a short particle
  trail; the game moves its root. Its particles live in its space, so they travel with it.
- **Settings:** a struct each with `Default` (seed, sizes, colours, counts, the extras on or off,
  the kicks). Every value is my choice, tuned by eye in `examples/juice`.
- **Checked on the RTX 5070 Ti:** `juice-shots` renders `juice::spectacle_scene` (all four:
  an explosion going off at 3.2 s, a hit at 4.0 s, a fire, and an orb circling) at four times
  off the fire's 1/120 s births, and checks every item's particles, ribbons and trail against the
  CPU as for the firework: everything at least 2 pixels across drawn, 0 stray pixels. (At times
  on the births, one flame born exactly at the frame was a knife edge between f64 and f32;
  shapes under 2 pixels may miss their middle pixel's samples, so they are checked for strays
  only.)

## The cartoon puff preset (track G, Nov 13)

`DECISIONS.md`, 2026-11-13, "Track G, a cartoon puff preset in the particles";
`engine_render::spectacle::puff`. A general preset any game can use: a round, bouncy cloud
with a pop (harvest-1621 turns a hit animal into one; families and kids, so no fire, smoke,
shake, flash or hitstop). Additive: built only from the existing particle kinds and settings
(soft dots, one-shot windows, death bursts); no existing preset, particle behaviour or shader
changed.

- **`puff(scene, place, now, &Puff) -> Spectacle`:** `Kick::NONE`, and `ends` the scene time
  its last particle is gone (under a second after `now`: about 0.94 s at the defaults).
- **`Puff`** (`Default`): `seed`; `size` (the cloud's width at its fullest, roughly, in world
  units; 60); `light` (front blobs and pop; white, linear `(1.0, 0.99, 0.95)`) and `shade` (back
  blobs; cream, `(0.95, 0.91, 0.82)`); `blobs` (16, at least 2: half behind rounded up, the rest
  in front); `pop` (on); `sparkles` (6; 0 for none) and `sparkle` (pale yellow); `art` (dots).
- **What it adds** under its group root, in drawing order:
  - **The pop** (with `pop`): a soft disc in `light` swelling from 0.3 to 1.1 × size and fading
    in 0.12 s; a ring of 16 dots flung out to about half the size, stopped by drag, fading in
    0.25 s.
  - **The cloud:** two layers of soft round blobs, the back in `shade` launched every way, the
    front in `light` launched mostly up (within 1.3 rad), so the shade shows below and around.
    They start in a small box, slow by drag (6) and rise (buoyancy 0.6 × size). Each blob is four
    stages, each a one-child death burst of the one before that carries on its motion exactly
    (same drag and gravity, its velocity inherited whole): a **swell** (0.12 s ± 30%, from a
    quarter of its fullest size to its fullest: 0.62 × size behind, 0.5 in front), a **settle**
    (0.1 s, back to 82%: the bounce), a **hold** (0.28 s, to 72%), and a **shrink** (0.3 s ±
    30%, to nothing, fading to a quarter).
  - **Sparkles** (with `sparkles` > 0): small glowing dots in `sparkle` flung out 0.06 s in,
    stopped by drag, shrinking away in 0.45 s ± 30%; no GI.
- **Deterministic:** each part's randomness comes from `seed` plus a fixed offset, as every
  emitter's does; the same seed and settings give the same puff.
- **Seen on the RTX 5070 Ti** (Nov 13): `engine/render/examples/puff_frames.rs`, a throwaway
  example, renders it at 0, 0.05, 0.1, 0.25, 0.5 and 0.8 s over a mid-brown ground and a
  sky-blue sky, beside harvest-1621's softened explosion at the same moments. Not compared with
  the CPU reference; it uses only paths `juice-shots` checks (windowed roots, death-burst
  chains, here 4 levels, within `MAX_DEPTH`).
- **Mine, not asked:** every number above (sizes, speeds, drag, lives, the four stages and the
  82% and 72% of the bounce and hold, the layer split, the pop's flash and ring, the sparkles,
  the default colours and counts), the 1/64 s birth window, `ends` from each part's longest life,
  and the field names. All tuned by eye on the renders.
- **Owner's follow-up** (`DECISIONS.md`, 2026-11-13, "Track G, the cartoon puff preset
  built"): the back layer a little whiter by default (`shade` `(0.95, 0.91, 0.82)`, was `(0.91,
  0.83, 0.68)`); an optional blob art, soft by default; still under a second; such effects stay
  generated by the particle system, not frame based.
- **`Puff::art`** (a `ParticleArt`, default `Dot`): what the cloud's blobs draw, through all four
  stages: soft dots, or a sprite (a hard-edged or outlined blob), tinted by their colours. The
  pop and sparkles stay dots. The game loads the sprite's page as for any particle sprite.
- **Not built:** per-blob colour variation (an emitter's colour isn't randomised), and
  harvest-1621's switch to it (the game's own step).
- **Tests:** `engine/render/tests/puff.rs`, written first; **run** (owner's leave, Nov 13, this
  file only), natively and on WebAssembly in Node: 8 of 8 pass on both. It goes off once with no
  kicks and is gone within a second; each blob swells, settles back a little, holds and shrinks
  to nothing, carrying its motion; the cloud grows fast then shrinks away; it billows out and up;
  the cloud and pop take the colours given and default to cream and white; the same seed gives the
  same puff and another seed another; without its pop and sparkles it adds fewer nodes; its blobs
  draw the art given and are soft dots by default.

## Compute particles on native (3c step 8)

`DECISIONS.md`, "3c step 8, compute particles on native"; `engine_render::simulation`.

- **`Emitter::simulate: Option<Simulation>`** (checked): `count` (the pool, 1 to
  `MAX_SIMULATED`, 1,048,576), `world_space`, `collide: Option<SceneCollide { radius,
  restitution, friction }>` (GI's distance field), `wind`, up to `MAX_FIELDS` (4) `Field`s
  (`Attractor` or `Vortex` at a place, a strength at the centre fading to 0 at a radius), and
  `turbulence` (strength, scale). Visual only: may differ between GPUs and runs; gameplay never
  reads it. Without compute, and for a burst, the emitter draws in closed form with this
  ignored; a burst under a simulated emitter draws nothing where it is simulated (its parent's
  lives aren't closed form there).
- **The reference, `Simulator::step(emitter, simulation, surroundings, node, time)`** (step 8a):
  - The first step starts its clock; it starts empty. A time not after the last changes nothing
    (hitstop holds it); more than a second on empties it (a jump).
  - Each step every live particle moves on by the step: velocity × e^(−drag × dt), plus the
    acceleration × dt (gravity; wind sideways, `wind × lean × strength` of the scene's
    `Wind`; each field; turbulence, smooth value noise of `strength` over features `scale`
    across, changing over a second); then the place by the velocity (semi-implicit Euler). Then
    a collision: within `radius` of a shape (the distance function), it is pushed out along the
    field's slope (central differences 1 world unit apart), its speed into the shape reversed ×
    restitution and along it × (1 − friction). Then it ages, and goes at its life's end.
  - Births on the emitter's schedule: birth k at k / rate seconds, for each k since the last
    step, takes pool slot k mod count (replacing what was there: the oldest when it's full),
    generation k / count, launched from those keys as closed form launches (`seeded`; in world
    space, through the node's transform at birth), then moved on from its birth.
  - So without forces it is closed form exactly (constant velocity moves exactly under Euler).
- **On the GPU** (step 8b; `SimGpu`, `SIM_SHADER`): every simulated node's state lives in one
  storage buffer, two vec4s a particle (place and velocity; age, life and its generation's
  bits; life 0 empty), `rows_for(count)` rows of 2,048 particles each at its own place, kept
  across frames, given up when the node isn't drawn. Each `render` first steps every simulated
  emitter in the frame once (`gpu_step` works out its births in f64; `gpu_params` packs a
  256-byte uniform block: the emitter's settings, the step, the node's transform, the wind and
  the fields), one compute invocation a pool slot, then copies the rows into an `Rgba32Float`
  texture. The particle pipelines read it as a second binding beside the settings rows (a 1×1
  stand-in where nothing is simulated, so WebGL2 binds one too): the renderer marks its own copy
  of the frame (`DrawItem::sim`: first row, pool, world space), and the vertex shader draws a
  marked emitter's pool from the texture (dots: size and colour by age over life; ribbons are
  closed form's), through its pass's view when in world space.
- **Collision with the scene** (step 8c): a simulation with `collide` (which needs
  `world_space`: the field is in the pass's space) on a layer of a GI group meets that group's
  signed distance field, last frame's (the step runs before this frame's GI: one frame behind,
  my detail). The renderer hands each GI group's layers, domain and field to the step
  (`FieldSource`); the shader samples it bilinearly between texel centres, in world units, and
  applies the CPU reference's rule (push out along the slope by central differences a world
  unit apart, reflect the speed into it, slide). Off the field, or with no GI there, nothing
  collides.
- **Checked on the RTX 5070 Ti** (`juice-sim`): a world-space fountain of 400 a second (pool
  2,000) from a swaying node, with gravity, drag and a vortex, stepped at 60 frames a second
  beside the CPU reference: at 1.5 s 600 of 600 drawn where the CPU puts them and 0 stray
  pixels; at 2.5 s 941 of 941 and 0; at 3.5 s 937 of 937 and 12 stray pixels (f32 against f64
  through the vortex over seconds; visual only, as decided). A swarm of 100,000 (an attractor and
  turbulence) renders in 0.45 ms a frame (median CPU wall clock, render and wait). The
  glassworks renders are byte-identical to step 7's. Collision: rain (300 a second, world
  space) on a tilted slab GI knows as an occluder, drawn on its own after 4 s: with collision 0
  of its lit pixels inside the slab and 0 under it (it lands, slides down and pours off the
  end); without, 637 and 2,296.
- **My details:** the integrator, the wind's push, the fields' falloff, the noise, the
  collision's push and slope, the pool's turnover, and the jump rule.

## 3c's gate: trait 17 (volume without a cliff)

`juice-bench` draws 1, 10, 100 and 1,000 campfires (`juice::campfire`, 160 flames a second,
glowing, no lights; each its own seed) in a grid over the view at 1920×1080 with 4× MSAA, and
times each count's frames (median CPU wall clock around render and a wait for the GPU, 60 frames
after 30 to warm up) against 16.7 ms. On the RTX 5070 Ti (Nov 11): 1 emitter 0.26 ms, 10 0.35
ms, 100 0.40 ms, 1,000 (160,000 particle slots) 2.34 ms, 14% of the budget: no cliff. Not yet
measured on other GPUs. **WebGL2** (`examples/juice/tests/web_bench.rs`, a browser test run in the
pinned Chrome without SwiftShader, so WebGL2 runs on the RTX 5070 Ti through ANGLE and Direct3D
11): the same fires, 600 frames after 30 to warm up, timed from one wait for the GPU before them
to one after (a wait, one texel read back, takes 160 to 213 ms in Chrome, so it is spread over 600
frames). Two runs, with the wait counted: 1 emitter 0.46 to 0.49 ms, 10 0.46 to 0.51 ms, 100 0.55
to 0.61 ms, 1,000 3.16 to 3.97 ms (17 to 22% of the budget): no cliff. Run with
`CHROMEDRIVER` and `WASM_BINDGEN_TEST_WEBDRIVER_JSON` pointing at the pinned driver and a
capabilities file without the SwiftShader flags, then `cargo test -p juice --target
wasm32-unknown-unknown --release --test web_bench -- --nocapture`.

## The per-tier particle cap (M7, after 3c)

`DECISIONS.md`, "M7's per-tier particle cap".

- **Caps:** `tier_cap(tier)`: native 200,000 particle slots a frame, WebGPU 100,000, WebGL2 50,000,
  provisional from trait 17 until a phone and a weaker GPU are measured.
  `Renderer::set_particle_cap(Some(n))` sets a game's own (lower) cap; none uses the tier's.
- **Thinning:** each frame the renderer totals its particle items' slots (a burst's level's, a
  simulated pool's count) and works out `keep_share(total, cap)`: 1 at or under the cap, else
  cap / total. Every emitter then keeps that share of its slots: slot `s` draws when `kept(seed,
  s, keep)`, its hash (`random(seed, s, 0, 99)`) under the share, so a lower share only drops
  slots. The share reaches the particle shader as 1 − keep in the globals' first spare float (0,
  as every other pass writes it, keeps all). Node trails are kept whole. Fire lights still come
  from every particle (my detail).
- **Checked on the RTX 5070 Ti** (`juice-shots`): each gate-scene emitter drawn alone under a cap
  of half its slots draws all 57 kept particles and none of the dropped ones; scenes under the cap
  draw as before (the glassworks renders byte-identical).

## Drawing (step 2)

- **`Visual::Particles(Emitter)`**, a node's visual: its particles in its space. Batching gives one
  `ParticleInstance` per emitter (88 bytes since 3c step 3: its node's affine to viewport pixels,
  its row, slots, art and glow, its sprite's UVs, the layer's ambient and lit amount, the
  smallest drawn size and its time) on `Source::Particles(page)`, the page of its sprite art or
  `PARTICLE_DOTS`, its slots in `Batches::particle_slots`, and its settings in
  `Batches::particle_rows`. A draw is instanced over its emitters with 6 × the largest's slots
  vertices; the vertex shader (`PARTICLE_SHADER`) evaluates slot `vertex / 6` as `particle_at`
  does, and a slot between lives draws nothing.
- **Settings rows** (`DECISIONS.md`, "3c step 3, sub-emitters"): each instance's `ParticleRow`
  holds `emitter_texels` (thirteen texels: rate, life, life spread and slots; velocity and spreads;
  gravity, drag and streak; wobble and sizes; the two colours; the spawn and GI strength; the
  seed and burst as words; the burst's inheritance and the plane's response and splat; the plane;
  a bounce and the ribbon's kind and points; a trail's seconds, widths and fade; the tile) for the emitter, then for up to `MAX_DEPTH` (8)
  ancestors, zero past the last. The renderer writes the frame's rows into an `Rgba32Uint` data
  texture, floats as their bits so no value changes on the way, `PARTICLE_ROW_TEXELS` (117) wide
  with one row per instance, grown to the next power of two. On upload each instance's row is
  its index among the frame's instances. The vertex shader reads its settings from there
  (`settings_at`). Past the device's texture height (2048 rows on WebGL2) an emitter has no row
  and draws nothing.
- **Look:** a soft dot (coverage (1 − d²)², d the distance from the middle over the radius) or
  the sprite's art, × its colour; a glow adds (alpha 0) and isn't lit; others are lit like other
  art (`rgb × mix(1, ambient × sky visibility + light, lit)`). Streaking particles stretch along
  their velocity by speed × `streak`. Particles have no fog and no motion blur (they write zero
  velocity), and aren't placed on the coverage grid.
- **GI:** in GI's inject pass glowing particles add `colour × art × gi` to emission and block
  nothing; each draws at least `PARTICLE_GI_MIN` (3) GI texels across, its emission scaled down by
  the area it grew, so it doesn't ring. Others add nothing to GI.
- **Kinds:** `Particles` and its velocity, count and GI kinds, one pipeline path on every backend
  (no compute); light passes skip particles.

## Tests

`tests/gpu.rs`, `particles_draw_where_their_closed_form_puts_them` (step 2) and
`a_splat_lies_flat_where_its_closed_form_lands_and_a_hit_bursts_there` (3c step 4) and
`ribbons_draw_where_their_closed_form_puts_them` (3c step 5), and `tests/particles.rs` (written, not yet run, by the owner's rule): slots and the cap, the checks,
the hash, slot births and lives, motion in closed form with and without drag, spread and speed
bounds, spawn areas, size and colour over life, the wobble's sway, and the same seed and time
giving the same particles; for collision (3c step 4): the checks, a stop and its splat, the hit
with drag, a bounce and friction, a particle born behind its plane, a slanted plane, and hit
bursts (where and when, none without a hit, lives in turn); for ribbons (3c step 5): the checks, a
trail along its own path and from its birth, a tiled trail, a rope in birth order, a tiled
rope's whole repeats, and a burst's ring.
