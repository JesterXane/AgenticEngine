//! HDR display output in the native host (`DECISIONS.md`, "3b-P step 6" rows): DX12 first on
//! Windows, the output and levels a window gets, the line naming them at startup, and the
//! window events that make the host look at the display again.

#![cfg(not(target_arch = "wasm32"))]

use engine_host::GraphicsConfig;
use engine_host::hdr_output::{
    HdrSignal, OutputPlan, describe, display_may_have_changed, native_backends, plan, signal,
};
use engine_render::hdr::{Levels, Output};
use engine_render::wgpu::{
    Backends, DisplayCoarseRange, DisplayHdrInfo, DisplayLuminance, SurfaceColorSpaces,
    SurfaceFormatCapabilities, TextureFormat,
};

#[test]
fn games_ask_for_hdr_output_at_the_displays_own_levels_by_default() {
    let config = GraphicsConfig::default();
    assert!(config.hdr_output);
    assert_eq!((config.paper_white_nits, config.peak_nits), (None, None));
}

#[test]
fn windows_tries_dx12_first_then_vulkan() {
    assert_eq!(
        native_backends(true),
        [Backends::DX12, Backends::PRIMARY - Backends::DX12]
    );
    assert_eq!(native_backends(false), [Backends::PRIMARY]);
}

fn dx12_formats() -> Vec<SurfaceFormatCapabilities> {
    use SurfaceColorSpaces as C;
    [
        (TextureFormat::Bgra8UnormSrgb, C::SRGB),
        (TextureFormat::Rgb10a2Unorm, C::SRGB | C::BT2100_PQ),
        (TextureFormat::Rgba16Float, C::EXTENDED_SRGB_LINEAR),
    ]
    .into_iter()
    .map(|(format, color_spaces)| SurfaceFormatCapabilities {
        format,
        color_spaces,
    })
    .collect()
}

fn display(hdr: bool) -> DisplayHdrInfo {
    DisplayHdrInfo {
        luminance: Some(DisplayLuminance {
            max_nits: Some(1000.0),
            max_full_frame_nits: Some(600.0),
            min_nits: Some(0.01),
            sdr_white_nits: Some(240.0),
        }),
        coarse: Some(DisplayCoarseRange {
            high_dynamic_range: Some(hdr),
            gamut: None,
        }),
        ..Default::default()
    }
}

#[test]
fn an_hdr_display_gets_scrgb_at_its_levels_unless_hdr_is_off_somewhere() {
    let config = GraphicsConfig::default();
    let windows = Levels {
        paper_white_nits: 240.0,
        peak_nits: 1000.0,
        unit_nits: 80.0,
    };
    assert_eq!(
        plan(&dx12_formats(), &display(true), &config, true, false),
        OutputPlan {
            output: Output::Scrgb,
            levels: Some(windows),
            requested: HdrSignal::Auto,
        }
    );
    let sdr = OutputPlan {
        output: Output::Sdr,
        levels: None,
        requested: HdrSignal::Auto,
    };
    // The display in SDR (the dev machine's), the game's setting off, or 8-bit rendering.
    assert_eq!(
        plan(&dx12_formats(), &display(false), &config, true, false),
        sdr
    );
    let off = GraphicsConfig {
        hdr_output: false,
        ..GraphicsConfig::default()
    };
    assert_eq!(
        plan(&dx12_formats(), &display(true), &off, true, false),
        sdr
    );
    assert_eq!(
        plan(&dx12_formats(), &display(true), &config, false, false),
        sdr
    );
    // The player's paper white and peak.
    let set = GraphicsConfig {
        paper_white_nits: Some(160.0),
        peak_nits: Some(600.0),
        ..GraphicsConfig::default()
    };
    let levels = plan(&dx12_formats(), &display(true), &set, true, false)
        .levels
        .unwrap();
    assert_eq!((levels.paper_white_nits, levels.peak_nits), (160.0, 600.0));
}

