# Image generation models and services for painted 2D game art (agent-driven pipeline)

Research date: 2026-10-30. All pages below were opened on that date unless marked otherwise. Quality reference (Hollow Knight, Ori) defines a bar only; nothing here proposes copying any game's art. "Judgment" marks my own opinion. Several official pages (openai.com terms, midjourney docs, Adobe Firefly API docs, Krea API) blocked automated fetches or rendered prices client-side; those items are listed under Gaps rather than filled in from memory.

## Q1. Which models/services are usable from an automated pipeline, and what do they offer (API, price, resolution, references, fine-tuning, alpha, inpainting, consistency, batch)?

### Takeaway
The hosted APIs with the most pipeline-relevant features as of Oct 2026 are OpenAI GPT Image 2.5 (native transparent PNG/WebP output, multi-image reference editing, masks, batch at half price), Google's Gemini image models (Nano Banana family; Imagen is being retired), BFL FLUX (FLUX 3 / FLUX.2, with a hosted fine-tuned LoRA endpoint in beta), Recraft (cheap API with style-from-reference and background removal) and Stability (per-call style guide/transfer/structure/sketch controls). Midjourney still has no official API, and its terms reportedly prohibit automation. For style consistency the strongest lever is owning a fine-tune: open weights with commercial-friendly licenses (FLUX.2 [klein] 4B Apache-2.0, Qwen-Image Apache-2.0, HiDream-I1 MIT, SD 3.5 Community License under $1M revenue) or a hosted trainer (Scenario, BFL fine-tuned endpoints, Firefly Custom Models).

### Cited Findings

