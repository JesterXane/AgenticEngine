//! The web host in headless Chrome (`cargo xtask check` runs it with the pinned Chrome for
//! Testing): localStorage saves, and a game run on a canvas fed synthetic keyboard and focus
//! events and a faked `navigator.getGamepads()`. The native host is tested in
//! `tests/window.rs`.

#![cfg(target_arch = "wasm32")]

use engine_host::LocalStorageBackend;
use engine_platform::storage::{Backend, Opened, SaveStore};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

fn local_storage() -> web_sys::Storage {
    web_sys::window().unwrap().local_storage().unwrap().unwrap()
}

#[wasm_bindgen_test]
fn saves_live_under_one_local_storage_key_per_game() {
    let storage = local_storage();
    storage.clear().unwrap();
    let mut backend = LocalStorageBackend::new();
    assert_eq!(backend.load("g1"), Ok(None));
    backend.store("g1", "agentic-save 1 g1 1\n").unwrap();
    assert_eq!(
        storage.get_item("agentic-save:g1").unwrap().as_deref(),
        Some("agentic-save 1 g1 1\n")
    );
    assert_eq!(
        backend.load("g1"),
        Ok(Some("agentic-save 1 g1 1\n".to_string()))
    );
    assert_eq!(backend.load("g2"), Ok(None), "namespaces are separate");
}

#[wasm_bindgen_test]
fn corrupt_saves_are_set_aside_under_numbered_keys() {
    let storage = local_storage();
    storage.clear().unwrap();
    let mut backend = LocalStorageBackend::new();
    backend.store("g", "junk one").unwrap();
    assert_eq!(
        backend.set_aside("g").as_deref(),
        Ok("agentic-save:g.corrupt-1")
    );
    assert_eq!(backend.load("g"), Ok(None));
    backend.store("g", "junk two").unwrap();
    assert_eq!(
        backend.set_aside("g").as_deref(),
        Ok("agentic-save:g.corrupt-2")
    );
    assert_eq!(
        storage
            .get_item("agentic-save:g.corrupt-1")
            .unwrap()
            .as_deref(),
        Some("junk one")
    );
    assert_eq!(
        storage
            .get_item("agentic-save:g.corrupt-2")
            .unwrap()
            .as_deref(),
        Some("junk two")
    );
}

#[wasm_bindgen_test]
fn a_save_store_round_trips_through_local_storage() {
    local_storage().clear().unwrap();
    let (mut store, opened) = SaveStore::open(LocalStorageBackend::new(), "game", 1, &[]);
    assert_eq!(opened, Opened::New);
    store.set("best", b"1050").unwrap();
    store.flush().unwrap();
    let (store, opened) = SaveStore::open(LocalStorageBackend::new(), "game", 1, &[]);
    assert_eq!(opened, Opened::Loaded);
    assert_eq!(store.get("best"), Some(&b"1050"[..]));
}

#[wasm_bindgen_test]
fn a_full_storage_reports_an_error_instead_of_throwing() {
    local_storage().clear().unwrap();
    let mut backend = LocalStorageBackend::new();
    // Far past any browser's localStorage quota.
    let huge = "x".repeat(64 << 20);
    assert!(backend.store("big", &huge).is_err());
}

#[wasm_bindgen_test]
fn list_names_this_engines_saves_sorted_without_set_aside_or_other_keys() {
    let storage = local_storage();
    storage.clear().unwrap();
    let mut backend = LocalStorageBackend::new();
    assert_eq!(backend.list(), Ok(Vec::new()));
    backend.store("g.slot-2", "b").unwrap();
    backend.store("g.slot-1", "a").unwrap();
    backend.store("bad", "x").unwrap();
    backend.set_aside("bad").unwrap();
    storage.set_item("someone-else", "not ours").unwrap();
    assert_eq!(
        backend.list(),
        Ok(vec!["g.slot-1".to_string(), "g.slot-2".to_string()])
    );
}

#[wasm_bindgen_test]
fn remove_deletes_one_local_storage_save() {
    let storage = local_storage();
    storage.clear().unwrap();
    let mut backend = LocalStorageBackend::new();
    backend.store("a", "1").unwrap();
    backend.store("b", "2").unwrap();
    assert_eq!(backend.remove("a"), Ok(()));
    assert_eq!(storage.get_item("agentic-save:a").unwrap(), None);
    assert_eq!(backend.load("b"), Ok(Some("2".into())));
    assert_eq!(backend.remove("a"), Ok(()), "already gone");
}

