//! The failure screen in headless Chrome (`DECISIONS.md`, "3b-P step 3, the no-GPU failure
//! screen"): with `navigator.gpu` hidden and every canvas refusing WebGL, a game's start ends in
//! the panel instead of the canvas. Its own file, since a page starts one event loop.

#![cfg(target_arch = "wasm32")]

use engine_host::unsupported::UnsupportedText;
use engine_host::{Config, Game, GraphicsConfig, run};
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

struct Blind;

impl Game for Blind {
    type Action = ();

    fn config(&self) -> Config {
        Config {
            title: "Spark Run".into(),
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

    fn bind(&self, _map: &mut ActionMap<()>) {}

    fn step(&mut self, _input: &InputFrame<()>) {}

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn focus_changed(&mut self, _focused: bool) {}
}

/// No WebGPU, and canvases (on and off screen) that give no WebGL context.
const NO_GPU: &str = r#"
    Object.defineProperty(Navigator.prototype, "gpu", { configurable: true, get: () => undefined });
    for (const Canvas of [HTMLCanvasElement, OffscreenCanvas]) {
        const original = Canvas.prototype.getContext;
        Canvas.prototype.getContext = function (kind, ...rest) {
            return kind.startsWith("webgl") ? null : original.call(this, kind, ...rest);
        };
    }
"#;

async fn wait_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms)
            .unwrap();
    });
    JsFuture::from(promise).await.unwrap();
}

#[wasm_bindgen_test]
async fn without_webgpu_or_webgl2_the_page_shows_the_failure_panel() {
    js_sys::Function::new_no_args(NO_GPU)
        .call0(&wasm_bindgen::JsValue::NULL)
        .unwrap();
    run(Blind).expect("the event loop starts");
    let document = web_sys::window().unwrap().document().unwrap();
    let mut panel = None;
    for _ in 0..150 {
        panel = document.get_element_by_id("engine-unsupported");
        if panel.is_some() {
            break;
        }
        wait_ms(20).await;
    }
    let panel = panel.expect("the failure panel within 3 s");
    let text = panel.text_content().unwrap_or_default();
    let wording = UnsupportedText::default();
    assert!(
        text.contains("Spark Run can't run in this browser"),
        "{text}"
    );
    assert!(text.contains(&wording.no_backend), "{text}");
    assert!(text.contains(&wording.help), "{text}");
    assert!(
        document.query_selector("canvas").unwrap().is_none(),
        "the panel takes the canvas's place"
    );
}
