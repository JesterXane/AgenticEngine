//! The window's GPU side (`DECISIONS.md`, "Window surface"): the surface, device, renderer,
//! presenter and render scale. Each frame renders the game's scene into an offscreen target at
//! the render scale's size, then presents it into the viewport's rectangle with bars around it.
//! Natively the surface carries HDR where the display shows it (`crate::hdr_output`), looked
//! at again when the window moves, refocuses, resizes or rescales.

use crate::game::{Game, Graphics, GraphicsConfig};
use crate::unsupported::StartError;
use engine_platform::timing::Clock;
use engine_platform::viewport::Viewport;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, Tier};
use engine_render::present::{Presenter, alpha_mode, present_mode, surface_format};
use engine_render::renderer::Renderer;
use engine_render::scale::{RenderScale, clamp_side, clamp_side_to};
use engine_render::scene::Scene;
use engine_render::wgpu;

/// What a frame needs from the window host afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presented {
    /// Shown, or skipped for now (timeout, occluded, outdated and reconfigured).
    Done,
    /// The surface is lost: the host creates a new one ([`Display::replace_surface`]).
    SurfaceLost,
}

pub(crate) struct Display {
    /// The automatic GI level stored for this GPU, so it's written only when it changes.
    gi_level_stored: Option<usize>,
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    presenter: Presenter,
    target: Option<Target>,
    scale: RenderScale,
    bars: Color,
    empty: Scene,
    /// The game's graphics settings (HDR output's among them).
    #[cfg(not(target_arch = "wasm32"))]
    settings: GraphicsConfig,
    /// The output the surface was last configured for, and its startup line.
    #[cfg(not(target_arch = "wasm32"))]
    output: Option<(crate::hdr_output::OutputPlan, String)>,
}