mod host {
    use engine_host::{Config, Game, GraphicsConfig, run};
    use engine_platform::input::{
        ActionMap, AxisSource, Button, InputFrame, Key, PadAxis, PadButton, PadSlot,
    };
    use engine_platform::viewport::{Fit, Viewport};
    use engine_render::gpu::Tier;
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    enum Action {
        Jump,
        Fire,
        Climb,
    }

    #[derive(Debug, Default)]
    struct Log {
        steps: u32,
        draws: u32,
        jump_presses: u32,
        jump_held: bool,
        fire_presses: u32,
        climb: f64,
        focus: Vec<bool>,
        viewport: Option<Viewport>,
        loads: u32,
        adapter: String,
        tier: Option<engine_render::gpu::Tier>,
        hdr: Option<bool>,
        /// Whether the game wants text now, and what it was typed (text input, track G).
        wants_text: bool,
        typed: String,
        /// Whether the game reports its field's area ahead of time, and what is being composed.
        fields: bool,
        composition: String,
    }

    struct Probe(Rc<RefCell<Log>>);

    impl Game for Probe {
        type Action = Action;

        fn config(&self) -> Config {
            Config {
                title: "browser test".into(),
                rate_hz: 60,
                max_frame_ns: 250_000_000,
                max_steps: 8,
                fit: Fit::Fixed {
                    width: 320.0,
                    height: 180.0,
                    max_scale: 4.0,
                },
                wheel_line_px: 40.0,
                graphics: GraphicsConfig::default(),
            }
        }

        fn bind(&self, map: &mut ActionMap<Action>) {
            map.bind_button(Action::Jump, Button::Key(Key::KeyA));
            map.bind_button(Action::Fire, Button::Pad(PadSlot::Any, PadButton::South));
            map.bind_axis(
                Action::Climb,
                AxisSource::Pad {
                    slot: PadSlot::Any,
                    axis: PadAxis::LeftY,
                    dead_zone: 0.25,
                },
            );
        }

        fn step(&mut self, input: &InputFrame<Action>) {
            let mut log = self.0.borrow_mut();
            log.steps += 1;
            log.jump_presses += input.presses(Action::Jump);
            log.jump_held = input.held(Action::Jump);
            log.fire_presses += input.presses(Action::Fire);
            log.climb = input.axis(Action::Climb);
            for text in input.text() {
                if let engine_platform::input::TextInput::Char(ch) = text {
                    log.typed.push(*ch);
                }
            }
            log.composition = input.composition().text.clone();
        }

        fn draw(&mut self, _alpha: f64, viewport: &Viewport) {
            let mut log = self.0.borrow_mut();
            log.draws += 1;
            log.viewport = Some(*viewport);
        }

        fn focus_changed(&mut self, focused: bool) {
            self.0.borrow_mut().focus.push(focused);
        }

        fn load(&mut self, graphics: &mut engine_host::Graphics) {
            let mut log = self.0.borrow_mut();
            log.loads += 1;
            log.adapter = graphics.gpu.adapter.get_info().name;
            log.tier = Some(graphics.gpu.tier());
            log.hdr = Some(graphics.renderer.hdr());
        }

        /// Mouse look (track G, M5 step 5): a click asks the page for the pointer lock.
        fn mouse_look(&self) -> bool {
            true
        }

        /// Text input (track G): a field at the view's top-left while the test wants text.
        fn text_input(&self) -> Option<engine_platform::input::TextArea> {
            self.0.borrow().wants_text.then_some(FIELD)
        }

        /// The same field, reported ahead of time while the test says so.
        fn text_field_areas(&self) -> Vec<engine_platform::input::TextArea> {
            if self.0.borrow().fields {
                vec![FIELD]
            } else {
                Vec::new()
            }
        }
    }

    const FIELD: engine_platform::input::TextArea = engine_platform::input::TextArea {
        x: 10.0,
        y: 10.0,
        width: 100.0,
        height: 20.0,
    };

