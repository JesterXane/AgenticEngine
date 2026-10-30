# Platform layer choice: research notes

Date: 2026-10-30. Scope: windows, input and the web canvas for a Rust + wgpu 2D/2.5D engine (open question 15 in `DECISIONS.md`).
Fixed context (not revisited): Rust, wgpu, native Steam builds (Windows, macOS, Linux, Steam Deck), web on `wasm32-unknown-unknown` + wasm-bindgen with WebGL2, iOS Safari 15.0 as the oldest browser, full controller support for Deck Verified, deterministic fixed step.

Conventions: every fact links to a page I opened (or a file from the published crate, fetched from `static.crates.io`, which is what docs.rs renders). **Judgment** marks my own opinion. **Not confirmed** marks things I could not verify.

---

## 0. Versions and dates checked today (crates.io API)

| Crate | Latest | Date | Declared MSRV | Source |
|---|---|---|---|---|
| winit | 0.30.13 stable; 0.31.0-beta.4 | 2026-03-02; 2026-10-24 | 1.70 (0.30.x); 1.86 (0.31 betas) | https://crates.io/api/v1/crates/winit |
| gilrs | 0.11.2 (gilrs-core 0.6.8) | 2026-05-30 | 1.84 | https://crates.io/api/v1/crates/gilrs |
| sdl3 (sdl3-rs) | 0.20.0 (0.19.0 the day before) | 2026-09-07 | not declared | https://crates.io/api/v1/crates/sdl3 |
| sdl3-sys | 0.7.2+SDL-3.4.18 | 2026-10-03 | 1.85 | https://crates.io/api/v1/crates/sdl3-sys |
| SDL (C) | 3.4.18 (monthly 3.4.x releases since Apr 2026) | 2026-10-02 | n/a | https://github.com/libsdl-org/SDL/releases |
| miniquad | 0.4.11 | 2026-06-03 | 1.70 | https://crates.io/api/v1/crates/miniquad |
| glfw (glfw-rs) | 0.63.0 | 2026-09-23 | 1.56 | https://crates.io/api/v1/crates/glfw |
| steamworks (steamworks-rs) | 0.13.1 | 2026-05-05 | n/a | https://crates.io/api/v1/crates/steamworks |

winit README states MSRV 1.86 and the policy `min(sid, stable - 3)`: https://github.com/rust-windowing/winit/blob/master/README.md. All of these are below the chosen Rust 1.99.1.

---

## 1. Gamepads

### 1a. winit + gilrs

