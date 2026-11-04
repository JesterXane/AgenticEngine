# Image and audio models for game assets: a sourced comparison

Written Nov 4, 2026, for open question 4 in `DECISIONS.md`. Nothing here is decided. The owner decides.

**How to read this.**
- Tags like [O1] point to the numbered list under "Sources". All pages were opened on Nov 4, 2026.
- "Not confirmed" means I could not find the fact on a page I opened.
- Anything marked **Judgment** is my opinion, not a sourced fact.
- This is not legal advice. Have a lawyer read the terms before the game is sold.

**Limits of this research.**
- I generated no images or audio, called no paid API and signed up for nothing. So I have **no first-hand evidence of quality**.
- Most pages were read through a fetch tool that summarises them. Terms and prices should be reread by a person before paying. The two Copyright Office PDFs I read as extracted text.
- OpenAI's terms, OpenAI's main pricing page and all of Midjourney's own pages refused the fetch (HTTP 403).
- Retro Diffusion's website returned only a title, so its terms are not confirmed.

## Short answer

1. **Nothing shows that any model reaches the Hollow Knight or Ori bar.** I found no independent test of game art. The comparison pages I opened are by vendors [V1, V2]. The one general leaderboard ranks general images, not game art, and its scores did not come through [V3]. Quality for each of the four styles is **not confirmed**. Only a test with the owner judging can settle it.
2. **Almost every service allows use in a sold game on a paid plan.** Free plans usually do not. The traps are smaller than that:
   - ElevenLabs Music has game revenue limits, and two of its own pages disagree [E5, E6].
   - Recraft and PixelLab bar training other models on their output [Rc4, P2].
3. **Steam and itch.io both want disclosure.** Neither bans AI content in the rules I read. itch.io warns against projects made "predominantly" by AI "with minimal human intervention" [IT1].
4. **Copyright depends on what a human does.** Prompts alone are not enough [C2]. Agent selection is not human selection (**Judgment**). The provenance log must record what the owner did, separately from what agents did.
5. **Judgment:** run a small paid test on the bar-test assets before choosing. Costs and the test are below.

## 1. Image options

Prices are per image in USD unless stated. "NC" means not confirmed on a page I opened.

### Hosted services and APIs

| Option | Style consistency | Alpha output | Tiling | Sprite sheets, frames | Price | Rate limits | Sold-game rights |
|---|---|---|---|---|---|---|---|
| **OpenAI GPT Image 2.5** (`sunburst`, `flare`) | Several reference images through edits. No seed mentioned. OpenAI warns it may not keep recurring characters consistent [O1] | Yes, native: `background: "transparent"` [O1] | NC | NC | Tokens: image output $30 per 1M, batch $15. Per-image cost NC [O2] | Images-per-minute values are only in the console. Tiers by spend [O4] | NC. Terms page refused the fetch |
| **Google Nano Banana** (2.1, 2, 2 Lite, Pro) | Up to 14 references. Pro: 6 object, 5 character, 3 style. 2.1 and 2: 10 object, 4 character. Seed not mentioned [G1] | NC. Not mentioned in the 200,000 of 237,303 characters I read [G1] | NC | NC | 2.1: $0.0336 (1K), $0.0504 (2K), $0.113 (4K). Pro: $0.134 (1K, 2K), $0.24 (4K). Batch 2.1: $0.0168 [G2] | Values are only in the console. Tiers by spend [G4] | Paid: Google claims no ownership, may give others similar output, no training on prompts [G3] |
| **Black Forest Labs FLUX 3 Image, FLUX.2** | FLUX 3: up to 10 references [B2]. FLUX.2 max, pro, flex: 8 by API. klein: 4. Colors by hex in the prompt [B3]. Fine-tuned endpoint in public beta [B1] | NC | NC | NC | Price cells blank on the docs [B1]. A press report says the Klein API starts at $0.009 per 1K image [B8] | HTTP 429 with no number [B7] | API "where commercial rights are included" [B5]. API terms not opened |
| **Scenario** (game-focused) | Trains your own LoRAs on FLUX.2, Qwen Image and Z-Image [Sc2]. Guidance on image count varies: 5 to 15, 50 at most [Sc2], or 10 to 30 for a style [Sc1] | By a background-removal step [Sc3] | NC | NC. Video generation exists [Sc3] | $15, $45 or $75 per month. Training from the $45 plan [Sc1]. About 2 to 15 compute units per image [Sc4] | NC | Paid plans: full commercial license [Sc1]. Assets assigned to you. May use self-serve content to improve models [Sc5] |
| **Retro Diffusion** (pixel art) | Up to 9 references on RD Pro. Seed gives approximately the same image. `input_palette` forces colors [R1] | Yes, `remove_bg` [R1] | Yes, `tile_x`, `tile_y`, plus tileset styles [R1] | Yes. 4 to 16 frames for walk, idle, jump, crouch, attack, destroy. 8-direction rotate. PNG sheet output [R1] | $0.03 to $0.18. Animations $0.07 to $0.25. Tilesets $0.10 [R1] | 429 with `Retry-After`, no general number [R1] | NC |
| **PixelLab** (pixel art) | Style reference on several endpoints. Seed not mentioned [P1] | Yes, on several endpoints [P1] | Tilesets: top-down, sidescroller, isometric [P1] | Yes. Up to 40 frames (beta), up to 256 px. 8-direction rotation [P1] | About $0.0079 to $0.15, estimates [P1] | NC | You own the copyright. Commercial allowed. No training other models without permission [P2] |
| **Recraft** (vector, design) | Reusable custom styles from reference images, $0.005 each [Rc1, Rc2] | Background removal, $0.01 [Rc1] | NC | NC | V4.1: $0.035 raster, $0.08 vector (SVG). Pro 2K: $0.21. Flash: $0.007 [Rc1] | NC | API: you own Assets. Recraft does not train on them. You may not train any AI on them; a breach ends the terms [Rc4]. Do not remove AI markings [Rc3] |
| **Ideogram** | Seed. Style references. 1 character reference [I4] | Yes, a transparent endpoint on Ideogram 3.0 [I5] | NC | NC | Official table did not load [I1]. A reseller read $0.03 to $0.10 for 4.5 on Oct 14, 2026 [I6] | 10 in-flight requests by default [I1] | No ownership claimed, commercial use allowed, no liability for it [I3]. Free plan images are public [I2] |
| **Midjourney** | NC | NC | NC | NC | NC | No official API, and automation barred, according to a rival vendor quoting terms effective May 27, 2026 [M1]. Midjourney's own pages refused the fetch | NC |