    /// A logical point of the view in the page's CSS pixels.
    fn page_point(log: &Rc<RefCell<Log>>, x: f64, y: f64) -> (f64, f64) {
        let viewport = log.borrow().viewport.expect("a viewport");
        let window = web_sys::window().unwrap();
        let dpr = window.device_pixel_ratio();
        let rect = canvas().get_bounding_client_rect();
        let s = viewport.display_scale;
        (
            rect.left() + (viewport.rect.x as f64 + x * s) / dpr,
            rect.top() + (viewport.rect.y as f64 + y * s) / dpr,
        )
    }

    /// A finger tapping the canvas at a logical point (down, then up).
    fn tap_at(log: &Rc<RefCell<Log>>, x: f64, y: f64) {
        let (cx, cy) = page_point(log, x, y);
        js(&format!(
            r#"const c = document.querySelector("canvas");
            for (const kind of ["pointerdown", "pointerup"]) {{
                c.dispatchEvent(new PointerEvent(kind, {{ pointerId: 5, pointerType: "touch",
                    isPrimary: true, button: 0, buttons: kind === "pointerdown" ? 1 : 0,
                    bubbles: true, cancelable: true, clientX: {cx}, clientY: {cy} }}));
            }}"#
        ));
    }

    /// The focused element's tag name.
    fn active_tag() -> String {
        web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .active_element()
            .map(|e| e.tag_name())
            .unwrap_or_default()
    }

    /// Counts the page's pointer-lock requests on canvases in `window.__canvas_locks` (the lock
    /// itself needs a real window, so the request is what headless Chrome can check).
    const COUNT_LOCKS: &str = r#"
        window.__canvas_locks = 0;
        const request = Element.prototype.requestPointerLock;
        Element.prototype.requestPointerLock = function (options) {
            if (this instanceof HTMLCanvasElement) {
                window.__canvas_locks += 1;
                return Promise.resolve();
            }
            return request.call(this, options);
        };
    "#;

    fn canvas_locks() -> f64 {
        js_sys::Reflect::get(&web_sys::window().unwrap(), &"__canvas_locks".into())
            .unwrap()
            .as_f64()
            .unwrap_or(0.0)
    }

    async fn wait_ms(ms: i32) {
        let promise = js_sys::Promise::new(&mut |resolve, _| {
            web_sys::window()
                .unwrap()
                .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
                .unwrap();
        });
        JsFuture::from(promise).await.unwrap();
    }

    /// Waits until `ready` holds for the log, failing after 3 s. Startup takes a few hundred
    /// milliseconds in headless Chrome.
    async fn wait_for(log: &Rc<RefCell<Log>>, what: &str, ready: impl Fn(&Log) -> bool) {
        for _ in 0..150 {
            if ready(&log.borrow()) {
                return;
            }
            wait_ms(20).await;
        }
        panic!("timed out waiting for {what}: {:?}", log.borrow());
    }

    fn js(body: &str) {
        js_sys::Function::new_no_args(body)
            .call0(&wasm_bindgen::JsValue::NULL)
            .unwrap();
    }

    fn canvas() -> web_sys::HtmlCanvasElement {
        web_sys::window()
            .unwrap()
            .document()
            .unwrap()
            .query_selector("canvas")
            .unwrap()
            .expect("the host appended a canvas")
            .dyn_into()
            .unwrap()
    }

    fn key(kind: &str, code: &str) {
        let init = web_sys::KeyboardEventInit::new();
        init.set_code(code);
        init.set_key("a");
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event = web_sys::KeyboardEvent::new_with_keyboard_event_init_dict(kind, &init).unwrap();
        canvas().dispatch_event(&event).unwrap();
    }

    fn focus_event(kind: &str) {
        let event = web_sys::FocusEvent::new(kind).unwrap();
        canvas().dispatch_event(&event).unwrap();
    }

    /// One Standard Gamepad, its buttons and axes set from `window.__pad`.
    const FAKE_PAD: &str = r#"
        window.__pad = {
            id: "Fake pad (STANDARD GAMEPAD Vendor: 045e Product: 028e)",
            index: 0,
            connected: true,
            mapping: "standard",
            timestamp: 0,
            buttons: Array.from({ length: 17 }, () => ({ pressed: false, touched: false, value: 0 })),
            axes: [0, 0, 0, 0],
        };
        Object.defineProperty(navigator, "getGamepads", {
            configurable: true,
            value: () => [window.__pad],
        });
    "#;

