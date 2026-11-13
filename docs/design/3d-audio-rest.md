# 3d audio, the remaining parts: design questions

`DECISIONS.md`, "3d's remaining parts go to this session" (Nov 12). Track G's M3 built 3d parts A, C and E and the music-loop slice of B (`docs/design/g-audio-a.md`, `g-audio-ce.md`). This document asks the questions for what is left: the rest of B (the look-ahead sequencer), D (per-syllable voices) and 3d's gate. Research: `docs/research/aaa-2d-features.md`, section 4.15, and checklist traits 26 to 30.

## What exists (Nov 12)

- **Music** (`engine/audio/src/music.rs`): players with up to 32 stems on one playhead, loop points in samples with an optional crossfade, a beat grid per player (`MusicTrack { bpm, beats_per_bar, first_beat }`), and actions (`Play`, `Stop`, `Gain`, `StemGain`) quantized `MusicWhen::{Now, Beat, Bar, End}` on any player's grid. Fades are equal power or linear.
- **Synth** (`synth.rs`, `patch.rs`): patches as data, made of oscillator or noise layers through biquads with LFOs. There are no formant or vowel voices.
- **The recording sink** (`engine/testkit/src/audio.rs`): renders the graph offline, hashes samples and logs commands; the host hookup reports each player's frames taken.
- **Not present:**
  - a section or clip model with transition rules;
  - logic triggers from the simulation's `Outbox`;
  - position-driven fades;
  - audio-driven gameplay events;
  - any text reveal or syllable timing;
  - any speech.
- **The sample game** plays no audio: its `Outbox<Sound>` is only logged by the host.
- **Meat Grinder's voice** (`MeatGrinder/src/audio.js:61`, `:668`): a vowel table (ah, eh, ee, oh, oo, uh: three formant frequencies each) and a "mouth": a sawtooth with 6 Hz vibrato through three bandpasses (Q 6, 8 and 10; gains 1, 0.55 and 0.3). Its `yelp` picks a vowel and never repeats one twice in a row. It has no text-driven speech.

## Part B, the rest

**3D-Q1. Sections and transitions.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Sections on a track, with a transition table | Named sections (start and end in beats) on a music track. Rules from section to section: when (now, beat, bar, end), fade (none, in, out, cross with seconds and curve) and where to enter (start, same position, previous position). One default rule, plus overrides per pair. | Godot's interactive stream model ("next beat", "next bar", "end"; fades none, in, out, cross; to-position start, same or previous). It covers Hades' sections and HLD's crossfades. |
| B. A full transition matrix only | Every pair of sections has its own rule. | Wwise-like and exhaustive; a lot to author for a small game. |
| C. No model | Games compose today's `MusicAction`s themselves. | Nothing to build, but every game re-invents sections. |

**My recommendation: A.**

**3D-Q2. Logic triggers: where game events become music changes.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. In the simulation | A `MusicDirector` the game owns maps its `Outbox` events and state to section changes and stem gains each fixed step, by rules as data. It sends the quantized commands the graph already takes. | Deterministic and replayable: the CPU owns gameplay (research answer 12). Changes land on the audio thread's next beat, bar or end. |
| B. On the audio thread | The graph reads game events itself. | Needs an event path into the real-time thread, and isn't replayable. |

**My recommendation: A.**

**3D-Q3. Position-driven fades.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Curves in the director | Each stem's gain follows a piecewise-linear curve of a position: distance to a point, or a coordinate along an axis. The director evaluates it each step and sends `StemGain` ramps over one step. | Simple and deterministic. Gains move at step rate, with ramps between, which HLD's position fades need. |
| B. Positions sent to the audio thread | The graph evaluates the curves per buffer. | Smoother at very fast moves; more audio-thread code. |

**My recommendation: A.**

