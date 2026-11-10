# Living Minds: Neural NPC System — Design Spec

Nov 4, 2026 · @James Matthew Godowns

## Summary and the differentiator

Living Minds gives every NPC its own small neural mind, trained from scratch in Rust and run on the GPU wherever a target has one and it helps, with a CPU fallback on every target. The same NPC stays recognizably itself across playthroughs, yet never lives the same moment twice.

What a player notices:

- **NPCs change when nobody is watching.** Moods drift, impulses fire with no trigger, rumors travel between NPCs, and lives change course off-screen.
- **NPCs remember by feeling, not by log.** An event reshapes a fixed-size block of state, about 4.3 KB, and is then discarded.
- **NPCs only talk about what they know.** An entity an NPC has never heard of is blocked twice: its token is masked during decoding, and a validator rejects any line that spells its name.

**The claim, stated precisely.** Among the systems reviewed for this spec (see Prior art), none combines all five properties below. Each has precedent on its own; the combination is the selling point.

1. Every NPC carries learned neural state that updates continuously, on-screen and off.
2. No third-party weights and no model-generated training data: every trained weight is trained from scratch in Rust, on public-domain text and the game's own data. Reservoir weights are random and never trained.
3. Speech is generated from the NPC's continuous mental state, with unknown entities blocked by a decoding mask and a validator check on the finished line.
4. Memory is one fixed-size block per NPC, about 4.2 KB plus one bit per world entity, with no event log or memory stream.
5. It targets desktop, handheld and web, with consoles planned, for up to about 1,000 simulated NPCs: on the GPU where one is available, on the CPU otherwise.

This is a combination claim reviewed as of the date above. Recheck it before using it in marketing. Each property is a design target until its gate passes.

## Prior art

Modern systems put a pretrained language model at the center and keep memory as records. Creatures put a learned brain at the center but had almost no language. Living Minds puts a learned mind at the center and trains its language too.