Not examined: Leonardo.ai, Layer.ai, Adobe Firefly, and Ludo as a product. Ludo's own guide claims sprite sheets and 8-direction sprites, unverified [V1].

### Run locally

These need a local GPU. Whether the owner's machine meets them is not confirmed.

| Option | What it offers | Hardware | License |
|---|---|---|---|
| **FLUX.2 [klein] 4B** | Open weights you can fine-tune. LoRA in about 1 to 3 hours on a consumer GPU [B5] | About 12 GB VRAM [B5] | Apache 2.0, commercial, no fees [B5] |
| **FLUX.2 [klein] 9B** | Larger | About 22 GB [B5] | Non-commercial locally; a license is needed [B5] |
| **FLUX 3 Image Klein** | Newer open weights. LoRA training with AI Toolkit; the guide's example uses 65 images [B4] | Training: at least 24 GB [B4]. Running: 8 GB claimed, not tied to a variant [B8] | FLUX Kommunity License [B4]. Free commercial use under $5M revenue, per a press report [B8]. License text not opened |
| **Stable Diffusion 3.5** | Described as the best LoRA ecosystem, by an untested guide [L3] | NC | Community License: commercial under $1M revenue, you own outputs [St1] |
| **LayerDiffuse** | Generates transparent layers. Base models not named on the page [L1] | NC | Apache 2.0 [L1] |
| **Qwen-Image-Layered** | Splits one image into RGBA layers. Weak at text-to-layers [L2] | NC | Apache 2.0 [L2] |

### For 3D-rendered sprites

Image models do not make these directly. **Judgment:** make a mesh, then render it in the engine's own lights.

| Option | What it offers | License |
|---|---|---|
| **Meshy** (hosted) | 10 to 25 credits per image-to-3D or text-to-3D. Rigging at 0 credits. API costs and limits not read [D1] | Paid: private license, you own output. Free: CC BY 4.0 [D1] |
| **TRELLIS.2** (local) | PBR materials, GLB output. At least 24 GB VRAM [D2] | MIT, code and weights [D2] |
| **Hunyuan3D 2.1** (local) | Shape and PBR texture. About 29 GB for both [D3] | License text not shown on the page [D3]. A guide says it excludes the EU, UK and South Korea, which matters for sales there; not confirmed [L3] |

Tripo: only search snippets, not confirmed.

### Limits worth knowing