**3D-Q4. Gameplay that reacts to audio (trait 30).**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Predicted from the grid | The simulation computes beats and bars from a track's tempo and the step its music started on: a pure function, so "on the beat" events are deterministic. The audio clock follows the same grid. | Deterministic and replayable. If the audio thread falls behind (an underrun), sound and gameplay drift by that much, which the report can measure. |
| B. Reported back | The audio thread reports beats; the simulation acts on them the next step. | Exact to what was heard, but timing depends on the device, so it isn't replayable. |

**My recommendation: A.**

## Part D, voices

**3D-Q5. How voices sound.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Formant synthesis | Port Meat Grinder's mouth as a synth voice kind: a sawtooth with vibrato through three bandpasses, from a vowel table, with each syllable's pitch, vowel and length set per call. | Celeste's approach (research 4.15: "synthesized formants"). No recordings needed; it fits code-drawn games. |
| B. Sampled syllables | Short recordings per character, played per syllable with pitch variation. | Needs recordings, through M15's audio recipes. |
| C. Both | A then B. | |

**My recommendation: A now, B later if a game asks.**

**3D-Q6. Syllable timing: the "text pipeline".** Nothing reveals text today.

| Option | What | Trade-off |
| --- | --- | --- |
| A. A text reveal in engine-ui | Letters appear at characters per second, with pauses at punctuation. Each vowel group starts a syllable event, which drives the voice. Skipping shows the whole line, and the voice stops. | Trait 28's test ("syllables matching the text draw") falls out of it. It also serves any dialogue box. |
| B. Syllables from a line's text only | Count the syllables and time them evenly, with no reveal. | Smaller; doesn't match a typewriter reveal. |

**My recommendation: A.**

**3D-Q7. A character's voice.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A voice description per character, with moods | Base pitch and range, the vowels it uses, syllable length, emphasis probability (a pitch jump), and mood presets (calm, excited, sad) that shift pitch, speed and emphasis. Hashed randomness from the line id, so a line always sounds the same. Never the same syllable twice in a row. | Celeste and Night in the Woods both shape voices by state (research 4.15). Replayable. |
| B. One voice per character | No moods. | Smaller. |

**My recommendation: A.**

**3D-Q8. Dialogue at scale (trait 26).** The trait asks for a script of 20,000 lines with an audio id per line, loaded under the first-load budget.

| Option | What | Trade-off |
| --- | --- | --- |
| A. A line table | Lines keyed by id, each with speaker, text and an optional audio id, in our TOML subset or a line format. Parsed at load; a test loads 20,000 lines under the budget. | Enough for trait 26 and the gate. Branching dialogue stays the game's (or Living Minds'). |
| B. Defer to a dialogue module | Trait 26 waits. | 3d's gate would leave a trait unmet. |

**My recommendation: A.**

## The gate

**3D-Q9. The gate scene.** The roadmap says: "the sample game with adaptive music and synthesized voices, tested through the sink. Checklist traits 26 to 30."

| Option | What | Trade-off |
| --- | --- | --- |
| A. The sample game gains audio | Synth sound effects for its outbox. Music in sections: calm while exploring, tense near enemies (a position fade on a stem), a win stinger on the bar. A talking sign or NPC with a voiced line through the text reveal. Sink tests for traits 26 to 30, and replay goldens of the command log. | The roadmap's gate. Adds art (a sign) and music made with the synth kit. |
| B. A separate audio demo | | Not the roadmap's gate. |

**My recommendation: A.** The music would be made with the synth kit in code, as the sample game's art is.

## The owner's answers (Nov 12)

`DECISIONS.md`, "3d's remaining parts, the design questions".

| Question | Answer |
| --- | --- |
| Q1 sections | **B, a full transition matrix**: every pair of sections has its own rule (not my recommendation) |
| Q2 logic triggers | A, a `MusicDirector` in the simulation |
| Q3 position fades | A, curves in the director |
| Q4 gameplay from music | A, predicted from the grid |
| Q5 voice sound | **B, sampled syllables** (not my recommendation) |
| Q6 syllable timing | A, a text reveal in engine-ui |
| Q7 a voice | A sample set per character, with moods |
| Q8 dialogue at scale | A, a line table |
| Q9 the gate | A, the sample game gains sound, sectioned music and a voiced sign |
| The gate's syllables | Made through M15's audio recipes (not my recommendation, which was clips rendered from the synth kit) |
| The audio model | Install one in ComfyUI now: I research candidates, and the owner approves the model, licence and download |

