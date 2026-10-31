# Third-party teardowns and frame analyses: Ori (Blind Forest, Will of the Wisps) and Hollow Knight (plus Silksong)

Scope note: this file covers only evidence from people outside the studios who inspected how these games render, plus the developer statements those findings would confirm or refute. Every claim is labelled **[developer]**, **[journalist]** or **[community/third-party]**. Items marked "search snippet only" were seen in a search result but the page was **not opened**. They are leads, not findings, and should not be cited as facts.

Overall result: **no published frame capture (RenderDoc / PIX / Nsight) of either Ori game or of Hollow Knight was found.** The third-party technical evidence is thin. It consists of (a) a Silksong mod page whose author describes the game's background-blur render target, (b) a Hollow Knight debug mod's feature list that shows vignette and player lighting are separate toggleable objects, (c) player reports about disabling Hollow Knight's depth-of-field blur, and (d) secondary coverage of Digital Foundry's Ori videos (the videos themselves were not opened).

## Has anyone published a frame breakdown of either Ori game or Hollow Knight (render passes, layer counts, post effects such as bloom, blur/DOF, colour grading, fog, distortion)?

### Takeaway
Not found. Searches for RenderDoc or frame-analysis breakdowns of Ori: Blind Forest, Ori: Will of the Wisps and Hollow Knight returned nothing game-specific. No "Behind the Pretty Frames" or Courrèges-style teardown of these games turned up. The closest thing to pass-level evidence is a Silksong modder's description of a low-resolution background-blur render target with multiple blur passes and a separate bloom at a fraction of screen resolution.

