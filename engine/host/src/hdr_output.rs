//! HDR display output in the native host (`DECISIONS.md`, "3b-P step 6" rows): the backends
//! tried (DX12 first on Windows, where this machine's Vulkan surface offered no HDR format), the
//! output a window gets ([`plan`]), the startup line naming it ([`describe`]), and the window
//! events after which the host looks at the display again ([`display_may_have_changed`]).

use crate::game::GraphicsConfig;
pub use crate::game::HdrSignal;
use engine_render::hdr::{Levels, Output, choose_output, levels};
use engine_render::wgpu::{Backends, DisplayHdrInfo, SurfaceFormatCapabilities, TextureFormat};
use winit::event::WindowEvent;

/// The backends to try in order: on Windows DX12, then the other primary backends.
pub fn native_backends(windows: bool) -> Vec<Backends> {
    if windows {
        vec![Backends::DX12, Backends::PRIMARY - Backends::DX12]
    } else {
        vec![Backends::PRIMARY]
    }
}

/// The signal after the environment: `ENGINE_HDR_OUTPUT` set to `auto`, `scrgb`, `hdr10` or
/// `sdr` (any case) overrides the game's; anything else leaves it.
pub fn signal(configured: HdrSignal, env: Option<&str>) -> HdrSignal {
    match env.map(str::to_ascii_lowercase).as_deref() {
        Some("auto") => HdrSignal::Auto,
        Some("scrgb") => HdrSignal::Scrgb,
        Some("hdr10") => HdrSignal::Hdr10,
        Some("sdr") => HdrSignal::Sdr,
        _ => configured,
    }
}

/// A window's output, for HDR output its levels, and the signal asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutputPlan {
    pub output: Output,
    pub levels: Option<Levels>,
    pub requested: HdrSignal,
}

/// The output for a surface offering `formats` on a display described by `info`
/// ([`choose_output`]), at the display's levels or the game's ([`levels`]). HDR output needs
/// the game's `hdr_output` and HDR rendering (`rendering_hdr`). A forced signal
/// (`hdr_signal`) is used where offered, else Auto's choice. `edr` is macOS's extended dynamic
/// range (a Metal surface).
pub fn plan(
    formats: &[SurfaceFormatCapabilities],
    info: &DisplayHdrInfo,
    config: &GraphicsConfig,
    rendering_hdr: bool,
    edr: bool,
) -> OutputPlan {
    let on = config.hdr_output && rendering_hdr && config.hdr_signal != HdrSignal::Sdr;
    let auto = choose_output(formats, info, on);
    let only = |format| -> Vec<SurfaceFormatCapabilities> {
        formats
            .iter()
            .filter(|f| f.format == format)
            .cloned()
            .collect()
    };
    let forced = match config.hdr_signal {
        HdrSignal::Scrgb => Some(Output::Scrgb),
        HdrSignal::Hdr10 => Some(Output::Hdr10),
        _ => None,
    }
    .and_then(|want| {
        let (format, _) = want.surface()?;
        (choose_output(&only(format), info, on) == want).then_some(want)
    });
    let output = forced.unwrap_or(auto);
    let levels = (output != Output::Sdr)
        .then(|| levels(info, edr, config.paper_white_nits, config.peak_nits));
    OutputPlan {
        output,
        levels,
        requested: config.hdr_signal,
    }
}

/// The line the host prints at startup: the output, its levels, and what the display reports.
pub fn describe(plan: &OutputPlan, info: &DisplayHdrInfo) -> String {
    let nits = |v: Option<f32>| v.map_or("unknown".to_string(), |v| format!("{v:.0} nits"));
    let luminance = info.luminance.unwrap_or_default();
    let range = match info.coarse.and_then(|c| c.high_dynamic_range) {
        Some(true) => "HDR",
        Some(false) => "SDR",
        None => "range unknown",
    };
    let asked = match (plan.requested, plan.output) {
        (HdrSignal::Scrgb, out) if out != Output::Scrgb => "; scRGB was asked for, not offered",
        (HdrSignal::Hdr10, out) if out != Output::Hdr10 => "; HDR10 was asked for, not offered",
        _ => "",
    };
    let display = format!(
        "display: {range}, peak {}, SDR white {}{asked}",
        nits(luminance.max_nits),
        nits(luminance.sdr_white_nits)
    );
    match (plan.output, plan.levels) {
        (Output::Sdr, _) | (_, None) => format!("engine-host: SDR output ({display})"),
        (output, Some(l)) => format!(
            "engine-host: HDR output {}, paper white {:.0} nits, peak {:.0} nits ({display})",
            if output == Output::Hdr10 {
                "HDR10"
            } else {
                "scRGB"
            },
            l.paper_white_nits,
            l.peak_nits
        ),
    }
}

/// A swapchain's bytes: `latency + 1` images of `size` in `format` (wgpu-hal 30.0.1: DX12
/// makes `maximum_frame_latency + 1` buffers, Metal as many drawables, and Vulkan asks for at
/// least that many images, so a driver may keep more). For GPU memory budgets (`DECISIONS.md`,
/// "3b-P gate, traits 33 and 34: accounting and API").
pub fn swapchain_bytes(format: TextureFormat, (width, height): (u32, u32), latency: u32) -> u64 {
    let texel = format.block_copy_size(None).unwrap_or(0) as u64;
    width as u64 * height as u64 * texel * (latency as u64 + 1)
}

/// Whether the window may now be on another display, or the display's mode may have changed:
/// moved, focused, resized or rescaled.
pub fn display_may_have_changed(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::Moved(_)
            | WindowEvent::Focused(true)
            | WindowEvent::SurfaceResized(_)
            | WindowEvent::ScaleFactorChanged { .. }
    )
}