- **Seeds do not guarantee a repeat.** Only Retro Diffusion and Ideogram documented a seed on the pages I read, and Retro Diffusion says "approximately" [R1, I4].
- **Older models get shut down.** OpenAI ended `gpt-image-1` on Oct 23, 2026 and ends `gpt-image-1.5` and `gpt-image-1-mini` on Dec 1, 2026 [O3]. Google ends Nano Banana (2.5) on Mar 15, 2027 [G2].
- **Hosted outputs can carry marks.** All Google images carry SynthID [G1].

## 2. Audio options

| Option | What it makes | Consistency, control | Stems | Loops | Format | Price | Rate limits | Sold-game rights |
|---|---|---|---|---|---|---|---|---|
| **ElevenLabs Sound Effects** (v2, v3) | SFX, 0.5 to 30 s [E1] | `prompt_influence` [E1]. Seed NC | n/a | **Yes, `loop: true`** [E1] | WAV or PCM at 44.1 kHz need Pro or above [E1] | $0.12 per minute by API; the FAQ also says per generation [E3]. About 200 credits each [E2] | NC | Paid: commercial [E7]. Described as royalty-free [E3] |
| **ElevenLabs Music** (`music_v2_5`) | Vocal or instrumental, 3 s to 5 min. Composition plans. Inpaint one section [E4] | Fine-tune $1.50 [E3]. Seed NC | **Yes, a separation API** [E8] | NC | MP3, WAV [E4] | $0.15 per minute [E3] | NC | Pages disagree. See below [E5, E6] |
| **Stable Audio 3.0 Large** (API) | Music or SFX, up to about 6 min. Audio-to-audio, inpaint, continuation [St3] | Tags such as `TrackType: SFX` [St3] | NC | NC | NC | $0.08 per generation [St2] | 150 requests per 10 s [St4] | Commercial allowed if no infringement [St4]. Terms not opened |
| **Stable Audio 3 Small SFX, Small, Medium** (local) | Open weights, Medium about 2B parameters, inpaint [St5, St6] | Fine-tunes allowed under the license [St1] | NC | NC | 44.1 kHz NC | Free to run | Local | Community License under $1M revenue, you own outputs [St1]. Encoder under Gemma terms [St6] |
| **Google Lyria 3.5, 3 Clip** | Songs of "a couple of minutes", or 30 s clips [G5] | Prompt only. Seed NC [G5] | NC | Clips suggested for loops; no control documented [G5] | MP3. WAV stated for 3.5, with no value shown [G5] | $0.08, $0.04 [G2] | NC | Google claims no ownership [G3]. Music page has no game note [G5] |
| **Suno** | Songs, covers, mashups by REST API, plus an MCP beta [Su2, Su3] | NC | NC | NC | NC | NC [Su2] | NC | Pro or Premier only. Commercial use only for permitted downloads, capped by tier. Remixes not commercial. Terms never mention games. Effective Sep 3, 2026 [Su1] |
| **SOUNDRAW API** | Tracks and stems from genre and mood [Sr1] | NC | Advertised, no detail [Sr1] | NC | NC | $29.99 per month for 100 songs. $300 for 1,000, six-month minimum [Sr1] | NC | "Safe for Commercial Use". Ownership not stated; license not opened [Sr1] |
| **ACE-Step 1.5** (local) | Music. Repaint, stem separation, LoRA on 8 songs in 1 hour on a 3090 [A1] | LoRA [A1] | Yes [A1] | NC | NC | Free to run. Under 4 GB VRAM claimed [A1] | Local | Code MIT. Weights license not stated on the repo [A1]; the Hugging Face page refused the fetch (401). A guide says MIT [L3]. Output rights not addressed [A1] |
| **Magenta RealTime 2** (local) | Real-time music. Streaming needs Apple Silicon [Mg1] | Fine-tuning planned [Mg1] | NC | Not mentioned [Mg1] | NC | Free to run | Local | Code Apache 2.0. Weights license not on the repo page [Mg1] |

**Not usable now:**
- **Udio:** no export, per a page by a promotion company dated April 26, 2026 [U1].
- **MiniMax music:** closed to new users since Aug 20, 2026 [Mm1].

**Loops.** Only ElevenLabs Sound Effects documented a loop setting. I found no music model with one. **Judgment:** plan on making seamless music loops as a post step: inpaint the seam, then verify in a test.

### The ElevenLabs Music conflict

