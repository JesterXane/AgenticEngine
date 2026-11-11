//! GPU nodes (`docs/design/ecs.md`, "GPU nodes"; `DECISIONS.md`, "Living Minds GPU nodes, step
//! 13"): the scheduling half of GPU work, with no GPU code.
//!
//! - **A system queues a job** on a [`GpuNodes<D>`] resource: a closure over a device type `D`
//!   this crate never names, with an estimate of its cost in milliseconds.
//! - **The host runs the queue** after the frame's render passes, with [`GpuNodes::run_frame`]:
//!   jobs run in order while their estimates fit the frame's budget, and the rest wait.
//! - **Each result is a message,** handed over when the host calls [`deliver_gpu_results`] at the
//!   start of the next frame, so no system waits on the GPU.
//!
//! The device is whatever the host passes: a renderer's device and queue, a tensor library's
//! device, or a stand-in in a test. This crate still holds no window or GPU code.

use std::collections::VecDeque;

use crate::world::World;

/// A job as it waits: what it is estimated to cost, when it was queued, and the work.
struct Job<D> {
    estimate_ms: f32,
    queued_at: u64,
    run: Box<dyn FnOnce(&mut D) -> Delivery + Send + Sync>,
}

/// A finished job's result, wrapped so it can be sent as a message of its own type.
type Delivery = Box<dyn FnOnce(&mut World) + Send + Sync>;

/// What one [`GpuNodes::run_frame`] did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameReport {
    /// How many jobs ran this frame.
    pub ran: usize,
    /// How many are still waiting.
    pub waiting: usize,
    /// The estimates of the jobs that ran, added up.
    pub estimated_ms: f32,
}

/// A queue of GPU jobs for a device of type `D`, with a budget per frame. A resource.
pub struct GpuNodes<D> {
    waiting: VecDeque<Job<D>>,
    finished: Vec<Delivery>,
    budget_ms: f32,
    /// How many frames have been run.
    frame: u64,
}

/// A usable estimate: a number that isn't negative. Anything else counts as nothing.
fn usable(estimate_ms: f32) -> f32 {
    if estimate_ms.is_nan() || estimate_ms < 0.0 {
        0.0
    } else {
        estimate_ms
    }
}

impl<D: 'static> GpuNodes<D> {
    /// An empty queue that runs up to `budget_ms` of estimated work a frame.
    pub fn new(budget_ms: f32) -> GpuNodes<D> {
        GpuNodes {
            waiting: VecDeque::new(),
            finished: Vec::new(),
            budget_ms: usable(budget_ms),
            frame: 0,
        }
    }

    /// The budget: the most estimated work run in a frame, in milliseconds.
    pub fn budget_ms(&self) -> f32 {
        self.budget_ms
    }

    /// Changes the budget, from the next frame run.
    pub fn set_budget_ms(&mut self, budget_ms: f32) {
        self.budget_ms = usable(budget_ms);
    }

    /// Queues a job. `estimate_ms` is what it is expected to cost; an estimate that is negative or
    /// not a number counts as zero. The job's result is sent as a message of type `R` at the frame
    /// after it runs.
    pub fn submit<R: Send + Sync + 'static>(
        &mut self,
        estimate_ms: f32,
        job: impl FnOnce(&mut D) -> R + Send + Sync + 'static,
    ) {
        self.waiting.push_back(Job {
            estimate_ms: usable(estimate_ms),
            queued_at: self.frame,
            run: Box::new(move |device| {
                let result = job(device);
                Box::new(move |world: &mut World| world.send_message(result))
            }),
        });
    }

    /// How many jobs are waiting to run.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// How many frames the oldest waiting job has waited through. Zero with nothing waiting.
    pub fn oldest_wait_frames(&self) -> u64 {
        self.waiting
            .front()
            .map_or(0, |job| self.frame - job.queued_at)
    }

    /// Runs this frame's jobs on `device`. The host calls it after the frame's render passes.
    ///
    /// Jobs run strictly in the order queued, while their estimates fit the budget. The first job
    /// of a frame runs whatever its estimate, so one that could never fit doesn't block the queue.
    /// A job that panics is dropped and the panic carries on to the caller; the jobs behind it
    /// still wait.
    pub fn run_frame(&mut self, device: &mut D) -> FrameReport {
        self.frame += 1;
        let mut ran = 0;
        let mut estimated_ms = 0.0;
        while let Some(next) = self.waiting.front() {
            if ran > 0 && estimated_ms + next.estimate_ms > self.budget_ms {
                break;
            }
            let job = self.waiting.pop_front().expect("the front was just seen");
            estimated_ms += job.estimate_ms;
            ran += 1;
            self.finished.push((job.run)(device));
        }
        FrameReport {
            ran,
            waiting: self.waiting.len(),
            estimated_ms,
        }
    }

    /// Takes the results of the jobs that have run and not been delivered.
    fn take_finished(&mut self) -> Vec<Delivery> {
        std::mem::take(&mut self.finished)
    }
}

/// Sends the result of every job that has run on a world's `GpuNodes<D>` as a message, in the
/// order the jobs ran. The host calls it at the start of a frame, before the step's systems, so a
/// result reaches its readers the frame after its job ran. With no such queue in the world it
/// does nothing.
pub fn deliver_gpu_results<D: 'static>(world: &mut World) {
    let Some(nodes) = world.resource_mut::<GpuNodes<D>>() else {
        return;
    };
    for deliver in nodes.take_finished() {
        deliver(world);
    }
}
