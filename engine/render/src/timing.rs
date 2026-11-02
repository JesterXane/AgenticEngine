//! Frame timing (`DECISIONS.md`, "Camera, render scale and timing"): CPU timings from the
//! engine's `Clock`, and GPU timings from wgpu-profiler wherever the device has timestamp
//! queries: natively, and on WebGPU in browsers (3b-P step 5; Chrome rounds them to 100 µs).
//! WebGL2 has none, so there the timer times nothing.

use crate::gpu::Gpu;

/// One frame's CPU time in the renderer, in milliseconds: preparing runtime text, batching
/// (and the overlay), uploading, and encoding and submitting; their total; and the time since
/// the previous frame started (none for the first timed frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTimings {
    pub text_ms: f64,
    pub batch_ms: f64,
    pub upload_ms: f64,
    pub submit_ms: f64,
    pub total_ms: f64,
    pub interval_ms: Option<f64>,
}

/// A frame's GPU time in milliseconds: all its render passes, each kind of pass by the label its
/// cost names it by (`crate::coverage::PassCost`; repeats summed, in the order first drawn), and
/// the sprite, mesh and text draws in them (summed; zero where the adapter can't time inside
/// passes).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuTimings {
    pub frame_ms: f64,
    pub passes: Vec<(String, f64)>,
    pub sprites_ms: f64,
    pub meshes_ms: f64,
    pub text_ms: f64,
}

/// The device features GPU timing uses, where the adapter has them.
pub(crate) fn timer_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    adapter.features() & wgpu_profiler::GpuProfiler::ALL_WGPU_TIMER_FEATURES
}

pub(crate) type Query = Option<wgpu_profiler::GpuProfilerQuery>;

/// Scopes GPU work in a frame and collects the results a few frames later.
pub(crate) struct GpuTimer {
    profiler: wgpu_profiler::GpuProfiler,
    enabled: bool,
    /// No queries are begun while paused ([`GpuTimer::set_paused`]); results still arrive.
    paused: bool,
    /// The device was lost, or the profiler's readback failed: the profiler is never called
    /// again (its buffers may be invalid), and timing stays off.
    broken: bool,
    latest: Option<GpuTimings>,
    /// Finished frames not yet taken, oldest first, at most [`KEPT_FRAMES`].
    finished: std::collections::VecDeque<GpuTimings>,
}

/// How many finished frames' timings wait to be taken before the oldest are dropped.
const KEPT_FRAMES: usize = 4096;

impl GpuTimer {
    pub(crate) fn new(gpu: &Gpu) -> Self {
        let settings = wgpu_profiler::GpuProfilerSettings::default();
        let profiler = wgpu_profiler::GpuProfiler::new(&gpu.device, settings)
            .expect("wgpu-profiler's default settings are valid");
        GpuTimer {
            profiler,
            enabled: true,
            paused: false,
            broken: false,
            latest: None,
            finished: std::collections::VecDeque::new(),
        }
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled && !self.broken;
        if !enabled {
            self.latest = None;
            self.finished.clear();
        }
    }

    /// Pauses timing for frames that shouldn't be measured (a prewarm): no queries are begun,
    /// and earlier frames' results still arrive and are kept.
    pub(crate) fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub(crate) fn latest(&self) -> Option<GpuTimings> {
        self.latest.clone()
    }

    /// Every finished frame's timings since the last call, oldest first.
    pub(crate) fn take(&mut self) -> Vec<GpuTimings> {
        self.finished.drain(..).collect()
    }

    /// A query timing a render pass, through the pass's timestamp writes.
    pub(crate) fn begin_pass(&mut self, label: &str, encoder: &mut wgpu::CommandEncoder) -> Query {
        (self.enabled && !self.paused).then(|| self.profiler.begin_pass_query(label, encoder))
    }

    pub(crate) fn pass_writes(query: &Query) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        query
            .as_ref()
            .and_then(|q| q.render_pass_timestamp_writes())
    }

    /// A query inside a pass, nested under `parent`.
    pub(crate) fn begin(
        &mut self,
        label: &str,
        pass: &mut wgpu::RenderPass,
        parent: &Query,
    ) -> Query {
        (self.enabled && !self.paused).then(|| {
            self.profiler
                .begin_query(label, pass)
                .with_parent(parent.as_ref())
        })
    }

    pub(crate) fn end_in_pass(&mut self, pass: &mut wgpu::RenderPass, query: Query) {
        if let Some(q) = query {
            self.profiler.end_query(pass, q);
        }
    }

    pub(crate) fn end_in_encoder(&mut self, encoder: &mut wgpu::CommandEncoder, query: Query) {
        if let Some(q) = query {
            self.profiler.end_query(encoder, q);
        }
    }

    pub(crate) fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if !self.broken {
            self.profiler.resolve_queries(encoder);
        }
    }

    /// Turns timing off for good: the profiler's resources can't be trusted any more.
    fn break_down(&mut self) {
        self.broken = true;
        self.set_enabled(false);
    }

    /// Ends the frame after its submit and takes in any finished earlier frame. On a lost
    /// device the profiler's new buffers are invalid without an error, so mapping them would be
    /// a validation error (fatal by default): once the loss is seen, or the readback reports an
    /// error before it is, timing turns off for good.
    pub(crate) fn end_frame(&mut self, gpu: &Gpu) {
        if self.broken {
            return;
        }
        if gpu.lost_seen() {
            self.break_down();
            return;
        }
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let ended = self.profiler.end_frame();
        if popped_error(scope).is_some() {
            self.break_down();
            return;
        }
        if ended.is_err() {
            return;
        }
        let period = gpu.queue.get_timestamp_period();
        while let Some(results) = self.profiler.process_finished_frame(period) {
            if self.enabled
                && !results.is_empty()
                && let Some(timings) = parse(&results)
            {
                if self.finished.len() == KEPT_FRAMES {
                    self.finished.pop_front();
                }
                self.finished.push_back(timings.clone());
                self.latest = Some(timings);
            }
        }
    }
}

/// The error an error scope caught. Natively wgpu resolves the pop at once (`ready`), so one
/// poll answers it; a pending pop (in a browser it resolves later) counts as no error.
fn popped_error(scope: wgpu::ErrorScopeGuard) -> Option<wgpu::Error> {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let mut pop = std::pin::pin!(scope.pop());
    match pop.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(error) => error,
        Poll::Pending => None,
    }
}

/// Sums the frame's pass queries, by label, and their nested draws by kind.
fn parse(results: &[wgpu_profiler::GpuTimerQueryResult]) -> Option<GpuTimings> {
    let ms = |r: &wgpu_profiler::GpuTimerQueryResult| {
        r.time.as_ref().map(|t| (t.end - t.start) * 1000.0)
    };
    let mut passes: Vec<(String, f64)> = Vec::new();
    for pass in results {
        let v = ms(pass)?;
        match passes.iter_mut().find(|(label, _)| *label == pass.label) {
            Some((_, sum)) => *sum += v,
            None => passes.push((pass.label.clone(), v)),
        }
    }
    let mut timings = GpuTimings {
        frame_ms: passes.iter().map(|(_, v)| v).sum(),
        passes,
        sprites_ms: 0.0,
        meshes_ms: 0.0,
        text_ms: 0.0,
    };
    for draw in results.iter().flat_map(|f| &f.nested_queries) {
        let Some(v) = ms(draw) else {
            continue;
        };
        match draw.label.as_str() {
            "sprites" => timings.sprites_ms += v,
            "meshes" => timings.meshes_ms += v,
            "text" => timings.text_ms += v,
            _ => {}
        }
    }
    Some(timings)
}