    #[wasm_bindgen_test]
    async fn the_host_runs_the_loop_and_feeds_keyboard_gamepad_and_focus() {
        js(FAKE_PAD);
        js(COUNT_LOCKS);
        let log = Rc::new(RefCell::new(Log::default()));
        run(Probe(log.clone())).expect("the event loop starts");
        wait_for(&log, "steps", |l| l.steps >= 10).await;
        // The device comes up asynchronously, then the game loads once. The host tries WebGPU
        // first: SwiftShader's Chrome has no WebGPU adapter, so it falls back to WebGL2 there;
        // in the WebGPU step it gets the machine's GPU.
        wait_for(&log, "the GPU", |l| l.loads == 1).await;
        if engine_testkit::pixels::browser_webgpu() {
            assert_eq!(log.borrow().tier, Some(Tier::WebGpu), "{:?}", log.borrow());
        } else {
            assert_eq!(log.borrow().tier, Some(Tier::WebGl2), "{:?}", log.borrow());
            assert!(
                log.borrow().adapter.contains("SwiftShader"),
                "{:?}",
                log.borrow()
            );
        }
        // HDR is on by default, and both web tiers render it.
        assert_eq!(log.borrow().hdr, Some(true));
        {
            let log = log.borrow();
            assert!(log.draws > 0);
            let viewport = log.viewport.expect("a viewport");
            assert!(
                viewport.rect.width > 0,
                "the canvas has a size: {viewport:?}"
            );
            // The host turned the browser's own gestures off on its canvas (track G, M2).
            assert_eq!(
                canvas()
                    .style()
                    .get_property_value("touch-action")
                    .as_deref(),
                Ok("none")
            );
            // The host reads the safe area each frame; desktop headless Chrome has none.
            assert_eq!(
                viewport.safe,
                engine_platform::viewport::Insets::ZERO,
                "{viewport:?}"
            );
        }

        key("keydown", "KeyA");
        wait_for(&log, "the key press", |l| {
            l.jump_presses == 1 && l.jump_held
        })
        .await;
        key("keyup", "KeyA");
        wait_for(&log, "the key release", |l| !l.jump_held).await;
        assert_eq!(log.borrow().jump_presses, 1);

        // Text input (track G; `DECISIONS.md`, 2026-11-15, "Track G, text input"): while the
        // game wants text, the same key types an "a" and presses nothing.
        log.borrow_mut().wants_text = true;
        let steps = log.borrow().steps;
        wait_for(&log, "a frame wanting text", |l| l.steps > steps + 1).await;
        key("keydown", "KeyA");
        wait_for(&log, "the typed key", |l| l.typed == "a").await;
        key("keyup", "KeyA");
        let steps = log.borrow().steps;
        wait_for(&log, "steps after the release", |l| l.steps > steps + 1).await;
        assert_eq!(log.borrow().jump_presses, 1, "typing never jumps");
        assert!(!log.borrow().jump_held);
        log.borrow_mut().wants_text = false;
        let steps = log.borrow().steps;
        wait_for(&log, "a frame wanting no text", |l| l.steps > steps + 1).await;
        key("keydown", "KeyA");
        wait_for(&log, "the key press after text", |l| l.jump_presses == 2).await;
        key("keyup", "KeyA");
        wait_for(&log, "its release", |l| !l.jump_held).await;
        assert_eq!(log.borrow().typed, "a", "nothing more is typed");

        // The web's hidden input (`DECISIONS.md`, 2026-11-15, "Track G, text input as built, and
        // the web keyboard"): a tap on a field the game reported focuses it inside the tap.
        log.borrow_mut().fields = true;
        let steps = log.borrow().steps;
        wait_for(&log, "a frame with the field", |l| l.steps > steps + 1).await;
        tap_at(&log, 300.0, 170.0);
        assert_ne!(active_tag(), "INPUT", "a tap off the field leaves it");
        tap_at(&log, 60.0, 20.0);
        assert_eq!(active_tag(), "INPUT", "focused inside the tap");
        // The tap starts editing, as the game's UI would.
        log.borrow_mut().wants_text = true;
        let steps = log.borrow().steps;
        wait_for(&log, "frames editing", |l| l.steps > steps + 2).await;
        assert_eq!(active_tag(), "INPUT", "kept while text is wanted");
        assert!(
            log.borrow().focus.is_empty(),
            "the canvas's blur isn't a focus loss: {:?}",
            log.borrow().focus
        );
        // The input sits over the field, its text 16 px.
        {
            let input: web_sys::HtmlElement = web_sys::window()
                .unwrap()
                .document()
                .unwrap()
                .active_element()
                .unwrap()
                .dyn_into()
                .unwrap();
            let rect = input.get_bounding_client_rect();
            let (x, y) = page_point(&log, FIELD.x, FIELD.y);
            assert!((rect.left() - x).abs() < 1.0 && (rect.top() - y).abs() < 1.0);
            assert_eq!(
                input.style().get_property_value("font-size").as_deref(),
                Ok("16px")
            );
        }
        // Typed text comes from its beforeinput, and a typing key presses nothing.
        js(
            r#"document.activeElement.dispatchEvent(new InputEvent("beforeinput",
            { inputType: "insertText", data: "b", bubbles: true, cancelable: true }));"#,
        );
        wait_for(&log, "text from the input", |l| l.typed == "ab").await;
        js(
            r#"document.activeElement.dispatchEvent(new KeyboardEvent("keydown",
            { code: "KeyA", key: "a", bubbles: true, cancelable: true }));"#,
        );
        // A composition shows, then is typed when it ends.
        js(r#"const i = document.activeElement; i.value = "ka";
            i.dispatchEvent(new CompositionEvent("compositionstart", { data: "" }));
            i.dispatchEvent(new CompositionEvent("compositionupdate", { data: "ka" }));"#);
        wait_for(&log, "the composition", |l| l.composition == "ka").await;
        js(
            r#"document.activeElement.dispatchEvent(new CompositionEvent("compositionend",
            { data: "か" }));"#,
        );
        wait_for(&log, "the composition typed", |l| {
            l.typed == "abか" && l.composition.is_empty()
        })
        .await;
        assert_eq!(
            log.borrow().jump_presses,
            2,
            "typing on the input never jumps"
        );
        // Text no longer wanted: focus goes back to the canvas, and the game never paused.
        {
            let mut l = log.borrow_mut();
            l.wants_text = false;
            l.fields = false;
        }
        let steps = log.borrow().steps;
        wait_for(&log, "frames after editing", |l| l.steps > steps + 2).await;
        assert_eq!(active_tag(), "CANVAS");
        assert!(log.borrow().focus.is_empty(), "{:?}", log.borrow().focus);

        // Standard Gamepad: button 0 is the bottom face button; axis 1 is the left stick's
        // y, -1 up. The engine's up is -1 too.
        js(
            "window.__pad.buttons[0] = { pressed: true, touched: true, value: 1 }; window.__pad.axes[1] = -1;",
        );
        wait_for(&log, "the pad", |l| l.fire_presses == 1 && l.climb == -1.0).await;

        focus_event("blur");
        wait_for(&log, "focus loss", |l| l.focus == [false]).await;
        let steps_when_blurred = log.borrow().steps;
        wait_ms(200).await;
        assert_eq!(
            log.borrow().steps,
            steps_when_blurred,
            "no steps while unfocused"
        );
        focus_event("focus");
        wait_for(&log, "steps after focus returns", |l| {
            l.focus == [false, true] && l.steps > steps_when_blurred
        })
        .await;

        // Mouse look (track G, M5 step 5): the game wants it, so a mouse click on the canvas
        // asks for the pointer lock.
        assert_eq!(canvas_locks(), 0.0, "no request before a click");
        js(
            r#"document.querySelector("canvas").dispatchEvent(new PointerEvent("pointerdown", {
            pointerId: 1, pointerType: "mouse", isPrimary: true, button: 0, buttons: 1,
            bubbles: true, cancelable: true, clientX: 10, clientY: 10 }));"#,
        );
        for _ in 0..150 {
            if canvas_locks() > 0.0 {
                break;
            }
            wait_ms(20).await;
        }
        assert_eq!(canvas_locks(), 1.0, "one request for the click");
    }
}
