# Window host (`engine/host`, crate `engine-host`)

Runs a game in a native window or a browser canvas: the fixed-step loop, input and size fitting from `engine-platform`, driven by winit (windows, keyboard, pointers, the canvas) and gilrs (gamepads). **Decided** (Oct 30): Phase 1 step 8 (`DECISIONS.md`, "Window host"); the window surface in Phase 3a step 7 ("Window surface", Oct 31). Steam Input is not wired in yet; it needs steamworks-rs, which is not yet approved.

## Game hookup (`Game`, `Config`)

- A game implements `Game`:
    - `config()`: its title, step rate, stall caps, `Fit`, wheel line size and `graphics` (`GraphicsConfig`: MSAA samples, default 4; quality factor, default 1; an optional dynamic-resolution budget in milliseconds; vsync, default on; bar color, default black; `hdr`, default on, used where the device can render it).
    - `bind(&mut ActionMap)`: its action bindings, applied once.
    - `input(event, &mut ActionMap)` (track G, M2; **Decided** 2026-11-11, `DECISIONS.md`, "Track G, M2 on-screen controls as built"): optional. Every input event comes through it on its way to the action map, focus loss included; the default passes it straight on, as the host itself used to. A game with on-screen touch controls owns them and feeds the event through them (`controls.feed(event, map)`).
    - `touch_controls()` (**Decided** 2026-11-11, `DECISIONS.md`, "Track G, the modules' second passes": it stays, since the host cannot flush controls it cannot reach): optional; the game's `TouchControls`, which the host flushes before each step (see the runner).
    - `step(&InputFrame)`: one fixed step.
    - `draw(alpha, &Viewport)`: called each frame before the host renders, for anything that isn't the scene.
    - `scene()`: the `Scene` the host renders (default none, which draws just the clear color). `clear_color()`: default black.
    - `render(graphics, target) -> bool` (Nov 1, `DECISIONS.md`, "Host render hook"): called each frame after `draw`. False, the default, has the host render `scene()`. True means the game drew the frame itself into `target` (the host's offscreen target at the render scale's size), for example several scenes composed into one with `Target::copy_from`; the host presents it as usual. The window smoke test draws every other frame itself, including after its device loss.
    - `load(&mut Graphics)`: loads atlases, shapes and fonts into `graphics.renderer` with `graphics.gpu`, and can turn on the overlay. It's called once the GPU is ready, and again with a new renderer after a device loss.
    - `focus_changed(bool)`: shows or hides its pause screen.
    - `audio()`, `audio_started(sender, info)` and `audio_state_changed(state)`: the game's mixer and the output's sender and state (`docs/spec/audio.md`; Nov 9, `DECISIONS.md`, "Track G wave 1, the builders' questions"). Natively `run` starts the output before the first frame, and the runner passes it focus and updates it each frame. Nothing starts on the web yet.
    - `audio_report(report)`: the report back from the audio thread, once a frame after the draw while the output runs (natively): the graph's counters, each music player's frames taken and the voices that have ended (`docs/spec/audio.md`, "The report back from the audio thread"; `DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped format"). Its tests are in `engine/host/tests/audio_hookup.rs`; first run 2026-11-12, natively (the file is native only): all pass. The command queue the `Sender` feeds holds 16,384 records (`audio_native::QUEUE_CAPACITY`), sized for samples on their way to the PCM arena and the music rings (`docs/spec/audio.md`, "The host hookup"). A `MusicFeeder` leaves its last 1024 records for commands (`docs/spec/audio.md`, step 6, "The feeder spreads a big fill"; `DECISIONS.md`, 2026-11-12, "Track G, M3's demo: music prefill and rate on filters"); `a_full_music_prefill_leaves_room_for_the_commands_after_it` in the same test file checks M3's demo case through the runner (added and run Nov 12, passing). The sound loader leaves the same room (`a_big_sound_load_leaves_room_for_the_commands_after_it`, added and run Nov 12, passing).
    - `audio_load::SoundLoader` loads a FLAC or WAV file's bytes into the audio graph's PCM arena, a slice a frame (`docs/spec/audio.md`, "The loader"). It is why the host depends on `engine-audio-decode`. Its tests are `engine/host/tests/audio_load.rs`; first run 2026-11-12, natively and in WebAssembly (Node): all pass.
    - `after_present()` (track G, M14): called at the end of every frame, after presenting (or, with no display yet, after the steps and draw), where the game writes the saves it marked in its steps (`Slots::flush_pending`).
    - `wants_quit()`: optional.
- `run(game)` owns the window, clock and loop. Natively it returns when the window closes or the game quits. On the web it returns at once, and the browser's animation frames drive the loop.

## Runner (`Runner`)

The loop's logic without a window, generic over a `Clock`, so tests run it with the test kit's `FakeClock`:

- **`frame()`** reads the clock, runs the due steps (each with `ActionMap::take_step()`), then draws. Before each step's input is taken it flushes the game's on-screen controls into the action map (`Game::touch_controls`, `TouchControls::flush_into`), so a release the controls made between events (a layout switch, the game turning them off) is in that step's frame. **Decided** 2026-11-11 (same row): the host flushes the controls before each step.
- **`handle(InputEvent)`** gives the event to `Game::input`, which by default hands it to the action map, and `resize(w, h)` refits the viewport.
- **`set_focused(false)`** pauses the `Pacer`, sends `FocusLost` through `Game::input` to the action map (releasing everything, the game's controls too), and tells the game. Frames keep drawing. `set_focused(true)` resumes without catching up and tells the game. Repeats are ignored.
- **`set_safe_area(SafeArea)`** (track G, M1): the window host reads `Window::safe_area()` each frame (winit sends no event when it changes), scaled like the surface on the web, and the runner keeps it through resizes in the viewport it fits (`Viewport::safe`). The example pages use `viewport-fit=cover` so the page fills the display and the insets apply (`tests/pages.rs`).
- **`set_scale_factor(f64)`** (track G, M2; `DECISIONS.md`, 2026-11-09, "Track G wave 2: M2 ...": sizes in points): the window host reads `Window::scale_factor()` each frame beside the safe area (device pixels per point: the browser's `devicePixelRatio`), multiplied by the surface's clamp on the web so it is in the surface's pixels, and the runner keeps it through resizes in the viewport it fits (`Viewport::with_scale_factor`, giving `Viewport::point`). Until the host reports one, a point is one logical pixel.
- **`after_present()`** calls the game's `after_present`.

Mine, not asked (M2 host wiring):
- **Focus loss goes through the hook** like any event, so the controls let go together with the map.
- **The scale factor is read every frame,** like the safe area, rather than from winit's scale-factor event; a changed value refits the viewport.
- **The flush runs before every step,** so with several steps in one frame a release made in one step is in the next step's frame.

Tests: `tests/runner.rs` (the cases from `a_game_is_given_each_event_on_its_way_to_the_map` on are M2's: the input hook, the flush and the scale factor; written first; first run 2026-11-12, natively and as Wasm in Node: all seven pass). The whole file, M1's safe-area cases included, ran natively on 2026-11-13: 15 pass.

## Translation (`translate`)

- **Keys:** by physical code. winit 0.31's `KeyCode` is the keyboard-types crate's `Code`, named by the W3C values, so `Key::from_code(code.to_string())` maps all 154 engine keys (tested).
- **Synthetic key events are ignored.** winit sends synthetic presses on focus for keys already held, and they would count as new presses (winit's `KeyboardInput::is_synthetic` docs).
- **Pointers:**
    - Positions go through `Viewport::to_logical`.
    - The mouse is id 0 and the pen is id 1 (tablets report one tool). Contact maps to Left and barrel to Right.
    - Each touch gets a fresh id from 2 up, assigned on `PointerEntered` and dropped on `PointerLeft`. The system may reuse finger ids (winit's `PointerSource::Touch` docs).
    - Mouse buttons past Forward are dropped.
- **Wheel:**
    - In logical pixels. Line steps count the game's `wheel_line_px`.
    - Signs follow the browser's WheelEvent, so positive dx and dy scroll toward the right and bottom edges (Pointer Events 4, section 12). winit's sign is the reverse, so it is negated, with `0.0 - v` so a still axis is never -0.0 (which would hash differently).
- **Gamepads:**
    - gilrs buttons map by Standard Gamepad position: gilrs's `LeftTrigger` is the shoulder and `LeftTrigger2` the trigger, whose analog value becomes `PadAxis::LeftTrigger`. `C`, `Z` and `Unknown` are dropped.
    - Stick Y is negated: gilrs reports up as positive on every platform (`gilrs_core::IS_Y_AXIS_REVERSED`), and the engine's up is −1.
    - The pad slot is gilrs's `GamepadId`.

Tests: `tests/translate.rs`.

## Mouse look (`mouse_look`, track G M5 step 5)

**Decided** (Nov 9): `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13" (a delta action kind shared with mouse look; design `docs/design/g-controls-fpview.md`, M2-Q4 A and M5.6 step 5: pointer lock on click and raw motion into M2's delta kind). The tests were written first; first run 2026-11-12: all pass (see Tests below).

- **`Game::mouse_look()`** (default false), read every frame: whether the game wants mouse look. A game turns it off under its menus.
- **On a click:** a mouse button press (`PointerDown` from the mouse, not a touch or pen) while the game wants it and the lock doesn't hold asks the window for it: `CursorGrabMode::Locked`, natively falling back to `Confined` where locking isn't supported (winit's `CursorGrabMode` docs: X11 can't lock), and natively the cursor is hidden. **That click is swallowed** (**Decided** 2026-11-12, `DECISIONS.md`, "Track G, M5 steps 1 to 5 and 8 as built", answer 1): its press and the release of the same mouse button never reach the game (`MouseLook::swallows`); only later clicks do. A refused request still swallows its click and waits for the next one.
- **Motion:** while the lock holds, winit's raw `DeviceEvent::PointerMotion` becomes `InputEvent::MouseMotion { dx, dy }` in logical pixels (times the surface's clamp, then `Viewport::length_to_logical`), which `ActionMap::bind_delta(action, DeltaSource::MouseMotion)` sums per step (`docs/spec/platform.md`). Motion that isn't finite is dropped. `engine_core::first_person::Look` turns the deltas into angles.
- **Letting go:** when the game stops wanting it, or the window loses focus or is occluded, the host releases the grab and shows the cursor. On the web the page's lock is granted a little after the request and the browser ends it on Escape without telling winit, so each frame the host reads `document.pointerLockElement`: motion goes through only once the page has the lock, and a lock the page lost is let go (the next click asks again).
- **The logic** is `MouseLook` (`pressed`, `swallows`, `lock_result`, `frame`, `motion`), headless; the window host calls it and does what it returns (`Grab::Lock`, `Grab::Release`).
- **Sources:** winit-web 0.31.0-beta.4 asks for the lock with `unadjustedMovement` where the browser has it (`src/lock.rs:42-61`) and reports raw motion converted to physical pixels (`src/event_loop/runner.rs:337-344`), so the web's motion is in device pixels. **Not confirmed:** what unit native raw motion is in (winit's docs say "unspecified units"; on Windows it is raw mouse counts), so natively one count is taken as one device pixel; whether winit-web's request runs inside the click's user activation, which the browser requires (MDN, Pointer Lock API, cited as [S12] in the design).
- **Speed across builds** (**Decided** 2026-11-12, same row, answer 2): the engine passes motion through as it arrives, so native raw counts and the web's device pixels may feel different at one sensitivity; the game ships a default sensitivity per build, tuned on devices. Nothing in the host scales it.
- **Per-pose GPU goldens** for the first-person view wait for the prototype's hunt scene (same row, answer 3; `docs/spec/render.md`, "First-person view").
- **Mine, not asked:** a game method read every frame rather than a `Config` field (so menus can turn it off); any mouse button locks; the swallowed release is the same button's; the `Confined` fallback and hiding the cursor natively (the page's lock hides it on the web); releasing on focus loss; raw counts as device pixels natively.

