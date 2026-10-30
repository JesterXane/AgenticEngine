# Shipping a 2D/2.5D game on Steam (Windows, macOS, Linux, Steam Deck): native builds vs web-tech wrappers

Research date: 2026-10-30. Every cited fact comes from a page opened during this session. Facts with older publication dates are marked. Items marked "Judgment" are this researcher's own inferences, not sourced facts. Note: some pages were read through a summarizing fetch tool, so short quotes are as that tool reported them.

## Steam Deck: Verified criteria, native Linux vs Proton, and known issues for Chromium-based games

### Takeaway
Steam Deck Verified needs full controller support with correct glyphs, an on-screen keyboard path for text entry, 1280x800 (or 720p) output, no text smaller than 9 px at 1280x800, a default of 30 fps at 800p, and no launcher that needs a mouse. Valve says it has "no strong preference" between native Linux and Windows-under-Proton builds. When both exist, Valve tests the native Linux build first, and if that build has problems it publishes whichever result is better. Chromium-wrapped games (NW.js, Electron) have a record of Linux and Deck trouble: crashes, sandbox hangs, and gamescope and fullscreen bugs. The best-known case, Vampire Survivors, was only rated Verified after it moved off its web stack.

### Cited Findings
**Verified criteria (Valve, Steam Deck compatibility review page):**
- Verified requires passing every check. Most failures give "Playable", and "Unsupported" is used when Proton or the hardware blocks the game. — [Steamworks: Steam Deck Compatibility Review](https://partner.steamgames.com/doc/steamdeck/compat)
- Input: "On Steam Deck, your game must support Steam Deck's physical controls." The default configuration must expose all content, and players must not need to change in-game settings to enable it. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Glyphs must match the active device. Keyboard and mouse glyphs must not appear during default controller use. Valve recommends the Steam Input API. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Text input: the game must either call a Steamworks text-entry API to open the on-screen keyboard or offer built-in entry that works with only a controller. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Resolution: the game must run at a resolution the Deck supports. Native 1280x800 is preferred, and 1280x720 is also recommended. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Text: "the smallest on-screen font character should never fall below 9 pixels in height at 1280x800". Valve recommends aiming for 12 px and offering adjustable text size. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Performance: "the game must ship with a default configuration that results in a playable framerate", which on the Deck means 30 fps at 800p. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Seamlessness: no warnings that the Deck is unsupported. Launchers must meet the same requirements, including full controller navigation, and Valve "strongly recommends against" requiring launcher navigation to start the game. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Some anti-cheat providers and media codecs aren't supported yet. Missing middleware can make a game Unsupported. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)

**Native Linux vs Proton:**
- Valve tests a native Linux build by default if one exists. If that build fails or has significant issues, Valve tests the Windows build under Proton and publishes whichever result is more favorable. The result shows the runtime used under "Recommended Runtime", and developers can request a re-review on a platform they name. — [Steamworks compat](https://partner.steamgames.com/doc/steamdeck/compat)
- Steam Deck FAQ: "Valve has no strong preference. It comes down to whatever's the best experience." A native Linux build is "even better" if the developer can deliver and maintain a great experience. — [Steamworks: Steam Deck FAQ](https://partner.steamgames.com/doc/steamdeck/faq)
- Valve's Deck recommendations: "We recommend targeting Vulkan as your primary graphics API for best performance and battery life." Proton "includes a DirectX-to-Vulkan translation layer", and Valve suggests a well-made DirectX build may run better through it than a custom Vulkan implementation would. — [Steamworks: Steam Deck Recommendations](https://partner.steamgames.com/doc/steamdeck/recommendations)
- Other Deck recommendations: put all required functionality in the game client rather than a launcher (SetGameLauncherMode helps when a launcher is unavoidable). Open the on-screen keyboard automatically. Let mouse and joystick camera input work together. Support offline single-player. Save graphics settings per device, not in cloud saves. Support aspect ratios "much wider or taller" than 16:9 or 16:10. — [Steamworks: Steam Deck Recommendations](https://partner.steamgames.com/doc/steamdeck/recommendations)
- FAQ: "We recommend that all games have an FPS limit" for battery life, either in the game or through Valve's global limiter. The Deck disconnects from Wi-Fi while suspended. — [Steamworks: Steam Deck FAQ](https://partner.steamgames.com/doc/steamdeck/faq)

**Known Chromium/NW.js/Electron issues on Linux and Deck:**
- CrossCode (NW.js): in December 2019 the developers planned to update NW.js, "the software/engine we use to run CrossCode", hoping to "fix some of the Crash issues people experience on Linux as well as Memory Leaks on Windows". — [RPG Site, 4 Dec 2019](https://www.rpgsite.net/news/9249-deck13-and-radical-fish-games-provide-an-update-on-the-console-versions-of-crosscode)
- CrossCode community thread (created 8 Mar 2022): "the Linux version crashes on some systems, this can be fixed by updating the version of nwjs in use" (tested with NW.js 0.62.0). `--disable-gpu` is "necessary for people on radeonsi and other older drivers". One user said the fix "worked like a charm" on SteamOS on the Deck. Others reported it stopped working, and the original poster attributed the remaining failure to "a bug with gamescope or steam's game ui". Community reports, not developer statements. — [itch.io CrossCode forum: "Linux version crashes"](https://itch.io/t/1979944/linux-version-crashes)
- steamworks.js PR #49 (opened 28 Oct 2022, still open and unmerged at last check) documents passing `--no-sandbox` in Steamworks launch options to fix Linux launch failures (linked issue #42, "Error running app on Steam Deck"). The author reproduced the problem on Ubuntu 22 and Manjaro 22. `--disable-seccomp-filter-sandbox` "helped to mitigate the problem". The README text warns that no-sandbox makes running third-party code unsafe. — [steamworks.js PR #49](https://github.com/ceifa/steamworks.js/pull/49)
- Vampire Survivors 1.6 (17 Aug 2023) moved "over to the Unity game engine". The developers "made their Linux build official now too", and the release notes mention fixes for Linux launch issues and Steam Overlay problems. The GamingOnLinux author says "the performance on Steam Deck is many times better", making it a Verified experience. That article doesn't name the old engine. — [GamingOnLinux, 17 Aug 2023](https://www.gamingonlinux.com/2023/08/vampire-survivors-co-op-and-new-game-engine-upgrade-is-live/)
- Tauri on Linux (WebKitGTK, which is also what a Tauri game would use on a native Deck build): see the Tauri section below for the documented silent WebGL slow path.

### Inferences
- Judgment: for a web-tech game, the Windows build under Proton is often the safer Deck target than a native Linux Chromium build. Valve publishes the better of the two results, and the documented Linux failures (sandbox, GPU driver, gamescope) are mostly in the native Linux Chromium path. This is inferred from the sources above. No Valve page states it for Electron specifically.
- Judgment: the 9 px minimum and 1280x800 target matter more for 2D pixel-art games than for 3D. UI scale should be a design input from the start.

### Gaps
- No Valve page found on Electron, NW.js or Chromium games on the Deck. Not confirmed whether Valve tracks them as a category.
- No primary source found on WebGL2 frame pacing for Electron under Proton on the Deck. Not confirmed.
- The specific Electron-era problems in Vampire Survivors before 1.6 were not confirmed from a primary source (poncle's own post was not found). The Wikipedia and 2022 GamingOnLinux claims about Phaser and Electron appeared only in search snippets, so they are not cited here.

## Steam overlay: requirements and how web-tech games make it work, including on the Deck

### Takeaway
The overlay hooks DirectX 7-12, OpenGL, Metal or Vulkan, and needs a game that renders frames continuously. Valve's own FAQ says browser-based games typically can't do that and suggests embedding Chromium in a native app. For Electron, steamworks.js provides `electronEnableSteamOverlay()`, which turns on two Chromium switches and forces a repaint about 60 times a second. Valve's overlay page says nothing about Linux or the Deck, and community reports show the overlay failing on Linux Electron builds.

### Cited Findings
- "The overlay supports games that use DirectX 7 - 12, OpenGL, Metal, and Vulkan." It is inactive in software-rasterized games. SteamAPI_Init must be called before the graphics device is created so the overlay can hook it. — [Steamworks: Steam Overlay](https://partner.steamgames.com/doc/features/overlay)
- The overlay FAQ says the overlay needs a game that keeps drawing frames continuously, which browser-based games typically can't do, and suggests embedding Chromium in a native app as a workaround. — [Steamworks: Steam Overlay](https://partner.steamgames.com/doc/features/overlay)
- The game must be launched through the Steam client (or call SteamAPI_RestartAppIfNecessary). The overlay is off by default for "Software" app types. macOS 10.15 needs entitlements. The page gives no Linux or Steam Deck overlay details. — [Steamworks: Steam Overlay](https://partner.steamgames.com/doc/features/overlay)
- steamworks.js README: "To make the steam overlay working, call the `electronEnableSteamOverlay` on the end of your `main.js` file". Using the native module in the renderer requires `contextIsolation: false` and `nodeIntegration: true`. — [steamworks.js README](https://github.com/ceifa/steamworks.js)
- In the source, `electronEnableSteamOverlay` calls `app.commandLine.appendSwitch` with `in-process-gpu` and `disable-direct-composition`. Unless `disableEachFrameInvalidation` is set, it also runs a timer on every BrowserWindow at 1000/60 ms that calls `webContents.invalidate()` when the page isn't painting. There are no platform conditionals. — [steamworks.js index.js](https://raw.githubusercontent.com/ceifa/steamworks.js/main/index.js)
- Community reports (steamworks.js issues, surfaced by search; issue pages not opened individually, so treat as unconfirmed): `init` and `electronEnableSteamOverlay` may need to run before `app.whenReady()`. On Ubuntu 22.04 the overlay process ran but the overlay wasn't visible or clickable. — Not confirmed (search snippets only).

### Inferences
- Judgment: forcing an invalidate every frame is how steamworks.js meets Valve's "consistently render frames" requirement. It means an Electron game is never idle-throttled, which costs battery on the Deck.
- Judgment: a native renderer (OpenGL, Vulkan, D3D or Metal through SDL or similar) gets the overlay with no workarounds, as long as SteamAPI_Init runs before device creation.

### Gaps
- Not confirmed whether the Electron overlay works on the Deck, either native Linux or under Proton. No primary source found.
- No NW.js-specific overlay documentation found. Greenworks overlay status is not confirmed.
- CEF overlay integration was not researched (no source opened).

## Steamworks SDK bindings per language and their maintenance status

### Takeaway
C++ uses the SDK directly. C# has two mature wrappers, Steamworks.NET (built against SDK 1.65) and Facepunch.Steamworks (supports Unity and IL2CPP). Rust has steamworks-rs (crate 0.13.0, SDK 1.80.0). JavaScript has steamworks.js, the modern prebuilt option, and greenworks (SDK 1.62, "best-effort"). GodotSteam's GitHub repository was archived on 20 Oct 2026 and moved to Codeberg. Zig and Odin bindings weren't confirmed.

### Cited Findings
- **Steamworks.NET (C#):** "Currently building against Steamworks SDK 1.65." "fully supports Windows (32 and 64 bit), OSX, and Linux." Usable "either with Unity or your C# based Application." 510 commits and 166 open issues. No release date shown on the page. — [Steamworks.NET GitHub](https://github.com/rlabrecque/Steamworks.NET)
- **Facepunch.Steamworks (C#):** supports Windows, Linux and macOS, and Unity including IL2CPP. "Single C# dll (no native requirements apart from Steam)". MIT license. 3.8k stars, 1,320 commits, 185 open issues. SDK version and last release date are not stated. — [Facepunch.Steamworks GitHub](https://github.com/Facepunch/Facepunch.Steamworks)
- **steamworks-rs (Rust):** "Rust bindings to the SteamWorks SDK". The compatibility table lists crate 0.13.0 with SDK 1.80.0. It loads the SDK dynamically, so the redistributable must sit next to the binary (otherwise STATUS_DLL_NOT_FOUND or "Image not found"). Apache-2.0/MIT. 642 commits and 39 open issues. — [steamworks-rs GitHub](https://github.com/Noxime/steamworks-rs)
- **GodotSteam (Godot 4.x):** "An ecosystem of tools for Godot Engine and Valve's Steam. For Linux, Mac, and Windows." The repository "was archived by the owner on Oct 20, 2026. It is now read-only" and "has been moved to Codeberg" (codeberg.org/godotsteam/godotsteam). — [GodotSteam GitHub](https://github.com/GodotSteam/GodotSteam)
- **steamworks.js (Node, Electron, NW.js):** "a modern implementation of the Steamworks SDK for HTML/JS and Node.js applications", shipped as a prebuilt npm native module. It replaces greenworks, which the author found unmaintained, outdated and without TypeScript types. 637 stars, 52 open issues, 14 open PRs. No version or date on the page. — [steamworks.js GitHub](https://github.com/ceifa/steamworks.js)
- **greenworks (Node, NW.js, Electron):** "a node.js addon that allows you to integrate your HTML5 game (or app) with Steamworks". Supports NW.js 0.8 and 0.11+, Electron 1.0.0+, and "Steam SDK v1.62". It is "maintained on a best-effort basis" and "active development is not a priority". Built for Game Dev Tycoon. — [greenworks GitHub](https://github.com/greenheartgames/greenworks)
- **steamworks-rs vs Steamworks.NET SDK versions:** 1.80.0 vs 1.65. — sources above.

### Inferences
- Judgment: a binding's SDK version is a rough freshness signal. steamworks-rs (1.80) appears more current than Steamworks.NET (1.65) or greenworks (1.62).
- Judgment: the GodotSteam move to Codeberg is a hosting change, not an abandonment signal on its own. Check Codeberg for current releases.

### Gaps
- Unity has no first-party Steamworks binding that I confirmed. Unity projects typically use Steamworks.NET or Facepunch, which is not confirmed beyond those READMEs listing Unity support.
- Zig and Odin Steamworks bindings: not confirmed (not researched to a primary page).
- Current Steamworks SDK version from Valve: not confirmed.
- Release dates and last-commit dates weren't visible on most GitHub pages fetched.

## Tauri 2 webviews, Electron/NW.js size and memory, and commercial games per wrapper

### Takeaway
Tauri 2 uses the OS webview: WebView2 (Chromium, self-updating) on Windows, WKWebView (tied to the macOS version) on macOS, and WebKitGTK (from the distro package) on Linux. Tauri's own docs warn that on Linux, WebGL can silently fall onto a slow or software path that the app can't detect, and recommend a non-WebGL fallback. Electron bundles Chromium. Tauri claims a minimal app "can be less than 600KB". No sourced Electron size or memory figure was found. Confirmed commercial examples: CrossCode (NW.js), Game Dev Tycoon (greenworks, so an HTML5 wrapper), and Vampire Survivors (moved to Unity in 1.6).

### Cited Findings
- Windows: WebView2, based on Edge and Chromium. "WebView2 can update itself, you are guaranteed a relatively recent chromium build on all Windows targets." Preinstalled on Windows 11. — [Tauri 2: Webview Versions](https://v2.tauri.app/reference/webview-versions/)
- macOS: WKWebView, "updated with the regular OS updates". "unsupported macOS versions **do not** receive WebKit updates." — [Tauri 2: Webview Versions](https://v2.tauri.app/reference/webview-versions/)
- Linux: WebKitGTK (`webkit2gtk`), with the version set by the distro package. "it is very hard to compile accurate information about WebKitGTK." — [Tauri 2: Webview Versions](https://v2.tauri.app/reference/webview-versions/)
- Tauri Linux graphics page: WebGL and canvas content can "silently land on a slow path while the rest of the app looks fine", which shows up as high input latency or low frame rates while the same code runs fast in a browser. "WebGL2 context creation succeeds even when the result is backed by a software rasterizer or a slow presentation path." "WebKitGTK masks the WebGL renderer string for fingerprinting protection", so `WEBGL_debug_renderer_info` reports "Apple GPU". — [Tauri 2: Linux Graphics Issues](https://v2.tauri.app/develop/debug/linux-graphics/)
- On NVIDIA, the WebKitGTK DMABUF renderer requests buffer formats the driver doesn't provide, causing blank windows, resize flicker and Wayland Error 71. Workarounds: `WEBKIT_DISABLE_DMABUF_RENDERER=1` (gives up the faster path), `__NV_DISABLE_EXPLICIT_SYNC=1`, and `WEBKIT_DISABLE_COMPOSITING_MODE=1` (last resort). Advice: "give it a non WebGL fallback on Linux and consider exposing a setting so users can switch." — [Tauri 2: Linux Graphics Issues](https://v2.tauri.app/develop/debug/linux-graphics/)
- Tauri: apps "doesn't need to bundle a browser engine with every app", and a minimal app "can be less than 600KB in size". — [Tauri 2: What is Tauri](https://v2.tauri.app/start/)
- Electron "ships with a current version of Chromium". The performance guide gives no size or memory figures. — [Electron: Performance](https://www.electronjs.org/docs/latest/tutorial/performance)
- CrossCode runs on NW.js (developer statement, Dec 2019). — [RPG Site](https://www.rpgsite.net/news/9249-deck13-and-radical-fish-games-provide-an-update-on-the-console-versions-of-crosscode)
- Game Dev Tycoon: greenworks was built "to enable Steam integration in Game Dev Tycoon" (an HTML5 game on NW.js or Electron; which wrapper isn't stated on that page). — [greenworks GitHub](https://github.com/greenheartgames/greenworks)
- Bitburner: the repository has an `electron` folder, and the README says only that the game can be "installed through Steam". It doesn't say the Steam build uses Electron. — [bitburner-src GitHub](https://github.com/bitburner-official/bitburner-src)

### Inferences
- Judgment: for a game, Tauri's main weakness is that three different engines (Chromium, WebKit and WebKitGTK) mean three sets of rendering behavior, with the Linux one (which a native Deck build would use) having a documented, undetectable WebGL slow path. Electron and NW.js at least ship one known Chromium everywhere.
- Judgment: Bitburner's `electron` folder strongly suggests an Electron Steam build, but that is not confirmed from a primary statement.

### Gaps
- Electron and NW.js bundle size and baseline memory overhead: no sourced figure found. Not confirmed.
- No commercial Steam game shipped on Tauri was found or confirmed.
- Primary confirmation that early Vampire Survivors was Electron (rather than NW.js or another wrapper): not confirmed.
- No CEF-based Steam game examples were researched.

## macOS requirements and Linux packaging (Steam Linux Runtime)

### Takeaway
Steam has required new macOS apps to be 64-bit and Apple-notarized since 14 Oct 2019, and Steam isn't compatible with the App Sandbox entitlement. Valve's page doesn't mention Apple Silicon, universal binaries or Metal. For Linux, scout remains the default runtime for native games for backwards compatibility, Valve's repository recommends new native games target Steam Linux Runtime 4.0 (steamrt4), and sniper (3.0) is also selectable. You build inside the matching SDK container and pick the runtime in Steamworks under Installation > Linux Runtime.

### Cited Findings
- "Starting October 14th, 2019 Steam will require all new macOS Applications to be 64-bit and notarized by Apple." — [Steamworks: Platforms](https://partner.steamgames.com/doc/store/application/platforms)
- Catalina support needs `com.apple.security.cs.disable-library-validation` and `com.apple.security.cs.allow-dyld-environment-variables`. "Steam is not currently compatible with the com.apple.security.app-sandbox entitlement." Steam supports "Intel Mac, OS X version 10.11 (El Capitan), or later" (this text looks outdated). — [Steamworks: Platforms](https://partner.steamgames.com/doc/store/application/platforms)
- Linux: Steam officially supports only Ubuntu 12.04 LTS or newer and SteamOS. Valve "highly recommended that you ship 64 bit binaries". — [Steamworks: Platforms](https://partner.steamgames.com/doc/store/application/platforms)
- Native Linux titles "may select a specific version of the Steam for Linux runtime to execute under". The runtime must match the SDK used to compile. You set up a Linux launch option, then choose Installation > Linux Runtime. Vulkan is preferred, OpenGL 3.0 core if using OpenGL, and SDL 2.0 is the windowing and audio layer Valve uses and the backend for Steam Input. — [Steamworks: Developing for SteamOS and Linux](https://partner.steamgames.com/doc/store/application/platforms/linux)
- Runtimes: 1.0 scout (a soldier container plus the scout LD_LIBRARY_PATH runtime), 2.0 soldier, 3.0 sniper, and 4.0 steamrt4. Scout "is still the default when a developer publishes a native Linux game". Valve recommends targeting steamrt4 for new native games and building in a runtime container (Toolbx, Distrobox, Podman or Docker with the official SDK images). Proton mapping: Proton 11+ runs on steamrt4, Proton 8-10 on sniper, and Proton 5.13-7.0 on soldier. — [ValveSoftware/steam-runtime GitHub](https://github.com/ValveSoftware/steam-runtime)

### Inferences
- Judgment: for a new native Linux or Deck build in late 2026, target steamrt4 and build in its SDK container, not on a host distro.
- Judgment: the macOS rules that bite web-tech wrappers are notarization plus the hardened runtime (Electron and NW.js ship many helper binaries that must all be signed). Hardened-runtime details weren't confirmed from Apple, see Gaps.

### Gaps
- Apple's notarization page renders with JavaScript and returned no content. Details on the hardened runtime, notarytool and the altool retirement date are not confirmed from Apple.
- Apple Silicon and universal binary requirements on Steam, and Steam's current minimum macOS version: not confirmed (Valve's platforms page doesn't cover them and its 10.11 statement looks stale).
- Valve's gitlab.steamos.cloud SLR docs blocked automated access (Anubis bot protection), so the Debian base versions of each runtime are not confirmed.

## Frame pacing, input latency, fullscreen and controller differences between native and wrapped web games

### Takeaway
There's little primary documentation. The sourced points are these: Tauri on Linux can show high input latency and low frame rates in WebGL views. The Electron overlay workaround forces continuous invalidation. CrossCode on NW.js had a broken native-Linux fullscreen (community report) and needed a GPU flag on older drivers. Steam Input, the API Valve recommends for Deck glyphs and mixed input, is designed around native code and SDL.

### Cited Findings
- WebGL-heavy views in WebKitGTK can show "high input latency or low frame rates" while running fast in a regular browser. — [Tauri 2: Linux Graphics Issues](https://v2.tauri.app/develop/debug/linux-graphics/)
- The steamworks.js overlay helper forces `webContents.invalidate()` about every 16.7 ms and turns on in-process GPU and no DirectComposition. — [steamworks.js index.js](https://raw.githubusercontent.com/ceifa/steamworks.js/main/index.js)
- CrossCode (NW.js) on Linux needed `--disable-gpu` on radeonsi and older drivers. A Deck user saw the game run in the background with sound but no picture in Steam UI, which the thread author attributed to gamescope or Steam's game UI. The newest post says R2 and L2 triggers don't work. — [itch.io CrossCode thread, 2022](https://itch.io/t/1979944/linux-version-crashes)
- Valve says mixed mouse and joystick camera input "is automatic when using the Steam Input API", and SDL 2.0 is the backend for Steam Input. — [Steamworks: Steam Deck Recommendations](https://partner.steamgames.com/doc/steamdeck/recommendations); [Steamworks: Linux](https://partner.steamgames.com/doc/store/application/platforms/linux)

### Inferences
- Judgment: with a native SDL, GLFW or similar loop, the game controls vsync, swap interval and frame timing itself. A wrapped web game inherits the browser compositor's requestAnimationFrame cadence and has more layers between input and display. No measurement was found to put a number on this.
- Judgment: a web game reaching Steam Input from JavaScript depends on the binding (steamworks.js or greenworks) exposing the input API. Not verified for either.

### Gaps
- No measured input-latency or frame-pacing comparison between Electron, NW.js or Tauri and native builds was found. Not confirmed.
- Gamepad API vs Steam Input behavior inside Electron on the Deck: not confirmed.
- Fullscreen behavior differences (exclusive vs borderless) for Electron or NW.js on Windows and macOS: not researched to a primary source.