### Cited Findings
- **[community/third-party]** Silksong (Team Cherry's sequel, also Unity): the mod author states "The game natively renders the background at a fixed 360p resolution". The blur hides this, but the low resolution causes visible flicker in motion. — [Thunderstore: BackgroundBlurImproved v0.8.1 by alexkiri](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.1/)
- **[community/third-party]** The same mod exposes these settings, which imply the following pipeline structure:
  - `BlurTextureHeight`: "increases the resolution of the render target that displays the background blur effect", at little performance cost. The background is therefore blurred in a separate render target.
  - `BlurPassCount`: more passes raise blur intensity, at medium-to-heavy performance cost. The blur is iterative and multi-pass.
  - `BloomResolution`: Low = 1/4 of main resolution, High = 1/2. Bloom is a separate downsampled post effect.
  - `BloomBlurIterations`: the number of bloom blur iterations.
  - Disabling the blur is not recommended because "some source textures are low-res", so the background looks inconsistent without it.

  — [Thunderstore: BackgroundBlurImproved v0.8.1](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.1/)
- **[community/third-party]** The mod's to-do list includes "Allow multiple background layers blurred at different intensities". This implies that the stock game blurs background content at a single intensity, through one blur target, rather than per layer. This is my inference from the to-do wording and is not confirmed. — [same page](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.1/)
- **[community/third-party]** The same page says that large `BlurPassCount` values offset the background slightly, and that the only fix is the "renodx" mod, which also adds HDR and 16-bit rendering. This implies, but does not confirm, that the stock game renders in 8-bit LDR. — [same page](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.1/)
- **[community/third-party]** Hollow Knight (original), from a 2017 Steam discussion:
  - Players treat the background blur as a "depth of field" effect, and some disabled it with a mod from PCGamingWiki toggled with F2.
  - One user (MRK0017) reports that some areas (Fog Canyon) look worse without it "because low-resolution assets show", while indoor areas such as Soul Sanctum look better. They speculate the blur was a cost-saving choice.
  - Another user says editing the DLLs changed only the "fisheye lens". This is anecdotal and suggests a lens-distortion or perspective effect, but it is not verified.

  — [Steam Community discussion, app 367520](https://steamcommunity.com/app/367520/discussions/0/1484358860942157546)
- **[community/third-party]** Hollow Knight DebugMod lists separate toggles to "Disable the lighting around the player", "Disable the vignette drawn around the player" and "Change the camera zoom level". The player halo light and the vignette are therefore discrete scene objects or effects that a mod can switch off independently. — [GitHub seanpr96/DebugMod](https://github.com/seanpr96/DebugMod)

### Inferences
- (My inference) Silksong's background blur is a low-resolution offscreen pass (about 360p) with an iterated blur, composited behind full-resolution gameplay. Bloom is a separate quarter- or half-resolution pass. Because Silksong is Team Cherry's follow-up on the same engine family, the original Hollow Knight plausibly uses a similar "blur camera / render texture" approach, but this is **not confirmed** for the first game.
- (My inference) The Fog Canyon remark suggests the blur also hides low-resolution background art, which matches the Silksong modder's statement that some source textures are low-res. This is two independent community observations pointing the same way.

### Gaps
- No RenderDoc / PIX / Nsight capture of Ori: Blind Forest, Ori: Will of the Wisps or Hollow Knight was found. Draw order, render-target formats, layer counts, colour grading, fog and distortion passes are therefore **not found** from third-party sources.
- An Esoteric Software (Spine) forum thread (hi.esotericsoftware.com/forum/d/15204) and a GameDev.net thread (topic 703948) discuss how Hollow Knight's foreground/background blur might be achieved. One speculates the blur is baked into the art; another suggests camera stacking with Gaussian blur. **Search snippet only, not opened. Speculation in any case, not inspection.**

## What do Hollow Knight (and Ori) modding communities' technical docs reveal (shader/material names, camera setup, blur planes, lighting objects, particle systems, atlas sizes)?

### Takeaway
Very little is documented publicly in pages I could open. The Hollow Knight modding ecosystem (hk-modding/api, ModCommon, DebugMod, CustomKnight) exists, and CustomKnight reskins tk2d sprites. No opened page documented shader names (e.g. `Sprites/Default`), whether the camera is perspective, z-depth placement, blur-plane objects or atlas sizes. The Ori WotW randomizer is a native C++ client loaded via a `winhttp.dll` proxy. Its public pages describe no rendering internals.

### Cited Findings
- **[community/third-party]** The Hollow Knight modding API is hosted at github.com/hk-modding/api. Utility libraries (Kerr1291/ModCommon) and DebugMod also exist. **Search snippet only for the API and ModCommon descriptions.** DebugMod was opened (see above). — [GitHub seanpr96/DebugMod](https://github.com/seanpr96/DebugMod)
- **[community/third-party]** DebugMod's camera-zoom toggle, separate player-lighting toggle and separate vignette toggle are the only opened evidence about camera and lighting objects. — [GitHub seanpr96/DebugMod](https://github.com/seanpr96/DebugMod)
- **[community/third-party]** The Ori community GitHub organisation hosts `wotw-rando-client` ("Game Client/Mod for the Ori and the Will of the Wisps Randomizer", C++), a Rust seed generator, a Kotlin server and a Vue launcher. No repo description mentions rendering, shaders, camera or textures. — [GitHub ori-community](https://github.com/ori-community)
- **[community/third-party]** `wotw-rando-client` is loaded with a "winhttp.dll proxy file" placed next to the game. Its README does not mention IL2CPP, a Unity version, shaders, the camera or textures. — [GitHub ori-community/wotw-rando-client](https://github.com/ori-community/wotw-rando-client)
- **[journalist]** DSOGaming describes WotW as using "a 2D camera viewpoint and 3D objects for plants, objects and characters". This is a journalist's visual observation, not a capture. It is consistent with the developer's statement about 3D characters (below). — [DSOGaming WotW PC impressions](https://www.dsogaming.com/?p=136478)
- **[developer]** Jeremy Gritton (Art Director) lists dynamic lighting, physics and 3D characters as advances in Will of the Wisps. Gennadiy Korol mentions the "painterly lighting engine", parallax art and reactive environmental animation. — [Nintendo Life feature, Jan 2021](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)

### Inferences
- (My inference) The Ori WotW rando client is native C++, uses a DLL proxy and has no managed-code (BepInEx) mod framework. This suggests WotW ships as IL2CPP. **Not confirmed**: no opened page states it.

### Gaps
- No opened source names Hollow Knight's sprite/material shaders, confirms a perspective camera with sprites at z depths, names a blur-plane component, or gives texture atlas sizes. **Not found.** Likely places to look are decompiled Assembly-CSharp dumps or the HK modding Discord. Neither was accessible as an opened page.
- No Ori: Blind Forest modding documentation covering rendering was found.
- PCGamingWiki pages for all three games, which often document config keys such as blur and shader-quality settings, returned HTTP 403 to the fetch tool and could not be read. **Not confirmed.**

## Digital Foundry or similar performance analyses: resolution, frame rate, effects cut or changed on Switch, dynamic resolution?

### Takeaway
Digital Foundry covered both the WotW launch performance problems and the Switch port, but I could not open DF's own article or video. All DF content here is relayed through secondary sources. Developer statements say the WotW Switch port hit 60 fps after a rendering-pipeline rewrite and the automated removal of low-impact scene elements. Third-party resolution figures for the Switch versions (900p/720p maxima with dynamic floors) came only from unopened or low-quality pages and are **not confirmed**.

### Cited Findings
- **[developer]** Ori: WotW on Switch:
  - The first Switch build, made after the Xbox optimisation passes, ran at 24 fps.
  - Gennadiy Korol (co-founder/lead engineer) said that if any area missed its budget, "60fps would be off the table".
  - The team had to "re-imagine how the rendering pipeline worked".
  - Daniel van Leeuwen (lead artist) said "the way the game was rendered was completely rewritten to allow for a better control of where detail is preserved".
  - Art stripped "any unnecessary elements that weren't visible or barely contributed to the overall impression", using automated tools that gave each element a "visual impact" value.
  - Dynamic light rays were kept at 60 fps on Switch.
  - Streaming the seamless world "in correctly and in time" was a major challenge.

  — [Nintendo Life feature, Jan 2021](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- **[developer, relaying journalist]** In the same feature, Jeremy Gritton says "Digital Foundry did a really informative video" on the port's engineering. The feature does not restate DF's findings. — [Nintendo Life feature](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- **[developer]** Ori: WotW on Xbox Series X/S (patch notes):
  - Series X: "4K HDR locked at 120 FPS", and an "Optional 6K Supersampled mode at 60FPS outputting in 4K HDR".
  - Series S: "1080p HDR locked at 120 FPS", with an optional 4K/60 mode.
  - A Sharpness setting was added on all Xbox platforms.
  - PC gained High/Low Quality Graphics modes, where High means "Sharp, Supersampled image rendering with highest visual effect settings".
  - Fixes for "OOM and Graphics related crashes".

  — [orithegame.com release notes](https://www.orithegame.com/release-notes-ori-xbox-series-x-s/)
- **[journalist]** Ori: WotW PC launch (DSOGaming impressions): on an i9-9900K with an RTX 2080 Ti at 4K, a 101 fps minimum and 145 fps average, with "occasional stutters". The article cites reports of drops to 45 fps on Xbox One X. — [DSOGaming](https://www.dsogaming.com/?p=136478)
- **[journalist, search snippet only, not opened]** Ori: WotW Xbox launch: PureXbox reported that DF published a tech review showing launch performance issues. GameSpot's Series X review says launch stutter and tearing were gone after the update. — PureXbox (purexbox.com/news/2020/03/the_new_ori_game_is_great_but_its_having_performance_issues); GameSpot (gamespot.com/reviews/ori-and-the-will-of-the-wisps-xbox-series-x-review/1900-6417613/)
- **[unverified, search snippet only, low-quality aggregator]** The gocdkeys.com platform-comparison page lists:
  - WotW Switch: 1600x900 docked maximum (floor about 1120x720) and 1280x720 handheld maximum (floor about 896x576).
  - WotW Xbox One X at launch: dynamic 3072x1728 to about 2560x1440.
  - Xbox One: about 1600x900 to about 960x780.

  It attributes these to video analyses (plausibly DF), but this is **not confirmed**. Do not cite it as fact without DF's original.
- **[journalist, search snippet only, not opened]** Ori: Blind Forest on Switch: multiplayer.it (2019) reports 1080p/60 docked and 720p/60 handheld. **Not confirmed** from an opened page.
- **[journalist]** Hollow Knight: Silksong on Switch 2: Nintendo Life (Jim Norman, hands-on) reports a TV-mode option for 120 Hz displays where "resolution is reduced in the process". The article gives no measured figures, and the author notes that supporting 120 Hz doesn't mean it will necessarily play at 120 fps. — [Nintendo Life, Aug 2025](https://www.nintendolife.com/news/2025/08/hollow-knight-silksong-offers-buttery-smooth-performance-on-switch-2)
- **[unverified, search snippet only]** Silksong on Switch 1 at 720p/60, and Switch 2 docked at 2160p60 or 1080p120 with 1080p handheld. These come from twistedvoxel.com and dtgre.com comparison pages, which were not opened. **Not confirmed.** Nintendo's eShop listing (snippet) says only "higher resolution, improved frame rates and additional effects".

### Inferences
- (My inference) The developer's account of WotW on Switch (pipeline rewrite, automated culling of low-visual-impact elements, "control of where detail is preserved") suggests the Switch version reduced layer or element counts and probably used varying resolution. The specific mechanism (dynamic resolution, lower-resolution background layers) is **not confirmed** by any opened third-party measurement.

### Gaps
- Digital Foundry's own WotW launch analysis and WotW Switch port video/article were not opened. Their measured resolutions, dynamic-resolution ranges and the specific effects cut are **not confirmed** here.
- No DF analysis of the original Hollow Knight on Switch was found.
- No third-party analysis of which effects were cut or changed on Switch for Hollow Knight or Ori: Blind Forest was found.

## Any measurements of overdraw, texture memory or asset sizes?

### Takeaway
Not found. No opened source measured overdraw, VRAM or texture memory, or atlas and texture dimensions for any of the three games. The only quantitative render-target figure is the Silksong modder's "fixed 360p" background blur target and bloom at 1/4 or 1/2 of screen resolution.

### Cited Findings
- **[community/third-party]** Silksong background blur render target: fixed 360p. Bloom runs at 1/4 (Low) or 1/2 (High) of main resolution in the mod's settings. Whether the stock game uses 1/4 or 1/2 is not stated. — [Thunderstore BackgroundBlurImproved v0.8.1](https://thunderstore.io/c/hollow-knight-silksong/p/alexkiri/BackgroundBlurImproved/v/0.8.1/)
- **[developer]** WotW Switch: the team optimised "rendering, simulation, gameplay, graphics, streaming and memory management". No figures were given. — [Nintendo Life feature](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)
- **[developer]** WotW patch notes mention "OOM" (out-of-memory) crash fixes on Xbox. This points to memory pressure but gives no sizes. — [orithegame.com release notes](https://www.orithegame.com/release-notes-ori-xbox-series-x-s/)

### Inferences
- (My inference) Overdraw is likely a major cost in these heavily layered, alpha-blended 2D scenes. That would fit the developer's emphasis on removing barely visible elements on Switch. This is a judgment, **not a measurement**.

### Gaps
- Overdraw heatmaps, texture memory, atlas sizes and texture formats are **not found** for all three games. A Unity asset dump (e.g. AssetStudio / UABE on Hollow Knight's data files) would answer atlas sizes and formats directly, but no published dump was found among the opened pages.
- A Unity case study, "How Ori: Will of the Wisps scaled for multiple platforms" (create.unity.com/moon-studios-multiplatform-case-study, with a PDF), exists. The PDF fetch returned only binary data, so its contents are **not confirmed** here. It is a developer/vendor source and probably holds the best Switch figures.