- Its API page says "Music requires an additional license for advertising, film, TV, games, and enterprise distribution" [E6].
- Its Music Terms (Oct 9, 2026) are more specific. Free through Business allow all commercial use "except film, TV, radio, and Studio Games" [E5].
- An **Indie Game** is not a Studio Game. It must have under $500,000 lifetime revenue, from a developer with under $1,000,000 game revenue in its last financial year [E5].
- If a game stops qualifying, you have 60 days to get a plan that permits it, which the terms' table shows as Enterprise Music. Copies distributed before the end of that period may keep the music [E5].
- Free, Starter, Creator and Pro are "For Individual Use Only". Streaming distribution needs Creator or above. Free needs attribution [E5].
- You may not use output to build a Music Library for third parties [E5]. Prompts may not name artists, songs or labels [E5].

**Judgment:** the dated terms likely control. Get written confirmation from ElevenLabs before relying on them.

## 3. Commercial terms: what catches people out

The tables hold the per-service facts. These points cut across them.

- **Free plans.** Commercial use is barred on free plans at Recraft [Rc3], Scenario [Sc1], ElevenLabs [E7] and Suno [Su1]. Recraft owns free-tier output [Rc3].
- **No-train clauses.** Recraft [Rc4] and PixelLab [P2] bar training other models on outputs without permission. **Judgment:** this breaks a tempting loop, training a LoRA on your best keepers. Log the source of every image in a training set.
- **Training on your unreleased art.** Scenario may use self-serve content to improve its models [Sc5]. ElevenLabs has an opt-out setting [E7]. Recraft does not train on API assets [Rc4]. Google does not on paid services, but may review free-tier content [G3].
- **Others can get similar output.** Google [G3], Ideogram [I3] and ElevenLabs [E7] say so. Scenario makes no promise of uniqueness [Sc5].
- **Clearance is yours.** Recraft [Rc3], Scenario [Sc5], ElevenLabs [E5] and Ideogram [I3] put this on the user.
- **Revenue limits.** ElevenLabs Music: above. Stability: $1M [St1]. FLUX 3 Klein: $5M, per a press report [B8]. FLUX.2 klein 4B: none stated [B5].

## 4. Store rules

**Steam** [ST1, page undated; the form changed Jan 16, 2026, per ST2]:
- The section covers AI "in creating content that ships with your game, and is consumed by players". "Efficiency gains through the use of these tools is not the focus of this section."
- **Pre-generated:** "created with the help of AI tools during development". You promise no "illegal or infringing content", and that the game matches its marketing. Valve reviews the output like any other content.
- **Live-generated:** content made while the game runs. Same rules, plus you state your guardrails.
- You must describe the implementation in detail. Examples listed are artwork, sound, narrative and localization [ST3].
- Disclosure also covers store-page marketing assets [ST2]. Press reports a statement of AI use shown on the store page [ST3]. Valve's page says only that answers help customers understand the content [ST1].
- I found no stated penalty on Valve's page.

**itch.io** [IT1, page undated, © 2026]:
- "Avoid uploading excessive amounts of automatically generated or AI-generated content."
- Projects "predominantly created by algorithms or AI with minimal human intervention" are an example of excessive content.
- AI use should be stated in the description and should add "substantial value".
- Tag projects with generative AI through the AI Disclosure section. They appear on the AI Assisted browse page.
- Self-contained algorithms without external large datasets need no disclosure. Traditional game AI needs none.
- Strict enforcement names "all game asset, soundtrack, physical game, comic, and book pages". Failure "may result in delisting".
- The form offers sub-types: Graphics, Sound, Text & Dialog, Code. Answering no adds a No AI tag [IT2, about a year old].

**Judgments:**
- Disclose on both stores from the first build. The provenance log can generate the text.
- Do not use live generation in the first game. It adds a guardrails duty and breaks replay assumptions.
- Whether agent-written game code needs disclosure is **not confirmed** for either store. Steam's text points away from it. itch.io has a Code sub-type, so tick it.
- Purely code-drawn assets may fall under itch.io's "self-contained algorithms" exemption. Agents wrote that code, though, so treat that as unsettled.
- itch.io's "minimal human intervention" line is the real risk for an AI-built game. The store page should show the owner's direction honestly.

## 5. Copyright (U.S., not legal advice)

