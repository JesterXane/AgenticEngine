//! The window's GPU side (`DECISIONS.md`, "Window surface"): the surface, device, renderer,
//! presenter and render scale. Each frame renders the game's scene into an offscreen target at
//! the render scale's size, then presents it into the viewport's rectangle with bars around it.

use crate::game::{Game, Graphics, GraphicsConfig};
use engine_platform::timing::Clock;
use engine_platform::viewport::Viewport;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target};
use engine_render::present::{Presenter, alpha_mode, present_mode, surface_format};
use engine_render::renderer::Renderer;
use engine_render::scale::RenderScale;
use engine_render::scene::Scene;
use engine_render::wgpu;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a frame needs from the window host afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presented {
    /// Shown, or skipped for now (timeout, occluded, outdated and reconfigured).
    Done,
    /// The surface is lost: the host creates a new one ([`Display::replace_surface`]).
    SurfaceLost,
}

pub(crate) struct Display {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    presenter: Presenter,
    target: Option<Target>,
    scale: RenderScale,
    bars: Color,
    lost: Arc<AtomicBool>,
    empty: Scene,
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
    ) -> Result<Display, String> {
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
                .map_err(|e| format!("no GPU adapter: {e}"))?,
        };
        let gpu = Gpu::new(adapter).await?;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        gpu.device
            .set_device_lost_callback(move |_, _| flag.store(true, Ordering::SeqCst));
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = surface_format(&caps.formats).ok_or("the surface offers no formats")?;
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
        // A new renderer renders HDR where the device can; the game may turn it off.
        let mut renderer = Renderer::with_samples(&gpu, settings.samples)?;
        if !settings.hdr {
            renderer.set_hdr(&gpu, false)?;
        }
        renderer.set_clock(clock);
        let presenter = Presenter::new(&gpu, format);
        let mut scale = RenderScale::new(settings.quality);
        if let Some(budget) = settings.dynamic_budget_ms {
            scale = scale.with_dynamic(budget);
        }
        Ok(Display {
            gpu,
            surface,
            config,
            renderer,
            presenter,
            target: None,
            scale,
            bars: settings.bar_color,
            lost,
            empty: Scene::default(),
        })
    }

    /// Lets the game load into this display's renderer.
    pub(crate) fn load<G: Game>(&mut self, game: &mut G) {
        game.load(&mut Graphics {
            gpu: &self.gpu,
            renderer: &mut self.renderer,
        });
    }

    /// True once the device is lost; the host then builds a new display. wgpu calls the lost
    /// callback when it maintains the device, not inside `Device::destroy` (wgpu-core's
    /// `device_destroy`), so this polls first.
    pub(crate) fn is_lost(&self) -> bool {
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        self.lost.load(Ordering::SeqCst)
    }

    /// The surface's new size in device pixels.
    pub(crate) fn resize(&mut self, (width, height): (u32, u32)) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.gpu.device, &self.config);
    }

    pub(crate) fn replace_surface(&mut self, surface: wgpu::Surface<'static>) {
        self.surface = surface;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    /// Renders `scene` (or nothing) at `alpha` and presents it.
    pub(crate) fn frame(
        &mut self,
        scene: Option<&Scene>,
        alpha: f64,
        viewport: &Viewport,
        clear: Color,
    ) -> Presented {
        let size = self.scale.target_size(viewport.render_size());
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            self.target = Some(Target::new(&self.gpu, size));
        }
        let target = self.target.as_ref().expect("made above");
        let logical = (viewport.width, viewport.height);
        let frame = scene.unwrap_or(&self.empty).frame(alpha, logical);
        self.renderer
            .render(&self.gpu, &frame, logical, target, clear);
        if let Some(cost) = self.renderer.frame_cost_ms() {
            self.scale.observe(cost);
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
