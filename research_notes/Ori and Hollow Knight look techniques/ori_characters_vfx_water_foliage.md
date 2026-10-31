# Ori: character rendering, animation, VFX, water and foliage (Ori and the Blind Forest 2015, Ori and the Will of the Wisps 2020)

Abbreviations: **OBF** = Ori and the Blind Forest (2015). **WotW** = Ori and the Will of the Wisps (2020).

Source-quality notes, read first:
- Moon Studios has published very little low-level technical material. I found **no GDC/Unite talk dedicated to Ori's VFX, animation tech, water or foliage**. The one relevant GDC session ("The Art of 'Ori and the Will of the Wisps'", GDC 2021) has only a description available without a Vault login.
- The best developer sources are interviews: RockPaperShotgun (2020, read via the official mirror on orithegame.com, which is truncated with a "Read the rest" link), Nintendo Life (2021), TheGamer (2020), the Thomas Mahler Q&A on orithegame.com, MCV (OBF-era, Gennadiy Korol), Unity's case study PDF (2021), and Gennadiy Korol's own Unity-forum posts.
- rockpapershotgun.com, web.archive.org and polycount.com refused automated fetches (403/blocked), so the full RPS article and the Polycount threads were **not opened**.

## 1. Is Ori a 3D model rendered into the 2D scene? Which characters are 3D vs 2D? How does it fit the painted art?

### Takeaway
In **OBF**, characters were modeled and animated in 3D, then **pre-rendered to 2D sprites**. Moon chose this on purpose so the 3D characters would sit better in the hand-painted 2D art. Ori's sprite animated at **30 fps** while the game ran at 60. In **WotW**, Moon switched to a **full 3D pipeline**: Ori and the creatures, including "massive 3D creatures", are real-time 3D models over multilayered hand-painted 2D backgrounds. A dynamic "painterly" lighting system lit by hand-painted directional light maps ties characters, effects and environment together. I found no developer statement on outline or toon/cel shading for the WotW 3D characters.