**Copyright Office, Part 2: Copyrightability, Jan 29, 2025** [C1, C2]:
- "Copyright does not extend to purely AI-generated material, or material where there is insufficient human control over the expressive elements."
- "Based on the functioning of current generally available technology, prompts do not alone provide sufficient control."
- Using AI "to assist rather than stand in for human creativity does not affect" protection.
- Humans keep copyright in their work "perceptible in AI-generated outputs", and in "creative selection, coordination, or arrangement" or "creative modifications".
- It is decided "case-by-case".
- A larger human work stays protected. "A film that includes AI-generated special effects or background artwork is copyrightable, even if the AI effects and artwork separately are not."
- Selecting and arranging only two or three elements is generally not enough.

**Registration Guidance, Mar 16, 2023** [C3]: applicants must disclose AI content, and AI content "more than de minimis" should be excluded from the claim.

**Courts** [C4, March 2026]: the Supreme Court denied review in *Thaler v. Perlmutter* on Mar 2, 2026, so the human-authorship ruling stands. No bright line exists for how much contribution is enough. *Allen v. Perlmutter*, over a work made with more than 600 prompts, was pending then. Its status today is not confirmed.

**Judgments:**
- A raw generated sprite likely has weak or no protection alone. Others could likely copy it. The whole game, as a human-directed arrangement, is on firmer ground, but only if a human actually directs it.
- **Agents do not count as authors.** An agent or critic rejecting variants is not human selection. The log must keep them apart.
- The strongest contributions are the owner's own sketches used as image input, owner paintovers, and owner edits to music in an audio editor. Those stay perceptible.
- AI-written code raises the same question. Not researched here.

## 6. Storage, versioning and palette (all **Judgment**, except cited facts)

**Facts about this repo.** It has no Git remote. `.gitattributes` has no LFS filters. `.git` is 24 MB and `assets` is 704 KB. Git LFS 3.7.1 is installed on this machine.

**Facts about the tools.**
- GitHub LFS: 10 GiB storage and bandwidth included on Free and Pro, 2 GB file limit [GH1, GH2]. Extra is $0.07 per GiB storage and $0.0875 per GiB transfer, labelled future metered rates [GH4]. Storage counts all LFS objects tied to the repo [GH3].
- DVC keeps metafiles in Git and data in S3, SFTP and others [DVC].
- Epic's Lore is MIT and handles chunked binaries, but says it is "pre-1.0" and formats may change [Lore].

**Recommendation.**
1. **Shipped masters go in Git LFS.** It is the simplest option, keeps assets and code in one commit, and is already installed. Adding it still needs owner approval under `CLAUDE.md` rule 4.
2. **Rejected variants stay out of Git.** Keep them in a content-addressed folder or bucket, named by SHA-256, with a Git-tracked manifest. Cost is not the main reason. Rough estimate: 7,000 kept files at an assumed 2 MB is 14 GB, and ten rejects each is 140 GB more, about $10 a month. The reasons are that rejects clutter every agent's tree, and LFS objects are awkward to purge.
3. **Never regenerate at build time.** The bytes are the asset. Models are shut down and seeds are not reliable. Download results at once, since some links expire [I5].
4. **Keep masters lossless and bake from them.** PNG and WAV go in; the build makes KTX2 and compressed audio. KTX2 packing already exists in the repo.
5. **LoRAs and weights stay out of the repo.** A FLUX 3 Klein LoRA is about 161 MB [B4]. Record the hash and license, and store the file in the bucket.
6. **Do not adopt Lore yet.** It is pre-1.0. Look again at 1.0.

**Provenance log** (in line with `SPEC.md`). One small text file beside each asset, in Git:
- Output SHA-256, and hashes of inputs and references.
- The brief, model and exact version, endpoint, seed and parameters.
- **The plan and terms version at generation time.** Rights depend on them, and terms change.
- The date and cost.
- Critic results, marked as agent actions.
- Human actions, kept separate: who selected, what they changed, and before and after hashes.
- A store disclosure category.

A check should fail if a shipped asset has no log. A prompt check should fail on any named game or living artist, to keep the "original work only" rule. Reference images need the same check: reference games must not be used as style references or training data.

**Palette rule: yes, but different per style.**

| Style | Rule | Why |
|---|---|---|
| Pixel art | **Hard.** Every opaque pixel must be in the style bible's palette. Alpha is 0 or 255. | Exact checks work. Retro Diffusion can force a palette at generation [R1]. |
| Vector or ink | **Hard for fills.** Antialiased edges get a tolerance. | Mostly code assets; colors are data already. |
| Hand-painted | **Soft, measured, never quantized.** Share of pixels within a set distance of the area's color script in a perceptual space (OKLab, say), plus value range and saturation limits. | Quantizing soft paint would band gradients, and that soft paint is the point of this style. |
| 3D-rendered | **Hard-ish on albedo textures, soft on the render** under a fixed reference light. | The engine's lighting legitimately moves final colors. |