#[test]
fn the_startup_line_names_the_output_and_the_displays_values() {
    let scrgb = plan(
        &dx12_formats(),
        &display(true),
        &GraphicsConfig::default(),
        true,
        false,
    );
    let line = describe(&scrgb, &display(true));
    assert_eq!(
        line,
        "engine-host: HDR output scRGB, paper white 240 nits, peak 1000 nits \
         (display: HDR, peak 1000 nits, SDR white 240 nits)"
    );
    let sdr = plan(
        &dx12_formats(),
        &display(false),
        &GraphicsConfig::default(),
        true,
        false,
    );
    assert_eq!(
        describe(&sdr, &display(false)),
        "engine-host: SDR output (display: SDR, peak 1000 nits, SDR white 240 nits)"
    );
    assert_eq!(
        describe(&sdr, &DisplayHdrInfo::default()),
        "engine-host: SDR output (display: range unknown, peak unknown, SDR white unknown)"
    );
}

#[test]
fn moving_focusing_or_resizing_the_window_rechecks_the_display() {
    use winit::dpi::{PhysicalPosition, PhysicalSize};
    use winit::event::WindowEvent;
    assert!(display_may_have_changed(&WindowEvent::Moved(
        PhysicalPosition::new(10, 20)
    )));
    assert!(display_may_have_changed(&WindowEvent::Focused(true)));
    assert!(!display_may_have_changed(&WindowEvent::Focused(false)));
    assert!(display_may_have_changed(&WindowEvent::SurfaceResized(
        PhysicalSize::new(800, 600)
    )));
    assert!(!display_may_have_changed(&WindowEvent::CloseRequested));
}

#[test]
fn the_signal_can_be_forced_by_the_game_or_the_environment() {
    assert_eq!(GraphicsConfig::default().hdr_signal, HdrSignal::Auto);
    assert_eq!(signal(HdrSignal::Auto, Some("HDR10")), HdrSignal::Hdr10);
    assert_eq!(signal(HdrSignal::Hdr10, Some("auto")), HdrSignal::Auto);
    assert_eq!(signal(HdrSignal::Auto, Some("scrgb")), HdrSignal::Scrgb);
    assert_eq!(signal(HdrSignal::Scrgb, Some("sdr")), HdrSignal::Sdr);
    // Anything else, or nothing, leaves the game's.
    assert_eq!(signal(HdrSignal::Hdr10, Some("pq")), HdrSignal::Hdr10);
    assert_eq!(signal(HdrSignal::Hdr10, None), HdrSignal::Hdr10);
    let forced = |signal| GraphicsConfig {
        hdr_signal: signal,
        ..GraphicsConfig::default()
    };
    let hdr10 = plan(
        &dx12_formats(),
        &display(true),
        &forced(HdrSignal::Hdr10),
        true,
        false,
    );
    assert_eq!(hdr10.output, Output::Hdr10);
    let sdr = plan(
        &dx12_formats(),
        &display(true),
        &forced(HdrSignal::Sdr),
        true,
        false,
    );
    assert_eq!((sdr.output, sdr.levels), (Output::Sdr, None));
    // Forced but not offered (no Rgb10a2 PQ): Auto's choice, and the line says so.
    let scrgb_only: Vec<_> = dx12_formats()
        .into_iter()
        .filter(|f| f.format != TextureFormat::Rgb10a2Unorm)
        .collect();
    let fallback = plan(
        &scrgb_only,
        &display(true),
        &forced(HdrSignal::Hdr10),
        true,
        false,
    );
    assert_eq!(fallback.output, Output::Scrgb);
    assert!(
        describe(&fallback, &display(true)).ends_with("; HDR10 was asked for, not offered)"),
        "{}",
        describe(&fallback, &display(true))
    );
    // Forcing can't make an SDR display show HDR.
    let on_sdr = plan(
        &dx12_formats(),
        &display(false),
        &forced(HdrSignal::Hdr10),
        true,
        false,
    );
    assert_eq!(on_sdr.output, Output::Sdr);
}

#[test]
fn a_swapchain_holds_latency_plus_one_images() {
    use engine_host::hdr_output::swapchain_bytes;
    // wgpu-hal 30.0.1: DX12 makes latency + 1 buffers, Metal latency + 1 drawables, Vulkan asks
    // for at least latency + 1 images.
    assert_eq!(
        swapchain_bytes(TextureFormat::Bgra8UnormSrgb, (1920, 1080), 2),
        1920 * 1080 * 4 * 3
    );
    // An scRGB surface is 8 bytes a pixel.
    assert_eq!(
        swapchain_bytes(TextureFormat::Rgba16Float, (2560, 1440), 2),
        2560 * 1440 * 8 * 3
    );
}
