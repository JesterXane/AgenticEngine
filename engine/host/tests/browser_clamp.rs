//! The 4096 canvas clamp in headless Chrome (`DECISIONS.md`, "3b-P step 4"): a canvas wider
//! than 4096 device pixels gets a backing store 4096 wide, the same shape, which the browser
//! stretches over it. Its own file, since a page starts one event loop.

#![cfg(target_arch = "wasm32")]

use engine_host::{Config, Game, Graphics, GraphicsConfig, run};
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::scale::clamp_side;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

struct Wide(Rc<Cell<bool>>);

impl Game for Wide {
    type Action = ();

    fn config(&self) -> Config {
        Config {
            title: "wide".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: 320.0,
                height: 180.0,
                max_scale: 64.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, _map: &mut ActionMap<()>) {}

    fn step(&mut self, _input: &InputFrame<()>) {}

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn focus_changed(&mut self, _focused: bool) {}

    fn load(&mut self, _graphics: &mut Graphics) {
        self.0.set(true);
    }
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

#[wasm_bindgen_test]
async fn a_canvas_wider_than_4096_device_pixels_draws_4096_wide() {
    let window = web_sys::window().unwrap();
    let document = window.document().unwrap();
    let body = document.body().unwrap();
    body.set_attribute("style", "margin: 0; width: 5000px; height: 200px")
        .unwrap();
    let loaded = Rc::new(Cell::new(false));
    run(Wide(loaded.clone())).expect("the event loop starts");
    for _ in 0..150 {
        if loaded.get() {
            break;
        }
        wait_ms(20).await;
    }
    assert!(loaded.get(), "the game loads within 3 s");
    // A few frames, so any resize after the start has landed.
    wait_ms(200).await;
    let canvas: web_sys::HtmlCanvasElement = document
        .query_selector("canvas")
        .unwrap()
        .expect("the host's canvas")
        .dyn_into()
        .unwrap();
    let ratio = window.device_pixel_ratio();
    let device = (
        (canvas.client_width() as f64 * ratio).round() as u32,
        (canvas.client_height() as f64 * ratio).round() as u32,
    );
    assert!(
        device.0 > 4096,
        "the page makes the canvas wide: {device:?}"
    );
    assert_eq!((canvas.width(), canvas.height()), clamp_side(device));
    assert_eq!(canvas.width(), 4096);
}