Tests: `tests/mouse_look.rs` (nothing locked before a click; a mouse click asks only when wanted, not for touches, pens or moves; a refused lock; no second request while locked; motion in logical pixels, through a clamped surface, non-finite dropped; letting go when unwanted and on focus loss; the web's late grant and Escape; the locking click's press and release swallowed, later clicks passed on, nothing swallowed when mouse look isn't wanted, a refused lock's click swallowed, other events never swallowed). `tests/browser.rs`: the host test's game wants mouse look, and a mouse `pointerdown` on the canvas makes exactly one pointer-lock request (counted by a stand-in for `requestPointerLock`, since the lock itself needs a real window). First run 2026-11-12: `tests/mouse_look.rs` 15 of 15 natively and as Wasm in Node; the browser check passes in headless Chrome on SwiftShader and on WebGPU.

## Gamepads

- gilrs uses its **XInput** backend on Windows (`default-features = false, features = ["xinput"]`).
- gilrs's default filters are replaced. The dpad-axes-to-buttons and jitter filters are kept; its dead zone filter is dropped, because the engine applies its own dead zone per binding. With custom filters, gilrs's docs say to update its state by hand, so the host does (my judgment).
- gilrs polls; the host drains its events at the start of each frame.

## Focus

- The host treats the game as focused while the window has focus and is not occluded. Each change calls `Runner::set_focused`.
- winit reports `Occluded` on the web, including for hidden pages through `visibilitychange` (winit-web source). It does not report it on Windows (winit's `WindowEvent::Occluded` docs), so a minimized window pauses only through its focus loss.

## Web

- The canvas is appended to the page and styled to fill its parent. winit reports its size in device pixels.
- **Browser gestures** (track G, M2; **Decided** Nov 9, `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13": the page uses `touch-action: none`): each example page's stylesheet has `canvas { touch-action: none; }`, so the browser's own panning and zooming stay off the game's canvas and on-screen controls get every touch. `tests/pages.rs` checks every page for the rule. Written first; first run 2026-11-12: passes.
    - **The host sets it too** (**Decided** 2026-11-11, `DECISIONS.md`, "Track G, the modules' second passes"): `CANVAS_STYLE`, the inline style the host gives the canvas it creates, has `touch-action: none` beside the fill, so a page without the rule is still covered. `tests/pages.rs` checks the list; `tests/browser.rs` reads the property back from the real canvas. Written first; first run 2026-11-12: `tests/pages.rs` passes, and in headless Chrome (SwiftShader and WebGPU) the canvas reads back `touch-action: none`.
    - **Mine, not asked:** the page's rule is on `canvas` (the host appends the canvas, so the page can't name it) and not on the page's other elements (the itch.io start page's menu keeps normal touch).
    - **Not built:** the design's headless-Chrome check of the canvas's computed `touch-action` (it needs the example pages served to the browser test, which the host's browser tests don't do), an edge guard against Safari's back swipe (design M2-Q10 B: only if the iPhone check shows it), and the iPhone and S24 checklist.
- **A touch lost mid-press** (design M2-Q10): a finger that leaves without lifting comes from winit as `PointerLeft` and becomes `PointerGone`, which releases whatever it held, an on-screen control included (`tests/translate.rs`, `a_touch_that_leaves_mid_press_lets_go_of_what_it_held`; written first; first run 2026-11-12, natively and as Wasm in Node: passes). **Not confirmed:** that winit-web turns a browser `pointercancel` into `PointerLeft`. The design found no `pointercancel` listener in winit-web 0.31.0-beta.4, and only a real device shows whether the `pointerout` that may follow one arrives. Losing focus releases everything either way.
- Each redraw requests the next animation frame.
- The clock is `performance.now()`, since `Instant` is a stub on `wasm32-unknown-unknown`.
- `HostWallClock` (track G, M14) is the platform `WallClock`: `Date.now()` on the web, `SystemTime` natively; a clock before 1970 reads 0 (`tests/wall_clock.rs`; first run 2026-11-13, natively and as Wasm in Node: passes).
- **`LocalStorageBackend`** (web only):
    - One key per game, `agentic-save:<namespace>`, holding the same save text as a native file.
    - Corrupt saves move to `agentic-save:<namespace>.corrupt-<n>`.
    - Storage is looked up on every call, so blocked storage (where reading `window.localStorage` throws), missing storage and full storage all become errors that the save store degrades on.
    - `list` scans the page's keys with the prefix (without set-aside copies) and `remove` deletes one key (track G, M14). Their tests in `tests/browser.rs`, first run 2026-11-13 in headless Chrome (SwiftShader): the file's 7 pass.

## Quality tiers (`quality`, 3b-P gate)

`DECISIONS.md`, the "3b-P gate, traits 33 and 34" rows and "3b-P gate, quality tiers in the API".
- **`GraphicsConfig::quality`** takes `Quality::{Auto, High, Medium, Low}`, Auto by default:
    - **High:** 4× MSAA, render scale 1, every effect.
    - **Medium:** 4× MSAA, render scale 0.75, every effect.
    - **Low:** 1× MSAA, render scale 0.75, no motion blur.
    - **Auto** picks High natively (desktop, Deck), Medium on WebGPU (phones, WebGPU browsers) and Low on WebGL2.
- **Overrides:** `samples`, `render_scale` and `motion_blur` are `Option`s. `None` takes the tier's value. `quality_settings(tier)` resolves them.
- **The display** opens the renderer with the resolved samples and render scale, and turns motion blur off where the tier says so or the device lacks it (`Renderer::set_motion_blur`).
- Tests: `tests/quality.rs` (natively and in the browser).

## Display (`display`)

- **Startup:**
    - Natively, the instance tries `hdr_output::native_backends`: on Windows DX12, then Vulkan (3b-P step 6: this machine's Vulkan surface offered no HDR format); elsewhere wgpu's primary backends (Metal on macOS, Vulkan on Linux and Steam Deck). It uses the window's display handle. A display that fails on one backend is tried on the next. The surface is made on the window. The high-performance adapter is preferred, falling back to any. The host waits with its own tiny executor, since wgpu's native requests are ready at once.
    - On the web, the display is created in a task spawned with `wasm-bindgen-futures`, which first makes the instance with WebGPU and WebGL2, dropping WebGPU when `wgpu::util::is_browser_webgpu_supported` finds no adapter (what `new_instance_with_webgpu_detection` does, done here so the host knows which it got; `gpu_choice`). Frames run without drawing until it's ready. The tier and adapter are logged once it is (`engine-host: WebGpu tier on ...`).
    - **`GraphicsConfig::preference`** (`GraphicsPreference::Auto`, the default, or `WebGl2`) picks the web backends; the page's URL query `gpu=webgl2` or `gpu=auto` (any case) overrides it (`gpu_choice::preference`). Native builds ignore it.
- **Surface:** an sRGB format if offered (`engine_render::present::surface_format`), opaque alpha where offered, Fifo with vsync or AutoNoVsync without, two frames of latency, and wgpu's automatic color space. It's reconfigured on resize. Natively it carries HDR where the display shows it (below).
- **HDR output (`hdr_output`, 3b-P step 6; `DECISIONS.md`, "3b-P step 6" rows):**
    - **`plan(formats, info, config, rendering_hdr, edr)`** picks the output and its levels (`engine_render::hdr`). It needs `GraphicsConfig::hdr_output` (on by default) and HDR rendering. The levels come from the display, or from `paper_white_nits` and `peak_nits` where set.
    - **`GraphicsConfig::hdr_signal`** (`HdrSignal::{Auto, Scrgb, Hdr10, Sdr}`) forces a signal. The environment variable `ENGINE_HDR_OUTPUT=auto|scrgb|hdr10|sdr` overrides it (`signal`). A forced signal the surface doesn't offer falls back to Auto's choice.
    - **The display** configures the surface's format and colour space, the renderer's HDR output and an HDR presenter. Its targets take the renderer's `output_format()`. If the HDR presenter or renderer can't be made, it falls back to SDR.
    - **Startup line:** the host prints the output and what the display reports (`describe`), for example `engine-host: HDR output scRGB, paper white 240 nits, peak 1000 nits (display: HDR, peak 1000 nits, SDR white 240 nits)`.
    - **Re-checking:** after the window moves, gains focus, resizes or rescales (`display_may_have_changed`), the display looks again and reconfigures when the output or its levels changed, printing the new line.
    - **Swapchain memory:** `swapchain_bytes(format, size, latency)` is latency + 1 images. Per wgpu-hal 30.0.1, DX12 makes `maximum_frame_latency + 1` buffers, Metal as many drawables, and Vulkan asks for at least that many images. For the GPU memory budget (3b-P gate, trait 34).
    - Tests: `tests/hdr_output.rs` (headless) covers the backend order, the plan, forcing, the line and the events. The window smoke test runs the whole path; on the development machine's SDR display it prints `SDR output (display: SDR, peak 331 nits, SDR white 80 nits)` on DX12.
- **Each frame,** after the steps and `draw`:
    - The game loads first if it hasn't yet on this display.
    - Its scene is rendered at `alpha` and the viewport's logical size into an offscreen target at the render scale's size (recreated when that changes), with its clear color. The renderer is timed by a host clock.
    - The frame cost feeds dynamic resolution.
    - The presenter draws the target into the viewport rectangle with bars around it.
- **Errors:**
    - An outdated surface is reconfigured and the frame skipped; a suboptimal one is used, then reconfigured.
    - Timeouts, occlusion and validation errors skip the frame. A lost surface is made again on the same device.
    - A lost device is noticed through `Gpu::is_lost` (engine-render), which polls before reading the flag its lost callback sets: wgpu calls that callback when it maintains the device, and only once the device's queued work is done, not inside `Device::destroy` (wgpu-core 30.0.1, `device_destroy` and `Device::maintain`). Frames drawn before then render on the lost device without panicking. The display is then rebuilt and the game loads again.

## The 4096 clamp (3b-P step 4)

- **Web:** the canvas's backing store stays at most 4096 on its longer side (`engine_render::scale::clamp_side`, keeping its shape; the browser stretches it over the page): the host hands the surface and the runner the clamped size, and the translator scales pointer positions by the same factor (`Translator::set_surface_scale`).
- **Native:** the window's surface keeps its full size (shrinking a swapchain below its window isn't portable), and the display clamps the size it renders the scene at; the presenter upscales.
- **Every frame** the host also keeps the display's size with the window's: on the web the display starts asynchronously, and a resize landing meanwhile used to leave a 1x1 canvas.

## Failure screen (`unsupported`, 3b-P step 3)

- **When:** on the web, the display doesn't start: the browser offers neither WebGPU nor WebGL2 (`StartError::NoBackend`, also when WebGPU is absent and the canvas refuses WebGL2), or an adapter's device or surface fails to open (`StartError::Failed`). A device lost mid-game is recreated as before (`DECISIONS.md`, "3b-P step 3, the no-GPU failure screen").
- **What:** the host logs the error and replaces the canvas with a panel (`id="engine-unsupported"`): "<title> can't run in this browser", the failure's reason, and what to try (`panel_lines`). The wording is `GraphicsConfig::unsupported` (`UnsupportedText`: `no_backend`, `no_device`, `help`), the engine's by default. Natively the error goes to the console.

## Native frame pacing

Once there is a display, each frame requests the next redraw and presenting paces the loop: vsync with Fifo, as fast as it can without. Before then, frames are paced at the step rate with `ControlFlow::WaitUntil`.

## Tests

- **`tests/runner.rs` and `tests/translate.rs`:** natively and as Wasm in Node.
- **`tests/window.rs`** (native, `harness = false`, since winit wants the main thread): opens a real window on the real GPU and draws a square. After 20 frames the game destroys its device, and the host must rebuild the display and call `load` again. It quits 80 frames after the reload. A watchdog fails it after 30 s. It needs a desktop session.
- **`tests/gpu_choice.rs`:** (native and browser) the default preference, the backends each tries, and the URL query overriding the game's choice.
- **`tests/unsupported.rs`:** (native and browser) the default wording, each failure's reason under the game's title, a game's own wording, and the errors' console text.
- **`tests/browser_clamp.rs`:** in headless Chrome, a canvas made 5000 CSS pixels wide gets a backing store of `clamp_side` of its device size, 4096 wide.
- **`tests/browser_unsupported.rs`:** in headless Chrome, with `navigator.gpu` hidden and canvases refusing WebGL through JavaScript, a game's start ends in the panel (title, reason, help) where the canvas was. Its own file, since a page starts one event loop.
- **`tests/browser.rs`:** runs in headless Chrome (`wasm_bindgen_test_configure!(run_in_browser)`). It covers the localStorage backend, including a full-storage error, and a game run on the canvas, fed synthetic `KeyboardEvent`s, canvas blur and focus events, and a faked `navigator.getGamepads()` with one Standard Gamepad (gilrs reads the pad through structural getters). It checks steps, that the game loads once after the asynchronous start (on SwiftShader's Chrome the WebGPU detection finds no adapter and falls back to WebGL2; in the WebGPU step it gets the WebGPU tier), key press and release, a pad button press, stick up as −1, no steps while blurred, and steps after focus returns.
- **Chrome for Testing 156.0.8078.80**, unpacked into `tools/chrome-for-testing/156.0.8078.80/` (git-ignored). `cargo xtask check` points wasm-bindgen-test-runner at it through `CHROMEDRIVER` and a capabilities file (`target/webdriver.json`). That file adds flags that stop headless Chrome from throttling animation frames: without them I measured 4 frames in 200 ms, and with them 49 in 1 s. SHA-256 of the win64 downloads (from https://storage.googleapis.com/chrome-for-testing-public/156.0.8078.80/win64/):
    - `chrome-win64.zip`: `16edb57d6107bf1c48a7c149b8d78b155fe614410093796dd72441fd6640540f`
    - `chromedriver-win64.zip`: `d9e6ac0f49ead56069e4809384e21e024baaa924b6c8bfe0e593506499c57364`

## Demo (`examples/host-demo`)

- **Natively** (`cargo run -p host-demo`): opens a window and prints jumps (Space or pad south), moves (WASD or left stick), clicks, focus changes and its view size. Escape quits.
- **On the web,** `cargo xtask check` builds it with the wasm-bindgen 0.2.130 CLI into `target/host-demo-web/` (with `index.html`), then runs the Safari 26 gate on its final `host_demo_bg.wasm`. Serve that folder over HTTP to try it; the log goes to the console.
- Tests: `tests/demo.rs`.

## Open

- Steam Input through steamworks-rs (glyphs, gyro, Deck), once that crate is approved.
- A held stick reads 0 after focus returns until it moves, because gilrs only reports changes.
- The Linux and macOS Chrome for Testing layouts in `xtask/src/web.rs` are not confirmed.

## Asset packs and loading (`pack`, `loader`, `pack_files`; track G, M16)

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading ..."; design `docs/design/g-ui-saves-loading.md` (M16-Q1 to Q8). Written test-first; first run 2026-11-13 (see Tests below). The builder's details (the pack layout, one fetch at a time, the progress weighting) were accepted as built (`DECISIONS.md`, "Track G wave 1, the builders' questions", Nov 9).
- **Pack format** (`pack`): `AGNTPACK`, format 1, an entry count, then per entry (sorted by name) the name, size and XXH3-64; an index checksum; then the files' bytes. `write_pack`, `read_index` (from a download's first bytes), `Pack::parse` (rejects short, long, not-a-pack, unknown format, damaged index), `get` and `file` (check the file's hash), `lookup` (for `Renderer::load_packed_atlas`). Files are stored as they are; a `.pck` name travels gzipped from itch.io.
- **`Loader`** (`loader`, no I/O): named groups of packs (`GroupSpec`, optional ones don't block), asked for in order and fetched one pack at a time (`poll` gives `Command::Fetch`); the fetcher reports `fetch_progress`, `fetch_done` and `fetch_failed`. Failures (including damaged or cut-short packs) retry after doubling delays (`RetryPolicy`), then fail the group until `retry`. `decode(clock, budget, decoder)` time-slices the main thread: it checks every file's hash, then hands files to the game's `Decoder`, until the budget is spent (at least one file a call); a file that won't decode fails its group. `progress(group)` gives bytes and files; `Progress::fraction` weighs receiving and decoding half each. `StateHash` for replay goldens.
- **Native** (`pack_files::FileFetcher`): the same pack files, read from beside the executable by default.
- **Web** (`web_fetch::WebFetcher`, wasm only): `run(commands)` starts a `fetch` per pack as a browser task, reading the body's stream in chunks and counting the bytes; `apply(loader, now)` hands the reports (progress, done, failed) to the loader in order; `idle()` says nothing is in flight. An HTTP error status is a failed fetch. The HTTP cache only. web-sys features `ReadableStream`, `ReadableStreamDefaultReader` and `Response`.
- **Budget** (Decided Nov 9): `cargo xtask package-itch` fails when the look test's upload adds up to more than `FIRST_LOAD_BUDGET` unpacked bytes (20 MB, 10^6 bytes each), listing the files largest first (`xtask/src/web.rs`, `check_budget`).
- **The page's Wasm download bar** (Decided Nov 9): `engine/host/web/loader.js` (moved from the look test's folder on Nov 15, step E1 below), in `itch_files`. It fetches the Wasm, counts each chunk into the bar's `data-progress` (held at 99 until the last byte, since whether `Content-Length` is the packed size is not confirmed), and gives wasm-bindgen's `init` a counted `Response` typed `application/wasm`. `package-itch` checks it: `xtask/src/itch_page.rs` serves the upload from a local `std::net` server, loads `?look` in Chrome for Testing with `--dump-dom` and `--virtual-time-budget`, and fails unless the bar reached 100. That the budget makes Chrome wait for the fetch is not confirmed.
- Tests: `tests/pack.rs`, `tests/loader.rs` (natively and as Wasm), `tests/pack_files.rs` (native), `tests/browser_fetch.rs` (headless Chrome; the pack served as a `data:` URL); `xtask/src/itch_page.rs` (server, parsing and arguments).
- **First run, 2026-11-13:** natively, `tests/pack.rs` 12 of 12, `tests/loader.rs` 14 of 14 once its replay golden `LOADER_GOLDEN` was recorded (it was a placeholder; the same natively and as Wasm in Node), `tests/pack_files.rs` 3 of 3; as Wasm in Node, `pack.rs` 12 and `loader.rs` 14; xtask's `itch_page` tests 5 of 5 and `check_budget`'s 3 (with `the_itch_package_is_the_start_page_and_the_look_tests_bindings`) pass. `tests/browser_fetch.rs` in headless Chrome (SwiftShader): 2 of 2. Not run: `package-itch`'s check of the page's download bar in Chrome (`itch_page::check_page`), which runs inside `cargo xtask package-itch` and its whole web build.

## Packaging a game that lives outside the engine (`cargo xtask package-game`; track G, engine gap 2)

**Decided** (Nov 15): design `docs/design/g-game-packaging.md`; the owner's answers Q1 to Q8 are in `DECISIONS.md`, 2026-11-15, "Track G, packaging a game that lives outside the engine". xtask learns to build and package a game crate from its own folder (Q1). Built test-first on branch `track-g/package`, steps E1 to E9, E11 and E12 of the design; E10 (the fixture outside game, run by hand) comes later. **None of these tests has been run** (the owner's standing rule; compiled and linted only).

- **E1, one `loader.js`:** the page's Wasm download bar moved from the look test's folder to `engine/host/web/loader.js`, its one engine home (`xtask/src/web.rs`, `loader_js`). `itch_files` takes it from there; a game's upload takes the same file. Tests: `the_itch_package_is_the_start_page_and_the_look_tests_bindings` (updated), `the_download_bar_script_lives_in_the_engines_host_and_only_there`.
- **E2, the bar check takes the page's query:** `itch_page::check_page(chrome, files, query)` loads `page_url(port, query)`. The look test passes `LOOK_TEST_QUERY` (`?look`); a game's page passes none (`xtask/src/itch_page.rs`). Test: `the_page_is_loaded_with_its_own_query_or_none`. Mine, not asked: a query given without its `?` gets one.
- **E3, two budgets:** `web::check_budgets(upload, later, Budgets { whole, first_load })` checks the whole upload and its first load (`first_load_files`: every file but the packs in `later`, the background groups' packs), both through the same unpacked count as `check_budget`, naming each budget it is over with its files largest first. The look test keeps its one `FIRST_LOAD_BUDGET` check (`check_budget`, whose message is unchanged). Q2 (a): harvest's are 50 MB in all and 20 MB first load, given in its package file (E4). Tests in `xtask/src/web.rs`: `the_first_load_is_everything_but_the_packs_loaded_in_the_background`, `an_upload_within_both_budgets_passes_with_both_totals`, `a_first_load_over_its_budget_fails_though_the_whole_fits`, `a_whole_upload_over_its_budget_fails_though_the_first_load_fits`, `both_budgets_failing_are_both_named`, `the_look_tests_single_check_still_names_the_upload`.
- **E4, the package file** (`xtask/src/game_package.rs`, `PackageFile::parse` and `read`): `<game>/web/package.toml`, read with engine-agent's TOML subset. `format = 1`; `page` (in `web/`, published as `index.html`); optional `page_files` (other files in `web/`, published under their names; never `index.html` or `loader.js`); `art` (the art folder the ship gate checks); `whole_budget` and `first_load_budget` (unpacked bytes above 0; the first load's no more than the whole); optional `first_load_groups` (each must have a pack); optional `[[pack]]` tables, each `file` (a bare name ending `.pck`, named once), `group` (letters, digits, `-`, `_`) and at least one of `atlases` (pack-atlas manifests), `sounds` (FLAC masters only: "effects ship as their FLAC masters", `DECISIONS.md`, 2026-11-11) and `files` (as they are). Every path is relative and stays inside its folder; unknown keys are refused with their line. `later_packs` lists the packs outside the first load. Mine, not asked: the file's name, keys and every rule above (the design left its layout to the builder). Tests in the same file: `a_full_package_file_names_its_page_art_packs_groups_and_budgets`, `the_first_package_needs_no_packs`, `every_pack_is_later_unless_its_group_is_in_the_first_load`, `a_package_file_needs_its_format_page_art_and_both_budgets`, `unknown_keys_are_refused_with_their_line`, `paths_stay_inside_their_folders`, `the_engines_own_upload_names_are_not_page_files`, `budgets_are_positive_bytes_and_the_first_load_fits_in_the_whole`, `a_pack_is_a_bare_pck_name_in_a_named_group_holding_something`, `sounds_are_flac_masters`, `the_first_load_names_only_groups_that_have_packs`, `a_missing_package_file_says_what_it_is_for`.
- **E5, building the outside crate** (`game_package::build_game`): first `check_game` reads the game's `Cargo.toml` `[package]` name, checks its `Cargo.lock` holds wasm-bindgen once and at the CLI's `WASM_BINDGEN_VERSION` (0.2.130), and checks its `rust-toolchain.toml` channel is the engine's; each mismatch or missing file stops the build with a message. Then `web::check_wasm_bindgen_cli` (shared with `build_demo`), `cargo_build`: rustup's `cargo build --package <name> --lib --release --locked --target wasm32-unknown-unknown` run in the game's folder, so its `.cargo/config.toml` (SIMD) and toolchain file apply (Cargo book, Configuration, "Hierarchical structure"; that rustup reads the working folder's toolchain file is my reading, not confirmed), with `CARGO_TARGET_DIR` set to the game's `target/` and the engine run's `RUSTUP_TOOLCHAIN`, `CARGO`, `RUSTC`, `RUSTFLAGS` and `CARGO_ENCODED_RUSTFLAGS` removed; then `wasm_bindgen` into `target/<package>-web/` (`GameBuild`); then `safari::validate` on the final `.wasm`. Cargo's own files are full TOML, so `package_name`, `locked_packages` and `toolchain_channel` read only the lines they need. Mine, not asked: `--locked`, the target folder pinned by environment, and the variables dropped. Tests (no real build): `the_package_name_comes_from_the_games_cargo_toml`, `the_lock_files_packages_are_read_with_their_sources`, `the_games_wasm_bindgen_must_match_the_cli`, `the_games_toolchain_must_be_the_engines`, `an_outside_game_builds_into_its_own_target_folder`, `cargo_runs_in_the_games_folder_so_its_own_config_and_toolchain_apply`, `wasm_bindgen_writes_the_web_bindings_into_the_games_target`, `a_game_without_its_build_files_is_refused_before_building`.
- **E6, writing the packs** (`game_package::write_packs`, `pack_contents`, `pack_bytes`): each `[[pack]]`'s atlases go through `pack-atlas` (`xtask/src/pack.rs`, `run`) into `target/<package>-web/atlases/`, and every file it writes goes in under the name its layout gives it; sounds and other files go in as they are, under the path the package file gives them (Mine, not asked). The pack is written with `write_pack` and read back with `Pack::parse`, every file's hash checked, before it is kept. xtask compiles `engine/host/src/pack.rs` itself as `host_pack` (`#[path]` in `xtask/src/main.rs`), so the format has one copy and xtask does not depend on the whole host (Mine, not asked; it keeps `Cargo.lock` unchanged). **No text chunks:** every `.png` going into a pack is refused if it carries a `tEXt`, `zTXt` or `iTXt` chunk (`png_text_chunks`), since ComfyUI writes its workflow into one ("Confirm the bake strips them", `docs/design/g-asset-pipeline.md`). Tests: `a_png_with_text_is_found_and_one_without_is_clean`, `a_pack_reads_back_whole_through_the_engines_reader`, `no_page_pack_atlas_writes_carries_a_masters_text` (a master with a `tEXt` chunk, packed; its pages carry none), `a_png_with_text_put_in_a_pack_as_it_is_is_refused`, `a_name_twice_in_a_pack_or_a_missing_file_is_refused`.
- **E7, the ship gate first** (`game_package::ship_gate`): `asset::ship_check` on the game's art folder; any finding stops packaging, every finding listed (Q35, Nov 10; "Track G, M15 checking code-drawn assets", Nov 12). When clean, the gate writes `disclosure.draft.md` beside the art for the owner to edit and approve (Q37); itch.io's AI disclosure is entered on itch.io's page by hand and is not in the zip. A known limit (design, section 5): the gate sees only art with a recipe. Tests, on M15's own fixtures (asset.rs's test helpers are now `pub(crate)`): `a_clean_art_folder_passes_the_gate_and_gets_its_disclosure_draft`, `a_master_without_the_owners_pick_stops_packaging`, `a_code_drawn_asset_with_no_log_stops_packaging`, `a_missing_art_folder_stops_packaging`.
