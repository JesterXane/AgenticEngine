# Ori environment art, layering, lighting, atmosphere and post-processing (Moon Studios)

Scope: Ori and the Blind Forest (2015, "OBF"; Definitive Edition 2016; Switch 2019) and Ori and the Will of the Wisps (2020, "WotW"; Switch Sept 2020; Xbox Series X update). Each finding says which game it applies to.

Source-quality legend used below:
- **Dev**: a Moon Studios developer quoted on the page.
- **DF-via-summary**: Digital Foundry's Switch video/article, relayed by a secondary site. Eurogamer/DF pages refused automated fetch, so the DF original was **not opened**.
- **Talk notes**: a third-party blog's notes on a GDC talk, not the slides.
- **Unconfirmed (forum/fan source)**: forum posts by non-developers.

Pages that could not be opened (HTTP 403 or fetch refused): polycount.com threads (where Thomas Mahler posted about OBF's camera), eurogamer.net (Digital Foundry articles), linakit.artstation.com. Claims that exist only on those pages are listed under Gaps, not as findings.

---

## 1. How many depth layers/planes, how parallax and depth sorting work, and whether backgrounds are 2D planes, 3D geometry or both

### Takeaway
Both games are built from hand-painted 2D art placed at different depths in a 3D Unity scene ("2.5D"), with heavy parallax. The parallax comes from depth placement rather than a scripted 2D scroll factor; Mahler's first-hand statement of this could not be opened (see Gaps). Characters in OBF are pre-rendered sprites of 3D models. WotW adds real-time 3D characters and creatures over the painted 2D environment. No source gives a layer count.

### Cited Findings
- OBF: Gennadiy Korol (Moon Studios co-founder/technical lead) described the target as a game "in full HD 2.5D with insane levels of parallaxing" that had to hold a "solid and consistent 60fps without any loading screens, ever" (Dev). — [MCV/Develop, Unity Focus: Making Ori and the Blind Forest](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: the team needed "a 2D art pipeline that would allow them to efficiently build, preview and animate" all art directly in the Unity editor. Korol cites "gigabytes of handcrafted, painted and animated art" (Dev). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: Airborn Studios (external studio credited with "defining the visual style of the game") describes the result as a "layered painterly look that has depth to it and doesn't look as flat as 2D games often do", composed "directly in Unity". Its 3D artists "created 3D models, animated them, and rendered the result as sprites" for characters and creatures. — [Airborn Studios: Ori project page](https://www.airborn-studios.com/projects/ori/)
- OBF characters: the GDC 2015 talk "Animating Ori and the Blind Forest" (lead animator James Benson) is summarised as follows. Ori is a 3D rig (3ds Max, CAT) rendered to sprite frames from an **orthographic** side camera, which hides 3D lighting and perspective cues. The sprites are packed into atlases (Talk notes). — [zyzyz notes on GDC 2015 "Animating Ori"](https://zyzyz.github.io/en/2018/01/GDC2015-Animating-Ori/)
  - Note: the orthographic camera was used offline to render the character sprites. It does not describe the in-game scene camera.
- OBF in-game camera: forum users give conflicting accounts. One says "In the talk they said it is a perspective camera" and that depth comes from per-object Z positions. Another quotes Polycount: "there is not a single 3d model running in the engine." **Unconfirmed (forum source).** — [Unity Discussions: "Ori and the Blind Forest feature question"](https://discussions.unity.com/threads/ori-and-the-blind-forest-feature-question.288606/)
- WotW: art director Jeremy Gritton names "the inclusion of 3D characters, dynamic lighting, and physics" as the sequel's major technical advances. He says the dynamic lighting "helps sell the illusion of dimensionality" (Dev). — [Nintendo Life, Moon Studios on WotW's journey from Xbox to Switch](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW: Korol lists "the amount of parallaxing art, reactive physical animations of the environment and massive 3D creatures" as what made the Switch port hard (Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW Switch: DF reports that "Resolution can be adjusted on a per slice basis (layers)", which implies the scene renders in discrete depth slices (DF-via-summary). — [Nintendo Everything, WotW Switch tech analysis (summary of DF)](https://nintendoeverything.com/ori-and-the-will-of-the-wisps-switch-tech-analysis/)
- WotW: van Leeuwen says "all the assets are hand-painted", which is why light-direction data could not be extracted automatically (see section 3) (Dev). — [TheGamer, WotW art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW world structure: TheGamer describes the world as "several levels superimposed on top of one another", fully connected, with no loading screens. This is TheGamer's narration, not a quote. — [TheGamer, WotW Switch interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-switch-interview/)

### Inferences
- (My inference) "Per-slice (layer) resolution" on Switch means WotW groups its depth layers into a few render targets: at least background versus playfield/foreground, possibly more. These are rendered at separate resolutions and then composited. That is a strong hint for a wgpu design: render far parallax layers to a lower-resolution target and composite them.
- (My inference) OBF uses painted quads/meshes at real Z depths in a 3D scene. This rests on Korol's "2.5D … parallaxing", Airborn's "layered painterly look … composed directly in Unity", and the forum accounts. It is not a dedicated 2D parallax-scroll system. Mahler's direct statement of this is in Gaps.

### Gaps
- **Layer count:** no source gives the number of layers or planes per scene, or names categories such as "foreground / playfield / background N". Not confirmed.
- **Mahler's Polycount statement:** a search-engine summary attributes this to Thomas Mahler: "We don't use ortho cams in Ori. The sprites are placed in 3D space so all scenes have a real perspective." Polycount returned HTTP 403, so the page was not opened and the quote is **not confirmed** from the primary page. Original: https://polycount.com/discussion/135747/ori-and-the-blind-forest/p3
- **Depth sorting:** how transparent painted layers are sorted (per-object Z, sorting layers, render queues) is not confirmed.
- **Generated meshes vs. quads:** whether environment sprites use tight-fitting generated meshes to reduce overdraw is not confirmed.

---

## 2. How the environment art was made: painting, modular vs. unique pieces, tiling, decals, sprite kits, texture sizes, memory and compression (including the Switch port)

### Takeaway
OBF's environments were assembled in Unity from a large kit of hand-painted pieces: more than 7,000 hand-painted graphics, including 90+ unique trees plus combinable leaf and branch pieces. Each piece has its own lighting, colour and movement settings. Two lead artists made most of it. WotW reused and expanded the painted-kit approach to about 7,000 assets, each with six hand-painted light-direction maps. No source gives texture sizes or compression formats. Memory is described only as "very tight".

### Cited Findings
- OBF: Max Degen and Johannes Figlhuber were the sole artists for most of the project, and four more joined in the final year (Dev, Xbox Wire). — [Xbox Wire, The Art of Ori and the Blind Forest (2015-03-17)](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/)
- OBF: Degen says there are "over 90 unique tree graphics", plus many leaf and branch graphics that had to be combined, and "over 7,000 hand-painted graphics in this game". Each graphic can carry different lighting, colour and movement sets (modular kit plus per-instance variation) (Dev). — [Xbox Wire](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/)
- OBF process: Figlhuber says they started from "very rough block-outs", where "the game itself was just black-and-white silhouettes", and the artists then added light and story (Dev). — [Xbox Wire](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/)
- OBF: Degen kept Ori very small on screen so players "can see further ahead", and to show how insignificant the character is in the world (Dev). — [Xbox Wire](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/)
- OBF: the game was first conceived for Xbox 360. After the move to Xbox One, Figlhuber says, "There were essentially no limits" (Dev). — [Xbox Wire](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/); Korol says the game ran on Xbox One "within days" of choosing it — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF sprite atlases (characters): the talk notes say atlases are "very memory efficient". The atlas tool generates a chroma-key colour in place of an alpha channel, choosing the least-used colour while protecting important colours such as red eyes. The memory-saving rationale is the blogger's guess and not stated in the talk. Motion blur and depth of field are baked into the frames (Talk notes). — [zyzyz GDC 2015 notes](https://zyzyz.github.io/en/2018/01/GDC2015-Animating-Ori/)
- OBF trade-offs of pre-rendered sprites (talk notes): free high-quality motion blur and DoF and no polycount limit, against texture memory cost and slow re-renders. — [zyzyz GDC 2015 notes](https://zyzyz.github.io/en/2018/01/GDC2015-Animating-Ori/)
- WotW: about 7,000 assets, each with six hand-painted light-direction maps, about 30,000 light maps in total (see section 3) (Dev). — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW concept work: some prologue and swamp concepts were "painted on top of ingame screenshots". Search-result text only (artstation.com/artwork/ybzYkJ, Florian Herold); not opened, so **not confirmed**.
- WotW: Unity's case study says Moon fit "2D art and 3D animation" into "a very tight memory budget" (no numbers). — [Unity case study: How Ori: Will of the Wisps scaled for multiple platforms](https://create.unity.com/moon-studios-case-study)
- WotW Switch: artists stripped elements that were invisible or contributed little. Automated tools gave each element a "'visual impact' value" that decided whether it could be removed (van Leeuwen, Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch). Tools "would scan a scene and delete invisible or barely contributing assets for us … without really having any major visual difference" — [Nintendo Everything interview](https://nintendoeverything.com/interview-moon-studios-on-the-process-of-bringing-ori-and-the-will-of-the-wisps-on-switch-iam8bit-talks-collectors-edition-reception-more/)
- WotW Switch: some sections needed up to three optimisation passes by three artists to reach 60 fps. Artists "defended single blades of grass" (TheGamer narration of the van Leeuwen interview). — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- OBF Switch: the eShop listing gives a 3.5 GB file size. — search-result text for nintendo.com; not opened, so **not confirmed**.

### Inferences
- (My inference) "90 unique trees + combinable leaves/branches + per-instance lighting/colour/movement sets" describes a modular painted kit. Scenes are composed from reusable pieces that are tinted, lit and animated per instance, rather than painted as one unique image per screen. The 7,000-asset count supports this.
- (My inference) The "visual impact" metric suggests per-asset contribution metrics, such as on-screen coverage after occlusion, which an engine could compute automatically to prune overdraw.

### Gaps
- Painting software (Photoshop or other) is **not confirmed** for either game. No developer source opened names it.
- Texture resolutions, atlas sizes, compression formats (BCn, ASTC on Switch) and memory budgets in MB: **not confirmed**. No source opened gives numbers.
- Whether tiling textures or decals are used for ground and terrain: **not confirmed**.

---

## 3. Lighting: 2D lights, glows, light shafts / god rays, additive shapes, normal maps, dynamic light on Ori; WotW vs. OBF

### Takeaway
OBF's lighting is mostly painted into the art, with every asset lit by hand: van Leeuwen calls it "more like a coloring book … much more static". Shader tricks such as additive masks fake light direction. WotW adds a "dynamic painterly lighting engine". For every asset, artists hand-painted six light-direction maps (top, bottom, left, right, back, front). These are combined into a "pseudo-normal map" that responds to dynamic lights, and artists can paint light and shadow over whole groups of assets. WotW also has "dynamic light rays", kept at 60 fps on Switch, and uses deferred rendering with tiled light culling for 3D objects.

### Cited Findings
- WotW: "Because we're a 2D game and all the assets are hand-painted, you don't easily extract that data … You can run scripts on top of it, but it gives a very cheap, plasticky look, so we're forced to hand-paint all these light direction maps. For each of the assets in the game, we painted a top, down, left, right, back, and front light expression." These "were combined into a pseudo-normal map that interacts with dynamic sources" (Daniel van Leeuwen, lead artist, Dev). — [TheGamer, WotW art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW: "We had to paint like 30,000 light maps … 7,000 or so [assets], and all of them have six direction maps" (van Leeuwen). Gritton recalls new artists expecting a button to do it: "Not so simple" (Dev). — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/); also [TheGamer, 30,000 light maps](https://www.thegamer.com/ori-and-the-will-of-the-wisps-artists-hand-painted-30000-light-maps/)
- WotW: "We expanded the system so the artists could take a whole group of assets and paint light and shadows on top of that". Those groups still work with the different lighting systems (van Leeuwen, Dev). — [TheGamer, 30,000 light maps](https://www.thegamer.com/ori-and-the-will-of-the-wisps-artists-hand-painted-30000-light-maps/)
- OBF vs. WotW: per TheGamer's account of van Leeuwen, OBF's team had to light every asset by hand. OBF looked "more like a coloring book, but everything is much more static", and WotW tried to "layer more dynamic elements that elevated that base feeling" (Dev). — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW: Gritton says "Our dynamic lighting system is a big addition to the game … helps sell the illusion of dimensionality" and "the environment responds to the character even more than before". Korol cites "huge improvements to the dynamic painterly lighting engine" (Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW Switch: Korol describes "dynamic light rays" running at 60 fps on Switch, something he has "never seen… in other games at this framerate" (Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW Switch, per DF (DF-via-summary): — [Nintendo Everything DF summary](https://nintendoeverything.com/ori-and-the-will-of-the-wisps-switch-tech-analysis/)
  - "Deferred rendering still used for 3D objects along with tile light c[u]lling".
  - Light indices are stored in a 2D texture instead of a compute buffer, so the lighting pass can run at a lower resolution independently of the 3D rendering.
- OBF: after the in-house "Ubershader" framework existed, artists could "introduce a whole new level of polish into our art with all the lighting and animation". Lighting and environment animation were layered on afterwards (Korol, Dev). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: Ori's sprite uses a 100% self-illuminated diffuse texture, with no scene lighting, and a near-black or near-white silhouette for readability. An "additive multiply mask" on one side of a character fakes a directional light, such as a moon behind it, that stays on the same side when the sprite flips (Talk notes). — [zyzyz GDC 2015 notes](https://zyzyz.github.io/en/2018/01/GDC2015-Animating-Ori/)
- OBF: Xbox Wire says the artists aimed for "everything so vibrant" with depth and light, and that tools from the tech department let them experiment. — [Xbox Wire](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/)
- OBF: forum users guess that most environment lights are tinted PNG glow textures, with emission masks or sprite animation for door lights. **Unconfirmed (forum source).** — [Unity Discussions thread](https://discussions.unity.com/threads/ori-and-the-blind-forest-feature-question.288606/)

### Inferences
- (My inference, important for the engine) WotW's six painted light maps per asset (±X, ±Y, ±Z) behave like a hand-authored "directional lightmap" or "6-way lighting" basis. At runtime, a dynamic light direction can blend the six maps; Moon calls the result a pseudo-normal map. This gives normal-map-like response to moving lights while keeping a painted look. A wgpu equivalent would store six greyscale masks, or packed channels, per sprite and evaluate them in a deferred or tiled 2D light pass. The packing format and blend formula are **not confirmed**.
- (My inference) Storing light indices in a 2D texture and running lighting at reduced resolution (Switch) suggests the dynamic light contribution is low-frequency and composited over full-resolution painted albedo.

### Gaps
- How light shafts / god rays are rendered (screen-space radial blur, painted additive quads or volumetric) is **not confirmed**.
- Whether Ori's own glow in either game is a real dynamic light that lights the environment, rather than a painted or additive sprite, is **not confirmed** for OBF. For WotW, "environment responds to the character even more" hints at it, but the mechanism is not confirmed.
- Light falloff model, light count limits, shadows from dynamic lights: **not confirmed**.

---

## 4. Atmosphere and colour: fog, haze, distance tinting/desaturation, grading/LUTs, per-area palettes

### Takeaway
The only confirmed points are that each WotW biome has its own palette, with each cardinal direction in the second half getting a distinct colour feel, and that OBF aimed for "vibrant" colour. No developer source opened confirms fog layers, distance tinting or LUT grading.

### Cited Findings
- WotW: Gritton says "we really wanted to distinguish all of them into different biomes", and each cardinal direction in the second half has "this different color palette and feel to the game" (Dev). — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW: each region has "its own distinct visuals, gameplay themes, and physics" (TheGamer narration). — [TheGamer Switch interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-switch-interview/)
- OBF: Studio Ghibli (Princess Mononoke) was the main influence. Figlhuber loved "the world they created, and this depth" (Dev). — [Xbox Wire](https://news.xbox.com/en-us/2015/03/17/games-the-artwork-of-ori-and-the-blind-forest/); Gritton: "Blind Forest was developed with a different art team … heavily inspired by Studio Ghibli" — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW composition: van Leeuwen talks about balancing "leading lines that will nudge you to focus on something" and avoiding a look that "starts to feel gamey" (Dev). — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW: HDR output is supported on Xbox, per a forum summary of DF and Moon's known-issues list ("HDR improvements"). **Unconfirmed (forum relay).** — [ResetEra DF WotW Xbox analysis thread](https://www.resetera.com/threads/digital-foundry-ori-and-the-will-of-the-wisps-analysis-xb1s-dropping-as-low-as-28fps-and-x-as-low-as-35fps.175014/)

### Inferences
- (My inference) Since OBF "lit every asset by hand" and gave each graphic its own colour set, depth tinting there is probably painted or tinted per instance rather than computed as fog. This is not confirmed.

### Gaps
- Fog/haze layers, distance-based desaturation or tinting, colour grading or LUTs: **not confirmed** for either game. No developer or technical source opened describes them.

---

## 5. Post-processing: bloom, DoF/background blur, motion blur, vignette, chromatic effects

### Takeaway
Confirmed post-processing: per-pixel motion blur in OBF and WotW on Xbox (the only effect cut from WotW Switch), and high-quality depth of field in WotW, which survives on Switch. OBF characters also have baked-in motion blur and DoF in their sprite frames. Bloom, vignette and chromatic aberration are not confirmed by any source opened.

### Cited Findings
- OBF: Korol lists "GPU simulated water, motion blur, and much more" among the effects the game had to deliver at 60 fps (Dev). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- WotW Switch: "all visual effects, art and animation are present on the Switch with the only exception of the motion blur effect" (Korol, Dev). — [Nintendo Everything interview](https://nintendoeverything.com/interview-moon-studios-on-the-process-of-bringing-ori-and-the-will-of-the-wisps-on-switch-iam8bit-talks-collectors-edition-reception-more/). DF names the cut feature as per-pixel motion blur during fast camera pans (DF-via-summary) — [Nintendo Everything DF summary](https://nintendoeverything.com/ori-and-the-will-of-the-wisps-switch-tech-analysis/)
- WotW Switch: "High-quality depth of field remains in tact on Switch." Mesh trails are kept, soft-body physics and secondary animation are kept, and particle effects were preserved (DF-via-summary). — [Nintendo Everything DF summary](https://nintendoeverything.com/ori-and-the-will-of-the-wisps-switch-tech-analysis/)
- OBF characters: motion blur and depth of field are baked into the pre-rendered sprite frames, for example the blurred owl in the opening, because real-time DoF is expensive (Talk notes). — [zyzyz GDC 2015 notes](https://zyzyz.github.io/en/2018/01/GDC2015-Animating-Ori/)
- OBF: forum users believe bloom and motion blur are shader effects. **Unconfirmed (forum source).** — [Unity Discussions thread](https://discussions.unity.com/threads/ori-and-the-blind-forest-feature-question.288606/)

### Gaps
- Bloom, vignette, chromatic aberration, film grain: **not confirmed** for either game from a developer or technical source.
- Whether WotW's DoF is a screen-space post effect on the composited image or a per-layer blur (blurring far slices) is **not confirmed**.

---

## 6. Engine: Unity version and pipeline, custom shaders, Moon's in-house tools

### Takeaway
Both games run on Unity, heavily modified with source access; Moon calls WotW's fork "Moonity". OBF moved to Unity 5 for level streaming and used an in-house "Ubershader" framework that generates shader permutations. Custom tools included a 2D art pipeline in the editor, multi-scene world editing, a cinematic/animation framework and atlas generation. WotW needed render-pipeline modifications on Xbox and a fully rewritten pipeline for Switch.

### Cited Findings
- OBF: Moon moved from earlier Unity builds to Unity 5, "the Unity version that has all the necessary optimisation work for level streaming" (Korol, Dev). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: an in-house "Ubershader" framework auto-generates shader permutations for requested features and hides their complexity (Korol, paraphrased by the fetch). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: custom multi-scene editing for the continuous world, with designers arranging levels like blocks on a world map. A custom animation/cinematic framework stores each shot as a separate scene. Korol cites "heavy editor and build time optimisations" for consoles, and artists wait "eight-to-ten seconds" to enter play mode (Dev). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: the sprite atlas tools include automatic checks and chroma-key generation (Talk notes). — [zyzyz GDC 2015 notes](https://zyzyz.github.io/en/2018/01/GDC2015-Animating-Ori/)
- OBF Switch (2019): Mahler says "we've been working with our engine for a good 10 years now" and "A lot of the optimizations we did for Will of the Wisps ended up in the Blind Forest version for Switch" (Dev, quoted from ResetEra). — [GoNintendo, 2019-09-25](https://www.gonintendo.com/stories/345408-ori-and-the-blind-forest-definitive-edition-on-switch-features-o)
- WotW: Moon has used Unity since 2009 and used source access to integrate proprietary code. Korol: "Unity's value for multiplatform development is incredible, a huge benefit." — [Unity case study](https://create.unity.com/moon-studios-case-study). Search-result text, not visible on the fetched page, said the case study calls modifying the render pipeline so the new Xbox could showcase Ori's effects the greatest challenge — **not confirmed** from the opened page.
- WotW: "Ori 2 was built in a heavily modified version of Unity that we call 'Moonity'", and source access let the team build its own tools (Patrick Williams, gameplay tech lead, Dev). — [80.lv interview on No Rest for the Wicked](https://80.lv/articles/interview-inside-the-tech-and-artistic-inspirations-of-no-rest-for-the-wicked-from-moon-studios)
- WotW: Korol, on animation, says the team built rigs and software to translate traditional animation into a form Unity can use. — search-result summary of the RockPaperShotgun piece (orithegame.com mirror); not opened, so **not confirmed**.
- WotW Switch: "The rendering pipeline was completely rewritten with the Switch hardware in mind" and "developed rendering techniques for characters that made them look even sharper" (van Leeuwen, Dev). — [Nintendo Everything interview](https://nintendoeverything.com/interview-moon-studios-on-the-process-of-bringing-ori-and-the-will-of-the-wisps-on-switch-iam8bit-talks-collectors-edition-reception-more/); "The rendering system is set up in such a way where we just have a lot of dials now" — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)

### Gaps
- The exact Unity version of WotW, whether it used the built-in pipeline or an SRP, and its shader language and authoring details: **not confirmed**.
- No GDC, Unite or other conference talk by Moon on environment rendering or lighting was found. The GDC 2015 talk found covers animation only.

---

## 7. Performance: 60 fps on Xbox One and Switch, overdraw, resolution

### Takeaway
OBF targeted a locked 60 fps on Xbox One with no loading screens, using Unity 5 streaming. WotW struggled on Xbox One at launch; forum relays of DF/VGTech report dynamic 900p on the S with dips into the high 20s. WotW Switch started at 24 fps. Moon reached about 60 fps in roughly 3.5 months by rewriting the pipeline, using per-layer dynamic resolution (backgrounds down to about 60% while focal areas stay near full), running lighting at lower resolution, and auto-pruning low-impact assets. Motion blur was the only cut. Series X runs native 4K at 120 fps.

### Cited Findings
- OBF: target "solid and consistent 60fps without any loading screens, ever" (Korol, Dev). — [MCV/Develop](https://mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF Switch: Ori's sprite animations ran at 30 fps on Xbox and PC, and were updated to 60 fps for Switch (Mahler, Dev). — [GoNintendo](https://www.gonintendo.com/stories/345408-ori-and-the-blind-forest-definitive-edition-on-switch-features-o)
- WotW Xbox One launch, as relayed by a forum from DF and VGTech: XB1S about 900p dynamic with drops "as low as 28FPS" (VGTech: 26 fps). XB1X is 2160p with drops to 35 fps, and hitches of "over a full second". **Forum relay of DF/VGTech; DF original not opened.** — [ResetEra DF WotW analysis thread](https://www.resetera.com/threads/digital-foundry-ori-and-the-will-of-the-wisps-analysis-xb1s-dropping-as-low-as-28fps-and-x-as-low-as-35fps.175014/)
- WotW Switch starting point: "When we first ran the game after the heavy optimizations passes for the Xbox versions post launch, the game ran at 24fps". Every aspect ("rendering, simulation, gameplay, graphics, streaming and memory management") had to hit target or "60fps would be off the table" (Korol, Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch); "every single aspect of the engine … hit that 16ms frame target"; the port took about 3.5 months; the starting 24 fps came "even with heavily compromised visuals" — [Nintendo Everything interview](https://nintendoeverything.com/interview-moon-studios-on-the-process-of-bringing-ori-and-the-will-of-the-wisps-on-switch-iam8bit-talks-collectors-edition-reception-more/)
- WotW Switch: "the way the game was rendered was completely rewritten to allow for a better control of where detail is preserved". Scenes were readjusted "for the new rendering method specifically designed for the Switch" (van Leeuwen/Korol, Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch); "we know where people are focusing their eyes and we try to make sure it always looks sharp" — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW Switch, per DF (DF-via-summary): dynamic resolution "adjusted on a per slice basis (layers)". Background art can drop to about 60% resolution while "key areas remain close to full resolution". Lighting runs at its own lower resolution through 2D-texture light indices. It "Runs mostly at 60 frames per second with minor dips to the 50s". — [Nintendo Everything DF summary](https://nintendoeverything.com/ori-and-the-will-of-the-wisps-switch-tech-analysis/)
- WotW Switch overdraw/content: automated "visual impact" scoring removed invisible or low-contribution elements (Dev). — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch); [Nintendo Everything interview](https://nintendoeverything.com/interview-moon-studios-on-the-process-of-bringing-ori-and-the-will-of-the-wisps-on-switch-iam8bit-talks-collectors-edition-reception-more/). Profiling tools tracked game state "anywhere in the game, multiple times a day" — same Nintendo Everything interview.
- WotW Series X: "native 4k resolution running at 120 fps on Xbox Series X". The case study also says Moon reached 60 fps at the highest quality setting while still hitting its launch date. — [Unity case study](https://create.unity.com/moon-studios-case-study). Van Leeuwen: Series X was "easier" than Switch, which "was way harder" — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)

### Inferences
- (My inference, engine-relevant) Moon's Switch recipe maps directly onto a wgpu design:
  1. Render depth slices to separate targets with independent dynamic resolution scales, favouring the playfield and the focal area.
  2. Compute dynamic lighting into a lower-resolution buffer using tiled light lists stored in a texture, then composite it.
  3. Automatically cull painted assets by measured visual contribution to cut overdraw.
  4. Make per-pixel motion blur the first thing to drop on weak GPUs.

### Gaps
- Exact Switch docked and handheld resolutions: a fan-compiled table and a NeoGAF summary appeared only in search snippets (handheld target 1280x720 down to 896x576; docked target 1600x900 down to 1120x720). These pages were not opened: **not confirmed**.
- OBF's original Xbox One resolution and measured frame rate: **not confirmed** (DF pages not reachable).
- Overdraw numbers, draw-call counts, GPU timings per pass: **not confirmed**. No source gives them.