Check the master, before engine lighting. Set thresholds from the owner's approved test results rather than guessing. An owner override is allowed and logged. Add one nearby critic for alpha edges, because background removal can leave halos.

## 7. Recommendations (all **Judgment**)

**First, run a paid test.** Use the `SPEC.md` bar-test assets: a hero, an enemy, a large creature, plus one environment tile and one parallax layer. Make about 20 variants of each per service. The owner scores them blind. Include consistency across the set, not only the best image.

Rough test cost at listed prices: about **$200 to $250**, including one month each of Scenario Pro ($45) and ElevenLabs Pro ($99). The OpenAI and FLUX shares are guesses, since per-image prices are not confirmed. The owner must create the accounts; agents must not.

Rough production cost: 2,000 kept images at ten variants each is 20,000 images, or about $600 to $2,700 hosted at $0.03 to $0.134. Local generation lowers that but requires the GPU.

**What to test, per style:**

| Style | First choice to test | Second | Why |
|---|---|---|---|
| Pixel art | Retro Diffusion | PixelLab | Retro Diffusion documents palette forcing, tiling and animation in one API. **Read its terms first**; if they fail, PixelLab's are clear. |
| Hand-painted | A trained LoRA: FLUX.2 klein 4B locally if the GPU allows, else Scenario | Nano Banana Pro or 2.1 and GPT Image 2.5 with references, for key art | Consistency over thousands of assets likely needs a trained style. The 4B license states no revenue limit. GPT Image 2.5 documents native alpha across its current models; Ideogram documents it only on 3.0. |
| Vector or ink | Code assets | Recraft `_vector` | Meat Grinder's look was made this way (`SPEC.md`). Recraft is the only service here that documents SVG output. |
| 3D-rendered | Meshy paid, or TRELLIS.2 with 24 GB | | Render in the engine so lighting is ours. Mesh quality is not confirmed. |

| Sound | First choice to test | Second | Why |
|---|---|---|---|
| SFX | ElevenLabs Pro | Stable Audio 3 Small SFX | Documented loop setting and WAV. The local model suits cheap variations. Code synthesis stays allowed. |
| Music | ElevenLabs Music, once the conflict is settled in writing | Stable Audio 3 Large | Stems, inpainting, composition plans. Stability's terms are simpler but stems are not confirmed. Have the owner edit cues in an audio editor. |

**Skip for now:** Midjourney (no API, per [M1]), Udio, MiniMax. Suno has an API page, but its terms never mention games and its prices are not stated.

**Do not expect one tool to do it all.** The art bar came from "hand-made art in volume" in the reference games (`SPEC.md`). Budget owner time on the paintover and selection of hero assets. That raises quality and strengthens copyright at once.

## 8. Choices the owner has to make

1. **Test.** Approve about $250 and create the accounts? Or skip it and pick from the tables?
2. **Local or hosted.** Which GPU is available for generation? Thresholds: 12 GB for klein 4B, 22 GB for 9B, 24 GB for FLUX 3 LoRA training and TRELLIS.2, 29 GB for Hunyuan3D.
3. **First style.** All four must reach the bar. Which one does the first metroidvania use? That sets which tools matter first.
4. **Reference art.** Where does the training set come from: owner sketches, a commissioned artist, or generated images chosen by the owner? Generated sets must avoid the no-train clauses.
5. **Human contribution floor.** How much will the owner personally select and modify? Is thin protection acceptable for background assets if hero assets get real paintover?
6. **Seller.** Individual or company? ElevenLabs' cheaper plans are "For Individual Use Only" [E5], and revenue limits count the entity [E5, St1].
7. **ElevenLabs Music.** Ask for written confirmation on games? Accept the $500,000 and $1,000,000 limits?
8. **Storage.** Approve Git LFS under rule 4, choose a Git host (none exists today), and choose a place for rejects.
9. **Palette rule.** Accept the per-style table? Thresholds would follow the test.
10. **Disclosure.** Agree to disclose on both stores from the first build, and tick itch.io's Code type? Exclude live generation from the first game?
11. **Legal review.** Have a lawyer read the chosen terms before launch?

When answered, record the decisions in `DECISIONS.md` with the date (question 4) and update the "Open" line in `SPEC.md`.

## 9. Could not confirm

