//! Which GPU backend the web host tries (`DECISIONS.md`, "3b-P step 1 details"): WebGPU first,
//! falling back to WebGL2 when the browser has no WebGPU adapter, unless the game or the page's
//! URL (`?gpu=webgl2`) forces WebGL2. Native builds use wgpu's primary backends either way.

use engine_render::wgpu::Backends;

/// The game's choice of web backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GraphicsPreference {
    /// WebGPU where the browser has it, else WebGL2.
    #[default]
    Auto,
    /// WebGL2 only (for testing the fallback).
    WebGl2,
}

/// The preference after the page's URL query: `gpu=webgl2` or `gpu=auto` (any case) overrides
/// the game's; anything else leaves it.
pub fn preference(configured: GraphicsPreference, query: &str) -> GraphicsPreference {
    let query = query.strip_prefix('?').unwrap_or(query);
    let value = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "gpu")
        .map(|(_, value)| value.to_ascii_lowercase());
    match value.as_deref() {
        Some("webgl2") => GraphicsPreference::WebGl2,
        Some("auto") => GraphicsPreference::Auto,
        _ => configured,
    }
}

/// The browser backends to offer wgpu for `preference`; WebGPU is dropped at startup when the
/// browser has no adapter (`wgpu::util::new_instance_with_webgpu_detection`).
pub fn web_backends(preference: GraphicsPreference) -> Backends {
    match preference {
        GraphicsPreference::Auto => Backends::BROWSER_WEBGPU | Backends::GL,
        GraphicsPreference::WebGl2 => Backends::GL,
    }
}
