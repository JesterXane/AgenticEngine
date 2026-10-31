# Hollow Knight (2017, Team Cherry): visual techniques

Scope note: developer and credible-press sources say very little about Hollow Knight's rendering internals. The Unity case study is the only first-party technical source I could open. Most rendering details (camera type, blur, layer counts) come only from fan or mod pages and are labelled "unconfirmed (fan source)". Several pages I tried could not be fetched: the Kickstarter engine-switch update (403), the Rock Paper Shotgun concept-art piece (fetch blocked), the Frame Freak Studio Gibson interview (DNS failure), PC Gamer's art article (body truncated), and the Nintendo AU interview (404 after redirect). Their content is not used here.

## 1. Art pipeline, environment construction, layering and parallax

### Takeaway
Team Cherry confirms the art was hand-drawn, with traditional animation made in Photoshop and exported as plain PNGs. Levels were built by layering 2D assets in a 3D Unity scene. No developer source I opened gives layer counts, the camera projection, or how kits or tiling were handled.

### Cited Findings
- The look came from "hand-drawn art and traditional animation created in Photoshop and saved as simple PNGs." — [Unity case study](https://unity.com/case-study/hollow-knight)
- Levels were made of "2D assets layered in a 3D environment" using Unity's built-in 2D tools. — [Unity case study](https://unity.com/case-study/hollow-knight)
- Unity features named: 2D Physics, Sprite Packer (texture atlasing) and the Particle System, plus 2D Toolkit from the Asset Store. — [Unity case study](https://unity.com/case-study/hollow-knight)
- Ari Gibson on scanning sketches: "I photographed them with my phone and cleaned them up on the computer." Game Informer says his hand-drawn sketches were scanned directly into the game engine. — [Game Informer, "The Making Of Hollow Knight" (2018)](https://www.gameinformer.com/2018/10/15/the-making-of-hollow-knight)
- Gibson's guiding rule was "Keep it simple," which he credits with letting the team build a large world in about two years. — [Game Informer](https://www.gameinformer.com/2018/10/15/the-making-of-hollow-knight)
- Gibson: "The Hollow Knight look is all about speed. Simple is fast. Monotone is fast." — [Nintendo Life, "Bugging Out With Hollow Knight's Team Cherry" (Jan 2018)](https://www.nintendolife.com/news/2018/01/feature_bugging_out_with_hollow_knights_team_cherry)
- Gibson on choosing hand-drawn 2D over 3D: it was "probably the easiest part of it as compared to other 3D projects... A lot of my background is in 3D and it's a technical hell compared to just drawing a bunch of pictures." Also: "To draw a few little tiny bugs in Photoshop is simple." — [MCV/UK, "When We Made... Hollow Knight"](https://mcvuk.com/when-we-made-hollow-knight/)
- William Pellen on character design economy: "Putting a little cloak on a character is good because you can't see their arms." The Knight is "built from what is the simplest way of representing something bug-like." — [MCV/UK](https://mcvuk.com/when-we-made-hollow-knight/)
- Gibson says the Knight sprites from the 2014 jam prototype *Hungry Knight* are "the same sprites that we ended up using in *Hollow Knight*." — [MCV/UK](https://mcvuk.com/when-we-made-hollow-knight/)
- The game has over 150 enemies, each with a distinct design. — [MCV/UK](https://mcvuk.com/when-we-made-hollow-knight/)
- The project started in Stencyl and moved to Unity in January 2015 (Kickstarter update "New Engine!", cited by Wikipedia; I could not open the update itself). — [Wikipedia, Hollow Knight, Development](https://en.wikipedia.org/wiki/Hollow_Knight)
- PC Gamer's headline is "Hollow Knight's charming art sets the bar for hand drawn games". My search tool's snippet of the article mentions foreground objects blocking the screen, parallaxed background layers, particles, rolling clouds and subtle lighting changes, but I could not fetch the article body to confirm the wording. — [PC Gamer](https://www.pcgamer.com/uk/hollow-knights-charming-art-sets-the-bar-for-hand-drawn-games) (snippet only, not confirmed)
- Silksong: 80.lv says the world is "composed of multiple layers" that create the parallax effect. It gives no layer count, camera details or source. — [80.lv](https://80.lv/articles/check-out-how-game-devs-trick-players-using-simple-layers)
- Unconfirmed (fan source): a Godot forum user describes the Hollow Knight method as a perspective 3D camera with sprite planes pushed back on Z, so parallax comes from perspective. I only saw this as a search summary and did not open the thread. — search result pointing to [forum.godotengine.org](https://forum.godotengine.org/t/2d-with-3d-camera-help-needed/139837)
- Unconfirmed (fan source): a Steam user editing the game's DLLs found that "the only visual effect I could notably change through editing was the fisheye lense," which suggests a lens-distortion camera effect exists. — [Steam discussion (2017)](https://steamcommunity.com/app/367520/discussions/0/1484358860942157546)

### Inferences
- My inference: "2D assets layered in a 3D environment" plus the fan account of a perspective camera fit the common Unity setup of sprite quads at different Z depths under a perspective camera, with parallax coming free from perspective. Team Cherry has not confirmed this.
- My inference: "Simple is fast. Monotone is fast." points to a deliberate economy: low-saturation palettes per area and silhouette-driven characters, so a 2-to-3-person art team could fill a huge map. For our engine, the quality bar comes from the art direction as much as the renderer.
- My inference: Sprite Packer plus 2D Toolkit suggests atlased sprites, which keeps draw calls down.

### Gaps
- No developer source on the number of depth layers, the camera projection (perspective or orthographic), FOV, or Z ranges.
- No source on environment "kits": how far reusable pieces were scaled, rotated or tinted versus unique paintings, or whether tiling was used. Not confirmed.
- No source on export resolution, pixels-per-unit, or texture sizes.

## 2. Lighting

### Takeaway
The only first-party lighting statement is that Team Cherry skipped complex 3D lighting and faked light with "soft transparent shapes," using lightly modified stock sprite shaders. I found no source for normal maps or dynamic lights.

### Cited Findings
- They used a few basic shaders, "sprite_default and sprite_diffuse with minor modifications." — [Unity case study](https://unity.com/case-study/hollow-knight)
- They avoided complex 3D lighting and handled light with "soft transparent shapes." — [Unity case study](https://unity.com/case-study/hollow-knight)
- Silksong, unconfirmed (mod page): a Silksong mod exposes `BloomResolution` (Low = 1/4 of main resolution, High = 1/2) and `BloomBlurIterations`, which implies Silksong has a bloom post-process. — [Thunderstore, BackgroundBlurImproved 0.8.0](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.0/)

### Inferences
- My inference: "soft transparent shapes" most likely means hand-painted alpha (and possibly additive) glow sprites placed over the scene: light shafts, halos around lamps, glows on the Knight and NPCs. Including sprite_diffuse suggests some sprites do respond to Unity lights, but the case study does not say how much. For wgpu this maps onto alpha-blended and additive sprite passes, not a lighting system.

### Gaps
- Normal maps, dynamic 2D lights, how the Lumafly Lantern darkness is implemented, vignettes, and whether HK (not Silksong) uses bloom: not confirmed.

## 3. Atmosphere: fog, haze, tints, blur, grading

### Takeaway
Hollow Knight blurs its background layers; players call it "depth of field". Only fan sources describe it. A Silksong mod page says Silksong renders the blurred background to a fixed 360p target with multiple blur passes. No source covers per-area fog, tints or grading.

### Cited Findings
- Unconfirmed (fan source): Steam players in 2017 describe a "depth of field (background blur)" effect that could be switched off with a third-party mod (F2 toggle). They report that turning it off reveals "many low-res assets" in some areas, and that Fog Canyon looks worse without it. — [Steam discussion](https://steamcommunity.com/app/367520/discussions/0/1484358860942157546)
- Unconfirmed (fan source): a later poster says disabling it was possible only in "some older Hollow Knight version." — [Steam discussion](https://steamcommunity.com/app/367520/discussions/0/1484358860942157546)
- Silksong, unconfirmed (mod page): "The game natively renders the background at a fixed 360p resolution." The mod exposes `BlurTextureHeight` (resolution of the render target holding the blurred background), `BlurPassCount` (number of blur passes, medium-to-heavy cost) and `BlurEffectEnabled`. The author advises against disabling it because "some source textures are low res." The mod's TODO, "allow multiple background layers blurred at different intensities," implies the stock game uses one blurred background group. — [Thunderstore, BackgroundBlurImproved](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.0/)
- Silksong, unconfirmed (mod page): the same page says the original main-menu "Blur Quality" setting no longer has any effect once the mod is active. — [Thunderstore](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.0/)

### Inferences
- My inference: two independent fan reports, HK in 2017 and Silksong in 2025, both say the blur hides low-resolution background art. The blur is likely both an aesthetic depth cue and a texture-budget tool: background paintings can ship smaller because they are always blurred. That is cheap to copy in wgpu: render background layers to a low-res target, apply a separable blur in N passes, then composite.
- My inference: the Silksong setup (one low-res blurred background target, a sharp gameplay plane, bloom at 1/4 or 1/2 resolution) is probably evolved from HK's, but no source confirms that HK uses the same render-target approach.

### Gaps
- Per-area colour tints, fog sprites, haze, colour grading or LUTs, and foreground blur in HK: no developer or technical source found. Not confirmed.

## 4. Effects: particles, infection, soul/void, screen shake, hit-stop

### Takeaway
Particles used Unity's built-in Particle System alongside 2D Toolkit. That is the only effect technique any source confirms.

### Cited Findings
- Particle effects used Unity's Particle System, with 2D Toolkit supporting the 2D workflow. — [Unity case study](https://unity.com/case-study/hollow-knight)
- Team Cherry says the Lifeblood and Switch work included "a lot of tweaks to things like game balance, sound, and visual effects." — [Team Cherry blog, "Hollow Knight: Lifeblood & Switch Update"](https://teamcherry.com.au/blog/hollow-knight-lifeblood-amp-switch-update)
- The Forgotten Crossroads becomes the Infected Crossroads late in the game, with "corrupting orange goo" that changes enemies. This describes the design, not the technique. — [Game Informer](https://www.gameinformer.com/2018/10/15/the-making-of-hollow-knight)
- Enemies and interactive elements were built with PlayMaker visual scripting plus custom scripts, so effect triggers likely live in PlayMaker FSMs (inference from this source). — [Unity case study](https://unity.com/case-study/hollow-knight)

### Gaps
- How the infection blobs, soul and void effects, screen shake, hit flashes and hit-stop are implemented: no developer or technical source found. Not confirmed.

## 5. Character animation

### Takeaway
Animation is traditional frame-by-frame work drawn in Photoshop, played back as PNG sprite frames with 2D Toolkit in the toolchain. No source gives frame counts or frame rates, or confirms or rules out skeletal animation.

### Cited Findings
- "traditional animation created in Photoshop and saved as simple PNGs." — [Unity case study](https://unity.com/case-study/hollow-knight)
- 2D Toolkit (tk2d) from the Asset Store was part of the toolchain. — [Unity case study](https://unity.com/case-study/hollow-knight)
- Gibson says he and Pellen were comfortable "timing 2D characters and bosses," and that Pellen is an animator "though he doesn't advertise that much." — [MCV/UK](https://mcvuk.com/when-we-made-hollow-knight/)
- Pellen says the Knight's death animation, where the head falls and cracks, existed early and inspired the shade and currency-retrieval mechanic. — [Game Informer](https://www.gameinformer.com/2018/10/15/the-making-of-hollow-knight)
- Unconfirmed (fan source): the Custom Knight mod reskins "tk2d sprites" by loading custom texture sheets for the player, enemies and areas. That implies runtime sprites are tk2d sprite collections and atlases. I saw this as a search summary and did not open the repo. — search result pointing to [GitHub, PrashantMohta/HollowKnight.CustomKnight](https://www.github.com/PrashantMohta/HollowKnight.CustomKnight)

### Gaps
- Frame counts per animation, playback fps, and whether any boss uses cutout or skeletal rigs: not confirmed.

## 6. Performance and the Nintendo Switch port

### Takeaway
Team Cherry's stated Switch target was "minimal load times and a steady 60fps." The game had been built in "strange, unoptimized ways" and needed refactoring. The porting help came from Shark Jump Studios (Adelaide). I found no source naming "Shadow Play" for this port. No official source gives resolution, memory or texture figures.

### Cited Findings
- "Our aim has always been minimal load times and a steady 60fps for Switch. Over the last month we've smoothed out the last couple of problem spots and we're all locked in on this stuff now!" The update lists "Optimisations and performance enhancements" as part of the free Lifeblood update for PC. — [Team Cherry blog, Lifeblood & Switch Update (24 March, year not shown; the March 2018 coverage dates it)](https://teamcherry.com.au/blog/hollow-knight-lifeblood-amp-switch-update)
- On the delay to early 2018, a search summary paraphrases Team Cherry: the game was built in "strange, unoptimized ways" and needed a sweep to rewrite or fix parts so it runs smoothly. I did not open Team Cherry's original post; the summary drew on coverage such as [Gematsu](https://gematsu.com/2017/11/hollow-knight-switch-delayed-early-2018).
- Team Cherry on the port work: "a lot of it was refactoring technical stuff, breaking it down and redoing it a bit more cleverly." Also: "We hit a really good balance of character scale and the scale of everything generally" on the handheld screen. — [Nintendo Life (May 2018)](https://www.nintendolife.com/news/2018/05/hollow_knight_on_switch_at_the_finish_line_says_developer_team_cherry)
- Gibson: the Switch release includes "a bunch of smaller optimisations and improvements we've made along the way." — [Nintendo Life (Jan 2018)](https://www.nintendolife.com/news/2018/01/feature_bugging_out_with_hollow_knights_team_cherry)
- Shark Jump Studios, "an Adelaide based coding/development team," was brought in "to help us get Hollow Knight's Switch version tested, polished and ready for its console debut." — [Destructoid (May 2017)](https://www.destructoid.com/hollow-knight-now-has-a-second-team-to-help-speed-up-the-switch-port-436648.phtml)
- A Wii U version ran with most basic features, but performance needed more work. It was cancelled in early 2017 in favour of Switch. — [Game Informer](https://www.gameinformer.com/2018/10/15/the-making-of-hollow-knight)
- Switch release date was 12 June 2018. — [Wikipedia](https://en.wikipedia.org/wiki/Hollow_Knight)
- Unconfirmed (secondary): a search summary of a Canaltech article on the 2026 Switch 2 Edition gives the original Switch version as 720p/60fps and the Switch 2 Edition as 2160p/60 and 1080p/120 modes. I did not open the article and found no official confirmation. — [Canaltech](https://canaltech.com.br/games/o-que-melhora-em-hollow-knight-para-switch-2-em-relacao-ao-switch-original/)
- Silksong, unconfirmed (mod page): background blur is rendered at a fixed 360p target, which is cheap on fill rate. — [Thunderstore](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.0/)

### Inferences
- My inference: Team Cherry treats load times and a locked 60fps as the bar. For our engine: budget for a stable frame time on low-end GPUs, stream or preload per room, and watch overdraw from many stacked transparent layers and "soft transparent shape" lights.
- My inference: the user's mention of "Shadow Play" seems to be a mix-up. The sources I opened name Shark Jump Studios as the Switch porting partner.

### Gaps
- No Digital Foundry or other technical analysis of HK found. Docked and handheld resolution, memory budget, texture compression, overdraw and load-time numbers: not confirmed.

## 7. Engine, plugins and shaders

### Takeaway
Hollow Knight is a Unity game (after a 2015 switch from Stencyl), using 2D Toolkit, PlayMaker, Unity's 2D Physics, Sprite Packer and Particle System, with lightly modified stock sprite shaders. No source I opened gives the Unity version.

### Cited Findings
- The toolchain was Unity's 2D Physics, Sprite Packer and Particle System, 2D Toolkit (Asset Store), PlayMaker visual scripting for enemies and interactive elements, and custom scripts. — [Unity case study](https://unity.com/case-study/hollow-knight)
- Shaders were "sprite_default and sprite_diffuse with minor modifications." — [Unity case study](https://unity.com/case-study/hollow-knight)
- Stencyl was replaced by Unity, announced in Team Cherry's Kickstarter update of 30 January 2015 (cited by Wikipedia; the update returned 403). — [Wikipedia](https://en.wikipedia.org/wiki/Hollow_Knight)
- David Kazi became technical director "since he knew how to code" (Pellen). — [Game Informer](https://www.gameinformer.com/2018/10/15/the-making-of-hollow-knight)
- Unconfirmed (fan source): the community modding API patches the game's `Assembly-CSharp.dll` in `hollow_knight_Data/Managed`, which is consistent with a Unity Mono build. I saw this as a search summary and did not open the repo. — search result pointing to [GitHub, hk-modding/api](https://github.com/hk-modding/api)

### Gaps
- Unity version at launch and in later patches: not confirmed from any page I opened.
- Custom post-processing (blur, lens or "fisheye" distortion, bloom) in the original HK: only fan reports. Not confirmed.