- Whether any model reaches the quality bar, in any of the four styles.
- OpenAI's terms and its per-image prices. Terms and main pricing pages refused the fetch; token prices came from the developer docs [O2].
- Retro Diffusion's commercial terms.
- FLUX per-image prices, its API terms, and the FLUX Kommunity License text.
- Midjourney's terms and API status from its own pages; [M1] is a rival vendor.
- Image-per-minute limits for OpenAI and Google, and limits for most others.
- Alpha output for Nano Banana and FLUX. Tiling outside the pixel-art tools.
- Seeds at OpenAI, Google, FLUX and Scenario.
- Stable Audio stems and loops. Music loop settings anywhere.
- ACE-Step weights license and output rights. The Scenario, Stability, Soundraw and Tripo details marked NC.
- Whether agent-written code needs store disclosure.
- *Allen v. Perlmutter*'s status after March 2026.

## Sources

All opened Nov 4, 2026. "No date" means the page shows none.

**OpenAI**
- [O1] https://developers.openai.com/api/docs/guides/image-generation (no date)
- [O2] https://developers.openai.com/api/docs/pricing (no date)
- [O3] https://developers.openai.com/api/docs/deprecations (entries dated as cited)
- [O4] https://developers.openai.com/api/docs/guides/rate-limits (no date)

**Google**
- [G1] https://aistudio.google.com/docs/image-generation (no date)
- [G2] https://aistudio.google.com/docs/pricing (date not read)
- [G3] https://aistudio.google.com/docs/terms (effective Mar 23, 2026)
- [G4] https://aistudio.google.com/docs/rate-limits (no date)
- [G5] https://aistudio.google.com/docs/music-generation (no date; API revision 2026-05-20)

**Black Forest Labs**
- [B1] https://docs.bfl.ai/quick_start/pricing and https://docs.bfl.ml/quick_start/pricing.md (no date)
- [B2] https://docs.bfl.ml/flux_3/flux3_image_overview.md (no date)
- [B3] https://docs.bfl.ml/flux_2/flux2_overview.md (no date)
- [B4] https://docs.bfl.ml/flux_3/flux3_image_klein_lora_guide.md (no date)
- [B5] https://help.bfl.ai/articles/7108141705-can-i-run-or-fine-tune-flux-2-klein-locally ("updated 4 months ago")
- [B7] https://docs.bfl.ml/api_integration/errors.md (no date)
- [B8] https://venturebeat.com/ai/black-forest-labs-opens-flux-3-image-klein-weights-with-free-commercial-use-limited-to-smaller-businesses (Oct 15, 2026)
- Also opened: https://bfl.ai/licensing (©2026) and https://bfl.ai/pricing (no date). Neither gave per-model prices.

**Scenario**
- [Sc1] https://www.scenario.com/pricing (©2026)
- [Sc2] https://docs.scenario.com/get-started/training/training-models (no date)
- [Sc3] https://docs.scenario.com/ (no date)
- [Sc4] https://help.scenario.com/articles/7934059476-api-usage-and-credits-compute-units ("updated 26 days ago")
- [Sc5] https://www.scenario.com/terms-and-conditions (updated Jul 16, 2026)

**Pixel art**
- [R1] https://github.com/retro-diffusion/api-examples (no date)
- [P1] https://www.pixellab.ai/pixellab-api (©2026)
- [P2] https://www.pixellab.ai/termsofservice (updated Oct 30, 2026)

**Recraft**
- [Rc1] https://www.recraft.ai/docs/api-reference/pricing (no date)
- [Rc2] https://www.recraft.ai/docs/api-reference/getting-started (no date)
- [Rc3] https://www.recraft.ai/terms (Oct 21, 2026)
- [Rc4] https://www.recraft.ai/legal/developer-terms (Oct 20, 2026)

**Ideogram**
- [I1] http://ideogram.ai/pricing/?pricing_tab=api (©2026)
- [I2] https://docs.ideogram.ai/plans-and-pricing/available-plans (verified Oct 15, 2026)
- [I3] https://ideogram.ai/legal/tos (revised Aug 14, 2024)
- [I4] https://developer.ideogram.ai/api-reference/api-reference/generate-v3 (no date)
- [I5] https://developer.ideogram.ai/api-reference/api-reference/generate-transparent-v3 (no date)
- [I6] https://www.wireflow.ai/blog/ideogram-api-pricing (Oct 14, 2026; a reseller)

**Midjourney**
- [M1] https://unifically.com/blogs/midjourney-api (Aug 18, 2026, updated Oct 12, 2026; a rival vendor)

