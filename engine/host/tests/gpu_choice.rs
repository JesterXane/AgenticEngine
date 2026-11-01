//! Which GPU backend the web host tries (`DECISIONS.md`, "3b-P step 1 details"): WebGPU first
//! with WebGL2 as the fallback, unless the game or the page's URL forces WebGL2.

use engine_host::GraphicsConfig;
use engine_host::gpu_choice::{GraphicsPreference, preference, web_backends};
use engine_render::wgpu::Backends;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn games_try_webgpu_first_by_default() {
    assert_eq!(
        GraphicsConfig::default().preference,
        GraphicsPreference::Auto
    );
    assert_eq!(
        web_backends(GraphicsPreference::Auto),
        Backends::BROWSER_WEBGPU | Backends::GL
    );
    assert_eq!(web_backends(GraphicsPreference::WebGl2), Backends::GL);
}

#[test]
fn the_url_query_overrides_the_games_preference() {
    use GraphicsPreference::{Auto, WebGl2};
    let cases = [
        (Auto, "", Auto),
        (WebGl2, "", WebGl2),
        (Auto, "?gpu=webgl2", WebGl2),
        (Auto, "?level=3&gpu=webgl2", WebGl2),
        (WebGl2, "?gpu=auto", Auto),
        // Anything else leaves the game's choice.
        (WebGl2, "?gpu=vulkan", WebGl2),
        (Auto, "?gpux=webgl2", Auto),
        (Auto, "?gpu=WebGL2", WebGl2),
    ];
    for (configured, query, wanted) in cases {
        assert_eq!(
            preference(configured, query),
            wanted,
            "{configured:?} {query:?}"
        );
    }
}