impl Display {
    /// Opens the high-performance adapter for `surface` (any adapter if that fails), its
    /// device, and the renderer with `settings`, timed by `clock`.
    pub(crate) async fn new(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        size: (u32, u32),
        settings: &GraphicsConfig,
        clock: Box<dyn Clock>,
    ) -> Result<Display, StartError> {
        let failed = |e: String| StartError::Failed(e);
        let options = |power_preference, force_fallback_adapter| wgpu::RequestAdapterOptions {
            power_preference,
            force_fallback_adapter,
            compatible_surface: Some(&surface),
            apply_limit_buckets: false,
        };
        let adapter = match instance
            .request_adapter(&options(wgpu::PowerPreference::HighPerformance, false))
            .await
        {
            Ok(adapter) => adapter,
            Err(_) => instance
                .request_adapter(&options(wgpu::PowerPreference::None, true))
                .await
                .map_err(|_| StartError::NoBackend)?,
        };
        let gpu = Gpu::new(adapter).await.map_err(failed)?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = surface_format(&caps.formats)
            .ok_or_else(|| failed("the surface offers no formats".into()))?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: present_mode(settings.vsync),
            desired_maximum_frame_latency: 2,
            alpha_mode: alpha_mode(&caps.alpha_modes),
            view_formats: vec![],
            // wgpu's historical behavior: sRGB for 8-bit formats.
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&gpu.device, &config);
        // The quality tier's settings for this device, with the game's overrides.
        let quality = settings.quality_settings(gpu.tier());
        // A new renderer renders HDR where the device can; the game may turn it off.
        let mut renderer = Renderer::with_samples(&gpu, quality.samples).map_err(failed)?;
        if !quality.motion_blur || !renderer.motion_blur_supported() {
            renderer.set_motion_blur(false).map_err(failed)?;
        }
        if !settings.hdr {
            renderer.set_hdr(&gpu, false).map_err(failed)?;
        }
        renderer.set_clock(clock);
        let presenter = Presenter::new(&gpu, format);
        // Only native supersamples (`DECISIONS.md`, "Web-era caps come off native").
        let render_scale = match gpu.capabilities().tier {
            Tier::Native => quality.render_scale,
            Tier::WebGl2 | Tier::WebGpu => quality.render_scale.min(1.0),
        };
        let mut scale = RenderScale::new(render_scale);
        if let Some(budget) = settings.dynamic_budget_ms {
            scale = scale.with_dynamic(budget);
        }
        #[allow(unused_mut)]
        let mut display = Display {
            gi_level_stored: None,
            gpu,
            surface,
            config,
            renderer,
            presenter,
            target: None,
            scale,
            bars: settings.bar_color,
            empty: Scene::default(),
            #[cfg(not(target_arch = "wasm32"))]
            settings: settings.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            output: None,
        };
        #[cfg(not(target_arch = "wasm32"))]
        display.refresh_output();
        Ok(display)
    }

    /// Looks at the display and the surface's formats again ([`crate::hdr_output::plan`]) and,
    /// when the output or its levels changed, reconfigures the surface, the renderer and the
    /// presenter; then returns the new startup line.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn refresh_output(&mut self) -> Option<String> {
        use crate::hdr_output::{OutputPlan, describe, plan};
        use engine_render::hdr::Output;
        let caps = self.surface.get_capabilities(&self.gpu.adapter);
        let info = self.surface.display_hdr_info(&self.gpu.adapter);
        let edr = self.gpu.adapter.get_info().backend == wgpu::Backend::Metal;
        let rendering_hdr = self.renderer.hdr();
        let env = std::env::var("ENGINE_HDR_OUTPUT").ok();
        let settings = GraphicsConfig {
            hdr_signal: crate::hdr_output::signal(self.settings.hdr_signal, env.as_deref()),
            ..self.settings.clone()
        };
        let mut chosen = plan(
            &caps.format_capabilities,
            &info,
            &settings,
            rendering_hdr,
            edr,
        );
        if self.output.as_ref().is_some_and(|(p, _)| *p == chosen) {
            return None;
        }
        let hdr = match (chosen.output.surface(), chosen.levels) {
            (Some((format, space)), Some(levels)) => {
                let presenter = Presenter::hdr(&self.gpu, chosen.output, &levels);
                match (
                    presenter,
                    self.renderer.set_hdr_output(&self.gpu, Some(levels)),
                ) {
                    (Ok(presenter), Ok(())) => Some((format, space, presenter)),
                    _ => None,
                }
            }
            _ => None,
        };
        match hdr {
            Some((format, space, presenter)) => {
                self.config.format = format;
                self.config.color_space = space;
                self.presenter = presenter;
            }
            None => {
                chosen = OutputPlan {
                    output: Output::Sdr,
                    levels: None,
                    requested: chosen.requested,
                };
                let _ = self.renderer.set_hdr_output(&self.gpu, None);
                let format = surface_format(&caps.formats).unwrap_or(self.config.format);
                self.config.format = format;
                self.config.color_space = wgpu::SurfaceColorSpace::Auto;
                self.presenter = Presenter::new(&self.gpu, format);
            }
        }
        self.surface.configure(&self.gpu.device, &self.config);
        self.target = None;
        let line = describe(&chosen, &info);
        self.output = Some((chosen, line.clone()));
        Some(line)
    }

    /// The line naming the output the surface carries.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn output_line(&self) -> String {
        self.output
            .as_ref()
            .map_or_else(String::new, |(_, line)| line.clone())
    }

    /// Lets the game load into this display's renderer.
    /// The display's frame period, for GI's automatic quality.
    pub(crate) fn set_frame_period_ms(&mut self, period_ms: f64) {
        self.renderer.set_frame_period_ms(period_ms);
    }

    /// Whether the debug overlay is drawn, from the runner's F3 flag (track A).
    #[cfg(feature = "debug-view")]
    pub(crate) fn set_debug_shown(&mut self, shown: bool) {
        self.renderer.set_debug_shown(shown);
    }

    pub(crate) fn load<G: Game>(&mut self, game: &mut G) {
        let device = self.gpu.adapter.get_info().name;
        self.gi_level_stored = load_gi_level(&device);
        self.renderer.set_gi_auto_stored(self.gi_level_stored);
        game.load(&mut Graphics {
            gpu: &self.gpu,
            renderer: &mut self.renderer,
        });
        // Every shader compiles now, at load, not on the frame that first draws it
        // (`DECISIONS.md`, "Track G, the first-hit stall: shaders compile at game load").
        self.renderer.compile_pipelines(&self.gpu);
    }

    /// True once the device is lost ([`Gpu::is_lost`]); the host then builds a new display.
    /// A line naming the tier and adapter the display started on.
    pub(crate) fn started(&self) -> String {
        let info = self.gpu.adapter.get_info();
        format!(
            "engine-host: {:?} tier on {} ({:?})",
            self.gpu.tier(),
            info.name,
            info.backend
        )
    }

    pub(crate) fn is_lost(&self) -> bool {
        self.gpu.is_lost()
    }

    /// The surface's new size in device pixels.
    /// The surface's configured size.
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub(crate) fn resize(&mut self, (width, height): (u32, u32)) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.gpu.device, &self.config);
    }

    pub(crate) fn replace_surface(&mut self, surface: wgpu::Surface<'static>) {
        self.surface = surface;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    /// Renders `game`'s frame at `alpha` (drawn by the game itself through [`Game::render`],
    /// else its scene, or nothing) and presents it.
    pub(crate) fn frame<G: Game>(
        &mut self,
        game: &mut G,
        alpha: f64,
        viewport: &Viewport,
    ) -> Presented {
        // Within what the device takes, and 4096 on the web; the presenter fits it to the window
        // (`DECISIONS.md`, "Web-era caps come off native").
        let wanted = self.scale.target_size(viewport.render_size());
        let size = match self.gpu.capabilities().tier {
            Tier::Native => {
                clamp_side_to(wanted, self.gpu.device.limits().max_texture_dimension_2d)
            }
            Tier::WebGl2 | Tier::WebGpu => clamp_side(wanted),
        };
        let format = self.renderer.output_format();
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.size != size || t.texture.format() != format)
        {
            self.target = Some(Target::with_format(&self.gpu, size, format));
        }
        let target = self.target.as_ref().expect("made above");
        let mut graphics = Graphics {
            gpu: &self.gpu,
            renderer: &mut self.renderer,
        };
        if !game.render(&mut graphics, target) {
            let logical = (viewport.width, viewport.height);
            let frame = game.scene().unwrap_or(&self.empty).frame(alpha, logical);
            self.renderer
                .render(&self.gpu, &frame, logical, target, game.clear_color());
        }
        if let Some(cost) = self.renderer.frame_cost_ms() {
            self.scale.observe(cost);
        }
        if let Some(level) = self.renderer.gi_auto_level_to_store()
            && self.gi_level_stored != Some(level)
        {
            self.gi_level_stored = Some(level);
            store_gi_level(&self.gpu.adapter.get_info().name, level);
        }
        let (texture, suboptimal) = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => (texture, false),
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Presented::Done;
            }
            wgpu::CurrentSurfaceTexture::Lost => return Presented::SurfaceLost,
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return Presented::Done,
        };
        let view = texture.texture.create_view(&Default::default());
        self.presenter
            .present_to(&self.gpu, target, &view, viewport.rect, self.bars);
        self.gpu.queue.present(texture);
        if suboptimal {
            self.surface.configure(&self.gpu.device, &self.config);
        }
        Presented::Done
    }
}

/// Runs a future that needs no waking to completion: wgpu's native adapter and device
/// requests are ready at once.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// The GI level stored for this GPU.
fn load_gi_level(device: &str) -> Option<usize> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut backend =
            engine_platform::storage::FileBackend::new(crate::gi_store::native_dir()?);
        crate::gi_store::load(&mut backend, device)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut backend = crate::web_storage::LocalStorageBackend::new();
        crate::gi_store::load(&mut backend, device)
    }
}

/// Stores the GI level this GPU settled on.
fn store_gi_level(device: &str, level: usize) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = crate::gi_store::native_dir() {
        let mut backend = engine_platform::storage::FileBackend::new(dir);
        crate::gi_store::store(&mut backend, device, level);
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut backend = crate::web_storage::LocalStorageBackend::new();
        crate::gi_store::store(&mut backend, device, level);
    }
}