## Steps

1. Sections and the transition matrix, on the graph's existing quantized actions (trait 27's sink test).
2. The music director: rules from outbox events and state; position curves for stem gains (trait 27's position fade).
3. The beat grid in the simulation, and its events (trait 30).
4. The sampled voice: syllable sets played per syllable with pitch, never the same sample twice in a row.
5. The text reveal in engine-ui, with syllable events (trait 28).
6. Character voices and moods: hashed randomness from the line id (trait 28).
7. The line table and the 20,000-line load (trait 26).
8. The bus duck test (trait 29; the compressor exists). **Found built (Nov 12):** M3's `engine/audio/tests/compressor.rs`, `music_under_an_sfx_key_reaches_its_target_within_the_attack_time`, is trait 29's test as the research words it, so this step adds nothing; the gate adds dialogue ducking the music.
9. The audio model in ComfyUI (after the owner's approval) and the sample game's syllables through M15's audio recipes.
10. The gate: the sample game with sound, music and a voiced sign, its sink tests and replay goldens; then its demo document.

Steps 4 to 6 are tested with short test clips made in the tests themselves; only the gate needs the generated syllables.

## Step 10, the gate, in parts (Nov 12)

Q9 as answered, split so each part ships something testable:

- **10a. Sound:** the sample game's audio setup (buses `master`, `music`, `sfx` and `voice`, the music bus ducked by a compressor keyed on the voice bus), a synth patch for each of its `Sound` events, played from the outbox by the host. Sink test: each event plays its patch.
- **10b. Music in code:** a two-section piece (calm, tense) of two stems (base, threat), made from the synth kit and rendered at load into PCM through the engine's own graph; the score (full matrix); the director's rules: the play scene asks for calm, a lost life for tense, the threat stem follows the nearest enemy's distance, and a win plays a stinger on the bar.
- **10c. The talking sign:** a sign near the start; walking up to it reveals its line from the sample game's line table, spoken with the approved syllables (the seven masters sliced by their cut lists at load) through the speaker, in a dialogue box drawn with baked text.
- **10d. The gate's sink tests:** traits 26 to 30 on the sample game itself, and a replay golden of its audio command log.
- **10e. The demo document.**

## Part D redesigned (Nov 13)

`DECISIONS.md`, the Nov 13 rows "3d part D redesigned: natural voiced lines", "the voice model: a blind bake-off, run through audio.cpp", "the bake-off's licences as read", "the voice model chosen" and "the sign's line kept".

- **Why:** the owner played the talking sign with sampled-syllable babble and asked for "a convincing sounding model generated voice that doesn't sound robotic or AI generated".
- **What changed:** a character's voice is now a setting, `engine_audio::Delivery`: `Lines`, each line's own recording with the text paced to it (`Reveal::fitted`), or `Gibberish(VoiceDesc)`, the syllable speech built in steps 4 to 6, kept as a design choice. The sample game's sign speaks `Lines`.
- **The model:** Ming-3.0-tts 0.5B (MIT), the winner of the owner's blind bake-off against Maya1 and VoxCPM2 (3, 2 and 0 of 8 takes kept), run through audio.cpp 0.9.4, a C++ runtime with no Python, as M15's second runner (`xtask/src/audiocpp_runner.rs`).
- **Making a line:** a template is a character's voice (an `AudioCpp` node: model, voice description); a recipe is a line (its prompt is the line's text, its id the line's audio id). The owner keeps takes on the contact sheet; every kept take ships and they play in turn.
- **Still to do for the gate:** 10d (the sink tests for traits 26 to 30 on the sample game, and a replay golden of its audio command log) and 10e (the demo document).
