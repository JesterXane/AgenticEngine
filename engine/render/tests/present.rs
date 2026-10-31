//! Presenting: the surface settings the host picks from what a surface offers.

use engine_render::present::{alpha_mode, present_mode, surface_format};
use engine_render::wgpu::{CompositeAlphaMode, PresentMode, TextureFormat};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn an_srgb_surface_format_is_preferred() {
    use TextureFormat::*;
    assert_eq!(
        surface_format(&[Bgra8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb]),
        Some(Bgra8UnormSrgb)
    );
    assert_eq!(
        surface_format(&[Rgba16Float, Rgba8UnormSrgb]),
        Some(Rgba8UnormSrgb)
    );
    assert_eq!(
        surface_format(&[Rgba8Unorm, Bgra8Unorm]),
        Some(Rgba8Unorm),
        "without sRGB, the first (the shader encodes)"
    );
    assert_eq!(surface_format(&[]), None);
}

#[test]
fn vsync_is_fifo_and_without_it_auto_no_vsync() {
    assert_eq!(present_mode(true), PresentMode::Fifo);
    assert_eq!(present_mode(false), PresentMode::AutoNoVsync);
}

#[test]
fn the_surface_is_opaque_where_it_can_be() {
    use CompositeAlphaMode::*;
    assert_eq!(alpha_mode(&[PreMultiplied, Opaque]), Opaque);
    assert_eq!(alpha_mode(&[PostMultiplied, Inherit]), PostMultiplied);
    assert_eq!(alpha_mode(&[]), Auto);
}