- winit has no gamepad API. FEATURES.md lists platforms only, no gamepads (https://github.com/rust-windowing/winit/blob/master/FEATURES.md). The tracking issue "Gamepad support and device events overhaul" has been open since 2019 (https://github.com/rust-windowing/winit/issues/944).
- gilrs platform table (https://gitlab.com/gilrs-project/gilrs/-/blob/master/README.md):
  - Linux/BSD (evdev): input, hotplug, force feedback.
  - Windows: input, hotplug, force feedback. Default backend is Windows.Gaming.Input (WGI), which "requires an in focus window"; XInput is an opt-in feature.
  - macOS: input and hotplug, **no force feedback** (the macOS `ff.rs` in gilrs-core 0.6.8 is an empty stub).
  - Wasm: input and hotplug, force feedback "n/a" (the wasm `ff.rs` `set_ff_state` is a no-op in gilrs-core 0.6.8). Wasm uses wasm-bindgen.
  - Steam mappings: supports SDL2 mapping strings and reads `SDL_GAMECONTROLLERCONFIG`, "which Steam uses" (README; `gilrs/src/mapping/mod.rs` `add_env_mappings`).
- Glyph detection: gilrs exposes `name()`, `os_name()`, `uuid()`, `vendor_id()`, `product_id()` (`gilrs/src/gamepad.rs`). On wasm, vendor and product are parsed out of the browser's `Gamepad.id` string with a regex (`gilrs-core/src/platform/wasm/gamepad.rs`). There is no controller "type" enum and no knowledge of the real device behind Steam's virtual pad.
- Gyro: not supported. Issue "Add support for gyroscope and accelerometer" has been open since 2021 (https://gitlab.com/gilrs-project/gilrs/-/work_items/106). No sensor code in gilrs 0.11.2 or gilrs-core 0.6.8.
- `SDL_GAMECONTROLLER_IGNORE_DEVICES` (how Steam tells SDL to hide the physical pad behind its virtual one): no reference in the gilrs 0.11.2 / gilrs-core 0.6.8 sources (I grepped them). **Not confirmed** whether this causes duplicate pads under Steam Input in practice.
- Steam-related open issues on gilrs's tracker (https://gitlab.com/gilrs-project/gilrs/-/issues?search=steam):
  - #176 "Steam Input Crash": with Steam Input enabled, a gamepad ID mismatch crashes the game; still present in 0.11 (https://gitlab.com/gilrs-project/gilrs/-/work_items/176).
  - #177 "SteamDeck WGI crash when unwrapping NonRoamableId": a Windows build under Proton on the Deck crashes, and switching to XInput avoids it (https://gitlab.com/gilrs-project/gilrs/-/work_items/177).
  - #208 (2026-10-20): WGI `NonRoamableId` fails with 0x80070057 and controller events are dropped, on gilrs 0.11.2 (https://gitlab.com/gilrs-project/gilrs/-/work_items/208).
  - #163 "Force feedback support on Steam Deck?": the reporter says gilrs input "works great on the Steam Deck" through Bevy, but they could not get rumble working (https://gitlab.com/gilrs-project/gilrs/-/work_items/163).
  - #135: crash when a Steam Remote Play Together session starts on Windows (https://gitlab.com/gilrs-project/gilrs/-/work_items/135).
  - Closed #132: gilrs-core still works around a crash "when the app is run through steam" (comment in `gilrs-core/src/platform/windows_wgi/gamepad.rs`).
- gilrs has 80 open issues (GitLab API `x-total` header).

### 1b. SDL3 (through sdl3-rs / sdl3-sys)

- SDL3's gamepad API includes (https://wiki.libsdl.org/SDL3/CategoryGamepad):
  - type detection: `SDL_GetGamepadType`, `SDL_GetRealGamepadType`, `SDL_GetGamepadButtonLabel`
  - rumble: `SDL_RumbleGamepad`, `SDL_RumbleGamepadTriggers`
  - sensors: `SDL_SetGamepadSensorEnabled`, `SDL_GetGamepadSensorData`
  - touchpads, LED, mappings (`SDL_AddGamepadMapping...`)
  - `SDL_GetGamepadSteamHandle`
- `SDL_GetGamepadSteamHandle` returns the Steam Input `InputHandle_t` for an opened gamepad. Available since SDL 3.2.0 (https://wiki.libsdl.org/SDL3/SDL_GetGamepadSteamHandle).
- The `SDL_GamepadType` enum includes `SDL_GAMEPAD_TYPE_STEAM`, Xbox 360/One, PS3/4/5, Switch Pro/Joy-Cons and GameCube. There is no separate Steam Deck value (https://wiki.libsdl.org/SDL3/SDL_GamepadType).
- **Steam virtual pad to real device:**
  - `SDL_GetRealGamepadTypeForID` first looks up Steam's virtual-gamepad info and returns the real controller type behind Steam's emulated pad (https://github.com/libsdl-org/SDL/blob/main/src/joystick/SDL_gamepad.c, around line 3184; https://github.com/libsdl-org/SDL/blob/main/src/joystick/SDL_steam_virtual_gamepad.c).
  - SDL also has hidden-device hints `SDL_HINT_GAMECONTROLLER_IGNORE_DEVICES` and `_EXCEPT` (same file, lines 162 and 168).
  - It has Steam-specific button layouts: the Deck's "QAM, 4 back buttons, L/R trackpads" (same file, around line 1260).
- **Native Deck driver:**
  - SDL has a HIDAPI driver `SDL_hidapi_steamdeck.c` that reads the Deck's gyro and reports it as `SDL_SENSOR_GYRO` (https://github.com/libsdl-org/SDL/blob/main/src/joystick/hidapi/SDL_hidapi_steamdeck.c, lines 248-253).
  - Other HIDAPI drivers: PS4, PS5, Switch, Switch 2, Xbox, Steam controller and others (https://github.com/libsdl-org/SDL/tree/main/src/joystick/hidapi).
- Web rumble: SDL's Emscripten joystick backend uses `vibrationActuator`, including trigger rumble where the browser supports it (https://github.com/libsdl-org/SDL/blob/main/src/joystick/emscripten/SDL_sysjoystick.c, around lines 215 and 591).
- Valve's own advice favours SDL: "Use SDL version 2.0.8 or above, if possible ... This version allows Steam to tell SDL to ignore input for controllers configured by Steam Input" (https://partner.steamgames.com/doc/features/steam_controller/getting_started_for_devs).
- sdl3-rs (0.20.0) wraps:
  - type and real type
  - mappings
  - `button_label_for_gamepad_type`
  - touchpads
  - `set_rumble`, `set_rumble_triggers`
  - `set_led`
  - sensor enable and data
  - power info

  These are in `src/sdl3/gamepad.rs` of the published crate.
- sdl3-rs gaps:
  - It does **not** wrap `SDL_GetGamepadSteamHandle`; no match in the sources, so you would call `sdl3-sys` directly.
  - sdl3-rs issue #297 "Gamepad and joystick input is broken" is open (opened 2026-01-05; 5 comments; the reporter saw no gamepad values when polling): https://github.com/vhspace/sdl3-rs/issues/297. **Not confirmed** whether it is a binding bug or a usage error.
- sdl3-rs README: bindings "still being built", "Expect some bugs and missing features"; the "new SDL3 features" and "update documentation" items are unchecked (https://github.com/vhspace/sdl3-rs/blob/master/README.md).

### 1c. Steam Input interplay (applies to every option)

- **Gamepad emulation** (https://partner.steamgames.com/doc/features/steam_controller/steam_input_gamepad_emulation_bestpractices):
  - On Windows, the Steam overlay "will hook traditional gamepad input APIs such as XInput, DirectInput, RawInput, and Windows.Gaming.Input" and "inject an emulated Xbox controller device".
  - "On macOS and Linux emulated controller input is provided by a driver."
  - "The controller will show up in your game as an Xbox controller."
  - So without help, a game sees an Xbox pad whatever the real device is.
- **Glyphs and type:** the same page says you can query Steam for the controller type (`GetInputTypeForHandle`), and recommends the Steam Input API for "future-proof glyph support" (`GetGlyphForActionOrigin`).
- **Gyro:** with emulation, gyro can only be bound to mouse emulation, "only ... with a single local player". The page recommends the Steam Input API for gyro.
- **Deck Verified** (https://partner.steamgames.com/doc/steamdeck/compat):
  - "On-screen glyphs must match the inputs being used, whether it's Deck, Steam Controller, or Xbox glyphs."
  - "We strongly recommend using the SteamInput API, which will automatically show the correct glyphs".
  - Text input must open the Steam on-screen keyboard through a Steamworks API, or the game must have its own controller-only text entry.
  - "30fps at 800p".
- Deck recommendations (https://partner.steamgames.com/doc/steamdeck/recommendations):
  - Recommends the Steamworks on-screen keyboard APIs.
  - Gyro and trackpad friendliness is "automatic when using the Steam Input API".
  - "We recommend targeting Vulkan as your primary graphics API".
- **steamworks-rs 0.13.1 `Input`** wraps:
  - `get_input_type_for_handle`, `get_glyph_for_action_origin`
  - action sets and digital/analog actions
  - `get_motion_data` (gyro)
  - `show_binding_panel`

  Source: `src/input.rs` of the published crate. I found no wrapper for `GetControllerForGamepadIndex`, `GetActionOriginFromXboxOrigin` or `TriggerVibration` in that file. **Not confirmed** whether `steamworks-sys` exposes them raw (likely, but I did not check).
- **Judgment:** Deck glyph compliance and gyro are best solved by the Steam Input API (steamworks-rs), whichever platform layer we pick. The platform layer still matters for the non-Steam path (web, itch, DRM-free builds) and for mapping Steam's virtual pad back to a real device. SDL3 does that mapping (real type plus Steam handle); gilrs does not.

---

## 2. Web

- **winit:** "Winit supports compiling to the `wasm32-unknown-unknown` target with `web-sys`". Officially supported browsers are "Chrome, Firefox and Safari 13.1+". Source: `src/platform/web.rs` module docs in 0.30.13, https://docs.rs/winit/0.30.13/winit/platform/web/index.html.
  - Canvas: you can pass your own `HtmlCanvasElement`, or winit creates one (`with_canvas`, `with_append`). Do not put CSS `transform`, `border` or `padding` on the canvas; resize and pointer coordinates do not account for them.
  - DPI: "The scale factor is the ratio between CSS pixels and the physical device pixels" (`Window::scale_factor`). Resize is driven by a `ResizeObserver` (`web_sys/canvas.rs`).
  - Pointer lock: `CursorGrabMode::Locked` works on the web. `Confined` returns NotSupported on the web (`window.rs`). 0.31 adds raw mouse motion under lock and `is_cursor_lock_raw()` (https://github.com/rust-windowing/winit/blob/master/winit/src/changelog/v0.31.md).
  - Touch: `touchstart`/`touchend` and pointer events are handled (`web_sys/canvas.rs`, `pointer.rs`).
  - Focus and visibility: canvas `focus`/`blur`, a `visibilitychange` listener (`event_loop/runner.rs`) and an `IntersectionObserver` for `Occluded`.
  - Frame timing: `RedrawRequested` "will be aligned with the `requestAnimationFrame`".
  - Fullscreen: "Does nothing without a transient activation"; only borderless.
  - **IME:** `set_ime_allowed` and `set_ime_cursor_area` are "Unsupported" on the web in 0.30.13. I found no web IME entry in the 0.31 changelog, so **not confirmed** for 0.31.
- **gilrs on the web:** wasm-bindgen backend, polling-based ("events are only generated when you call `Gilrs::next_event()`"), no rumble (README; wasm `ff.rs` no-op).
- **wgpu on `wasm32-unknown-unknown`:** wgpu's `Cargo.toml` uses `wasm-bindgen`/`web-sys` (`HtmlCanvasElement`, `OffscreenCanvas`) for `cfg(all(target_family = "wasm", not(target_os = "emscripten")))`. The README lists WebGL2 (🆗) and WebGPU (✅) under "Web (wasm)" (https://github.com/gfx-rs/wgpu/blob/trunk/wgpu/Cargo.toml, https://github.com/gfx-rs/wgpu/blob/trunk/README.md). This pairs directly with winit's canvas.
- **SDL3 on the web needs Emscripten:**
  - sdl3-sys: "Builds for web are supported via Emscripten (`wasm32-unknown-emscripten`)"; Emscripten builds of SDL are always statically linked (https://codeberg.org/maia/sdl3-sys-rs/src/branch/main/README.md).
  - SDL's README-emscripten covers only Emscripten and does not mention `wasm32-unknown-unknown`. With SDL main callbacks "the mainloop defaults to using requestAnimationFrame". The canvas "must not have a border or padding". Nothing is presented "until your return from your mainloop function" (https://wiki.libsdl.org/SDL3/README-emscripten).
  - SDL3 has an `emscripten` video driver (https://github.com/libsdl-org/SDL/tree/main/src/video). Its source handles pointer lock (`emscripten_request_pointerlock`), `devicePixelRatio`, keydown and text input, and fullscreen (`src/video/emscripten/*.c`).
- **wgpu with Emscripten is currently broken:**
  - Issue #10274 (open, 2026-09-07): with wgpu 30.0.0 on `wasm32-unknown-emscripten`, `__wbindgen_placeholder__` imports stop `WebAssembly.instantiate()`, "impossible to use `wgpu` ... (e.g. SDL3-based engines ...)" (https://github.com/gfx-rs/wgpu/issues/10274).
  - Issue #10407 (open): wgpu's own Emscripten example does not compile (https://github.com/gfx-rs/wgpu/issues/10407).
  - Fix PR #10515 (open): it states that "`wasm32-unknown-unknown` is (I think) the only working wasm target", and the fix needs Emscripten ≥ 6.0.10 (https://github.com/gfx-rs/wgpu/pull/10515).
  - Issue #10718 (open, 2026-10-25): no WebGPU backend under Emscripten, reported by someone using sdl3-sys (https://github.com/gfx-rs/wgpu/issues/10718).
  - wgpu's `Cargo.toml` enables only the GLES backend for Emscripten.
  - **Consequence:** SDL3 means a second wasm target (`wasm32-unknown-emscripten`), not the decided `wasm32-unknown-unknown` + wasm-bindgen. Today it would also block wgpu on the web.
- **Browser APIs at iOS Safari 15** (MDN browser-compat-data, https://github.com/mdn/browser-compat-data, files `api/Gamepad.json`, `api/GamepadHapticActuator.json`, `api/Element.json`):

  | API | Safari | iOS Safari |
  |---|---|---|
  | Gamepad | 10.1 | mirrors desktop |
  | `Gamepad.vibrationActuator` / `playEffect` | 16.4 | `false` |
  | `Element.requestPointerLock` | 10.1 | `false` |

  So on iOS: no web rumble and no pointer lock, whatever the platform layer.

---

## 3. Native quality

- **Present modes and frame pacing:** these belong to wgpu (`PresentMode::{AutoVsync, AutoNoVsync, Fifo, FifoRelaxed, Immediate, Mailbox}`; `Fifo` is the default, "Supported on: All platforms"; https://github.com/gfx-rs/wgpu/blob/trunk/wgpu-types/src/surface.rs). Either layer only supplies a raw-window-handle surface; sdl3-rs has a `raw-window-handle` feature and a `raw-window-handle-with-wgpu` example (crate `Cargo.toml`, `examples/`).
  - **Judgment:** neither layer gives better pacing on its own. Pacing is our fixed-step loop plus the wgpu present mode.
  - winit on Windows: `request_redraw` uses `RedrawWindow` → `WM_PAINT` (`window.rs` docs).
- **High-DPI:**
  - winit: `scale_factor`, `ScaleFactorChanged` (core API).
  - SDL3: pixel density (`mode.pixel_density` in the Emscripten driver). I did not open SDL's README-highdpi, so the native details are **not confirmed**.
- **Fullscreen:**
  - winit has `Fullscreen::Borderless` and `Exclusive`.
  - On macOS, borderless "is the idiomatic way for fullscreen games", and exclusive disables task switching.
  - Wayland has no exclusive mode (`window.rs` `set_fullscreen` docs).
  - 0.31-beta.3 fixed "borderless game presentation options not sticking after switching spaces" on macOS, and beta.4 fixed a Windows crash creating a DXGI surface on a fullscreen + always-on-top window (v0.31 changelog).
- **IME/text:**
  - winit: `Ime` events with preedit and commit. The 0.31 betas contain many IME fixes (macOS, Windows, Wayland) and a new `request_ime_update`/`ImeHints` API (v0.31 changelog).
  - SDL3 on X11: when `SDL_HINT_ENABLE_STEAM_SCREEN_KEYBOARD` is set, `SDL_StartTextInput` opens the Deck keyboard via `steam://open/keyboard` ("Steam Deck will have an on-screen keyboard, so check their environment variable"; https://github.com/libsdl-org/SDL/blob/main/src/video/x11/SDL_x11video.c line 152, `SDL_x11keyboard.c` line 955).
  - **Not confirmed** that Steam sets that variable in Gaming Mode; I did not find a Valve page for it. With winit we would call the Steamworks `ShowFloatingGamepadTextInput` ourselves, which the compat page allows.
- **Physical keys:**
  - winit `KeyCode` "mostly conforms to the UI Events Specification's `KeyboardEvent.code`" (`keyboard.rs`). This matches SPEC.md's "keys by `event.code`" and the Meat Grinder port.
  - SDL uses `SDL_Scancode`. **Not confirmed**: I did not open the wiki page; SDL scancodes are commonly described as USB HID based.
- **Steam overlay:**
  - winit issue #843 "Steam overlay unresponsive on Linux" (X11 XInput2 event mask) has been open since 2019 with no comments (https://github.com/rust-windowing/winit/issues/843). Current status is **not confirmed**.
  - I found no open wgpu issue about the Steam overlay (GitHub search "steam overlay" in gfx-rs/wgpu returned only unrelated 2021 issues).
  - SDL overlay compatibility: **not confirmed** by a source. SDL credits mention TF2 using SDL at Valve (https://github.com/libsdl-org/SDL/blob/main/CREDITS.md).

---

## 4. Maturity

- **winit:**
  - 62.3M downloads; 6.2k stars; 730 open issues+PRs (GitHub API).
  - 0.30.x has had 13 patch releases since 2024. 0.31 has been in beta since 2025-11-16 (beta.1) through 2026-10-24 (beta.4).
  - Maintainers meet weekly (README).
- **winit 0.30 → 0.31 breaking changes** (v0.31 changelog):
  - `ActiveEventLoop` and `Window` become traits; `create_window` returns `Box<dyn Window>`.
  - `ApplicationHandler` takes `dyn ActiveEventLoop`; `user_event` becomes `user_wake_up`.
  - `can_create_surfaces` is split from `resumed`.
  - Pointer events are unified: `CursorMoved` → `PointerMoved`, `MouseInput` → `PointerButton`.
  - Per-platform `WindowAttributes` structs.
  - Many enums become `#[non_exhaustive]`.
  - `*ExtWebSys` → `*ExtWeb`; web `canvas()` returns a reference.
  - `set_ime_*` is deprecated.
  - **Judgment:** a new engine should start on 0.31 (beta) or plan one migration. Porting a thin adapter is small.
- **gilrs:** 9.6M downloads. 0.11.0 shipped 2024-09, 0.11.1 2026-01, 0.11.2 2026-05. 80 open issues. The main repository is on GitLab.
- **sdl3-rs:**
  - 268k downloads; 396 stars; 43 open issues+PRs.
  - Breaking minor releases are frequent: 0.16 → 0.20 in about 10 months, with 0.19.0 and 0.20.0 a day apart.
  - The README says the migration is in progress and asks for contributors.
  - The underlying SDL 3.4.x is mature: 3.4.4 → 3.4.18 monthly in 2026.
- **Users:**
  - Bevy (main, 0.20.0-dev) depends on `winit = "0.30"` (https://github.com/bevyengine/bevy/blob/main/crates/bevy_winit/Cargo.toml) and `gilrs = "0.11.0"` (https://github.com/bevyengine/bevy/blob/main/crates/bevy_gilrs/Cargo.toml). **Confirmed.**
  - Fyrox depends on `winit = "0.30"` (https://github.com/FyroxEngine/Fyrox/blob/master/fyrox-impl/Cargo.toml). I saw no gilrs line there; Fyrox gamepad support is **not confirmed**.
  - A shipped Steam game using gilrs (via Bevy) on the Deck is described by the reporter of gilrs #163 ("We are developing a game which uses gilrs (through bevy) ... works great on the Steam Deck"); the title is not named.
  - Shipped Steam games using sdl3-rs: **not confirmed**. A web search found none.
  - Tiny Glade is reported as Bevy-based, but **not confirmed** to use winit or gilrs.

---

## 5. Test friendliness

- **winit 0.30:**
  - `KeyEvent` has a `pub(crate) platform_specific` field, so user tests cannot build a `KeyboardInput` event (issue https://github.com/rust-windowing/winit/issues/3606).
  - `ActiveEventLoop` has a private field, so you cannot call `ApplicationHandler` methods without a real loop.
  - `DeviceId::dummy()` and `WindowId::dummy()` exist "for unit testing".
  - Fixed for 0.31 by PR #4029, which merged `KeyEventExtra` into `KeyEvent` "to allow constructing `KeyEvent` in user test code" (https://github.com/rust-windowing/winit/pull/4029).
  - In 0.31, `ActiveEventLoop` is a trait. **Judgment:** a test double may be possible but would be heavy.
  - There is no headless backend; "Add integration testing" is still open (https://github.com/rust-windowing/winit/issues/2866).
- **gilrs:** `Gilrs::insert_event(ev)` adds an event to the queue (`gilrs/src/gamepad.rs` line 509). **Not confirmed** that a `GamepadId` can be built without a real device.
- **SDL3:**
  - `SDL_PushEvent` lets the user "push their own events", is thread-safe, and "doesn't modify the state of the device" (https://wiki.libsdl.org/SDL3/SDL_PushEvent).
  - SDL ships `dummy` (with an `evdev` variant) and `offscreen` video drivers (https://github.com/libsdl-org/SDL/tree/main/src/video; `dummy/SDL_nullvideo.c`), selectable with `SDL_HINT_VIDEO_DRIVER` (https://wiki.libsdl.org/SDL3/SDL_HINT_VIDEO_DRIVER).
  - SDL has virtual joysticks, and sdl3-rs added bindings in PR #371 (merged 2026-04; https://github.com/vhspace/sdl3-rs/pull/371).
- **Judgment:** with either layer, the engine should turn platform events into its own plain `InputEvent`/action-state types at the edge. The fixed-step simulation then consumes recorded input frames, so tests (and replays) never touch winit or SDL. That makes the layer's own testability matter less, and SDL's advantage here is real but secondary.

---

## 6. Other candidates

- **miniquad 0.4.11:**
  - It is its own graphics abstraction (GL 2/3, GLES, Metal, **WebGL 1** on wasm; https://github.com/not-fl3/miniquad/blob/master/README.md).
  - Its `Cargo.toml` has no `raw-window-handle` or wgpu dependency (grep of https://github.com/not-fl3/miniquad/blob/master/Cargo.toml).
  - The README does not mention gamepads.
  - **Judgment:** incompatible with the wgpu decision. Rejected.
- **sokol (sokol-rust):**
  - The official bindings (https://github.com/floooh/sokol-rust) pick their own GL/D3D11/Metal backend.
  - The crates.io `sokol` crate is an unrelated 0.3.0 from 2019.
  - **Judgment:** sokol_app owns the graphics context, so it conflicts with wgpu. Rejected.
- **glfw-rs 0.63:** supports raw-window-handle 0.6 (README). Its README has no web or wasm target, and GLFW gamepads are XInput/SDL-DB based (not checked in depth). **Judgment:** no web path, so rejected.
- **Hybrid (judgment, an option to consider):**
  - Native: winit for windows, keyboard, mouse and IME, plus the SDL3 gamepad subsystem only (via sdl3-sys), plus steamworks-rs Steam Input on Steam builds.
  - Web: winit, plus gilrs or our own small `navigator.getGamepads()` reader.
  - This keeps `wasm32-unknown-unknown` and gets SDL's HIDAPI drivers, gyro, rumble and Steam virtual-pad mapping on native.
  - Costs: a C dependency and build step (SDL3 built from source or shipped as a DLL/dylib), and two gamepad backends.
  - **Not confirmed:** SDL gamepad input without an SDL window on Windows (background-event hints exist but I did not verify them).

---

## 7. Summary judgment (mine)

1. winit + gilrs fits the decided web target and wgpu path directly. SDL3 does not today: it needs Emscripten, and wgpu on Emscripten is broken (wgpu #10274/#10515).
2. SDL3 is clearly stronger for controllers (gyro, rumble on macOS and web, Deck HIDAPI, real type behind Steam's virtual pad). gilrs has open Steam/Proton crash reports on its default Windows WGI backend.
3. For Deck Verified glyphs and gyro, Valve recommends the Steam Input API in any case. steamworks-rs wraps the needed calls, which narrows the gap.
4. sdl3-rs as a full platform layer is immature (README, frequent breaking releases, open gamepad bug #297).
5. Leading candidates: winit (0.31) + gilrs + Steam Input, with gilrs set to the XInput backend on Windows; or the hybrid with SDL3 gamepads on native only. The owner should choose; this is a design decision per CLAUDE.md rule 2.

## 8. Key unconfirmed points

- Whether gilrs produces duplicate pads under Steam Input (it ignores `SDL_GAMECONTROLLER_IGNORE_DEVICES`), and the current state of gilrs #176/#177/#208 with the `xinput` feature.
- Whether gilrs rumble works on the Deck (#163 is unresolved).
- winit web IME in 0.31; winit Linux Steam overlay (#843) today.
- SDL Steam overlay behaviour; SDL scancode spec; native high-DPI details (pages not opened).
- Whether Steam sets `SDL_ENABLE_STEAM_SCREEN_KEYBOARD` in Gaming Mode.
- Any shipped Steam game on sdl3-rs; whether Tiny Glade uses winit or gilrs.
- Whether `steamworks-sys` exposes `TriggerVibration` / `GetActionOriginFromXboxOrigin`.

## Process note

My first crates.io API calls sent a User-Agent string containing the owner's email address (crates.io asks for contact info in the User-Agent). Later requests used a generic User-Agent. No other data was sent.