| System | Approach | Where it stops, relative to this design |
| --- | --- | --- |
| [PUBG Ally](https://developer.nvidia.com/blog/how-krafton-built-pubg-ally-a-co-playable-character-powered-by-nvidia-ace/) (KRAFTON + NVIDIA ACE, public beta June 2026) | One AI teammate. A 2B-parameter Mistral-NeMo-Minitron model, distilled from a larger teacher, runs on the player's GPU (8 GB VRAM minimum). A behavior tree handles reflexes; game state reaches the model as text from tool calls; long-term memory is a structured player profile and match record. | Pretrained foundation model; one companion, not a population; NVIDIA GPU; memory kept as records |
| [inZOI Smart Zoi](https://www.digitaltrends.com/gaming/inzoi-pubg-ai-cpc-characters-ces-2025/) (KRAFTON + NVIDIA ACE) | Life-sim citizens react to their surroundings through an on-device small language model built with NVIDIA ACE. | Same pretrained-model approach |
| [NVIDIA ACE Game Agent SDK](https://developer.nvidia.com/blog/build-on-device-ai-companions-with-the-nvidia-ace-game-agent-sdk-and-unreal-engine-5-plugins/) (June 2026) | Open-source C/C++ framework for small local models on RTX hardware, with Agent, Chat and RAG APIs; its Unreal Engine 5 plugins bundle a Qwen 3.5 4B model. | Off-the-shelf pretrained model; NVIDIA RTX; Unreal-first |
| [Ubisoft Teammates](https://hypebeast.com/2025/11/ubisoft-teammates-prototype-tests-voice-led-generative-play) (Nov 2025), successor to [Neo NPC](https://olhardigital.com.br/2026/07/28/games-e-consoles/ubisoft-testa-npcs-que-pensam-com-ia-generativa/) (GDC 2024) | Voice-directed squadmates built on Snowdrop, powered by Google Gemini plus in-house middleware. Neo NPC used Inworld's LLM and NVIDIA Audio2Face. | Third-party large models; companions, not a simulated population |
| [Inworld AI](https://inworld.ai/blog/introducing-unreal-ai-runtime-sdk) | Runtime SDKs for Unreal and Unity that orchestrate language and voice model providers for conversational characters. | Built on external model providers |
| [Generative Agents](https://ar5iv.labs.arxiv.org/html/2304.03442) (Stanford/Google, UIST 2023) | 25 agents driven by a large language model plus a memory stream: a complete natural-language record of experience, with reflection and planning. A Valentine's Day party emerged from one seeded intention. | Unbounded text memory; a large-model call per decision; research sandbox |
| [Creatures](https://www.alanzucconi.com/2020/07/27/the-ai-of-creatures/) (1996) | Each Norn has its own neural brain (952 neurons, about 5,000 connections in 9 lobes) that learns from reward and punishment chemicals, bootstrapped by instincts. | Speech limited to learned words; about 11 actions; no world-scale social simulation |
| [TinyStories](https://arxiv.org/abs/2305.07759) (Microsoft Research, 2023) | Language models under 10M parameters, trained from scratch, that write fluent multi-paragraph stories. The training set is synthetic: stories limited to a 3-to-4-year-old's vocabulary, generated by GPT-3.5 and GPT-4. | Text only: no game, minds or memory. Its corpus is model-generated, which D2 rules out here |

PUBG Ally's split between a fast reflex layer and a slower language layer is the closest structural precedent. Living Minds keeps that split but replaces the pretrained model and the behavior tree with networks trained from scratch on public-domain text and the game's own data.

TinyStories is the one entry that bears on dialogue quality, and it cuts both ways: small from-scratch models can be fluent, but only on a narrow corpus (see Training and Risks).

## Requirements

Every requirement below comes from your own statements or answers; two are derived and marked for confirmation. The last column names the check that proves each one. Checks marked proposed are new in this revision.

| ID | Requirement | Source | Verified by |
| --- | --- | --- | --- |
| R1 | No Qwen or any other pretrained model. Every weight is trained from scratch. The reservoir's weights are random and never trained; confirm in Open questions. | Stated by you | Proposed: a release build ships only weight files listed in the training pipeline's manifest |
| R2 | Shipped builds are not reproducible: no run seed. Behavior is not fully random either. | Stated by you | Divergence harness. Proposed: a build check that release builds contain no capture code |
| R3 | Behavior and speech are computed from mental state, personality, world, neighbors, geography and player state. The same NPC stays in character across playthroughs. An NPC never repeats any of its last 16 lines; other repeats are measured and kept near zero. | Stated by you; repeat rule set by your answer | Character consistency; Expression variety |
| R4 | NPCs act on spontaneous impulses with no event trigger. | Stated by you | Gate 3 |
| R5 | Memory and schedules stay fluid without an event web or large saved event logs. | Stated by you | Proposed: a harness check that each NPC's memory stays at its fixed block size over a long run |
| R6 | Engine-wide module: a game supplies its start state and data, with no NPC-specific code. | Stated by you | Phase 6, the Proving Ground |
| R7 | Integrates with the engine's new ECS, the from-scratch replacement for the current one. | Your answer | Gate 0 |
| R8 | Runs on desktop, handheld and web (WASM); consoles later. | Your answer | Gate 5 |
| R9 | Training is pure Rust, end to end. | Your answer | Proposed: the whole training pipeline runs from Cargo with no non-Rust trainer |
| R10 | Uses the GPU wherever a target has one and it helps; the CPU otherwise. Dialogue is GPU-first; mind ticks move to the GPU only past a measured crossover. | Your request; scope set by your answer | Gate 0 benchmarks; Gate 5 |
| R11 | The agent confirms each phase with an end-of-phase showcase demo; once the system is complete, a test game is built and trained to check that NPC reactions make sense. | Your request | QA and phase showcases |
| R12 | The same performance bars hold on the GPU path and on the CPU fallback: 1 ms or less of CPU time and 1 ms or less of GPU time per frame, and a line in 0.5 s or less. Frame targets are 60 fps on desktop and 30 fps on handheld and web. | Your answer | Performance test; Gate 5 |
| R13 | Gate 2 passes only if players rate the neural mind more believable than the reference mind in a blind playtest. Player playtests run at every gate from Gate 2 on. | Your answer | Gate 2 |
| D1 | Dialogue is text. Voice would need speech-recognition and speech-synthesis models, which R1 would require training from scratch as well. | Derived from R1; confirm in Open questions | Not applicable |
| D2 | No model-generated training data: all text is public domain, authored by you, or produced by the project's own grammars. | Derived from R1; confirm in Open questions | Proposed: a corpus manifest that lists the source of every training text |

## Architecture overview

Each NPC runs one loop: shared networks decide every tick, and the dialogue model runs only when the NPC speaks.

&#91;embedded content: one NPC's loop · decide path and speak path\]

Percepts flow through the shared networks every tick. Only when the policy chooses to speak does the dialogue model run, reading the intent and the NPC's mind state. The salience net runs per event and decides what enters the mind's episode slots. Not drawn: gossip between NPCs and decay, which change the mind state outside this loop.

## The mind model

Each NPC's mind is one block whose size is fixed per game: about 4.2 KB plus one bit per entity in the game's world. It holds readable state for designers, a learned latent vector, and a private chaotic reservoir. Events change the block and are then thrown away. At 1,000 NPCs and 256 regions, before items, the block is about 4.3 KB, so 1,000 NPCs need about 4.3 MB.

| Field | Size | What it holds | Changed by |
| --- | --- | --- | --- |
| Drives, moods, traits | 32 × f32 = 128 B | 8 drives (hunger, rest, safety, …), 8 moods, 16 personality traits | Drives: affordances and decay. Moods: events and inner weather. Traits: only large impulses |
| Place feelings | 256 regions × f16 = 512 B | One signed feeling per region, fear to comfort | Witnessing, gossip blending, decay |
| Relationships | 32 slots × 10 B = 320 B | NPC id plus trust, affection and fear | Interactions and gossip; the weakest slot is evicted |
| Known entities | 1 bit per entity in the world schema; 157 B at 1,000 NPCs + 256 regions | Which places, people and items this NPC has heard of | Perception and gossip set bits, and nothing clears them; drives entity masking |
| Episodes | 8 slots × 16 B = 128 B | Salient memories: what, where, who, how intense, when | The salience net admits them; eviction consolidates them |
| Recent lines | 16 hashes × 8 B = 128 B | Hashes of the NPC's last lines | Dialogue; an NPC never repeats any of these 16 lines (R3) |
| Latent state h | 128 × f32 = 512 B | Learned recurrent summary of experience | The mind core, every tick |
| Reservoir | 256 B state + 1,640 B weights (410 × f32) + 474 B wiring | Private chaotic "inner weather" | Runs on its own; weights and wiring drawn from entropy at spawn |
| Commitment | 64 B | Current goal and plan cursor | Decision layer and planner |
| **Total** | **4,162 B + 1 bit per entity** | About 4.3 KB at 1,000 NPCs and 256 regions, before items |  |

The reservoir's wiring is one byte per connection for its column plus a one-byte count per row (410 + 64 B). Proposed: exactly 410 connections per reservoir, so the block size stays fixed. Outside the block and not yet sized: the steps of the current plan (the `Plan` component) and each NPC's position in its random stream.

How the state behaves:

- **Absorb, then discard.** An event updates fields and is not stored, unless the salience net admits it to one of the 8 episode slots.
- **Forget by consolidation.** An evicted episode folds into place feelings and relationships: the details fade, the feeling stays.
- **Decay in closed form.** Values follow v × e^(−λΔt), so catching up after any time skip costs a few operations per NPC.
- **Gossip is blending.** When two NPCs talk, each moves its place feelings toward the other's, weighted by trust, plus noise. Known-entity bits spread with a probability.
- **Hybrid on purpose.** The structured fields keep minds designable and debuggable; the latent h carries what they miss.
- **Known entities only grow.** Bits are set and never cleared, so over long runs every NPC drifts toward knowing every entity. The harness reports the share of bits set over time (see Evaluation). Whether minds should forget entities is an open question.
- **Persistence.** Whatever a game saves for an NPC's mind is this block and nothing more. The latent state h only has meaning under the mind-core weights that produced it, so a save made before a weight update cannot reuse h as it stands. How saves treat h after an update is an open question.

## Neural components

The system has six neural parts. Four of them share one set of weights across all NPCs, about 220,000 parameters and under 1 MB, so each NPC brings only its state. The reservoir is unique to each NPC and never trained, and the dialogue model is shared but much larger.

| Part | Architecture | Size | In → out | Training |
| --- | --- | --- | --- | --- |
| Perception encoder | Percept embedding (32 features → 64) plus one self-attention block over the 16 most salient percepts | \~35K params | What the NPC senses now → a 64-value summary | Jointly with mind core and policy |
| Mind core | GRU, 128 inputs, 128 hidden units. 98 inputs are assigned (64 + 32 + 1 + elapsed time); 30 are unassigned | \~99K params | Percept summary, drives, moods, traits, feeling about the current place, time since this NPC's last tick → updated latent h | Joint |
| Decision policy | MLP (176 → 256 → 128) plus dot-product scoring of up to 32 candidate affordance–target pairs | \~78K params | h plus context → probabilities over intents | Imitation first, then reinforcement learning |
| Salience net | Small MLP | \~10K params | An event plus NPC state → store it? gossip it? how intense? | Supervised, on designer and playtest labels |
| Inner weather | Echo-state reservoir: 64 units, 410 connections (10% density), weights and wiring random per NPC | 64 units | Runs freely → restlessness and mood perturbation | Untrained; its spectral radius is tuned in the harness. Proposed: each reservoir is checked for sustained activity at spawn and redrawn if it settles |
| Dialogue model | Decoder-only transformer with its own BPE tokenizer plus one token per world entity | 10–30M params; 20M baseline | Intent plus state prefix → one line | Trained from scratch in two stages: next-token training on public-domain text, then fine-tuning on intent-to-line pairs |

**Terms.** An *intent* is what the policy picks on a tick: help, refuse, leave and so on. An *impulse* is an untriggered event from the inner-weather clock. A *goal* is what the policy samples when an impulse fires: an action, a target and a scale. A *commitment* is the goal an NPC is pursuing plus its place in the plan. How an intent relates to a goal's action is not yet defined (see Open questions). Also undefined: what the policy's 176 inputs are beyond the 128 values of h, and how candidate affordance–target pairs are embedded for scoring. Neither is in the parameter counts above.

**Impulses, with no trigger.** A Poisson clock fires with rate = base rate × restlessness (read from the reservoir) × a trait. The rate is per unit of game time, and each tick draws for the time since the NPC's last tick, so impulse frequency does not depend on tier. The impulse's size comes from a heavy-tailed distribution, so most are small and a few are life-changing. The policy samples a goal as action × target × scale, with a novelty bonus for places and people the NPC hasn't engaged. A GOAP or HTN planner over the game's affordances turns the goal into steps or rejects it. Large impulses can rewrite traits, home or trade. A goal aimed at somewhere distant needs candidates beyond the nearby affordances; where those come from is an open question.

**Speech from state.** A learned projection turns the mind state (h, moods, traits, the relationship to the listener) into 4 prefix vectors that the dialogue model reads before the intent tokens. Decoding sets every entity token whose bit is off in the known set to probability zero. The mask stops entity tokens only; ordinary word pieces could still spell a name. So a validator checks the finished line: length, intent match, the recent-line hashes, and that no lexicon display name of an unknown entity appears in the text. On failure it resamples once, then falls back to an authored bark that is not among the NPC's last 16 lines, which needs at least 17 authored barks per intent.

**Why decisions don't go through the language model.** A mind tick costs about 1.55 MFLOP; one spoken line costs about 2.56 GFLOP, roughly 1,650 times more (both derived in Platform, GPU and performance budgets). Decisions run at tick rate on the small networks, and the language model runs only when an NPC speaks. This mirrors PUBG Ally's split between a fast reflex layer and a slower language layer.

## Stochasticity model

Randomness comes from the operating system, never from a seed. It is applied in layers: low where character has to hold, high where words should vary.

Sources of entropy:

- At startup and periodically, a ChaCha generator is reseeded from OS entropy through the `getrandom` crate, which uses the browser's crypto API on the web. Each NPC draws from its own stream.
- Player input timing and frame timing feed the continuous state, so even identical inputs never meet identical minds.
- Shipped builds keep no seed and record nothing (R2). A developer-only capture mode is compiled out of release builds (see Tooling).

| Layer | What is sampled | Starting setting | Why |
| --- | --- | --- | --- |
| Intent | What to do: help, refuse, lie, leave, confront, … | Softmax, temperature 0.5 | Character holds: a hot-tempered NPC reliably flares |
| Target | Which person, place or object | Temperature 0.8 | Variety within character |
| Impulse timing | When an impulse fires | Poisson; rate per unit of game time, set by restlessness | No trigger needed |
| Impulse size | How big the impulse is | Heavy-tailed, tail exponent about 1.5 | Mostly small, rarely life-changing |
| Words | Each dialogue token | Temperature 0.9, top-p 0.95 | Same intent, different lines |
| Inner weather | Restlessness and mood drift | Deterministic chaos from per-NPC random weights | Rhythms nobody designed |

The starting settings are tuning knobs for the harness, not results. Character lives in the distribution, not the sample: Evaluation measures that the same NPC's intent distribution stays stable across playthroughs while its lines keep changing.

## Game-facing data contract

A game supplies data, not NPC code. The module never knows what a blacksmith is; it only knows what the world's affordances offer.

| Asset | Contains | Used by |
| --- | --- | --- |
| World schema | Entity kinds and their properties. The entity count sets the size of each NPC's known-entity set | Everything |
| Geography | Region ids (up to 256), adjacency, travel costs, tags | Place feelings, pathing, gossip about places |
| Affordances | Per entity kind: action, preconditions, effects on drives and state, duration, location | Planner and policy candidates |
| Perception rules | Sight and hearing radius, occlusion hook | Perception encoder |
| Drives | Names, decay rates, which affordances satisfy them | Mind state and training rewards |
| Personality ranges | Trait distributions per NPC class; authored values for named NPCs | Spawn |
| Start state | Placed entities, initial relationships, known-entity sets | Spawn |
| Lexicon | Display names for entity tokens; authored seed lines per intent, at least 17 per intent so fallback barks can honor R3 | Tokenizer, training data, fallback barks |

The data file format is open (RON suits a Rust codebase). At runtime the game implements one trait:

```rust
pub trait WorldHost {
    fn percepts(&self, npc: Entity, out: &mut PerceptBuf);           // what this NPC can sense now
    fn affordances_near(&self, npc: Entity, out: &mut Vec<AffordanceRef>);
    fn region_of(&self, e: Entity) -> RegionId;
    fn apply(&mut self, npc: Entity, step: &PlanStep) -> StepResult; // the game executes actions

    // Proposed additions; names and types are open.
    fn game_time(&self) -> GameTime;                                 // for decay and for the gap since an NPC's last tick
    fn occluded(&self, from: Entity, to: Entity) -> bool;            // the occlusion hook the perception rules name
    fn player_state(&self, out: &mut PlayerState);                   // R3 lists player state as an input
    fn drain_events(&mut self, out: &mut EventBuf);                  // salient events, so a Far-tier NPC can be woken
}
```

The last four methods are proposed additions. They fill gaps in the original trait: decay and tick gaps need game time, the perception rules name an occlusion hook, R3 lists player state as an input, and an event shorter than a Far-tier tick needs a way to reach the NPC. Still missing from the contract: where candidates for distant targets come from, and how a finished line is handed to the game.

## ECS integration

The module adds components to NPC entities and a fixed chain of systems. Minds update in batches by distance tier, and dialogue runs off the main thread. The module targets the engine's new ECS (R7), so Phase 0 cannot start until that ECS can register components and run a fixed system schedule.

**Components:** `Mind`, `Reservoir`, `KnownEntities`, `Episodes`, `Intent`, `Plan`, `SpeechRequest`, `MindTier`.

**Systems, in schedule order:**

1. `perceive` gathers percepts through `WorldHost`.
2. `tier` assigns Near, Mid or Far from distance and story importance. Proposed: a salient event reaching an NPC makes it due at once, whatever its tier.
3. `think` runs the batched encoder and mind core for NPCs due this tick, on the device chosen at startup.
4. `weather` steps the reservoirs and draws each impulse clock for the game time since the NPC's last tick. How often a reservoir steps is an open question.
5. `decide` samples the policy and calls the planner.
6. `act` hands plan steps to the game.
7. `socialize` blends gossip for co-located pairs.
8. `speak` queues dialogue jobs, batched across NPCs on the GPU, and validates lines that finished last frame.
9. `settle` applies closed-form decay and consolidates evicted episodes.

| Tier | NPCs in a 1,000-NPC world | Mind rate | Mind ticks per second |
| --- | --- | --- | --- |
| Near | 50 | 10 Hz | 500 |
| Mid | 200 | 1 Hz | 200 |
| Far | 750 | Once per minute | 12.5 |
| **Total** | **1,000** |  | **712.5 → about 1.1 GFLOP/s** |

- **Batching.** Shared weights mean one batched matrix multiply per tier per tick: on the GPU when the batch passes the measured crossover, otherwise split across CPU worker threads. Reservoirs are sparse and stay on the CPU.
- **Frame-time bar (R12).** 1 ms or less of CPU time and 1 ms or less of GPU time per frame for all module systems, on the GPU path and on the CPU fallback alike. Frame targets are 60 fps on desktop and 30 fps on handheld and web. Whether CPU time means main-thread time or the sum across worker threads is an open question.
- **Time skips.** Off-screen catch-up is closed-form decay plus one Poisson draw per NPC for the events and impulses in the gap. Two parts of the mind have no closed form and are not yet defined for a gap: the reservoir, which is chaotic, and the latent state h. Proposed for the reservoir: advance it a fixed number of steps, tuned in the harness, because a chaotic state soon stops depending on where it started. For h, see Open questions.
- **Web threads.** WASM threads need `SharedArrayBuffer`, which requires cross-origin isolation headers. Without them the module runs single-threaded with smaller tiers.
- **Mixed tick rates.** One mind core runs at 10 Hz, 1 Hz and once a minute. It takes the time since the NPC's last tick as an input and is trained on trajectories that mix all three rates, so an NPC behaves the same in any tier. Evaluation checks this as tier invariance.
- **Uncosted CPU work.** The 1.1 GFLOP/s figure covers mind ticks only. `perceive`, the planner, `socialize` and `settle` have no cost estimate yet; Phase 0 measures them.

Tier sizes are targets; the first game's counts are an open question. On the CPU fallback, tier sizes are the knob that makes R12 fit (see Platform, GPU and performance budgets).

## Training in pure Rust with Burn

Everything trains in Rust with [Burn](https://github.com/tracel-ai/burn): the same model code trains on a GPU backend and ships on whichever backend the player's machine has. The order matters: first imitate a hand-written reference mind, then improve on it with reinforcement learning.

What Burn provides today, per its repository:

- **GPU backends** for CUDA, ROCm, Metal, Vulkan and WebGPU (CubeCL), plus a CubeCL CPU backend.
- **Flex**, a pure-Rust CPU backend with no native dependencies that also runs on WASM and `no_std`.
- **Autodiff** over any backend, gradient checkpointing, a terminal training dashboard, and `burn-rl` and `burn-dataset` building blocks.
- **One codebase** for training and production, with no export step.
- **Churn to plan for:** LibTorch was deprecated in 0.22 and removed from main; 0.22 records use burnpack; the project warns of breaking changes. Pin a version.

| Network | Method | Data | Compute |
| --- | --- | --- | --- |
| Encoder + mind core + policy | Stage 1: behavior cloning of a hand-written utility-AI reference mind. Stage 2: PPO fine-tuning (implemented on Burn) with reward = drive satisfaction + designer shaping + novelty bonus. Both stages train on trajectories that mix the three tier rates | Trajectories from the headless harness, recorded at all three tier rates | Small: about 220K parameters |
| Salience net | Supervised classification | Designer and playtest labels on events captured in dev builds | Minutes |
| Tokenizer | BPE trained in Rust, plus reserved entity tokens | The dialogue corpus | Minutes |
| Dialogue model | Next-token training on filtered public-domain prose, then fine-tuning on (intent, state) → line pairs | Project Gutenberg texts filtered for the setting; authored seed lines; a grammar generator that expands them | 6 × 20M params × 1B tokens processed (corpus size not yet known) ≈ 1.2 × 10¹⁷ FLOPs |
| Reservoir | Not trained | None | None |

- **No model-generated data (D2).** All text is public domain, authored by you, or produced by our own grammars. Public-domain status varies by country, so check the corpus for every market you ship in.
- **State-to-line pairs.** The grammar generator works from bucketed states; fine-tuning jitters the state within each bucket so the prefix projection learns a smooth mapping. These pairs are keyed on structured state only, so they carry no signal about the latent state h: as specified, the prefix can learn from moods, traits and the relationship, but not from h. In authored lines and grammar output, entity names appear only as entity tokens, so the model never learns to spell a game name from ordinary word pieces.
- **Training time is unknown until measured.** It depends on your GPU and Burn's achieved utilization on it. For illustration only, 1.2 × 10¹⁷ FLOPs at a sustained 50 TFLOPS is about 40 minutes.
- **What the latent state is for.** Cloning a reference mind that decides from structured state gives h nothing it must remember. Gate 2 therefore includes an ablation: zero h and measure the change in the intent distribution. If nothing changes, the phase stops for your decision: remove h, or add a training objective that needs memory.
- **Corpus shape.** [TinyStories](https://arxiv.org/abs/2305.07759) models under 10M parameters were fluent on a corpus held to a small child's vocabulary. The same paper says models of about 125M parameters, such as GPT-2 small, rarely stay coherent beyond a few words. Project Gutenberg text filtered for the setting keeps a broad adult vocabulary, so the Phase 0 dialogue spike tests whether the 20M baseline is usable on it before anything depends on it.

## Platform, GPU and performance budgets

The dialogue model runs on the GPU wherever one is available, because it is the one workload large enough to gain. Mind ticks move to the GPU only when a tier's batch beats dispatch and readback cost, a crossover Phase 0 measures. Every target keeps a CPU fallback, and the same bars apply on both paths (R12).

| Workload | Cost | GPU when | CPU when |
| --- | --- | --- | --- |
| Mind ticks (encoder, mind core, policy) | 1.55 MFLOP each; 1,000 NPCs ≈ 1.1 GFLOP/s | A tier's batch passes the measured crossover, for example far past 1,000 NPCs or when CPU cores are busy | Below the crossover; always available as fallback |
| Reservoirs | About 410 sparse weights each | Never: sparse and tiny | Always |
| Dialogue lines | About 2.56 GFLOP each, batched across NPCs | Any target with a usable GPU | No usable GPU, or the GPU budget is spent |
| Training | 1.2 × 10¹⁷ FLOPs for the dialogue model | Always, on development machines | Not planned |

The arithmetic behind it:

- **Generation is bandwidth-bound.** Writing a line token by token reads every weight once per token, so each token takes at least weight bytes ÷ memory bandwidth. For illustration, 40 MB of f16 weights at 100 GB/s is 0.4 ms per token, about 10 ms for a 24-token line. Batching several NPCs' lines shares each weight read, which is why the GPU path batches dialogue.
- **CPU fallback.** 2.56 GFLOP ÷ effective CPU throughput gives 0.51 s per line at 5 GFLOP/s and 0.13 s at 20; the bandwidth bound applies here too. R12's 0.5 s bar therefore needs at least 5.12 GFLOP/s sustained on the dialogue thread.
- **VRAM.** 20–40 MB of dialogue weights, under 1 MB of mind weights, and up to 4.3 MB of mind state for GPU-batched tiers: under 50 MB in all, counting weights and state only. Activations and runtime overhead are not yet measured. For comparison, PUBG Ally fit a 2B-parameter model into the VRAM PUBG leaves free on 8 GB cards; this model has about 1% of that parameter count.

What R12 asks of the CPU fallback:

| CPU throughput | Mind ticks per second that fit at 60 fps (desktop) | At 30 fps (handheld, web) |
| --- | --- | --- |
| 5 GFLOP/s | 194 | 97 |
| 20 GFLOP/s | 774 | 387 |

The budget is 1 ms of CPU per frame, so 60 ms of CPU per second at 60 fps and 30 ms at 30 fps. The full tier table needs 712.5 mind ticks per second: 18.4 GFLOP/s at 60 fps and 36.8 GFLOP/s at 30 fps, before the uncosted systems. Only the fastest desktop case fits. Everywhere else the CPU fallback meets R12 only with smaller tiers, and at 30 fps the 1 ms budget buys half as much work per second as at 60 fps. These figures count total CPU work; if the budget means main-thread time only, work on worker threads does not count against it (see Open questions).

Where the numbers come from:

| Figure | Derivation |
| --- | --- |
| Mind block: 4,162 B + 1 bit per entity | Sum of the fields in The mind model |
| Shared mind weights: about 222K | 35K encoder + 99K mind core + 78K policy + 10K salience net |
| Mind tick: 1.55 MFLOP | 2 FLOPs per weight per use: encoder over 16 percepts (1.16 MFLOP) + mind core (0.20) + policy and candidate scoring (0.17) + salience net (0.02) |
| Mind ticks: 1.1 GFLOP/s | 712.5 ticks per second × 1.55 MFLOP |
| A line: 2.56 GFLOP | 64 token positions × 20M parameters × 2 FLOPs. The 64 positions cover the prefix, the intent tokens and the generated line; the split is an open question |
| Line latency example: about 10 ms | 24 generated tokens × 0.4 ms per pass over 40 MB of weights at 100 GB/s |
| Dialogue training: 1.2 × 10¹⁷ FLOPs | 6 × 20M parameters × 1B tokens processed |

Choosing the device:

- **Per machine, per workload.** At first launch the module benchmarks a mind batch and a dialogue line on each available device, then picks GPU, CPU or a split for each workload. Burn allows several backends in one application and chooses the device at runtime. The choice is cached and rechecked when hardware or drivers change.
- **Fusion** is on by default on Burn's accelerated backends.
- **Player override.** A setting forces NPC work onto the CPU.

Sharing the GPU with rendering and global illumination:

- **Same device when the renderer uses wgpu.** Burn's wgpu runtime can register an application's existing device and queue (`WgpuSetup`), so NPC work runs on the renderer's own device with no second GPU context. The engine must use the exact wgpu version Burn re-exports.
- **Separate device otherwise.** If the renderer uses another API, Burn opens its own device and the two compete without coordination, so budgets tighten.
- **Never stall a frame.** NPC GPU work is submitted after the frame's render passes, capped at a per-frame GPU budget (proposed 1 ms), and read back asynchronously the next frame. Dialogue tolerates latency, so it fills idle GPU time; an NPC can pause a beat before answering.
- **Budget governor.** Global illumination will be the largest GPU consumer. When frame time exceeds its target, the governor moves NPC work back to the CPU.

| Target | GPU path | CPU fallback | Status |
| --- | --- | --- | --- |
| Desktop (Windows, Linux, macOS) | Burn's wgpu runtime over Vulkan or Metal. CUDA and ROCm only on training machines, so shipped builds don't depend on one GPU vendor | CubeCL CPU or Flex | Measure in the Phase 0 spike |
| Handheld (Steam Deck class) | Vulkan on the integrated GPU, which shares memory bandwidth with the CPU | CubeCL CPU or Flex | Measure |
| Web (WASM) | WebGPU, where the browser supports it | Flex on WASM | Measure; WebGPU support varies by browser |
| Consoles (later) | Unverified: depends on each platform SDK's graphics API and Rust support | Flex: pure Rust, `no_std`-capable | Unverified |

8-bit weight storage is a target; confirm quantization support in the pinned Burn version.

## Evaluation

Runs are not reproducible, so every test compares distributions over many playthroughs, never one run. Pass bars below are proposals to tune, except Performance, which R12 fixes.

| Test | What it measures | Proposed pass bar |
| --- | --- | --- |
| Divergence harness | Many headless playthroughs with bot players (passive, aggressive, wanderer, random). Fingerprints per game-day: relationship graph, who lives where, who is alive, groups that formed, intent mix, dialogue n-grams. Pairwise distance between runs over time | Distance keeps growing through the first game-years; outcomes don't collapse into a few clusters |
| Character consistency | The same named NPC in the same probe situation (for example, insulted while irritated) across runs: its intent distribution | Jensen–Shannon divergence below 0.1 nats across runs, computed from the policy's intent probabilities, not from sampled outcomes |
| Expression variety | Exact-line and 4-gram overlap for the same probe across runs | No NPC repeats any of its last 16 lines (R3); other exact repeats near zero; low 4-gram overlap |
| Knowledge leaks | Entity tokens emitted outside the NPC's known set, and lexicon names of unknown entities spelled out in a line | Tokens: exactly zero, guaranteed by masking. Spelled-out names: zero in delivered lines, enforced by the validator |
| Real-world leaks | Blocklisted anachronisms in output | Zero in sampled lines |
| Believability | Playtest ratings and comments | Set after the first playtest |
| Performance | CPU and GPU time per frame and line latency, per platform and device | R12, on the GPU path and on the CPU fallback: CPU and GPU each 1 ms or less per frame, at 60 fps on desktop and 30 fps on handheld and web; a line in 0.5 s or less |
| Tier invariance | The same NPC in the same probe at the Near, Mid and Far tick rates: its intent distribution | Jensen–Shannon divergence below 0.1 nats between tiers |
| Known-entity growth | Share of known-entity bits set per NPC over game time | No bar yet; reported per run to decide whether minds need to forget |
| Reservoir activity | Each spawned reservoir's activity over a burn-in | No reservoir in play has settled to a fixed point or a short cycle |
| Blind comparison (Gate 2, R13) | Players see the reference mind and the neural mind unlabeled and pick the more believable one | The neural mind is picked by enough players that chance alone would pass less than 5% of the time: 9 of 10, 15 of 20, 20 of 30 or 32 of 50. The group size is an open question |

Sample size decides whether these bars mean anything. Two samples of 10 runs drawn from one identical distribution over, for example, six intents differ by 0.11 to 0.16 nats on average, which is above the 0.1 bar; that is why consistency is computed from probabilities. A bar of 8 in 10 runs passes a system that is right only 70% of the time in 38% of attempts; at 80 in 100 runs that falls to about 2%, which is why Phase 6 uses 100 runs.

KRAFTON's main lesson from PUBG Ally applies here: they tuned with A/B playtests and feedback from over a thousand players, and advise getting a cheap prototype in front of real players early and repeating that loop often. This plan starts player playtests at Gate 2 and repeats them at every later gate (R13).

## Tooling

Two tools make an emergent, non-reproducible system debuggable: a mind inspector and a developer-only capture mode.

- **Mind inspector.** A dev overlay that opens any NPC's mind: drives, moods and traits; a place-feeling heatmap on the map; relationships; episodes; a trace of reservoir activity; the last intents with their probabilities; the conditioning behind the last line.
- **Developer-only capture.** A cargo feature excluded from release builds. With it on, a session records its entropy draws, inputs and frame times so a bug can be replayed. Release builds cannot record, so R2 holds for players.
- **Training views.** Burn's terminal dashboard for learning curves, plus a harness report per build.
- **Data tools.** A corpus filter, the grammar generator, and a lexicon editor for entity names and seed lines.

## Build order and milestones

Build the simulation and the harness before any neural network, so every later phase has a reference to beat and a way to measure it.

&#91;embedded content: build order · 7 phases, each with a gate\]

Phases 0 and 1 train no part of the shipped mind: they produce the reference mind the networks imitate and the harness that judges every later phase. Phase 0 does include one dialogue spike, because dialogue quality is the biggest risk: train the 20M baseline on a first filtered corpus in Burn, then report training throughput, line latency on GPU and CPU, and sample lines for you to read. Phase 0 also waits on the new ECS (R7). Every gate needs the phase's showcase demo and your sign-off. From Gate 2 on, every gate also includes a player playtest, and Gate 2 itself passes only on a blind playtest win over the reference mind (R13). Phase 6 builds a test game to judge NPC reactions (see QA and phase showcases). Phases are not yet dated; map them onto your first-game timeline.

## QA and phase showcases

No phase is done until the coding agent shows it working: automated checks, a recorded showcase demo, a QA report, and your sign-off. From Gate 2 on, each gate also includes a player playtest (R13). After Phase 5, a separate test game is built and trained end to end to confirm NPC reactions make sense.

**End-of-phase protocol for the agent:**

1. Run the phase's automated checks. All must pass.
2. Build and run the phase's showcase scene. Runs are not reproducible, so record at least 3 runs of each scenario, each with a screen capture and mind-inspector snapshots at key moments.
3. From Gate 2 on, run the gate's player playtest and add its results to the QA report.
4. Write a QA report: what was built, each check and its result, links to the recordings, known issues, and any gate criterion not met.
5. Stop and wait for your sign-off. The next phase does not start until you approve.
6. If you reject it, fix the issues and repeat from step 1.

| Phase | Showcase demo | Automated checks |
| --- | --- | --- |
| 0 · Foundations | **Fear at the mill.** In a 50-NPC village, trigger a wolf attack at the mill from the debug console. Paths bend around the mill, fear spreads across the place-feeling heatmap as NPCs gossip, and it fades under fast-forward. | Closed-form decay matches stepped decay; gossip blending stays within bounds; CPU and GPU benchmark report; frame time within budget; dialogue spike report (training throughput, line latency on GPU and CPU, sample lines); the module builds for WASM and runs the benchmark there; cost measured for perceive, the planner, socialize and settle |
| 1 · Divergence harness | **A hundred villages.** Run many headless playthroughs overnight and show divergence over time and the spread of outcomes. Rerun with a deliberately over-stable and a deliberately over-chaotic configuration. | Both alarms fire on the known-bad configurations and stay quiet on the baseline |
| 2 · Neural mind | **Side by side.** The reference utility mind and the neural mind face the same probe scenarios, 10 runs each, with their intent distributions shown together. Then the blind playtest: players see both minds unlabeled and pick the more believable one. | Imitation accuracy on held-out trajectories; consistency divergence under the bar; PPO does not lower drive satisfaction; tier invariance under the bar; latent-state ablation reported; blind playtest won (R13) |
| 3 · Inner weather and impulses | **A year with no player.** Fast-forward a game-year untouched. Show the impulse timeline, mostly small with a few large, and follow one large impulse end to end, including how the world reacts. | Impulse sizes match the target heavy tail; planner success rate; divergence rises without collapse; every spawned reservoir passes the activity check |
| 4 · Dialogue | **Same insult, ten times.** The same probe in 10 runs gives the same kind of reaction in different words. Ask an NPC about a place it has never heard of; it says it doesn't know. Latency overlay on. | Zero knowledge leaks, by token and by spelled-out name, across sampled lines; zero blocklisted anachronisms; no NPC repeats any of its last 16 lines; line latency within R12 on each device |
| 5 · Platforms and playtests | **Every target.** The same scene on desktop, a Steam Deck-class handheld and a browser, with frame-time overlays. A heavy global-illumination stress test triggers the CPU fallback. | R12 met on each platform, on the GPU path and on the CPU fallback; the fallback engages and recovers |

**Phase 6: the Proving Ground test game.** Once the system is complete, the agent builds a small test game from the data contract alone, with no NPC code (R6): a village, a mill, a market, a forest road and about 40 NPCs. It runs the full pipeline on that game's own data, from corpus and tokenizer through training to a release-style build. This proves a new game can adopt the module without engine changes, and gives a stable place to judge reactions.

Reactions are judged against a scenario library. Each scenario names the expected kind of reaction, never an exact outcome, and runs at least 100 times (proposed; headless runs are cheap).

| Scenario | Expected reaction | Doesn't make sense if |
| --- | --- | --- |
| An NPC witnesses a wolf attack at the mill | Avoids the mill for days; fear spreads to people it talks to; fades over time | It walks into the mill area with nothing in its state to explain it, or the fear never fades |
| The player insults a hot-tempered NPC, then a mild one | The hot-tempered one mostly confronts; the mild one mostly brushes it off | Both react the same way across runs |
| The player helps an NPC, then asks a favor days later | Trust is higher; the favor is granted more often | The help has no effect on later behavior |
| An NPC hears about the attack only through gossip | Repeats the rumor, sometimes exaggerated, and avoids the area less than the witness | It describes details it could not know, or names a place it has never heard of |
| A hungry NPC whose usual market feels dangerous | Finds another food source, goes with company, or waits | It starves without trying alternatives, or walks in unconcerned while afraid |
| The player asks about a place the NPC has never heard of | Says it doesn't know, or asks about it | It invents a description or a name |
| The player leaves for three game-days | Moods and fears have shifted and decayed; an event or impulse may have happened | Everything is exactly as it was left |
| A long run with no player | Mostly routine, with rare large life changes that play through to the end | Constant chaos, or nothing ever changes |

Three layers of judgment:

1. **Automatic.** The agent checks each run against the "doesn't make sense" conditions and reports how many of the 100 runs show the expected reaction. Proposed bar: at least 80.
2. **Explained.** For each flagged reaction, the agent pulls the mind-inspector trace and the policy's input attributions (gradients through Burn's autodiff) to show which state values drove the choice. A reaction counts as a bug only if nothing in the NPC's state explains it.
3. **Human.** You play the Proving Ground and rate each scenario on "made sense" and "felt alive" from 1 to 5. The bar is set after your first session.

Failures go back to the phase that owns them: behavior to Phase 2 or 3, speech to Phase 4, performance to Phase 5. No model outside the system judges any of this (R1).

## Risks and open questions

The biggest risk is dialogue quality: a 20M-parameter model trained from scratch will be less fluent than a pretrained one, so the design leans on narrow intents, validation and authored fallbacks. The Phase 0 dialogue spike tests this before anything depends on it.

| Risk | Mitigation |
| --- | --- |
| The small from-scratch dialogue model sounds flat or odd | Narrow intents; corpus quality; validator plus authored fallback; track the share of lines kept |
| Reinforcement learning produces degenerate behavior | Imitation first; RL only as a constrained fine-tune; harness alarms |
| Burn breaking changes | Pin a version; wrap it behind a thin internal API |
| The CPU fallback cannot meet R12 at full tier sizes, above all at 30 fps on handheld and web | Phase 0 benchmark spike; smaller tiers on the fallback; tier sizes and model size are the knobs |
| Console toolchains | Verify Rust and Flex support with each platform SDK before committing |
| Non-reproducible bugs | Developer-only capture |
| Emergence breaks authored story | Invariants the planner must respect, such as a quest giver who can't leave before a given act |
| Public-domain text leaks real-world words | Tokenizer-level blocklist and a decode-time mask for anachronisms |
| NPC GPU work competes with rendering and global illumination | Per-frame GPU budget; the governor falls back to the CPU; a player setting forces the CPU |
| The renderer and Burn need different wgpu versions | Pin the renderer to the wgpu version Burn re-exports, or give Burn its own device with tighter budgets |
| A GPU path slower than the CPU for small batches | Per-workload device choice from the startup benchmark; mind ticks default to the CPU below the crossover |
| The filtered Gutenberg corpus is too broad for a 20M model to produce coherent lines (see TinyStories in Prior art) | Phase 0 dialogue spike; a narrower corpus; model size is a knob within 10–30M |
| The new ECS is not ready when Phase 0 should start (R7) | Phase 0 waits on it; its timeline is an open question |
| A randomly drawn reservoir settles instead of staying active | Activity check at spawn; redraw on failure |
| The latent state h carries nothing the structured fields lack | Ablation at Gate 2; your decision whether to remove h or add a memory objective |
| Known-entity sets saturate over long runs, so every NPC knows every entity | Track growth in the harness; decide whether minds forget |
| The Gate 2 blind playtest has too few players to show a preference | The pass rule scales with group size; set the group size before Phase 2 |

Open questions for you:

- [ ] Which GPU will you train on? It sets training time.
- [ ] Does the renderer use wgpu, and which version? It decides whether NPC work can share the renderer's GPU device.
- [ ] How many NPCs per tier does the first game need?
- [ ] Text-only dialogue: confirmed? Voice would mean training speech models from scratch too.
- [ ] Do named story NPCs get authored personalities, or are all drawn at spawn?
- [ ] Which consoles, and does each SDK support Rust?
- [ ] Is a developer-only capture mode acceptable alongside R2?
- [ ] Data files: RON or JSON?
- [ ] How should showcase demos reach you: recordings, a playable build, or both?
- [ ] R1 says every weight is trained from scratch, but the reservoir's weights are random and never trained. Is that acceptable?
- [ ] D2: is model-generated training text ruled out, as this spec derives from R1?
- [ ] When will the new ECS (R7) be able to register components and run a fixed system schedule? Phase 0 waits on it.
- [ ] Does "1 ms of CPU time per frame" (R12) mean main-thread time or the sum across worker threads?
- [ ] How many players can join the Gate 2 blind test, and who are the playtest players from Gate 2 on?
- [ ] How do a line's 64 token positions split between the prefix, the intent tokens and the generated line?
- [ ] What should the mind core's 30 unassigned inputs carry, or should its input shrink to 98?
- [ ] How does an intent relate to a goal's action? What are the policy's 176 inputs beyond h, and how are candidates embedded?
- [ ] Where do candidates for distant targets come from, and how is a finished line handed to the game?
- [ ] Are the four proposed `WorldHost` additions (game time, occlusion, player state, events) right?
- [ ] What happens to the latent state h across a time skip, and in a save loaded after a weight update?
- [ ] How often does a reservoir step? Confirm exactly 410 connections per reservoir.
- [ ] Should minds ever forget an entity they know?

## Sources

- [Q&A: How KRAFTON Built PUBG Ally](https://developer.nvidia.com/blog/how-krafton-built-pubg-ally-a-co-playable-character-powered-by-nvidia-ace/), NVIDIA Technical Blog
- [PUBG and inZOI are getting AI companion characters](https://www.digitaltrends.com/gaming/inzoi-pubg-ai-cpc-characters-ces-2025/), Digital Trends
- [Build On-Device AI Companions with the NVIDIA ACE Game Agent SDK and Unreal Engine 5 Plugins](https://developer.nvidia.com/blog/build-on-device-ai-companions-with-the-nvidia-ace-game-agent-sdk-and-unreal-engine-5-plugins/), NVIDIA Technical Blog
- [Ubisoft Debuts Prototype Game With Voice-Controlled AI Teammates](https://hypebeast.com/2025/11/ubisoft-teammates-prototype-tests-voice-led-generative-play), Hypebeast
- [Ubisoft testa NPCs que pensam com IA generativa](https://olhardigital.com.br/2026/07/28/games-e-consoles/ubisoft-testa-npcs-que-pensam-com-ia-generativa/), Olhar Digital
- [Unreal AI Runtime SDK](https://inworld.ai/blog/introducing-unreal-ai-runtime-sdk), Inworld AI
- [Generative Agents: Interactive Simulacra of Human Behavior](https://ar5iv.labs.arxiv.org/html/2304.03442), Park et al., UIST 2023
- [The AI of Creatures](https://www.alanzucconi.com/2020/07/27/the-ai-of-creatures/), Alan Zucconi
- [Burn repository](https://github.com/tracel-ai/burn), Tracel AI
- [TinyStories: How Small Can Language Models Be and Still Speak Coherent English?](https://arxiv.org/abs/2305.07759), Eldan and Li, 2023

* [burn\_tensor::wgpu module (WgpuSetup)](https://docs.rs/burn-tensor/0.22.1/burn_tensor/wgpu/index.html), docs.rs
