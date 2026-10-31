# AI audio generation (music, SFX, voice) for game assets, and storing/versioning generated assets with provenance

Research date: 2026-10-30. Source convention: "[opened]" pages were fetched and read; facts marked "(search snippet, page not opened)" come only from a search-engine summary and count as **not confirmed**. Anything under "Inferences" is my judgment, not a sourced fact. Prices are as shown on the page on 2026-10-30 unless a page date is given.

---

## 1. Music generation: which services are usable from an automated pipeline, at what price, with what rights and legal risk?

### Takeaway
As of late October 2026, the music generators with an official, self-serve API and published commercial terms are **Google Lyria (Gemini API / Vertex)**, **ElevenLabs Music**, and **Stability Stable Audio (2.5 / 3.0, API plus open weights)**. **Suno has no public API** (it is a curated partner program) and is in active litigation with UMG and Sony. **Udio has had downloads disabled since October 2025**. **Meta MusicGen weights are non-commercial (CC-BY-NC 4.0)**. Only Stable Audio 3 (Small / Medium) and Stable Audio Open can run locally with pinned weights, under a revenue-capped licence.

### Cited Findings

**Google Lyria (Gemini API)**
- Gemini API model IDs: `lyria-3-clip-preview` (fixed 30 s, MP3, 44.1 kHz stereo, "best for short clips, loops, previews") and `lyria-3.5` (full songs of "a couple of minutes", MP3 by default, WAV via `response_format`, 44.1 kHz stereo). Both can produce vocals and timed lyrics. You get instrumental output by prompting ("Instrumental only, no vocals"). Inputs are text, or text plus up to 10 images, through the Interactions API. Page last updated 2026-10-01. — [Gemini API music generation, opened](https://ai.google.dev/gemini-api/docs/music-generation)
- "All generated audio includes a SynthID audio watermark for identification", which is imperceptible to listeners. — [Gemini API music generation, opened](https://ai.google.dev/gemini-api/docs/music-generation)
- Prompts asking for specific artist voices or copyrighted lyrics are blocked by safety filters. Multi-turn editing of a clip is not supported. "Results can vary between identical calls." — [Gemini API music generation, opened](https://ai.google.dev/gemini-api/docs/music-generation)
- Pricing on the paid tier only (no free tier): Lyria 3.5 Full Song $0.08 per song; Lyria 3 Clip Preview (30 s) $0.04 per song; Lyria 3 Pro Preview (full song) $0.08 per song. Lyria RealTime is not listed on the pricing page. Page last updated 2026-10-30. — [Gemini API pricing, opened](https://ai.google.dev/gemini-api/docs/pricing)
- Lyria 2 (`lyria-002`) on Vertex AI: $0.06 per 30 s of output, 30 s WAV clips at 48 kHz, instrumental only. (search snippet, page not opened; the English Vertex pages I fetched were truncated before the body) — [Vertex Lyria reference (zh-TW)](https://docs.cloud.google.com/vertex-ai/generative-ai/docs/model-reference/lyria-music-generation?hl=zh-tw)
- A third-party guide says Google's deprecation list names `lyria-3.5` as the replacement for `lyria-3-pro-preview`. (search snippet, page not opened; not confirmed from a Google source) — [aicybr guide](https://aicybr.com/blog/google-lyria-3-5-gemini-api-guide)
- The Gemini API music page does not address commercial-use rights or deprecation. — [Gemini API music generation, opened](https://ai.google.dev/gemini-api/docs/music-generation)

**ElevenLabs Music**
- API model `music_v2_5` (most advanced), Music v2 (UI default), and Music v1 (still available during a transition, and still the API default until v2 replaces it). Duration is 3 s to 5 min. Composition plans and section-level editing are supported, as is inpainting that regenerates one section. Vocal or instrumental-only output. MP3 at 44.1 kHz, 128–192 kbps; WAV is supported. The page does not mention stems or watermarking. — [ElevenLabs Music docs, opened](https://elevenlabs.io/docs/overview/capabilities/music)
- Docs claim: "Created in collaboration with labels, publishers, and artists, Eleven Music is cleared for nearly all commercial uses." — [ElevenLabs Music docs, opened](https://elevenlabs.io/docs/overview/capabilities/music)
- API price: Music $0.15 per minute; fine-tuning $1.50 per finetune; "Commercial use licensing on Starter+ plans". No page date. — [ElevenLabs API pricing, opened](https://elevenlabs.io/pricing/api)
- **Games clause (critical).** On every plan except "Enterprise Music", media rights cover online and offline commercial use **excluding film, TV, radio and "Studio Games"**.
  - A Studio Game is a commercialized, publicly available game that does not meet the Indie Game definition.
  - An **Indie Game** has earned **under $500,000 since first commercial release** (all versions and DLC), *and* its developer or publisher had **under $1,000,000 total game revenue in its last financial year**. Revenue is counted net of platform fees and includes affiliates.
  - If a game stops qualifying, the developer has **60 days** to move to a plan that allows Studio Games. After that it must stop using the output, except in copies already distributed.
  - The free plan requires attribution and prohibits streaming distribution. API access starts at Starter. Eligibility by plan: Starter, Creator and Pro are for individuals only; Scale is for entities with fewer than 10 employees; Business for fewer than 50.
  - Between user and ElevenLabs, the user "retain[s] any and all rights in and to your Input and Output".
  - Users must follow each platform's AI-disclosure rules, including labelling and metadata.
  - Page "Last updated: 09 October 2026". — [ElevenLabs Music Terms, opened](https://elevenlabs.io/music-terms)
- Stability's competitor explainer says ElevenLabs Music is licensed via Merlin and Kobalt, opt-in with royalties. This is a competitor's claim; ElevenLabs' own docs I opened do not name Merlin or Kobalt. — [Stability explainer, opened, last updated 2026-09-09](https://stability.ai/explainers/stable-audio-vs-competitors-licensing-export-rights-and-self-hosting-compared)
- Conflict on maximum length: ElevenLabs' own docs and API pricing page say 5 minutes; Stability's explainer says up to 10 minutes. — [ElevenLabs Music docs](https://elevenlabs.io/docs/overview/capabilities/music); [Stability explainer](https://stability.ai/explainers/stable-audio-vs-competitors-licensing-export-rights-and-self-hosting-compared)

**Stability AI: Stable Audio 2.5 / 3.0 / Open**
- API pricing: Stable Audio 3.0 costs 8 credits ($0.08) per generation, up to 6 minutes. Stable Audio 2.5 costs 8 credits ($0.08) per generation, up to 3 minutes. 1 credit = $0.01. Audio-to-audio and inpaint are mentioned but not priced separately. No page date. — [Stability API pricing, opened](https://docs.stability.ai/pricing)
- Stable Audio 3.0 was released "May 20" (2026, per the licence update). Variants:
  - **Small SFX**: on-device sound effects.
  - **Small**: on-device music, up to about 2 min.
  - **Medium**: up to 6:20.
  - **Large**: API and enterprise self-hosting only.
  - Small SFX, Small and Medium are open weights on Hugging Face.
  - Length control is per second. Inpainting supports single-segment and multi-segment edits and causal continuation. LoRA fine-tuning docs exist for Small and Medium.
  - The page claims training on "fully licensed data" and mentions partnerships with UMG and WMG.
  - Stable Audio Open Small generates 11 s and Stable Audio Open 47 s. — [Stability Stable Audio 3 announcement, opened](https://stability.ai/news-updates/meet-stable-audio-3-the-model-family-built-for-artistic-experimentation-with-open-weight-models)
- Stability's explainer says Stable Audio 3.0 has no vocals or lyrics (instrumental and SFX only). Its training breakdown is 806,284 AudioSparx files plus Freesound CC-0, CC-BY and CC-Sampling+ material, with attribution for 1,278,902 recordings. Users own outputs and there is no download cap. Enterprise includes indemnification. — [Stability explainer, opened](https://stability.ai/explainers/stable-audio-vs-competitors-licensing-export-rights-and-self-hosting-compared)
- Stability Community License: free, including commercial use and distribution, for organizations with **under $1M in annual revenue** from any source. Above that, an Enterprise License is required (custom pricing). Between user and Stability, the user owns outputs. The licence can be revoked for violations. Covered models listed include **Stable Audio 3.0**. Stable Audio Open and 2.5 are not named on the visible page. No effective date shown. — [stability.ai/license, opened](https://stability.ai/license)
- Stable Audio Open 1.0:
  - Licence: Stability AI Community License. Output is up to 47 s, 44.1 kHz stereo.
  - Training data: about 486k recordings from Freesound (472,618) and the Free Music Archive (13,874), all CC0, CC-BY or CC Sampling+.
  - Limits: "cannot generate realistic vocals", and it is "better at sound effects and field recordings than at music". — [HF model card, opened](https://huggingface.co/stabilityai/stable-audio-open-1.0)

**Meta MusicGen / AudioCraft**
- "Code is released under MIT, model weights are released under CC-BY-NC 4.0." The model is trained on 20K hours of licensed data (Meta Music Initiative Sound Collection, Shutterstock, Pond5). Output is 32 kHz mono. It is described as being for AI research. — [HF musicgen-large, opened](https://huggingface.co/facebook/musicgen-large)
- AudioCraft repo: "The models weights in this repository are released under the CC-BY-NC 4.0 license" (covers MusicGen, AudioGen, MAGNeT). — [AudioCraft GitHub, opened](https://github.com/facebookresearch/audiocraft)

**Suno**
- No official public API. On July 1, 2026, CPO Jack Brody posted on LinkedIn that Suno is "exploring a developer API". Access is an intake form for a curated partner group, with no timeline and no published pricing. — [Music Business Worldwide, 2026-07-02, opened](https://musicbusinessworldwide.com/suno-explores-developer-api-seeking-apps-that-unlock-experiences-generative-music-makes-possible-for-the-first-time)
- A third-party vendor reports that platform.suno.com showed an API sign-in page by Oct 19, 2026, with no public docs. (search snippet, page not opened; not confirmed) — [Unifically](https://unifically.com/ru/models/suno)
- Litigation and licensing:
  - RIAA-coordinated suit, June 2024.
  - WMG settled with a licensing deal in Nov 2025, and Suno acquired Songkick.
  - BMG global licence and settlement, Aug 2026.
  - Believe/TuneCore partnership, Sep 8, 2026.
  - Munich court ruled against Suno in GEMA's case, Jul 31, 2026.
  - Koda (Denmark) sued, Nov 2025.
  - Round Hill sued, Aug 17, 2026.
  - Artist class action over names and likenesses, Sep 1, 2026.
  - SOCAN claim, Sep 2, 2026.
  - Suno's answer admitted using yt-dlp to obtain YouTube audio.
  - **UMG and Sony filed a second suit targeting v6 on Sep 18, 2026** (60,202 recordings).
  - Suno confirmed v6 was trained on user "creations", Sep 22, 2026. — [Wikipedia: Suno, opened](https://en.wikipedia.org/wiki/Suno_(platform))
- Product facts:
  - v6 launched Sep 9, 2026; "All previous models were retired."
  - Download caps took effect Sep 3, 2026: 20 songs per month on Pro, 60 on Premier, 7 lifetime trial downloads for free users.
  - Speech (beta) opened to all users Oct 1, 2026. — [Wikipedia: Suno, opened](https://en.wikipedia.org/wiki/Suno_(platform))
- Stability's explainer says Suno outputs run up to 8 min with vocals, downloadable commercial files require Pro, and Suno "concedes unlicensed training for models to date, citing fair use". This is a competitor's characterization. — [Stability explainer, opened](https://stability.ai/explainers/stable-audio-vs-competitors-licensing-export-rights-and-self-hosting-compared)

**Udio**
- Settlements: UMG settled in October 2025 (a licensed subscription platform), WMG settled in November 2025, and Sony is still litigating. Udio later signed Merlin (Jan 2026), Kobalt (Apr 2026) and Believe (Apr 2026). A May 2026 report names the forthcoming app "Starstruck". Users "will not be able to export works made within Udio's forthcoming platform." (search snippets, pages not opened) — [MBW UMG–Udio](https://www.musicbusinessworldwide.com/universal-music-settles-udio-lawsuit-strikes-deal-for-licensed-ai-music-platform/); [MBW Starstruck](https://www.musicbusinessworldwide.com/udios-licensed-ai-music-app-will-be-called-starstruck-with-four-creation-modes-for-fans-report/); [DMN Kobalt](https://www.digitalmusicnews.com/2026/04/09/udio-kobalt-deal/)
- Stability's explainer says "Downloads disabled since October 2025; outputs cannot be exported" and caps output at 2:10 with vocals at 48 kHz. — [Stability explainer, opened](https://stability.ai/explainers/stable-audio-vs-competitors-licensing-export-rights-and-self-hosting-compared)
- The American Federation of Musicians sued UMG and Warner, alleging they licensed members' recordings to Suno and Udio without compensation. (search snippet, page not opened) — [MBW](https://www.musicbusinessworldwide.com/musicians-union-sues-umg-and-warner-music-alleging-member-recordings-were-licensed-to-suno-and-udio-without-compensation-or-credit/)

**Others**
- Mubert, per Stability's explainer: has an API; the licence grants use, not ownership; Content ID and streaming distribution are prohibited; Creator tier costs $14/mo. — [Stability explainer, opened](https://stability.ai/explainers/stable-audio-vs-competitors-licensing-export-rights-and-self-hosting-compared)

### Inferences
- (Judgment) For an automated, agent-driven pipeline, the realistic set is Lyria (API, cheap at $0.04–0.08 per song, SynthID-watermarked, vocals available), Stable Audio 3 (API at $0.08, or local open weights under the Community License if the studio stays under $1M revenue, instrumental only), and ElevenLabs Music (API at $0.15/min, but **Studio Game use requires an Enterprise Music plan** once a game passes $500k lifetime revenue or the studio passes $1M yearly).
- (Judgment) Suno and Udio are not usable today: no public API, download caps, export disabled, and active suits that target the current Suno model.
- (Judgment) MusicGen/AudioGen weights are CC-BY-NC, so they suit prototyping only, not shipped assets.
- (Judgment) Only locally run open weights (Stable Audio 3 Small/Medium, Stable Audio Open) let a project pin the exact model file. Every hosted model can be retired. Suno retired all prior models at v6; Lyria IDs carry "-preview"; ElevenLabs Music v1 is "in transition".
- (Judgment) Loopability is not documented by any music provider I opened. Lyria's clip model is described as "best for… loops", but no seamless-loop guarantee is stated. Plan for loop-point post-processing in the engine's tooling.

### Gaps
- Lyria commercial-use and indemnity terms for Gemini API output, and the Lyria 2 retirement date. The Vertex English pages were truncated, and the Gemini page is silent on them.
- Whether `lyria-3.5` is GA or preview. Its ID has no "-preview" suffix, but GA status is not confirmed.
- Stems: no provider page I opened documents stem export for API generation.
- Stable Audio 3 sample rate (not stated on the announcement), and whether Stable Audio 2.5 and Stable Audio Open fall under the current Community License list (not visible on the licence page).
- Udio's current launch status (newest source is May 2026). Suno API GA status.

---

## 2. Sound effects: AI generators versus procedural synthesis

### Takeaway
ElevenLabs Sound Effects (API, up to 30 s, loop mode, 48 kHz WAV) and Stability's Stable Audio 3 Small SFX (open weights, on-device, Community License) are the main options. Meta AudioGen is non-commercial. sfxr-style procedural synthesis (MIT, 2007) remains a zero-licence-risk, deterministic option for retro or placeholder SFX.

### Cited Findings
- ElevenLabs SFX:
  - Models: `eleven_text_to_sound_v2` (default) and `eleven_text_to_sound_v3`, which is limited access and handles multi-part, vocal and musical sounds better.
  - Duration 0.1–30 s, or automatic. A looping option is "designed for seamless repeat playback, with no audible start or end point". Prompt-influence control is available.
  - Output: MP3, or WAV at 48 kHz for non-looping effects.
  - Cost: 40 credits per second when a duration is specified. — [ElevenLabs Sound Effects docs, opened](https://elevenlabs.io/docs/overview/capabilities/sound-effects)
- ElevenLabs API price for Sound Effects is $0.12 per minute. The FAQ on the same page says SFX are billed "per generation", which is inconsistent. — [ElevenLabs API pricing, opened](https://elevenlabs.io/pricing/api)
- Stable Audio 3 Small SFX runs on phones and consumer laptops, with open weights on HF under the Community License. — [Stability SA3 announcement, opened](https://stability.ai/news-updates/meet-stable-audio-3-the-model-family-built-for-artistic-experimentation-with-open-weight-models)
- The HF card for `stabilityai/stable-audio-3-small-sfx` lists 0.6B parameters, the T5Gemma text encoder under the Gemma Terms of Use, and a GGUF port for an `sa3.cpp` runtime. (search snippet, page not opened) — [HF model card](https://huggingface.co/stabilityai/stable-audio-3-small-sfx)
- Stable Audio Open 1.0 is "better at sound effects and field recordings than at music". — [HF model card, opened](https://huggingface.co/stabilityai/stable-audio-open-1.0)
- AudioGen weights are CC-BY-NC 4.0 (AudioCraft repo). — [AudioCraft GitHub, opened](https://github.com/facebookresearch/audiocraft)
- sfxr was made by DrPetter for Ludum Dare 10 (December 2007) to give jam entrants basic sound effects within 48 hours. It randomizes parameters from preset buttons, lets you tweak them, and exports .WAV. MIT licence, source available. Ports: SDL version, Debian package, NetBSD, cfxr (Mac). — [sfxr project page, opened](https://www.drpetter.se/project_sfxr.html)

### Inferences
- (Judgment) A procedural synth such as an sfxr port has no licence or provenance burden and is deterministic from its parameters. That fits the engine's replay and golden-hash discipline far better than any neural model: the parameter set *is* the reproducible source. AI SFX should be treated as frozen binary assets.
- (Judgment) The ElevenLabs SFX terms of use for games were not on the SFX page. The Studio-Game exclusion I found is in the *Music* terms. Whether a similar exclusion applies to SFX needs checking (see Gaps).

### Gaps
- ElevenLabs commercial terms specific to Sound Effects in games (not on the docs page; the Music Terms cover music only).
- bfxr/jsfxr details and licences (not found on the sfxr page). A Rust sfxr port was not researched.

---

## 3. Voice / TTS for characters and vocalizations; consent rules for cloning

### Takeaway
ElevenLabs (TTS, Voice Design from text, cloning), OpenAI (gpt-4o-mini-tts with steerable delivery, shutting down Jan 6, 2027 on `/v1/audio/speech`) and Gemini TTS are all usable through APIs. Every provider requires explicit consent from the voice owner for cloning, forbids children's voices, and (OpenAI explicitly) requires telling listeners the voice is AI. For union performers, the SAG-AFTRA 2025 Interactive Media Agreement requires notice and explicit consent for digital replicas.

### Cited Findings
- ElevenLabs TTS API prices (per 1K characters): v4 $0.08; v4 Turbo $0.04; v3 $0.08; v3 Conversational $0.04; Multilingual v2 $0.08; Flash/Turbo $0.04. No page date. — [ElevenLabs API pricing, opened](https://elevenlabs.io/pricing/api)
- ElevenLabs voice creation:
  - Instant Voice Cloning uses under 2 min of samples, is on most plans, and has no verification step described.
  - Professional Voice Cloning requires Creator plan or above and uses **voice-captcha** to verify the samples are the user's own voice.
  - Voice Design creates a voice from a 20–1,000-character text description and returns 3 previews.
  - Only Professional clones can be shared in the Voice Library.
  - Voice Library voices are not available via the API on the free tier. — [ElevenLabs voices docs, opened](https://elevenlabs.io/docs/overview/capabilities/voices)
- ElevenLabs use policy (updated 09 Oct 2026):
  - Cloning or impersonating a living person's voice requires "explicit and informed consent or other valid authorization".
  - Deceased persons are restricted where harmful or where post-mortem rights apply.
  - Voice recordings of anyone under 18 are banned. Political candidates are restricted.
  - Users must not remove or obscure ElevenLabs watermarks, metadata or provenance signals.
  - AI interaction must be disclosed where the law requires it or where omitting it would materially mislead.
  - Products directed at under-18s are prohibited unless approved in writing. — [ElevenLabs use policy, opened](https://elevenlabs.io/use-policy)
- OpenAI TTS:
  - Models: `gpt-4o-mini-tts` (steerable accent, emotion, intonation, whispering, and so on), `tts-1`, `tts-1-hd`. **All three shut down January 6, 2027.** The suggested migration is `gpt-realtime-2.1-mini` via the Realtime API, which is not a drop-in replacement.
  - 13 voices; marin and cedar are recommended. Voices are English-optimized.
  - Formats: MP3, Opus, AAC, FLAC, WAV, PCM (24 kHz 16-bit).
  - Usage policy: "clearly disclose to end users that the TTS voice they hear is AI-generated". — [OpenAI TTS guide, opened](https://developers.openai.com/api/docs/guides/text-to-speech)
- OpenAI custom voices:
  - Prompt-to-voice is generally available but works only with GPT-Live.
  - Voices from recordings are sales-gated and need a consent recording in which the voice owner reads an exact phrase: "I am the owner of this voice and I consent to OpenAI using this voice to create a synthetic voice model". The consent and the sample must come from the same person.
  - Limits: 20 recording-based voices and 100 prompt voices per organization.
  - Adult voices only. No imitation of named people, public figures or fictional characters.
  - Users must preserve provenance metadata and watermarks.
  - Voices "aren't guaranteed to be unique". — [OpenAI custom voices, opened](https://developers.openai.com/api/docs/guides/custom-voices)
- Gemini TTS audio output (Standard tier, per 1M tokens):
  - Gemini 3.8 Flash TTS: $9.00 through Dec 31, 2026, then $18.00.
  - Gemini 3.8 Flash-Lite TTS: $6.00, then $12.00.
  - Gemini 3.1 Flash TTS Preview: $20.00.
  - Gemini 2.5 Flash Preview TTS: $10.00.
  - Gemini 2.5 Pro Preview TTS: $20.00.
  - Batch is about half. Page updated 2026-10-30. — [Gemini API pricing, opened](https://ai.google.dev/gemini-api/docs/pricing)
- SAG-AFTRA 2025 Interactive Media Agreement (ratified July 2025 with 95.04%): advance notice and explicit consent before using AI to replicate a performer's voice, face or movements. Separate consent for uses beyond the original game. Real-time generation must be disclosed. A category exists for "Independently Created Digital Replicas". (search snippets, pages not opened) — [TheWrap](https://www.thewrap.com/sag-aftra-video-game-deal-details/); [FKKS](https://technologylaw.fkks.com/post/102mewu/inside-the-new-sag-aftra-interactive-media-agreement-new-standards-for-ai-and-di)

### Inferences
- (Judgment) For an agent-driven pipeline, designed voices (ElevenLabs Voice Design, or OpenAI prompt-to-voice where usable) avoid the consent problem entirely, because no real person is cloned. Cloning should be gated behind a human-provided, stored consent record.
- (Judgment) Non-verbal vocalizations (grunts, screams) are not a documented, separate product at any provider I opened. ElevenLabs SFX v3 claims better "vocal" sounds, and gpt-4o-mini-tts supports steerable "whispering". Treat both as experimental.
- (Judgment) The OpenAI shutdown on 2027-01-06 is a concrete example of why generated voice lines must be committed as audio files, not regenerated on demand.

### Gaps
- OpenAI TTS pricing (not on the guide page).
- ElevenLabs TTS commercial terms by plan for games (I only checked the Music Terms).
- Whether ElevenLabs embeds SynthID or C2PA in TTS output. A search snippet says ElevenLabs is adopting SynthID; not confirmed.

---

## 4. Provenance and storage: C2PA, sidecar metadata, Git LFS vs alternatives, reproducibility

### Takeaway
C2PA (spec 2.2, May 2025) defines signed, tamper-evident manifests that can be embedded in PNG, JPEG, WebP, WAV, MP3, FLAC and M4A, or stored externally as `.c2pa`. The open-source Rust SDK `c2pa-rs` (which contains c2patool) supports those formats but **not OGG**. Among generators, C2PA embedding is confirmed for images (Firefly, DALL-E 3, Imagen). Audio generators I checked use SynthID watermarks rather than documented C2PA. For storage, GitHub LFS gives 10 GiB of storage and bandwidth free on Free/Pro, then $0.07/GiB-month storage and $0.0875/GiB bandwidth. DVC (any bucket), git-annex (Haskell) and Xet (Rust client, chunk dedup, Hugging Face-centred) are the alternatives.

### Cited Findings

**C2PA / Content Credentials**
- Spec 2.2 is dated May 2025; a 2.5 index is linked. Definitions from the spec:
  - Manifest: "The set of information about the provenance of an asset based on the combination of one or more assertions", plus one claim and a claim signature.
  - Manifest store: "can either be embedded into an asset or be external to its asset".
  - Claim: "A digitally signed and tamper-evident data structure".
  - Soft binding: a fingerprint or invisible watermark, which "shall not be used as a hard binding".
  - The spec's normative references include RIFF and ID3. It references a separate "Guidance for Artificial Intelligence and Machine Learning" document.
  - Version history shows the digital-source-type URI `http://c2pa.org/digitalsourcetype/trainedAlgorithmicData`. — [C2PA spec 2.2, opened (first 100k of ~580k characters)](https://spec.c2pa.org/specifications/specifications/2.2/specs/C2PA_Specification.html)
- c2pa-rs supported formats:
  - Audio: `flac`, `m4a` (audio/mp4), `mp3`, `wav`. **OGG is not listed.**
  - Images: avif, dng, gif, heic, heif, jpg/jpeg, jxl, png, svg, tif/tiff, webp.
  - Video: avi, mov, mp4.
  - Other: pdf, and `c2pa` (`application/x-c2pa-manifest-store`) for standalone manifest stores.
  - Experimental structured text formats (toml, yaml, md and more) sit behind a feature flag.
  - When the extension and internal metadata disagree, "the SDK uses the extension". — [c2pa-rs supported-formats.md, opened](https://github.com/contentauth/c2pa-rs/blob/main/docs/supported-formats.md)
- Generators embedding C2PA (images, as of Feb 2026): Adobe Firefly (since March 2023), OpenAI DALL-E 3 (2023), Sora video, and Google Imagen (C2PA plus SynthID). Stability's hosted image platform is partial. **Midjourney does not.** The article does not cover audio tools. — [C2PA Viewer, updated 2026-02-27, opened](https://c2paviewer.com/articles/ai-tools-c2pa-support)
- Lyria output carries a SynthID audio watermark. — [Gemini API music generation, opened](https://ai.google.dev/gemini-api/docs/music-generation)
- ElevenLabs forbids removing its "watermarks, metadata, or other provenance signals". OpenAI requires users to "preserve provenance metadata, watermarks". — [ElevenLabs use policy](https://elevenlabs.io/use-policy); [OpenAI custom voices](https://developers.openai.com/api/docs/guides/custom-voices)

**Git LFS (GitHub)**
- Included quotas (bandwidth / storage): Free, Pro and Free-for-orgs get 10 GiB / 10 GiB. Team and Enterprise Cloud get 250 GiB / 250 GiB. Storage is billed hourly; bandwidth per GiB downloaded. Downloads by GitHub Actions count against the owner. Forks and pulls count against the parent owner. Source archives containing LFS objects count too. — [GitHub Docs: Git LFS billing, opened](https://docs.github.com/en/billing/concepts/product-billing/git-lfs)
- Overage rates: $0.07 per GiB-month storage and $0.0875 per GiB bandwidth. (search snippet, page not opened; from GitHub changelog and pricing calculator) — [GitHub changelog](https://github.blog/changelog/2024-06-03-new-enterprise-accounts-have-metered-billing-for-git-lfs/); [GitHub pricing calculator](https://github.com/pricing/calculator)
- The LFS budget defaults to $0 for accounts with no payment method. (search snippet, page not opened) — [GitHub Docs LFS billing](https://docs.github.com/billing/managing-billing-for-git-large-file-storage/about-billing-for-git-large-file-storage)
- Maximum LFS file size: 2 GB on Free/Pro, 4 GB on Team, 5 GB on Enterprise Cloud. LFS cannot be used with GitHub Pages or template repositories. You can choose whether archives include LFS objects. — [GitHub Docs: About Git LFS, opened](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-git-large-file-storage)

**Alternatives**
- DVC:
  - Data lives in a local cache and syncs to a "DVC remote" with `dvc push` / `dvc pull`. Remote config sits in `.dvc/config`, which is committed. Credentials go in `.dvc/config.local`, which is git-ignored.
  - Remotes: S3 and S3-compatible (MinIO), Azure, GCS, Google Drive, Aliyun OSS, SSH/SFTP, HDFS, HTTP, WebDAV, and local or NAS storage.
  - "DVC does not provide or recommend a specific storage service." — [DVC remote storage, opened](https://doc.dvc.org/user-guide/data-management/remote-storage)
- git-annex manages large files with git without storing their contents in git. It supports special remotes such as encrypted cloud and USB drives, and uses checksums. It is Free Software written in **Haskell**. — [git-annex home, opened](https://git-annex.branchable.com/)
- Xet:
  - Hugging Face's storage backend. Chunk-level deduplication; LFS-compatible pointer files plus `.gitattributes`. The protocol spec is open.
  - Client `xet-core` is "the Rust client for the Xet backend".
  - Git users install the `git-xet` extension (Windows via `winget install git-xet`), with Git and Git LFS as prerequisites.
  - 64-bit only. Uploads "only changed chunks". — [HF Xet index, opened](https://huggingface.co/docs/hub/xet/index); [Using Xet storage, opened](https://huggingface.co/docs/hub/xet/using-xet-storage)

**Reproducibility / model churn (facts)**
- Suno retired all previous models when v6 launched on 2026-09-09. — [Wikipedia: Suno](https://en.wikipedia.org/wiki/Suno_(platform))
- OpenAI's TTS models shut down 2027-01-06. — [OpenAI TTS guide](https://developers.openai.com/api/docs/guides/text-to-speech)
- Lyria: "Results can vary between identical calls"; model IDs carry "-preview". — [Gemini API music](https://ai.google.dev/gemini-api/docs/music-generation)
- ElevenLabs keeps archived Music v1 terms ("valid until 21 November 2025"), so terms are versioned by date. (search result title, page not opened) — [archived ElevenLabs Music v1 terms](https://elevenlabs.io/eleven-music-v1-terms-archived-nov-21-2025)

### Inferences
- (Judgment) Treat each generated binary as the source of truth and commit it. Regeneration from a prompt is not reproducible on hosted models: outputs vary per call, models get retired, and terms change. Pair every asset with a plain-text sidecar committed to normal git, recording:
  - provider and exact model ID;
  - API endpoint and request parameters (prompt, negative prompt, duration, seed if exposed, output format);
  - generation timestamp and request ID;
  - the licence or terms URL and its "last updated" date at generation time (ElevenLabs Music Terms 2026-10-09; Stability license);
  - plan tier at generation time, which matters for ElevenLabs Studio-Game rights;
  - a content hash of the output;
  - any consent record ID for cloned voices;
  - the agent or session that made the asset.
  Because terms are versioned and tier-dependent, the record should capture the rights state at generation time.
- (Judgment) C2PA is worth embedding for shipped images and audio in the supported formats. But OGG Vorbis/Opus, the usual game and web audio format, is not supported by c2pa-rs. For OGG, a `.c2pa` sidecar or the plain-text sidecar is the practical route. Signing needs a certificate; the trust and certificate details were not confirmed (see Gaps).
- (Judgment) For a solo or small project on GitHub Free, the 10 GiB free LFS bandwidth is the binding constraint: CI checkouts by Actions count against it. DVC with a cheap S3-compatible bucket, or git-annex, avoids GitHub's LFS billing but adds a dependency. Under the project's CLAUDE.md rule 4, that is a decision for the user. Xet is Rust and dedups, but its documented use is against the Hugging Face Hub; use with GitHub is not confirmed.
- (Judgment) Locally run open-weight models (Stable Audio 3 Small/Medium, sfxr-style synths) are the only paths where "same inputs, same output" is plausible, by pinning a weight-file hash plus the seed. Even then, bit-identical GPU output is not confirmed.

### Gaps
- c2patool command syntax, sidecar flag and signing-cert requirements: the c2patool README and docs pages returned 404 or empty to my fetcher.
- Exact C2PA embedding mechanism for WAV and MP3 (Appendix A was truncated), and the `trainedAlgorithmicMedia` / `compositeWithTrainedAlgorithmicMedia` digital-source-type values (not in the portion I read).
- Whether any audio generator (Lyria, ElevenLabs, Stability, Suno) embeds C2PA manifests in audio: no primary source found.
- DVC's Python requirement and pipeline lock files (`dvc.yaml` / `dvc.lock`): not on the page I opened. git-annex Windows support: not stated on its home page.
- Xet with non-Hugging Face git hosts, and Xet pricing.
- GitHub LFS overage rates come only from search snippets; the docs page I opened points to the calculator.

---

## 5. Steam's AI disclosure rules as they apply to audio and voice

### Takeaway
Steam's Content Survey requires disclosing **pre-generated** AI content (made during development, "ships with your game and is consumed by players", explicitly including "sound") and **live-generated** content (made while the game runs, which also requires describing guardrails). A January 2026 wording change excluded developer "efficiency" tools. AI music, SFX and voice lines shipped in a game are disclosable. Runtime TTS would be live-generated.

### Cited Findings
- The Steamworks Content Survey defines the categories:
  - Pre-Generated: "Any kind of content that ships with your game and is consumed by players" that is "created with the help of AI tools during development".
  - Live-Generated: "Any kind of content created with the help of AI tools while the game is running".
  - The section covers content "such as artwork, sound, narrative, localization, etc."
  - For Live-Generated content, "you'll need to tell us what kind of guardrails you're putting on your AI".
  - For Pre-Generated content, "you promise Valve that your game will not include illegal or infringing content".
  - "we don't want to ship Live-Generated AI Adult Only Sexual Content at this time."
  - The page carries no date. — [Steamworks Content Survey, opened](https://partner.steamgames.com/doc/gettingstarted/contentsurvey)
- January 2026 change: "Efficiency gains through the use of these tools is not the focus of this section. Instead, it is concerned with the use of AI in creating content that ships with your game, and is consumed by players." Developers must also describe AI use on the store page. — [GamingOnLinux, Jan 2026, opened](https://www.gamingonlinux.com/2026/01/valve-tweak-steam-ai-disclosure-form-for-developers-to-clarify-its-for-content-consumed-by-players/)
- I found no June 2026 policy change. June and October 2026 coverage concerns Tim Sweeney criticizing the policy, and Valve keeping it. (search snippets, pages not opened) — [VGC](https://videogameschronicle.com/news/epic-games-ceo-says-its-really-irresponsible-of-steam-to-make-studios-disclose-ai-use); [Notebookcheck](https://www.notebookcheck.net/Epic-CEO-Tim-Sweeney-lambasts-abhorrent-Steam-AI-Disclosure-Policy-claiming-labels-double-as-political-statement.1433682.0.html)

### Inferences
- (Judgment) The provenance sidecar from section 4 doubles as the evidence base for the Steam survey answer. An engine tool could aggregate all sidecars into a "pre-generated AI content" list (sound, music, voice, art) for the store disclosure.
- (Judgment) Runtime TTS or music generation (for example Lyria RealTime, or streamed TTS) would put a game in the live-generated category, which requires a guardrail description. OpenAI's policy would also require on-screen disclosure that the voice is AI.

### Gaps
- Voice is not named specifically on the Steamworks page (only "sound"). Whether Steam shows players a pre-generated vs live-generated filter is not confirmed.