### Cited Findings
**OBF (2015)**
- Thomas Mahler Q&A (official site): early in development the team chose "a sprite-based approach to make the 3d characters integrate better with the 2d art." Large characters were costly: Kuro needed a "1024×1024 sprite to hold up visually." — [orithegame.com Q&A with Thomas Mahler](https://www.orithegame.com/qa-with-thomas-mahler-celebrating-8-years-of-ori-the-game/)
- Same Q&A: OBF was first planned for Xbox 360 and "we very often crashed the system because we ran out of memory". The tech department wrote "clever proprietary compression algorithms". The move to Xbox One raised resolution "from 720p to 1080p". — [orithegame.com Q&A](https://www.orithegame.com/qa-with-thomas-mahler-celebrating-8-years-of-ori-the-game/)
- Airborn Studios, the outsourced art studio on OBF: concepts for characters and creatures went to 3D artists and animators, who "created 3D models, animated them, and rendered the result as sprites." The target look was "a layered painterly look that has depth to it and doesn't look as flat as 2D games often do", with art "always at the service of the gameplay". Scenes were composed directly in Unity, then "an engine that was not really built for extremely complex 2D games". — [Airborn Studios: Ori](https://airborn-studios.com/projects/ori)
- RockPaperShotgun, via the official mirror: in OBF Ori was a 2D sprite animated at 30 fps while the screen updated at 60 fps, so Ori's motion looked less smooth than the scene around him. — [RPS mirror on orithegame.com](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/); same claim in [Shazoo (RU), citing RPS](https://shazoo.ru/2020/04/13/92992/razrabotchiki-ori-and-the-will-of-the-wisps-rasskazali-pro-animaciyu-glavnogo-geroya)
- MCV, with Gennadiy Korol: OBF is "a full HD 2.5D 'painting comes to life' title" with hand-painted parallax layers. Artists needed a 2D art pipeline to build, preview and animate art directly in the Unity editor. — [MCV: Unity focus, making Ori and the Blind Forest](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- Xbox Wire, artists Johannes Figlhuber and Maximilian Degen: Ori was meant to be "very small on the screen", partly so players "can see further ahead". Early builds had only "black-and-white silhouettes". OBF has "over 7,000 hand-painted graphics". — [Xbox Wire: The Art of Ori and the Blind Forest](https://news.xbox.com/en-us/?p=4339)
- Unconfirmed (fan forum): Unity forum users say Ori was "A 3d model rendered out in orthographic projection and animated as a 2d/3d hybrid", that animations were made in 3D outside Unity, and that the camera was perspective. These are user posts, not staff. — [Unity Discussions thread](https://discussions.unity.com/t/ori-and-the-blind-forest-feature-question/562031)

**WotW (2020)**
- Gennadiy Korol (Moon), on Unity's forum, 4 Apr 2018: for WotW the team "switched to full 3d pipeline", so the game is 3D integrated with 2D. — [Unity Discussions: Making of the WotW teaser](https://discussions.unity.com/t/making-of-ori-and-the-will-of-the-wisps-teaser-cinematic-timeline-tools/679729)
- Unity case study: "Moon overhauled the 2D artwork in Blind Forest to 3D models played on multilayered backgrounds." Moon also had to "Fit gorgeous 2D art and 3D animation into the tight memory budget for Switch". — [Unity case study PDF](https://images.response.unity3d.com/Web/Unity/%7Bc0e25058-e259-4146-a977-1fc57d3b6278%7D_OriWillofTheWispsCaseStudy_Multiplatform.pdf)
- Jeremy Gritton (art director): "the implementation of 3D characters gave us a ton of freedom for combat." Korol: WotW has "massive 3D creatures." Gritton: "Our dynamic lighting system is a big addition", adding depth and integrating characters and effects into the environment. Korol: "huge improvements to the dynamic painterly lighting engine". — [Nintendo Life feature (2021)](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- Daniel van Leeuwen (lead artist): each of about 7,000 hand-painted assets got **six hand-painted directional light maps** (top, bottom, left, right, back, front). These were combined into a "pseudo-normal map that interacts with dynamic sources", about 30,000 light maps in all. Generated or scripted normal maps "give a very cheap, plasticky look". — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/); [TheGamer: 30,000 light maps](https://www.thegamer.com/ori-and-the-will-of-the-wisps-artists-hand-painted-30000-light-maps/)
- Mahler, 2018, via Daily Star as relayed by Wccftech: "every texture in the game reacts to lighting sources", and "we've gone in and painted light masking on every single surface, on every single asset." — [Wccftech](https://wccftech.com/ori-and-the-will-of-the-wisps-dynamic-lighting/amp/)
- RPS mirror: "So in Will Of The Wisps, he's 3D." — [RPS mirror](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/)

### Inferences
- (My judgment) A practical way to reproduce the OBF approach in a 2D engine: author the character in 3D, then bake it to a sprite atlas at a fixed animation rate. Moon's own stated reason was integration with the painted art, plus staffing and tools. OBF's memory pain shows the cost of high-resolution sprite sheets.
- (My judgment) The WotW "painterly" fit seems to come mainly from a **shared lighting model**: the environment is lit by artist-painted 6-direction light maps, and the 3D characters are lit by the same dynamic lights. No outline pass is documented. For our engine this suggests a 2D lighting path where each sprite carries painted directional light maps, or a pseudo-normal map built from them, rather than generated normals.

### Gaps
- No developer source on how the WotW 3D characters are shaded: toon ramp, rim light, fur or "glow" shader, outlines, or post-processing. **Not confirmed.**
- No developer list of which OBF/WotW enemies are 3D vs 2D. Polycount search snippets claimed "every character (besides the slugs) is 3d and then rendered to sprites" in OBF, but Polycount returned 403, so this is **not opened and not confirmed**.
- Whether OBF sprites were rendered orthographically, and in which DCC tool (Maya etc.): **not confirmed**. Only fan forum claims exist.

## 2. Animation: hand-keyed 3D, procedural layers, squash and stretch, deformation

### Takeaway
Both games use **hand-keyed keyframe animation**, and Mahler rejects motion capture. **WotW** adds real-time **blending between states**, animation authored for **60 fps**, a **procedural physics layer on Ori's ears and tail**, and custom **rigs that let animators stretch every joint**, for example an arm extended to 150% on a hit. A custom converter brings these animations into Unity. **OBF** used pre-baked sprites at 30 fps, with no runtime blending.

### Cited Findings
- WotW: because Ori is 3D, animations blend between states, such as spinning on vertical poles or jumping and landing. Korol: "there are no jerky transitions between movements." — [RPS mirror](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/)
- WotW frame rate: the animators came from Disney, Pixar and DreamWorks and were used to 24 fps. Mahler: "We went for 60, which is nuts." — [RPS mirror](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/); [Shazoo](https://shazoo.ru/2020/04/13/92992/razrabotchiki-ori-and-the-will-of-the-wisps-rasskazali-pro-animaciyu-glavnogo-geroya)
- WotW procedural layer: a physics layer animates Ori's ears and tail separately so they follow through on his body's momentum. Mahler: "You could never do that with sprites, because they're pre-baked." — [RPS mirror](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/)
- WotW squash and stretch: Mahler is a strong advocate. Example: an arm extended to "150% its normal length" on a hit. They also tried hit-stop. Korol: "it's very difficult to do squash and stretch with a 3D pipeline in games." Moon built rigs that let traditional animators stretch every joint, plus software that converts those animations into a format Unity can use. — [RPS mirror](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/); Shazoo adds that special skeletons were needed because distorting proportions worked poorly in 3D — [Shazoo](https://shazoo.ru/2020/04/13/92992/razrabotchiki-ori-and-the-will-of-the-wisps-rasskazali-pro-animaciyu-glavnogo-geroya)
- Keyframe, not mocap. Mahler: the studio "keeps the quality of keyframe animation up" — [RPS mirror](https://www.orithegame.com/rockpapershotgun-how-animation-powers-ori-and-the-will-of-the-wisps/). Also "I think motion capture is dumb", and mocap looks "kinda stilted and wooden" — [GamesRadar excerpt on orithegame.com](https://www.orithegame.com/gamesradar-moon-studios-thomas-mahler-on-the-art-science-and-magic-behind-ori-and-the-will-of-the-wisps)
- WotW, Mahler: during movement polish, "animations had to be top-notch, sound effects had to play into the mix, particles, etc." — [Game Developer Q&A](https://www.gamedeveloper.com/design/q-a-designing-the-gorgeous-metroidvania-i-ori-and-the-will-of-the-wisps-i-)
- OBF: Moon built its own animation and cinematic framework, with sequences edited in-engine. Each cinematic shot is its own scene file, and cutscenes crossfade between shots. — [MCV](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- WotW: a custom timeline tool, not Unity Timeline, "integrate[s] very tightly with all of our custom systems", covering animation, VFX, camera, depth of field, camera shakes and particles. Timelines are baked "directly into scenes and prefabs". — [Unity Discussions, Korol](https://discussions.unity.com/t/making-of-ori-and-the-will-of-the-wisps-teaser-cinematic-timeline-tools/679729)
- OBF trailer: a 2014 preview says the closing emotional animation was "apparently the work of a single animator" (journalist, secondhand). This appeared in a search snippet of [Shacknews E3 2014](https://www.shacknews.com/article/84954/ori-and-the-blind-forest-played-at-e3-2014). **Page not opened, so not confirmed.**

### Inferences
- (My judgment) Engine requirements this implies: skeletal animation that supports **non-uniform per-bone scale** (stretchy joints), cross-fade or state blending, and a secondary-motion solver (springs or verlet chains) on appendage bones such as ears and tail, driven by root velocity. The animation clock runs at the display rate, 60 fps, not stepped.
- (My judgment) Hit-stop and squash/stretch are design levers Moon tried. The engine should support time-scale freezes per entity.

### Gaps
- No source describes skeletal or mesh deformation on 2D environment sprites, such as Spine-style bones on painted plants. **Not confirmed.**
- WotW animation counts, tool chain (Maya, Blender?) and blend-tree structure are **not confirmed**. The RPS mirror is truncated.

## 3. VFX: particles, embers, spirit light, trails, bash, glow, distortion; authoring tools

### Takeaway
Developer detail is thin. **OBF** used Unity's built-in particle system, which MCV reports the team praised, plus a custom auto-generating **"Ubershader" framework**, GPU water, motion blur and bloom-like glow. **WotW** effects ran through a custom shader framework. Korol says the trailer's **volumetric scattering was "hand crafted using our shader framework and careful sprite placement."** WotW also has **dynamic light rays** that run at 60 fps even on Switch. On Switch, Unity engineers helped "tweak the particle systems". I found nothing developer-sourced on the bash effect, spirit-light orbs, trails, or screen-space distortion and refraction.

### Cited Findings
- OBF: Moon built an "Ubershader" framework that auto-generates shader permutations for requested features, hiding "thousands of shader permutations" from artists. Lighting and environment animation were added only after this framework existed. — [MCV](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF: the game uses GPU-simulated water, motion blur and "lush interactive environments". The team praised Unity's built-in particle system and wanted to "scale particle systems" in future versions. — [MCV](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- WotW teaser (2017–18), Korol: the volumetric scattering was "all hand crafted using our shader framework and careful sprite placement." — [Unity Discussions](https://discussions.unity.com/t/making-of-ori-and-the-will-of-the-wisps-teaser-cinematic-timeline-tools/679729)
- WotW, Korol: "dynamic light rays that we were able to make work at 60fps on the Switch". — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW Switch: Moon and Unity Professional Services found "ways to tweak the particle systems and reduce memory usage." The greatest Series X challenge was "modifying the render pipeline so that the new Xbox could showcase Ori's most spectacular effects." Moon added proprietary code to Unity's SRP ("Moon-ity"). — [Unity case study PDF](https://images.response.unity3d.com/Web/Unity/%7Bc0e25058-e259-4146-a977-1fc57d3b6278%7D_OriWillofTheWispsCaseStudy_Multiplatform.pdf)
- OBF preview (journalist observation): "particle effects during combat" and "a gorgeous glowing effect around Ori". "The glowing effect in particular is used as a gameplay mechanic to light areas as you enter them." — [SelectButton preview, Sep 2014](https://selectbutton.com/articles/ori-and-the-blind-forest-preview)
- OBF credits list Johannes Figlhuber for "lead art, cinematics, and FX". This appeared in a search snippet of [Wikipedia: OBF](https://en.wikipedia.org/wiki/Ori_and_the_Blind_Forest). **Page not opened.**
- Unconfirmed (fan forum): a user guessed that many OBF particle effects were "pre-rendered sprite animations" (e.g. shockwaves made in After Effects). This is speculation. — [Unity Discussions thread](https://discussions.unity.com/t/ori-and-the-blind-forest-feature-question/562031)

### Inferences
- (My judgment) "Shader framework + careful sprite placement" for volumetric light means hand-placed additive or soft-light sprite quads, not a ray-marched fog. That is cheap and art-directable, and a good fit for a wgpu 2D engine.
- (My judgment) The OBF statement that Unity's built-in particle system was praised suggests Shuriken was used. Moon never says it explicitly, so this is **not confirmed**.

### Gaps
- Bash, Spirit Flame, Spirit Edge, spirit-light orbs, trails, dust and embers: no developer breakdown found. **Not confirmed.**
- Screen-space distortion, heat haze or refraction: no source found. **Not confirmed.**
- No VFX artist ArtStation breakdown found. Kotaku's WotW art-book gallery lists artists (Koliagin, Shchepilov, Herold, Rakhmatullin and others) but no roles — [Kotaku](https://kotaku.com/the-art-of-ori-and-the-will-of-the-wisps-1842282051)

## 4. Water and foliage motion; interactive environment

### Takeaway
**OBF** water is **GPU-simulated**, per Korol via MCV. No further detail was found. **WotW**'s environment is far more physically reactive. Mahler says designer/programmer **Alexey Abramenko rigged "literally hundreds of objects so that they react to Ori's movement"** (bouncy twigs, swinging ropes), and Mahler says "Everything you stand on… moves in time with Ori." Foliage was heavily layered, down to single grass blades, and had to be thinned for Switch. Neither game has a documented foliage sway shader.

### Cited Findings
- OBF: "GPU-simulated water" and "lush interactive environments". — [MCV](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF foliage art: "over 90 unique tree graphics" plus "loads of leaf and branch graphics". Each graphic can get its own "different lighting, color, and movement sets". — [Xbox Wire (Degen)](https://news.xbox.com/en-us/?p=4339)
- WotW, Mahler: "literally hundreds of objects" were rigged to react to Ori (bouncy twigs, swinging ropes), mostly by Alexey Abramenko. "The world of Niwen feels much more alive." — [Game Developer Q&A](https://www.gamedeveloper.com/design/q-a-designing-the-gorgeous-metroidvania-i-ori-and-the-will-of-the-wisps-i-)
- WotW, Mahler: "physicality is everywhere… Everything you stand on, everything you interact with, it moves in time with Ori." — [Wccftech (relaying Daily Star)](https://wccftech.com/ori-and-the-will-of-the-wisps-dynamic-lighting/amp/)
- WotW, Korol: "reactive physical animations of the environment". Gritton: "The physics system was another big gain, as the environment responds to the character even more than before." — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW foliage density, Gritton: artists defended single blades of grass. Cutting enough for 60 fps on Switch sometimes took three passes by three artists. — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW Switch: automated tools gave each scene element a "'visual impact' value" to decide what could be removed. — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW rendering load: "hundreds of transparent layers per frame", which current consoles struggled with (Shazoo paraphrasing RPS). — [Shazoo](https://shazoo.ru/2020/04/13/92992/razrabotchiki-ori-and-the-will-of-the-wisps-rasskazali-pro-animaciyu-glavnogo-geroya)
- Unconfirmed (fan forum): a user claims OBF water "is a 3D mesh". — [Unity Discussions thread](https://discussions.unity.com/t/ori-and-the-blind-forest-feature-question/562031)

### Inferences
- (My judgment) The WotW approach is **per-object rigged physics**: springs or joints on twigs, ropes and platforms, reacting to the player's contact and velocity. That is different from a global wind or vertex-wobble shader. An engine needs both: cheap ambient sway, assumed but not documented, and contact-driven springs for interactable props.
- (My judgment) "Hundreds of transparent layers per frame" means our engine must budget for heavy alpha overdraw. Sorting, batching and an impact-based culling tool like Moon's "visual impact" value are worth planning for.

### Gaps
- Water surface technique: simulation method, refraction, reflections, splash particles, ripple interaction. Only "GPU-simulated" is sourced, so details are **not confirmed**.
- Whether ambient foliage sway is a vertex shader or bone/spring animation: **not confirmed**.

## 5. Camera; readability against busy painted backgrounds

### Takeaway
Sources are sparse. OBF kept Ori **small on screen** so players see further ahead. WotW uses a **six-layer parallax system** (120 fps on Series X) and its custom timeline drives camera, depth of field and camera shakes in cinematics. For readability, artists talk about **leading lines, contrast, per-region palettes**, and the dynamic lighting integrating characters into scenes. Journalists note the **glow around Ori**, which doubles as a light source. I found no developer statement on rim lights or outlines for readability.

### Cited Findings
- WotW: "drawing frames at 120 fps with a six-layer parallax system" required proprietary additions to Unity's SRP. — [Unity case study PDF](https://images.response.unity3d.com/Web/Unity/%7Bc0e25058-e259-4146-a977-1fc57d3b6278%7D_OriWillofTheWispsCaseStudy_Multiplatform.pdf)
- WotW, Korol cites "the amount of parallaxing art" as an improvement over OBF. — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- WotW cinematics: the custom timeline drives "camera, depth of field, camera shakes, particles" (listed system names only). — [Unity Discussions, Korol](https://discussions.unity.com/t/making-of-ori-and-the-will-of-the-wisps-teaser-cinematic-timeline-tools/679729)
- OBF camera history: early versions used separate rooms with "scroll locks" and fades to black. The shipped game is one continuous streamed world, with a multi-scene editor for authoring it. — [MCV](https://www.mcvuk.com/development-news/unity-focus-making-ori-and-the-blind-forest/)
- OBF framing: Ori was meant to be "very small on the screen", partly so players "can see further ahead". — [Xbox Wire](https://news.xbox.com/en-us/?p=4339)
- WotW readability, van Leeuwen: the team balances "leading lines" and contrast to guide players while avoiding a look that feels "gamey". Gritton: each region has its own palette. — [TheGamer art interview](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW, van Leeuwen: rendering was rewritten "to allow for a better control of where detail is preserved". The team knows where players focus, "so we try to make sure it always looks sharp", while "If you look in corners, you'll see some low-res stuff." — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch); [TheGamer](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)
- WotW, Gritton: dynamic lighting "integrates characters and effects into the environment". — [Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- OBF (journalist): "depth of field to make the backgrounds look distant" and "a gorgeous glowing effect around Ori", which is used to light areas as Ori enters them. — [SelectButton preview](https://selectbutton.com/articles/ori-and-the-blind-forest-preview)
- WotW render scale: Mahler said WotW renders at 6K internally on Series X and supersamples to 4K. This appeared in search snippets of [GamingBolt](https://gamingbolt.com/ori-and-the-will-of-the-wisps-on-xbox-series-x-renders-at-6k-and-supersamples-down-to-4k). **Page not opened.**

### Inferences
- (My judgment) Readability in Ori appears to come from **value and saturation contrast in the painted layers**, plus a small, bright, self-lit character whose glow also lights the scene. It is not described as coming from outlines.
- (My judgment) Detail is concentrated where the eye goes, with resolution saved at the screen edges. This argues for a per-layer or per-region resolution and detail control in our renderer.

### Gaps
- Gameplay camera behavior: follow and look-ahead, zoom changes, shake parameters, transitions. No developer source found. **Not confirmed.**
- No developer statement on rim light, outline or character-specific contrast passes. **Not confirmed.**
- The GDC 2021 talk "The Art of 'Ori and the Will of the Wisps'" by Gritton and van Leeuwen "covers the various technical methods that were implemented to push the game's visuals forward", but its content was not accessible. — [GDC Vault](https://gdcvault.com/play/1027035/The-Art-of-Ori-and)
