# Native languages and engines for Hollow Knight / Ori-class stylized 2D/2.5D games (as of 2026-10-30)

Scope note: Every Cited Finding below comes from a page that was actually opened (WebFetch) in this session. Where only a search snippet existed, the item is in Gaps or marked "not confirmed". Items labelled "Judgment" are the researcher's own opinion, not sourced fact. Vendor case studies (Unity, engine READMEs) are self-reported marketing and are flagged as such.

## Q1. Which acclaimed 2D/2.5D games were built with which language/engine?

### Takeaway
Most of the reference-class hand-drawn games (Hollow Knight, Silksong, Ori 1 and 2, Cuphead, Gris, Blasphemous, Spiritfarer) shipped on Unity (C#). The non-Unity outliers are proprietary or custom: UbiArt (Rayman Origins/Legends, Child of Light), Supergiant's C++ engine on The Forge (Hades), Nolla's C++ "Falling Everything" (Noita), Haxe (Dead Cells; Shiro's Heaps for Northgard/Wartales), XNA/FNA in C# (Celeste, Owlboy, Dust), and LÖVE/Lua (Balatro).

### Cited Findings
**Hollow Knight / Silksong (Team Cherry): Unity, C#**
- Team Cherry used Unity built-ins (2D Physics, Sprite Packer, Particle System) plus Asset Store add-ons including 2D Toolkit; Playmaker (visual scripting) was used for "all the enemies and interactive elements"; some custom scripts were written. — [Unity: Made with Unity, Hollow Knight](https://unity.com/made-with-unity/hollow-knight) (vendor page)
- Art: "hand-drawn art and traditional animation created in Photoshop and saved as simple PNGs"; shaders were basic Unity sprite shaders (sprite_default, sprite_diffuse) with minor changes; lighting was soft transparent shapes rather than a 3D lighting system. — [Unity: Hollow Knight](https://unity.com/made-with-unity/hollow-knight)
- Studio began as three developers in Adelaide (formed 2012); "Team Cherry has built each step of the journey with Unity, including getting Silksong ready to launch on Unity 6." Silksong released "September 4 on PC and major consoles." — [Unity: Hollow Knight](https://unity.com/made-with-unity/hollow-knight)

**Ori and the Blind Forest / Will of the Wisps (Moon Studios): Unity**
- Ori and the Blind Forest "instead uses the Unity engine" (contrasted with UbiArt); one large map "rendered at 1080p and 60 frames per second"; per Thomas Mahler, backgrounds are all individual components, none duplicated. ~4 years of development by a distributed team (Austria, Australia, Israel, US). Released Windows/Xbox One March 2015; Switch Definitive Edition 27 Sept 2019. — [Wikipedia: Ori and the Blind Forest](https://en.wikipedia.org/wiki/Ori_and_the_Blind_Forest)
- Unity case study: Moon has used Unity since 2009; Will of the Wisps hit "native 4k resolution running at 120 fps on Xbox Series X" and 60 fps at highest quality settings; "2D art and 3D animation" were fit into a tight memory budget; source-code access let them integrate proprietary code (no specifics). Founder Gennadiy Korol: "Unity's value for multiplatform development is incredible, a huge benefit." — [Unity: Moon Studios case study](https://create.unity.com/moon-studios-case-study) (vendor page; 2009 date conflicts with Wikipedia's 2010 studio founding, per search summary only, not confirmed)

**Cuphead (Studio MDHR): Unity**
- "All of the game's animated artwork has been drawn, penciled and inked on paper, and then colored in Photoshop"; "50,000 frames"; hand-painted watercolor backgrounds; animation at 24 fps, gameplay at 60 fps; uses Unity Sprite Renderer, Sprite Packer, 2D Physics, particles. Launched Xbox One, Windows 10, Steam. — [Unity: Made with Unity, Cuphead](https://unity.com/made-with-unity/cuphead) (vendor page; other outlets give different frame counts, not opened)

**Gris (Nomada Studio): Unity** — infobox engine Unity; team founded by ex-Ubisoft Roger Mendoza, Adrián Cuevas and artist Conrad Roset (Barcelona); platforms incl. Switch, PS4/PS5, Xbox One/Series, Windows, macOS, iOS, Android. — [Wikipedia: Gris](https://en.wikipedia.org/wiki/Gris_(video_game))

**Blasphemous (The Game Kitchen): Unity** — infobox engine Unity; Deluxe Edition on Xbox One, PS4, Switch. — [Wikipedia: Blasphemous](https://en.wikipedia.org/wiki/Blasphemous_(video_game))

**Spiritfarer (Thunder Lotus): Unity** — infobox engine Unity. — [Wikipedia: Spiritfarer](https://en.wikipedia.org/wiki/Spiritfarer). (Toon Boom Harmony animation pipeline: not confirmed, the interview page 404'd.)

**Rayman Origins/Legends, Child of Light, Valiant Hearts: UbiArt Framework (proprietary, Ubisoft Montpellier)**
- Described as "a 2.5D video game engine" letting "artists and animators to easily create content"; runs games at 60 fps above 1080p; proprietary, never licensed. Games: Rayman Origins (2011), Rayman Legends, Child of Light, Valiant Hearts, Rayman Jungle/Fiesta Run, Rayman Adventures, several Just Dance entries. In a 2019 IGN interview Yves Guillemot said it was not used as planned because its tools were hard to use and required training/support. — [Wikipedia: UbiArt Framework](https://en.wikipedia.org/wiki/UbiArt_Framework) (article flagged as outdated)

**Hades (Supergiant): custom C++ engine built on The Forge**
- Supergiant's original engine was C# on XNA (used since Bastion); during Hades development they rewrote it "using C++ based on the framework The Forge" for better performance and cross-platform support; full release + Switch launch 17 Sept 2020. — [Wikipedia: Hades](https://en.wikipedia.org/wiki/Hades_(video_game)) (rewrite-motivation sentence uncited on Wikipedia)
- The Forge README lists "most notable Supergiant Hades" among custom engines built from its building blocks. — [ConfettiFX/The-Forge README](https://github.com/ConfettiFX/The-Forge)

**Noita (Nolla Games): custom C++ engine "Falling Everything"**
- Petri Purho: "We have a custom engine called Falling Everything," "written in C++"; Lua scripting; libraries Box2D, Sean Barrett's Herringbone Wang Tiles, FMOD, SDL2 (window/input), stb_image. — [Game Developer: Road to the IGF, Noita](https://www.gamedeveloper.com/game-platforms/road-to-the-igf-nolla-games-i-noita-i-)

**Dead Cells (Motion Twin): Haxe**
- Dead Cells is listed in the Haxe games showcase as a Haxe game. — [haxe.org use cases: games](https://haxe.org/use-cases/games/)
- Art pipeline (Steve Filby, Motion Twin): characters/monsters are "3D models that we render as 2D sprites with a little homebrew tool"; models/animation "all done in 3DS Max by one guy"; backgrounds hand-drawn pixel art in Photoshop and "redrawn in normal maps" feeding a "dynamic 3D lighting system". — [80.lv interview with Dead Cells devs](https://80.lv/articles/interview-with-the-developers-of-dead-cells)

**Northgard, Evoland, Darksburg (Shiro Games): Haxe + Heaps + HashLink**
- "Heaps.io is the game engine that powers our games at Shiro"; Haxe used for "all games code and tools"; HashLink VM; tools HIDE (Heaps IDE) and CastleDB. Post by Nicolas Cannasse (Haxe creator, ~20 years at Motion Twin before Shiro), 6 April 2020. — [Haxe blog: Shiro Games Technology Stack](https://haxe.org/blog/shirogames-stack/)
- Northgard "now runs with HL and HLSDL library with the same performance" as its earlier Adobe AIR build, and is "also on consoles Nintendo Switch, PS4 and Xbox One." — [hashlink.haxe.org](https://hashlink.haxe.org/)

**Celeste (Maddy Makes Games): C#, XNA/FNA; consoles via BRUTE then (today) possible via NativeAOT**
- Noel Berry (Celeste programmer), 18 May 2025: FNA is what Celeste uses on non-Windows platforms; Celeste's console builds used BRUTE to transpile C# IL to C++. — [Noel Berry: Making Video Games in 2025 (without an engine)](https://noelberry.ca/posts/making_games_in_2025/)
- Conflicting/additional attribution: MonoGame's homepage showcase lists Celeste. — [monogame.net](https://monogame.net/) (Judgment: the showcase may refer to a specific port; Berry's first-hand account is the stronger source.)

**Owlboy (D-Pad Studio): XNA (C#)** — "still using the XNA toolset originally meant to support Xbox Live indie development" (Nov 2016). — [Game Developer: Surviving the nine-year development of Owlboy](https://www.gamedeveloper.com/design/surviving-the-nine-year-development-of-i-owlboy-i-)

**Dust: An Elysian Tail (Humble Hearts / Dean Dodrill): XNA** — infobox engine XNA; Dodrill did nearly all programming and art himself; ports to Windows, Linux/OS X, PS4 (1080p), iOS, Switch (2018). — [Wikipedia: Dust: An Elysian Tail](https://en.wikipedia.org/wiki/Dust:_An_Elysian_Tail)

**Balatro (LocalThunk): LÖVE + Lua** — "Balatro was programmed in Lua with the Löve game framework"; launched 20 Feb 2024 on Windows, PS4, PS5, Xbox One, Series X/S, Switch; Switch 2 version 25 Feb 2026. — [Wikipedia: Balatro](https://en.wikipedia.org/wiki/Balatro_(video_game))

**Slay the Spire 2 (Mega Crit): Godot (moved from Unity)** — development "initially began using Unity" and the studio "abandoned Unity and adopted the Godot engine instead" (article 12 April 2024). — [80.lv: Slay the Spire 2 is sticking with Godot](https://80.lv/articles/slay-the-spire-2-is-sticking-with-godot-leaving-unity-behind/). (Early Access 5 Mar 2026 and 3M+ sales: search snippets only, not confirmed.)

### Inferences
- Judgment: For the "Hollow Knight/Ori" tier specifically, Unity is the empirically proven path; the visual quality in those games came from art direction and hand-made assets (Photoshop PNGs, paper animation, painted backgrounds), not from exotic renderer features. Hollow Knight shipped on stock sprite shaders with fake lighting.
- Judgment: Teams that went custom (Supergiant, Nolla, Motion Twin/Shiro) were established studios with a programming core and a specific technical need (performance and console reach for Hades; pixel physics for Noita; an in-house language/toolchain for Haxe studios).
- Judgment: Proprietary art-centric engines (UbiArt) produced top-tier 2D but the tooling burden limited reuse even inside Ubisoft, a warning for a custom-engine plan.

### Gaps
- Whether Dead Cells specifically uses Heaps/HashLink (vs. another Haxe stack) was not confirmed on any opened page (Wikipedia names no engine).
- Silksong's art/render pipeline changes vs. Hollow Knight: not confirmed beyond "Unity 6".
- Ori's rendering techniques (layering, lighting, 3D-animated characters) beyond the Unity case-study phrase "2D art and 3D animation": not confirmed; no Moon Studios GDC talk was opened.
- Cuphead earlier XNA prototype claim: search snippet only, not confirmed.
- Spiritfarer's Toon Boom pipeline and Blasphemous' PowerSprite Animator usage: search snippets only, not confirmed.

## Q2. What did those teams say limited or enabled their visual quality?

### Takeaway
Enablers cited are artist-friendly pipelines (hand-drawn PNG import, Asset Store tooling, 3D-to-2D renders with normal-mapped lighting, editors like HIDE/CastleDB) and memory/perf headroom on target hardware; limiters cited are tooling difficulty (UbiArt), memory budgets (Ori), and engine defaults that force rewriting systems (Berry on Unity).

### Cited Findings
- Hollow Knight: Team Cherry relied on built-in Unity 2D features and Asset Store extensions so a tiny team could focus on art. — [Unity: Hollow Knight](https://unity.com/made-with-unity/hollow-knight)
- Ori WotW: hitting 4K/120 on Series X and fitting "2D art and 3D animation" in a tight memory budget were the cited technical achievements; source access to integrate proprietary code was the cited enabler. — [Unity: Moon Studios case study](https://create.unity.com/moon-studios-case-study)
- Dead Cells: 3D-rendered-to-pixel sprites let "one person to create a lot of animations very quickly" and modify any animation easily for gameplay; normal-mapped pixel decor lets "a torch on the left of a statue" light it from the correct direction. — [80.lv Dead Cells interview](https://80.lv/articles/interview-with-the-developers-of-dead-cells)
- UbiArt: built to let artists work directly on game environments, but tools were "hard to use" and needed training (Guillemot, 2019). — [Wikipedia: UbiArt Framework](https://en.wikipedia.org/wiki/UbiArt_Framework)
- Cuphead: 24 fps hand animation over 60 fps gameplay; 50,000 hand-drawn frames handled via Unity Sprite Packer/Renderer. — [Unity: Cuphead](https://unity.com/made-with-unity/cuphead)
- Noita: Purho said technical problems (e.g. holding 60 fps) were easier than design problems. — [Game Developer: Noita](https://www.gamedeveloper.com/game-platforms/road-to-the-igf-nolla-games-i-noita-i-)
- Noel Berry: finds Unity's default features "so lacking" he writes his own systems anyway; cites a Unity update that broke a system and forced a rewrite; uses Dear ImGui for custom level editors and live inspection; FMOD is the one proprietary tool because audio teams need dynamic control; calls Godot "the best option" if you need a big engine. — [Noel Berry 2025](https://noelberry.ca/posts/making_games_in_2025/)
- Hades rewrite was done for "better game performance and better cross platform support". — [Wikipedia: Hades](https://en.wikipedia.org/wiki/Hades_(video_game)) (uncited sentence)
- Shiro: CastleDB "one of the most important productivity tools"; HIDE editor for 2D/3D content. — [Haxe blog: Shiro stack](https://haxe.org/blog/shirogames-stack/)

### Inferences
- Judgment: None of the reference games depended on advanced GPU features; the quality bar is set by art throughput and tooling (animation import, level/set dressing editors, lighting and post-process layers, particle authoring). A new engine's differentiator for "surpassing" Hollow Knight/Ori is more likely an artist pipeline (skeletal/mesh deformation of painted art, 2D lighting with normal maps, parallax depth, high-quality particles/post) than raw rendering tech.
- Judgment: Memory and texture budgets on Switch-class hardware are the most-cited hard limit for hand-painted 2D at high resolution (Ori case study); a custom engine should plan texture streaming/compression early.

### Gaps
- No primary GDC talk or postmortem from Team Cherry or Moon Studios about renderer limits was opened; first-hand statements on what Unity limited for them are not confirmed.

## Q3. Which engines/languages have proven console ports, and how?

### Takeaway
Console paths are proven for Unity (first-party), C/C++ custom engines (native SDKs; The Forge, bgfx), C# frameworks (FNA, MonoGame; NativeAOT now viable), Haxe via HashLink/C (Shiro, Heaps), Defold (official incl. Xbox), Godot (third-party porters and W4 Games, not in open source), LÖVE (Balatro shipped on all consoles, method not confirmed), Go/Ebitengine (Switch). Rust has no first-party console story: console targets are Tier 3 at most.

### Cited Findings
- **Unity**: Ori WotW on Xbox Series X; Korol says Unity decides whether the studio can expand to a new platform at all. — [Unity: Moon Studios](https://create.unity.com/moon-studios-case-study). Silksong on "PC and major consoles". — [Unity: Hollow Knight](https://unity.com/made-with-unity/hollow-knight)
- **Godot**: "Currently, the only console Godot officially supports is Steam Deck (through the official Linux export templates)"; cited reasons are "the risks of legal liability, disproportionate cost, and open source licensing issues"; "there is no engine that is legally allowed to distribute console export templates" without licensed-developer proof. Porting companies listed (4.5 docs): Lone Wolf Technology (Switch, PS4), Pineapple Works (Switch 1 & 2, Xbox One, Series X/S, PS5; GDScript/C#), RAWRLAB (Switch), mazette! (Switch, Xbox), Olde Sküül (Switch, Xbox One, PS4, PS5), Tuanisapps (Switch), Seaven Studio (Switch, Xbox, PS4, PS5), Sickhead Games (Switch, PS4, PS5, Xbox One, Series). W4 Games offers official middleware ports for Switch, Xbox Series X/S, PS5. — [Godot docs 4.5: Console support](https://docs.godotengine.org/en/4.5/tutorials/platform/consoles.html)
- **FNA (C#)**: "has support for macOS/iOS/tvOS, Xbox (One, Series S|X), Nintendo Switch, and PlayStation 5"; developer has shipped "more than four dozen ports of XNA games". — [FNA homepage](https://fna-xna.github.io/)
- **C# NativeAOT**: "It is now possible to compile C# code for all the major console architectures" (previously JIT blocked consoles, hence Celeste's BRUTE C#-to-C++ transpile); SDL3 has console ports so a SDL3 platform layer "will 'just work'". — [Noel Berry 2025](https://noelberry.ca/posts/making_games_in_2025/)
- **MonoGame**: consoles PS4, PS5, Xbox One, Switch; "Console access requires you to be authorized for those platforms." Showcase: Celeste, Stardew Valley, Streets of Rage 4, Axiom Verge, Barotrauma, TMNT: Shredder's Revenge, Chasm, Carrion, Sweet Transit. — [monogame.net](https://monogame.net/)
- **Haxe/HashLink/C**: HL/JIT for daily dev, HL/C for release builds; they "share same runtime and semantics". — [hashlink.haxe.org](https://hashlink.haxe.org/). Shiro compiles to C for PlayStation, Xbox and Switch ports; engine supports HL/C with native APIs NVN (Switch), GNM (PS4), Xbox One. — [Haxe blog: Shiro stack](https://haxe.org/blog/shirogames-stack/). Heaps README: "Consoles (Nintendo Switch, Sony PS4, XBox One - requires being a registered developer)", contact nicolas@haxe.org; PS5 not listed. — [HeapsIO/heaps](https://github.com/HeapsIO/heaps)
- **Defold**: lists Xbox, PS5, PS4, Switch; "Microsoft Xbox support is available from Defold 1.14.0, free of charge for approved Xbox developers." — [defold.com](https://defold.com/)
- **The Forge (C++)**: supports Xbox One/Series, PS4/PS5, Switch; consoles "available only to accredited developers on request" and need a commercial license. — [The-Forge README](https://github.com/ConfettiFX/The-Forge)
- **bgfx (C/C++)**: Crypt of the NecroDancer uses bgfx on Windows, macOS, Linux, Switch and PS4; Switch builds of Unavowed, Hob's Barrow, Primordia; GNM backend for licensed PS4 devs. — [bkaradzic/bgfx README](https://github.com/bkaradzic/bgfx)
- **LÖVE**: Balatro shipped day one on PS4/PS5/Xbox One/Series/Switch (2024) and Switch 2 (2026). — [Wikipedia: Balatro](https://en.wikipedia.org/wiki/Balatro_(video_game)) (who/how ported: not confirmed)
- **Go/Ebitengine**: "Nintendo Switch™ is also supported!"; Odencat titles (Bear's Restaurant, Fishing Paradiso, Meg's Monster). — [ebitengine.org](https://ebitengine.org/)
- **XNA-era C# games** reached consoles via porters: Owlboy (BlitWorks handled ports, per search snippet only, not confirmed); Dust: An Elysian Tail on PS4 and Switch. — [Wikipedia: Dust](https://en.wikipedia.org/wiki/Dust:_An_Elysian_Tail)
- **Rust**: rustc platform list has no Xbox targets; console-related targets are all Tier 3 (no official builds, "may or may not work"): `aarch64-nintendo-switch-freestanding` (no_std only), `armv6k-nintendo-3ds`, `armv7-sony-vita-newlibeabihf`, `mipsel-sony-psp`, `mipsel-sony-psx`; no PS4/PS5 target. — [rustc Platform Support](https://doc.rust-lang.org/rustc/platform-support.html)
- **Bevy**: 0.20 release notes do not mention console support. — [Bevy 0.20](https://bevy.org/news/bevy-0-20/)
- **Hades** shipped on Switch at 1.0 (Sept 2020) on the C++/The Forge engine. — [Wikipedia: Hades](https://en.wikipedia.org/wiki/Hades_(video_game))

### Inferences
- Judgment: Console SDKs are C/C++ under NDA; any language that compiles to native code via C/C++ or an AOT path (C, C++, Haxe→HL/C, C# NativeAOT/BRUTE, Zig/Odin via C ABI) can reach consoles. Rust can likely be made to work privately under NDA, but there is no public Tier 1/2 target, so it is "not confirmed" for shipped commercial console games in this research.
- Judgment: Godot console ports work in practice but depend on paid third parties, which adds cost and schedule risk compared with Unity's in-house console support.

### Gaps
- Rust games shipped on PlayStation/Xbox/Switch: no primary source found (not confirmed either way).
- How Balatro's LÖVE console ports were built: not confirmed.
- Dead Cells' console toolchain (HL/C or other): not confirmed for Dead Cells specifically.
- Whether FNA console support today uses NativeAOT vs. BRUTE: the FNA homepage did not say.

## Q4. Maturity, licensing and business risk of each engine/language as of 2026

### Takeaway
Unity: mature, console-proven, runtime fee canceled (Sept 2024) but seat prices rose again in Jan 2026, so pricing risk is ongoing. Godot: MIT, donation-funded Dutch foundation, fast release cadence (4.7 June 2026, 4.8 beta), now with a breakout commercial hit (Slay the Spire 2), but consoles are third-party. Bevy: still pre-1.0 (0.20, Oct 2026) with breaking changes every ~4-6 months and no console support. FNA/MonoGame/Defold/Heaps: free, permissive, console-capable with registration.

### Cited Findings
**Unity**
- 12 Sept 2024: "we've made the decision to cancel the Runtime Fee for our games customers, effective immediately"; return to seat-based subscriptions; Personal free, ceiling doubled $100k→$200k; splash screen optional for Personal on Unity 6; Pro +8% to $2,200/seat/yr from 1 Jan 2025; Enterprise +25%, required above $25M. — [Unity blog: Unity is canceling the Runtime Fee](https://unity.com/blog/unity-is-canceling-the-runtime-fee)
- Announced 10 Nov 2025: "Unity Pro and Enterprise will see a 5% price increase, starting January 12th, 2026"; Pro "$2,310/yr per seat" or "$210/mo"; Personal available up to $200,000 revenue/funding; Pro/Enterprise/Industry no longer include Havok Physics from Unity 6.3. — [Unity: Changes to subscription plans and pricing](https://unity.com/products/pricing-updates)

**Godot**
- Godot Foundation is "Stichting Godot" (Dutch non-profit), formed 23 Aug 2022; "The Godot Project is funded entirely by donations"; the Foundation "does not own the Godot Project"; engine "released under the MIT license". — [godot.foundation](https://godot.foundation/)
- Releases: 4.0 (1 Mar 2023), 4.3 (15 Aug 2024), 4.4 (3 Mar 2025), 4.5 (15 Sep 2025), 4.6 (26 Jan 2026), 4.7 (18 Jun 2026), 4.7.2 (18 Aug 2026); 4.8 in beta. — [Godot download archive](https://godotengine.org/download/archive/)
- Consoles not in the open-source engine (see Q3). — [Godot docs 4.5](https://docs.godotengine.org/en/4.5/tutorials/platform/consoles.html)
- Slay the Spire 2 moved from Unity to Godot. — [80.lv](https://80.lv/articles/slay-the-spire-2-is-sticking-with-godot-leaving-unity-behind/)
- Noel Berry calls Godot "the best option" if a big engine is needed, valuing its open-source community model. — [Noel Berry 2025](https://noelberry.ca/posts/making_games_in_2025/)

**Bevy (Rust)**
- Release dates: 0.12 (4 Nov 2023), 0.13 (17 Feb 2024), 0.14 (4 Jul 2024), 0.15 (29 Nov 2024), 0.16 (24 Apr 2025), 0.17 (30 Sep 2025), 0.18 (13 Jan 2026), 0.19 (19 Jun 2026), 0.20 (8 Oct 2026); news page doesn't mention 1.0. — [bevy.org/news](https://bevy.org/news/)
- 0.20: 817 PRs, ~227 contributors; migration guide 0.19→0.20 with breaking changes (BSN scene syntax `@` prefixes, `VariantDefaults` removed, custom shaders moved from WGSL dialect to WESL `.wesl`, DLSS SDK update required); Solari path tracer; custom sprite shader materials and extendable 2D mesh materials; no standalone editor yet (Feathers UI described as building blocks for a scene editor); 1.0 and consoles not mentioned. — [Bevy 0.20](https://bevy.org/news/bevy-0-20/)

**FNA / MonoGame / Defold / Heaps / Haxe**
- MonoGame: owned by the MonoGame Foundation, a 501(c)(3) funded by donations; no subscription/royalty/runtime fees. — [monogame.net](https://monogame.net/)
- FNA: XNA 4.0 Refresh reimplementation focused on accuracy; uses only FOSS. — [FNA](https://fna-xna.github.io/)
- Defold: "Free forever & source available under a developer-friendly license" (license not named on page), "No runtime fee"; owned by the Defold Foundation. — [defold.com](https://defold.com/)
- Heaps: MIT; consoles for registered developers by contacting the maintainer. — [HeapsIO/heaps](https://github.com/HeapsIO/heaps)
- Haxe studios run their stack on HashLink with a small core team; HL/C used for release builds. — [hashlink.haxe.org](https://hashlink.haxe.org/), [Haxe blog: Shiro stack](https://haxe.org/blog/shirogames-stack/)

**Language notes (C#, Go, Odin, C)**
- Modern C# (2025) is "a great middle-ground" between speed and ease; hot reload via `dotnet watch`; reflection helps editor tooling; NativeAOT enables consoles. — [Noel Berry 2025](https://noelberry.ca/posts/making_games_in_2025/)
- Odin: "Solar Storm," a turn-based sci-fi artillery game "built with Odin and Sokol, released on Steam." — [floooh/sokol README](https://github.com/floooh/sokol)
- Go: Ebitengine runs on Windows, macOS, Linux, FreeBSD, web (Wasm), Android, iOS, Switch. — [ebitengine.org](https://ebitengine.org/)

### Inferences
- Judgment: Unity's business risk has shifted from "per-install fee" to "steady annual seat-price increases and feature unbundling" (e.g. Havok removed from Pro). Not catastrophic for a small studio, but the 2023 episode drove at least one major studio (Mega Crit) away permanently.
- Judgment: Bevy's cadence (two to three breaking releases per year, no 1.0, no editor, no consoles) makes it high-risk as the foundation of a commercial console-bound 2D game in 2026; it may be fine as a library (ECS) inside a custom engine, which is how Tiny Glade reportedly uses it (not confirmed).
- Judgment on languages for a custom engine: C++ has the lowest console friction and the deepest middleware (The Forge, bgfx, FMOD, Box2D); C# (with FNA/SDL3 + NativeAOT) has the best proven indie-2D track record (Celeste, Stardew, Owlboy, Dust) plus fast iteration; Haxe is proven but the ecosystem is small; Rust is attractive for safety but console status is unproven publicly; Zig/Odin/C are viable via C ABI but have few shipped commercial games (one Odin+Sokol Steam title found). Swift and JavaScript/TypeScript have no console-shipped engine found in this research (not confirmed either way).

### Gaps
- Defold's actual license name and Foundation governance details: not on the opened page.
- Godot Foundation board/governance and W4 Games relationship: not on the opened page.
- Zig, Swift, JS/TS shipped console games: no sources found.
- Macroquad, Raylib commercial track records and console support: no sources opened (raylib Steam titles not found via search).
- Love2D official console support: none found; Balatro's porting method unknown.
- Slay the Spire 2 sales/launch figures: search snippets only.

## Q5. For a custom engine: which low-level libraries are used in shipped commercial games?

### Takeaway
SDL (SDL2 in Noita; SDL3 under FNA and Noel Berry's current stack) is the most proven platform layer and has console ports; bgfx has the longest commercial list including Switch/PS4 titles; The Forge powers Hades and supports all current consoles under a commercial license; Sokol has a handful of Steam releases; wgpu and raylib were not confirmed in shipped commercial games in this research.

### Cited Findings
- **SDL3**: official release adds a GPU API ("access to modern 3D rendering and GPU compute in a cross-platform way"), main callbacks, dialog, filesystem/storage, camera, pen, audio stream APIs (release tagged 3.2.0, 21 Jan; year not shown on page, judged to be 2025). — [SDL release-3.2.0](https://github.com/libsdl-org/SDL/releases/tag/release-3.2.0)
- Noel Berry uses SDL3 for windowing/controllers/rendering, SDL GPU for D3D/Vulkan/Metal, and notes SDL3 has console ports for the major platforms; FNA uses SDL. — [Noel Berry 2025](https://noelberry.ca/posts/making_games_in_2025/)
- **SDL2** used by Noita for window and input. — [Game Developer: Noita](https://www.gamedeveloper.com/game-platforms/road-to-the-igf-nolla-games-i-noita-i-)
- **bgfx** (BSD-2-Clause): users include Crypt of the NecroDancer (incl. Switch, PS4), Guild Wars 2, Minecraft, Football Manager 2018/2024, Griftlands, Heroes of Hammerwatch, Galaxy Trucker, AirMech, Switch versions of Unavowed/Primordia/Hob's Barrow; backends D3D11/12, Metal, GL, GLES, Vulkan, WebGL2, WebGPU (Dawn), GNM. Rotwood listed as upcoming. — [bgfx README](https://github.com/bkaradzic/bgfx)
- **The Forge** (Apache 2.0 for PC/mobile/Steam Deck; commercial for consoles): Windows DX12, Steam Deck Vulkan, macOS/iOS Metal, Android, Quest, Xbox, PlayStation, Switch; used by Supergiant's Hades. — [The-Forge README](https://github.com/ConfettiFX/The-Forge)
- **Sokol** (zlib): standalone C headers; sokol_gfx backends GL/GLES3/WebGL2, Metal, D3D11, WebGPU, Vulkan (experimental); shipped: Solar Storm (Odin+Sokol, Steam), Spanking Runners/Samogonki (Steam), Sul Rim (MMORPG). — [sokol README](https://github.com/floooh/sokol)
- **Heaps/HashLink + HLSDL** used by Northgard. — [hashlink.haxe.org](https://hashlink.haxe.org/)
- Other middleware used by shipped 2D games: Box2D, FMOD, Lua, stb_image (Noita) — [Game Developer: Noita](https://www.gamedeveloper.com/game-platforms/road-to-the-igf-nolla-games-i-noita-i-); Dear ImGui for editors, FMOD for audio — [Noel Berry 2025](https://noelberry.ca/posts/making_games_in_2025/)

### Inferences
- Judgment: A low-risk custom stack for Steam (Win/macOS/Linux/Deck) plus later consoles is SDL3 (platform + SDL_GPU) or bgfx for rendering, Dear ImGui for tools, FMOD for audio, written in C++ or C# (NativeAOT). SDL3 and bgfx both have console paths; The Forge is the heavier, console-licensed option.
- Judgment: wgpu is the natural Rust-side choice but lacks console backends in what was checked; using it would tie console ports to custom work.

### Gaps
- wgpu in shipped commercial games: not confirmed (no page opened).
- raylib in shipped Steam/console commercial games: search found only itch.io listings; not confirmed.
- SDL3 commercial shipped titles (beyond FNA-based games implicitly): not confirmed by a named list.
- Tiny Glade's engine (modified Bevy ECS + custom Vulkan renderer) is claimed only on community forums; not confirmed.