**Stability**
- [St1] https://stability.ai/license (©2026)
- [St2] https://docs.stability.ai/pricing (no date)
- [St3] https://docs.stability.ai/stable-audio.md (no date)
- [St4] https://docs.stability.ai/faq.md (no date)
- [St5] https://huggingface.co/stabilityai/stable-audio-3-small-sfx (collection updated May 20; year inferred as 2026)
- [St6] https://huggingface.co/stabilityai/stable-audio-3-medium (same)

**Other local models and comparisons**
- [L1] https://github.com/lllyasviel/LayerDiffuse (no date)
- [L2] https://github.com/QwenLM/Qwen-Image-Layered (weights Dec 19, 2025)
- [L3] https://app.cinevva.com/guides/frontier-gen-ai-models (Sept 2026; no test method given)
- [V1] https://ludo.ai/compare/best-ai-image-generators-for-game-art (Nov 2026; by Ludo, which ranks itself first)
- [V2] https://agentbrush.dev/blog/best-image-generation-mcp-servers (no date; ranks itself first)
- [V3] https://artificialanalysis.ai/text-to-image (©2026)

**3D**
- [D1] https://docs.meshy.ai/pricing (©2026)
- [D2] https://github.com/microsoft/TRELLIS.2 (no date)
- [D3] https://github.com/Tencent-Hunyuan/Hunyuan3D-2.1 (latest news Jul 26, 2025)

**ElevenLabs**
- [E1] https://elevenlabs.io/docs/api-reference/text-to-sound-effects/convert (no date)
- [E2] https://elevenlabs.io/pricing (no date)
- [E3] https://elevenlabs.io/pricing/api (no date)
- [E4] https://elevenlabs.io/docs/overview/capabilities/music (no date)
- [E5] https://elevenlabs.io/music-terms (Oct 9, 2026)
- [E6] https://elevenlabs.io/api (note undated)
- [E7] https://elevenlabs.io/terms-of-use (Oct 9, 2026)
- [E8] https://elevenlabs.io/docs/api-reference/music/separate-stems (no date)

**Other audio**
- [Su1] https://suno.com/terms (revised Aug 10, 2026; effective Sep 3, 2026)
- [Su2] https://platform.suno.com/ (©2026)
- [Su3] https://help.suno.com/en/articles/14486145 (no date)
- [U1] https://dynamoi.com/learn/ai-music-distribution/is-udio-music-still-downloadable (Apr 26, 2026; a promotion company)
- [Mm1] https://platform.minimax.io/docs/guides/pricing-paygo (notice dated Aug 20, 2026)
- [Sr1] https://soundraw.io/api (Nov 2, 2026)
- [A1] https://github.com/ace-step/ACE-Step-1.5 (latest news Apr 2, 2026)
- [Mg1] https://github.com/magenta/magenta-realtime (©2026)

**Stores**
- [ST1] https://partner.steamgames.com/doc/gettingstarted/contentsurvey (no date)
- [ST2] https://gamedeveloper.com/business/valve-tweaks-and-clarifies-ai-disclosure-rules-for-steam (Jan 16, 2026)
- [ST3] https://gamingonlinux.com/2026/01/valve-tweak-steam-ai-disclosure-form-for-developers-to-clarify-its-for-content-consumed-by-players (Jan 17, 2026, updated Jan 18)
- [IT1] https://itch.io/docs/creators/quality-guidelines (©2026)
- [IT2] https://itch.io/post/11412333 ("1 year ago")

**Copyright**
- [C1] https://www.copyright.gov/ai/ (lists reports with dates)
- [C2] https://www.copyright.gov/ai/Copyright-and-Artificial-Intelligence-Part-2-Copyrightability-Report.pdf (Jan 29, 2025 per C1)
- [C3] https://www.copyright.gov/ai/ai_policy_guidance.pdf (Mar 16, 2023)
- [C4] https://www.mayerbrown.com/en/insights/publications/2026/03/supreme-court-denies-review-in-ai-authorship-case (March 2026)

**Storage**
- [GH1] https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-git-large-file-storage (no date)
- [GH2] https://docs.github.com/en/billing/concepts/product-billing/git-lfs (no date)
- [GH3] https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-storage-and-bandwidth-usage (no date)
- [GH4] https://github.com/pricing/calculator?feature=lfs (no date)
- [DVC] https://doc.dvc.org/use-cases/versioning-data-and-models (no date)
- [Lore] https://github.com/EpicGames/lore (©2026)