**OpenAI (GPT Image)**
- Current models are `gpt-image-2.5-sunburst` ("editing precision matters most") and `gpt-image-2.5-flare` ("fast, high-quality everyday image generation"). The guide recommends them for new integrations. `gpt-image-1` was shut down on 2026-10-23. — [OpenAI image generation guide](https://developers.openai.com/api/docs/guides/image-generation)
- Sizes: custom WxH, both edges multiples of 16, max edge 3840 px, aspect ratio between 1:3 and 3:1, 655,360 to 8,294,400 total pixels. Sizes above 2560x1440 are "experimental". — [OpenAI guide](https://developers.openai.com/api/docs/guides/image-generation)
- Transparency: page text reads "For transparent backgrounds with either model, set `background: "transparent"` and use `output_format: "png"` or `"webp"`." I confirmed this string in the raw page HTML. — [OpenAI guide](https://developers.openai.com/api/docs/guides/image-generation)
- The API generates from multiple reference images (the example uses 4; no maximum stated). Masked inpainting is supported, but masking is prompt-guided and the model "may not follow its exact shape with complete precision". Quality levels run `low` to `max` on 2.5 (2.5 adds `xhigh` and `max`). — [OpenAI guide](https://developers.openai.com/api/docs/guides/image-generation)
- OpenAI's own stated limitation: the model "may occasionally struggle to maintain visual consistency for recurring characters or brand elements across multiple generations." Complex prompts can take up to 2 minutes. — [OpenAI guide](https://developers.openai.com/api/docs/guides/image-generation)
- For gpt-image-2, `input_fidelity` must be omitted: every image input is processed at high fidelity, so reference-heavy edits use more input tokens. — [OpenAI guide](https://developers.openai.com/api/docs/guides/image-generation)
- Pricing per 1M tokens (standard / batch):
  - gpt-image-2.5-sunburst, gpt-image-2.5-flare and gpt-image-2 each cost text in $5 / $2.50, image in $8 / $4, image out $30 / $15.
  - gpt-image-1.5 costs image out $32 / $16.
  - gpt-image-1-mini costs image out $8 / $4.

  — [OpenAI pricing](https://developers.openai.com/api/docs/pricing)
- Per-image output cost for GPT Image 2 at 1024x1024 is $0.006 (low), $0.053 (medium) and $0.211 (high). At 1024x1536 or 1536x1024 it is $0.005, $0.041 and $0.165. The page gives no per-image table for 2.5; it points to a calculator. — [OpenAI guide](https://developers.openai.com/api/docs/guides/image-generation)
- OpenAI offers no customer fine-tuning or LoRA for image models. Not confirmed; I saw no mention of it on the pages I opened.

**Google (Gemini image / "Nano Banana"; Imagen)**
- Gemini API per-image prices, standard / batch (page updated 2026-10-30):
  - Nano Banana 2.1 (`gemini-nano-banana-2.1`): 1K $0.0336 / $0.0168, 2K $0.0504 / $0.0252, 4K $0.113 / $0.0567.
  - Gemini 3.1 Flash Image (`gemini-3.1-flash-image`): 1K $0.067, 2K $0.101, 4K $0.151, with batch at about half.
  - Gemini 3 Pro Image ("Nano Banana Pro"): 1K or 2K $0.134, 4K $0.24, with batch at half.
  - Gemini 2.5 Flash Image: $0.039. It shuts down on 2027-03-15.
  - No free tier for image models.

  — [Gemini API pricing](https://ai.google.dev/gemini-api/docs/pricing)
- Vertex AI image docs call Gemini Image the default recommendation. Imagen 3 and Imagen 4 endpoint IDs are listed as discontinued, with migration recommended before 2026-06-30. Vertex lists mask-based inpaint/outpaint, background replacement, subject/style/controlled/instruct customization and upscaling. The docs don't mention transparent output. — [Vertex AI image overview](https://docs.cloud.google.com/vertex-ai/generative-ai/docs/image/overview)

**Black Forest Labs (FLUX)**
- The hosted API lists FLUX 3 Image, FLUX 3 Image Klein, FLUX.2 [klein] 4B/9B, [pro], [max] ("highest quality, grounding search") and [flex] ("fine-grained control, typography"), plus FLUX.1 Kontext [pro]/[max], FLUX1.1 [pro]/Ultra/Raw and Fill [pro]. 1 credit = $0.01. FLUX 3 is billed per image by tier: 768sq, 1k (~1 MP), 1.5k (~2 MP), 2k (~4 MP), 4k (~16 MP). FLUX.2 is billed per megapixel. Page modified 2026-10-28. — [BFL pricing docs](https://docs.bfl.ai/quick_start/pricing)
- Per-model dollar prices are loaded client-side and were not visible. The BFL calculator showed "$0.048 / image" at default settings, without naming the model. — [bfl.ai/pricing](https://bfl.ai/pricing)
- "Fine-tuned Endpoints (Public Beta)": `flux-2-klein-9b-kv-finetuned` is billed at the same rate as `flux-2-klein-9b`, with a linked "LoRA inference guide". The page warns pricing may change after the beta. — [BFL pricing docs](https://docs.bfl.ai/quick_start/pricing)
- FLUX.2 [dev] is "Local only… Open weights, non-commercial (no hosted API)". — [BFL pricing docs](https://docs.bfl.ai/quick_start/pricing)
- Self-hosted license tiers are Builder, Platform, Professional, Enterprise and Synthetic Data. Each includes "Fine-tuning & LoRA rights" (Enterprise lists "API + Weights combo pricing" instead). No prices are shown. — [bfl.ai/pricing](https://bfl.ai/pricing)
- FLUX.2 [dev] supports single- and multi-reference editing and "needs no finetuning for character, object, or style reference" (the vendor's claim). — [HF FLUX.2-dev](https://huggingface.co/black-forest-labs/FLUX.2-dev)
- FLUX.2 [klein] 4B: Apache-2.0, open weights usable commercially, ~13 GB VRAM (RTX 3090/4070 class). It handles text-to-image and multi-reference editing in one model and is distilled for speed. The 9B variant has a non-commercial license. — [HF FLUX.2-klein-4B](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B)

**Midjourney**
- No official public API as of Aug 2026; access is via the web app and Discord. The current model is reported as V8.2 (2026-07-24). The source is a vendor selling competing APIs, so treat it as unverified. — [Unifically blog](https://unifically.com/blogs/midjourney-api)
- The Terms reportedly prohibit automated tools to access or generate Assets, and the Community Guidelines reportedly bar unauthorized API or third-party apps. These come from a third-party compliance tracker; Midjourney's own pages returned 403. — [ConductAtlas ToS provision](https://conductatlas.com/platform/midjourney/midjourney-terms-of-service/prohibition-on-competitive-use-reverse-engineering-and-automated-access/); [ConductAtlas guidelines](https://conductatlas.com/platform/midjourney/midjourney-community-guidelines/provision/CA-P-060175/no-unauthorized-api-or-third-party-apps/)

**Stability AI**
- API prices (1 credit = $0.01; the page has no date):
  - Generation: Stable Image Ultra $0.08, Core $0.03, SD 3.5 Large $0.065, Large Turbo $0.04, Medium $0.035, Flash $0.025.
  - Edits: Remove Background $0.05, Inpaint $0.05, Outpaint $0.04.
  - Upscale: Fast $0.02, Conservative $0.40, Creative $0.60.
  - Control: Style Guide $0.05, Style Transfer $0.08, Structure $0.05, Sketch $0.05.

  — [Stability pricing](https://docs.stability.ai/pricing)

**Recraft**
- API per-image prices:
  - V4.1 Flash raster: $0.007.
  - V4.1 raster: $0.035; vector $0.08; Pro raster (2K) $0.21.
  - V4 Styles raster: $0.035.
  - V3 raster: $0.04.
- Tool prices:
  - V3 inpaint, outpaint and background replace: $0.04 each.
  - Remove background: $0.01. Vectorize: $0.01. Crisp upscale: $0.004. Creative upscale: $0.25.
  - Create style: $0.005. "Generating with style references also creates a style, which adds $0.005 per request."

  — [Recraft API pricing](https://www.recraft.ai/docs/api-reference/pricing)

**Ideogram**
- The API is credit-based at "1¢ per credit", with a default limit of 10 in-flight requests. Per-model prices load dynamically and were not visible. — [Ideogram pricing (API tab)](https://ideogram.ai/pricing/?pricing_tab=api)

**Scenario (game-asset focused)**
- I did not open a Scenario page directly; one page returned 404.
- A search summary of Scenario's own docs reported:
  - Custom-model training is billed once in compute units, and `?dryRun=true` on the training request returns the exact cost.
  - Generations from a trained model bill at standard rates.
  - Scenario has a Unity plugin.

  Treat these as not confirmed by an opened page. — [Scenario API pricing (search result)](https://docs.scenario.com/page/api-pricing); [Scenario help](https://help.scenario.com/articles/7934059476-api-usage-and-credits-compute-units)

**Adobe Firefly Services**
- The API lists a Custom Models API ("train subject or style models", generate with a custom model asset ID, combine with style presets), composite APIs, Upscale (2x/4x/6x) and Instruct Edit. The current model is "Image Model 5 (Image5)" at native 4 MP. Tier and pricing are not stated. — [Adobe Firefly API docs](https://developer.adobe.com/firefly-services/docs/firefly-api/)

**Leonardo**
- The API is billed in API credits separate from web subscriptions. It offers a generations endpoint with `modelId`/`styleUUID` and webhooks. The getting-started page does not state support for LoRA training, transparency or character reference. — [Leonardo API getting started](https://docs.leonardo.ai/docs/getting-started)

**Open-weight models**
- Qwen-Image: Apache 2.0. Strong text rendering, editing (style transfer, object insert/remove, pose manipulation). Native sizes include 1328x1328 and 1664x928. A Qwen-Image-2512 Space exists. — [HF Qwen-Image](https://huggingface.co/Qwen/Qwen-Image)
- HiDream-I1-Full: MIT license, 17B parameters. "Generated images can be freely used for… commercial applications." The VAE and text encoders carry their own licenses. — [HF HiDream-I1-Full](https://huggingface.co/HiDream-ai/HiDream-I1-Full)
- Krea: the API page only redirects to the app. Nothing confirmed. — [Krea API](https://www.krea.ai/api)

### Inferences
- **Judgment.** For alpha output straight from the generator, OpenAI GPT Image 2.5 is the only hosted model I confirmed with a native `background: "transparent"` option. Every other path needs a separate matting step (Recraft or Stability remove-background, or BiRefNet locally).
- **Judgment.** For a non-generic, consistent house style, prompt-and-reference-only services are weaker than a LoRA trained on owner-made reference paintings. OpenAI itself flags consistency limits. The realistic routes are:
  - an Apache/MIT open model trained locally (FLUX.2 klein 4B, Qwen-Image);
  - a hosted trainer (Scenario, Firefly Custom Models, BFL's beta fine-tuned klein-9B endpoint, but check that endpoint's license against klein 9B's non-commercial weights license).
- **Judgment.** Midjourney is unsuitable for an agent-driven pipeline: no API, and reported anti-automation terms.
- **Price comparison** at roughly 1 MP, from the opened pages:

  | Model | Price per image |
  |---|---|
  | Recraft V4.1 Flash | $0.007 |
  | GPT Image 2, low | $0.006 |
  | Nano Banana 2.1, 1K | $0.034 |
  | Recraft V4.1 | $0.035 |
  | Stability SD 3.5 Large | $0.065 |
  | Gemini 3.1 Flash Image | $0.067 |
  | Nano Banana Pro | $0.134 |
  | GPT Image 2, high | $0.211 |

  Batch modes at OpenAI and Google halve cost, which suits overnight agent batches.

### Gaps
- Per-model dollar prices for FLUX 3, FLUX.2 and Ideogram are rendered client-side and were not visible.
- Per-image GPT Image 2.5 cost needs the calculator.
- Whether gpt-image-2 (not 2.5) supports transparent output: not confirmed.
- Krea, Leonardo model list and training API, and Scenario details were not confirmed from opened pages.
- Gemini/Nano Banana reference-image limits and character-consistency features: not confirmed (the page was not opened).
- No independent benchmark of painterly 2D quality across these models was found.

## Q2. Licensing and commercial terms (output ownership, indemnity, open-weight licenses, training provenance)

### Takeaway
Open-weight licenses split cleanly:
- Apache-2.0 or MIT, so commercial use is fine: FLUX.2 klein 4B, Qwen-Image, HiDream-I1, and tools such as BiRefNet (MIT), rembg (MIT) and LayerDiffuse (Apache-2.0).
- Non-commercial unless you buy a license: FLUX.1 [dev], FLUX.2 [dev], FLUX.2 klein 9B.
- Free under a $1M revenue cap: Stability's Community License.

Adobe is the only vendor in this set that I confirmed both claims licensed-only training data and offers IP indemnity, and the indemnity is narrowed to specific enterprise entitlements.

### Cited Findings
- **FLUX.1 [dev] Non-Commercial License v1.1.1.**
  - "We claim no ownership rights in and to the Outputs."
  - Outputs may be used commercially except where expressly prohibited.
  - "You may not use the Output to train, fine-tune or distill a model that is competitive with the FLUX.1 [dev] Model."
  - "Non-Commercial Purpose" excludes "revenue-generating activity" and use "in direct interactions with or that has impact on end users".
  - The fetch summary also flagged a §4(a)(i) clause against using "data produced by the FLUX.1 [dev] Model" for "commercial or production purposes". The clauses appear to be in tension, so read the full text.

  — [FLUX.1-dev LICENSE.md](https://huggingface.co/black-forest-labs/FLUX.1-dev/blob/main/LICENSE.md)
- FLUX.2 [dev] is under the "FLUX Non-Commercial License". The model card says outputs "can be used for personal, scientific, and commercial purposes", and refers to separate "Self-Hosted Commercial License Terms". — [HF FLUX.2-dev](https://huggingface.co/black-forest-labs/FLUX.2-dev)
- FLUX.2 [klein] 4B is Apache-2.0 and usable commercially; [klein] 9B is non-commercial. — [HF FLUX.2-klein-4B](https://huggingface.co/black-forest-labs/FLUX.2-klein-4B)
- **Stability Community License.**
  - Free commercial use and distribution for under "USD $1M annually of revenue". "You own outputs generated from the Core Models or Derivative Works (such as fine-tunes)."
  - LoRAs and fine-tunes are permitted.
  - The license is revocable on violation. Above $1M an Enterprise License is required (custom pricing).

  — [Stability license](https://stability.ai/license)
- Qwen-Image is Apache 2.0. — [HF Qwen-Image](https://huggingface.co/Qwen/Qwen-Image)
- HiDream-I1 is MIT, and outputs are usable commercially. — [HF HiDream-I1-Full](https://huggingface.co/HiDream-ai/HiDream-I1-Full)
- **Adobe Firefly.** Firefly "was trained on licensed content, such as Adobe Stock", is "designed to be commercially safe", and Adobe "offers customers IP indemnification for Firefly generated content" (blog, 2024-04-16). — [Adobe blog](https://blog.adobe.com/en/publish/2024/04/16/growing-responsibly-age-of-ai-adobe-firefly-stock)
- Search summaries of other Adobe pages (not opened, so not confirmed) say:
  - Indemnity requires a specific entitlement under an Express/Firefly site license or certain CC enterprise plans.
  - Indemnity excludes user-supplied infringing references.
  - The "commercially safe" label in AI Studio covers Firefly outputs, not partner models.

  — [Adobe Firefly AI approach](https://business.adobe.com/products/firefly-business/firefly-ai-approach.html) (timed out); [Adobe Stock AI Studio guide](https://helpx.adobe.com/stock/ai-studio-credits-and-commercial-use.html) (not opened)
- **Midjourney.** Companies with more than $1,000,000 gross annual revenue must buy Pro or Mega, per secondary summaries of Midjourney's plans page. Midjourney's page returned 403, so this is not confirmed first-hand. — [terms.law guide](https://terms.law/2026/01/15/midjourney-commercial-use-rights-complete-2026-guide/)
- **rembg** is MIT, but model weights carry their own licenses. Its default bria-rmbg (RMBG-2.0) "requires a paid agreement for commercial use". — [rembg GitHub](https://github.com/danielgatis/rembg)

### Inferences
- **Judgment.** For a commercial Steam release with a self-hosted fine-tune, the cleanest bases are FLUX.2 klein 4B (Apache-2.0), Qwen-Image (Apache-2.0) and HiDream-I1 (MIT; check its text-encoder licenses). SD 3.5 is fine while revenue stays under $1M.
- **Judgment.** FLUX.1/FLUX.2 [dev] should be treated as requiring a purchased BFL self-hosted license for production. Their output clauses are ambiguous enough to warrant legal review.
- **Judgment.** In the rembg toolchain, select a BiRefNet model explicitly rather than the bria default, to avoid the RMBG-2.0 commercial-license trap.

### Gaps
- OpenAI's output-ownership clause: the terms page returned 403, so not confirmed this session.
- Google Gemini API output-ownership and indemnity terms: not opened.
- Midjourney ToS text: 403.
- Recraft, Ideogram, Leonardo and Scenario output-ownership terms: not opened.
- Training-data provenance claims for non-Adobe vendors: none found on the opened pages.
- Copyright protectability of AI outputs (e.g., US Copyright Office position): not researched in this pass.

## Q3. Techniques for consistent, game-ready sprite sets (LoRA, ControlNet, background removal, upscaling, practitioner reports)

### Takeaway
Practitioners describe a consistent recipe:
- one project-wide style LoRA at a fixed weight;
- structure control (depth/pose ControlNet or reference editing);
- many seeds with heavy culling;
- an upscaler chosen per content type;
- mandatory human paint-over;
- a logged register of models and licenses.

For transparency, either generate with native alpha (GPT Image 2.5, or LayerDiffuse on SD-family models) or matte afterwards with BiRefNet via rembg.

### Cited Findings
- **Althera Games, "AI Asset Pipeline 2026" (2026-06-18).**
  - Tooling: SDXL plus a LoRA stack for textures, SD 3.5 for in-world text, Flux.1 dev for hero concept frames.
  - Style LoRA: an in-house LoRA trained on licensed references, run at weight 0.7 to 0.9 on every generation, never changed mid-project without regenerating earlier assets. LoRAs are stacked 3 to 5 deep.
  - Structure: ControlNet depth from engine screenshots at weight 0.4 to 0.7.
  - Volume: 20 to 60 seed variations per asset, with 80 to 90% discarded, in overnight batches of ~200 prompts on an RTX 4090.
  - Upscaling: 4x-UltraSharp for organic content, 4x-AnimeSharp for stylized.
  - Paint-over: 30 to 90 minutes per frame.
  - Characters are "almost entirely human"; AI output is "never for final shipped art without a human pass".
  - Records: an AI asset register CSV (model, version, hash, license), ComfyUI workflows committed as JSON, and Steam disclosures backed by the register.

  — [Althera Games blog](https://altheragames.com/en/blog/ai-asset-pipeline-stable-diffusion-ue5)
- **BiRefNet.** MIT-licensed high-resolution dichotomous segmentation, used for background removal by writing the mask to the alpha channel. Its example infers at 1024x1024. — [HF BiRefNet](https://huggingface.co/ZhengPeng7/BiRefNet)
- **rembg** has CLI, Python library, HTTP server and Docker modes. Models include isnet-anime and birefnet-general/-lite/-dis/-hrsod/-massive. Options: alpha matting `-a` for soft edges, color decontamination `-dc`, and ViTMatte `-vm`. — [rembg GitHub](https://github.com/danielgatis/rembg)
- **LayerDiffuse** ("Transparent Image Layer Diffusion using Latent Transparency") is Apache-2.0. It is available via Forge and a Diffusers CLI; ComfyUI and other ports depend on the community. The landing page doesn't name supported base models. — [LayerDiffuse GitHub](https://github.com/lllyasviel/LayerDiffuse)
- **Real-ESRGAN** is BSD-3-Clause and includes RealESRGAN_x4plus_anime_6B for illustrations, with 2x/4x models and an NCNN portable build. The newest linked binaries are dated 2022 (an inference from filenames). — [Real-ESRGAN GitHub](https://github.com/xinntao/Real-ESRGAN)
- **Hosted equivalents:**
  - Recraft: remove background $0.01, crisp upscale $0.004, vectorize $0.01.
  - Stability: remove background $0.05, plus structure and sketch controls for pose and layout.

  — [Recraft pricing](https://www.recraft.ai/docs/api-reference/pricing); [Stability pricing](https://docs.stability.ai/pricing)
- A vendor comparison argues generic models drift in character, palette and line weight across dozens of assets even with references. Its claim that Flux plus a LoRA holds style better is vendor-sourced. — [Ludo.ai comparison](https://ludo.ai/compare/best-ai-image-generators-for-game-art) (search summary, not opened)

### Inferences
- **Judgment.** A pipeline for this engine could look like this:
  1. The owner paints a style bible plus 20 to 50 reference pieces.
  2. Train a LoRA on an Apache/MIT base.
  3. Agents generate with the LoRA at a fixed weight, plus pose or depth control, or multi-reference edits.
  4. Cull with a scoring step.
  5. Matte with BiRefNet, or use native alpha.
  6. Upscale with an illustration-tuned model.
  7. Human paint-over.
  8. Log the model, LoRA hash, seed, prompt and workflow JSON per asset.
- **Judgment.** For parallax layers, generating wide canvases (OpenAI allows 3:1, up to 3840 px) and then outpainting edges is a plausible way to get horizontally tileable strips. Tileability itself was not confirmed by any source.
- **Judgment.** Painted, soft-edged art (glows, mist, VFX) is where binary matting fails. VFX sprites are better generated on black and converted to additive blending, or via native alpha, than cut out.

### Gaps
- No GDC talk or shipped-2D-game postmortem with measured results was found.
- The Hugging Face FLUX.2 klein LoRA blog returned 404, so dataset sizes and training times for klein were not confirmed.
- ControlNet availability and licenses for FLUX.2 and Qwen-Image were not checked.
- Sprite-sheet and animation-frame consistency methods (beyond the vendor claims I saw) were not confirmed.

## Q4. Steam's rules for AI-generated content

### Takeaway
Steamworks' Content Survey asks developers to describe AI use in two categories, Pre-Generated (made with AI during development and shipped) and Live-Generated (made while the game runs). Pre-generated content is reviewed like any other content. Live-generated content requires describing guardrails. A January 2026 revision, per press, exempts efficiency tools and focuses disclosure on content players consume, including store-page and marketing assets.

### Cited Findings
- **Steamworks Content Survey definitions.**
  - Pre-Generated: "Any kind of content that ships with your game and is consumed by players that is created with the help of AI tools during development."
  - Live-Generated: "Any kind of content created with the help of AI tools while the game is running."
- **Steamworks Content Survey rules.**
  - "If your game used AI services during development or incorporates AI services as a part of the product, this section will require you to describe that implementation in detail."
  - Valve will "evaluate the output of AI generated content in your game the same way we evaluate all non-AI content."
  - Live-generated content requires describing guardrails "to ensure it's not generating illegal content".
  - "Efficiency gains through the use of these tools is not the focus of this section."
  - Valve doesn't "want to ship Live-Generated AI Adult Only Sexual Content at this time."
  - The page carries no date and doesn't describe the store-page label.

  — [Steamworks Content Survey docs](https://partner.steamgames.com/doc/gettingstarted/contentsurvey)
- **January 2026 revision (press).**
  - Valve quotes: "We know that AI-based tools are a staple in many modern game development environments" and "This policy is not focused on efficiency gains through the use of such tools."
  - Disclosure covers AI content users consume (artwork, sound, narrative, translation), store pages, community assets, marketing materials, and AI used during gameplay.
  - Disclosure appears on the store page; the label format is not described.

  — [Gamemeca](https://www.gamemeca.com/en/view.php?gid=1770331)
- Press reports the policy was still in force in late Oct 2026, amid criticism from Epic's CEO. These are secondary sources only and were not opened. — [VGC](https://videogameschronicle.com/news/epic-games-ceo-says-its-really-irresponsible-of-steam-to-make-studios-disclose-ai-use)

### Inferences
- **Judgment.** Any agent-generated art that ships, even after a human paint-over, falls under "Pre-Generated" and must be disclosed and described. Concept-only use that doesn't ship is likely out of scope as an "efficiency" use (my reading, not confirmed by Valve text). An asset register (model, version, license, which assets) makes the survey answer accurate and auditable.

### Gaps
- The exact current survey question wording and the store-page "AI Generated Content Disclosure" label text were not confirmed from a Valve page; the Steam news post loaded without its body.
- The January 2026 rule text itself was not opened. Press says Simon Carless posted the before and after text on LinkedIn.
