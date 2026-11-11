//! GPU nodes (Living Minds Phase 0 step 13; `docs/design/ecs.md`, "GPU nodes"): a system queues a
//! job for a device the ECS never names, the host runs the queue after the frame's render passes
//! within a budget, and each result arrives as a message at the next frame.
//!
//! The device here is a stand-in that records what ran on it. No GPU is involved.

#[cfg(not(target_arch = "wasm32"))]
use std::panic::{AssertUnwindSafe, catch_unwind};

use engine_ecs::gpu_node::{GpuNodes, deliver_gpu_results};
use engine_ecs::message::MessageReader;
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::world::World;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A stand-in device: it records the name of each job that ran on it, in order.
#[derive(Default)]
struct Recorder {
    ran: Vec<&'static str>,
}

/// A job's result, as a message.
#[derive(Debug, PartialEq)]
struct Sum(u32);

/// Another kind of result.
#[derive(Debug, PartialEq)]
struct Name(&'static str);

/// A queue with a budget of one millisecond a frame.
fn nodes() -> GpuNodes<Recorder> {
    GpuNodes::new(1.0)
}

/// Queues a job that records `name` on the device and gives back `Sum(value)`.
fn queue(nodes: &mut GpuNodes<Recorder>, name: &'static str, estimate_ms: f32, value: u32) {
    nodes.submit(estimate_ms, move |device: &mut Recorder| {
        device.ran.push(name);
        Sum(value)
    });
}

/// Every `Sum` waiting to be read in a world.
fn sums(world: &mut World) -> Vec<u32> {
    let reader = world.add_message_reader::<Sum>();
    let mut found = Vec::new();
    world.read_messages::<Sum>(reader, |sum| found.push(sum.0));
    world.remove_message_reader(reader);
    found
}

// --- running ---

#[test]
fn a_job_runs_on_the_device_the_host_passes() {
    let mut nodes = nodes();
    queue(&mut nodes, "think", 0.2, 7);
    let mut device = Recorder::default();
    let report = nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["think"]);
    assert_eq!((report.ran, report.waiting), (1, 0));
    assert_eq!(report.estimated_ms, 0.2);
}

#[test]
fn nothing_runs_until_the_host_runs_the_frame() {
    let mut nodes = nodes();
    queue(&mut nodes, "think", 0.2, 7);
    assert_eq!(nodes.waiting(), 1);
}

#[test]
fn jobs_run_in_the_order_they_were_queued() {
    let mut nodes = nodes();
    for name in ["a", "b", "c"] {
        queue(&mut nodes, name, 0.1, 0);
    }
    let mut device = Recorder::default();
    nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a", "b", "c"]);
}

// --- the budget ---

/// Jobs run while their estimates fit the frame's budget; the rest wait for the next frame.
#[test]
fn jobs_past_the_budget_wait_for_the_next_frame() {
    let mut nodes = nodes();
    for name in ["a", "b", "c"] {
        queue(&mut nodes, name, 0.4, 0);
    }
    let mut device = Recorder::default();
    let first = nodes.run_frame(&mut device);
    assert_eq!(
        device.ran,
        ["a", "b"],
        "0.4 + 0.4 fits a budget of 1; a third doesn't"
    );
    assert_eq!((first.ran, first.waiting), (2, 1));
    assert_eq!(first.estimated_ms, 0.8);

    let second = nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a", "b", "c"]);
    assert_eq!((second.ran, second.waiting), (1, 0));
}

/// A job that could never fit would otherwise block the queue for good.
#[test]
fn the_first_job_of_a_frame_runs_even_if_it_is_over_budget() {
    let mut nodes = nodes();
    queue(&mut nodes, "huge", 5.0, 0);
    queue(&mut nodes, "small", 0.1, 0);
    let mut device = Recorder::default();
    let report = nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["huge"]);
    assert_eq!((report.ran, report.waiting), (1, 1));
}

/// Strictly in order: a small job doesn't jump past a bigger one that is waiting.
#[test]
fn a_job_never_jumps_the_queue() {
    let mut nodes = nodes();
    queue(&mut nodes, "a", 0.6, 0);
    queue(&mut nodes, "big", 0.9, 0);
    queue(&mut nodes, "tiny", 0.1, 0);
    let mut device = Recorder::default();
    nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a"], "tiny would fit, but big is ahead of it");
    nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a", "big", "tiny"]);
}

#[test]
fn a_budget_of_zero_runs_one_job_a_frame() {
    let mut nodes: GpuNodes<Recorder> = GpuNodes::new(0.0);
    queue(&mut nodes, "a", 0.1, 0);
    queue(&mut nodes, "b", 0.1, 0);
    let mut device = Recorder::default();
    nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a"]);
}

#[test]
fn the_budget_can_be_changed() {
    let mut nodes = nodes();
    assert_eq!(nodes.budget_ms(), 1.0);
    nodes.set_budget_ms(0.5);
    for name in ["a", "b"] {
        queue(&mut nodes, name, 0.4, 0);
    }
    let mut device = Recorder::default();
    nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a"]);
}

/// An estimate that isn't a usable number counts as nothing, rather than poisoning the sum.
#[test]
fn an_estimate_that_is_not_a_number_counts_as_zero() {
    let mut nodes = nodes();
    queue(&mut nodes, "a", f32::NAN, 0);
    queue(&mut nodes, "b", -3.0, 0);
    queue(&mut nodes, "c", 0.9, 0);
    let mut device = Recorder::default();
    let report = nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["a", "b", "c"]);
    assert_eq!(report.estimated_ms, 0.9);
}

// --- what is waiting ---

/// What a governor will read to decide when to move work back to the CPU.
#[test]
fn the_queue_says_how_many_wait_and_how_long_the_oldest_has() {
    let mut nodes = nodes();
    assert_eq!((nodes.waiting(), nodes.oldest_wait_frames()), (0, 0));
    for name in ["a", "b", "c"] {
        queue(&mut nodes, name, 0.9, 0);
    }
    assert_eq!((nodes.waiting(), nodes.oldest_wait_frames()), (3, 0));

    let mut device = Recorder::default();
    nodes.run_frame(&mut device);
    assert_eq!((nodes.waiting(), nodes.oldest_wait_frames()), (2, 1));
    nodes.run_frame(&mut device);
    assert_eq!((nodes.waiting(), nodes.oldest_wait_frames()), (1, 2));
    nodes.run_frame(&mut device);
    assert_eq!((nodes.waiting(), nodes.oldest_wait_frames()), (0, 0));
}

// --- results ---

/// A result is a message, handed over when the host delivers at the next frame, and not before.
#[test]
fn a_result_arrives_as_a_message_at_the_next_frame() {
    let mut world = World::new();
    let reader = world.add_message_reader::<Sum>();
    let mut nodes = nodes();
    queue(&mut nodes, "think", 0.2, 7);
    world.insert_resource(nodes);

    let mut device = Recorder::default();
    world
        .resource_mut::<GpuNodes<Recorder>>()
        .unwrap()
        .run_frame(&mut device);
    let mut seen = Vec::new();
    world.read_messages::<Sum>(reader, |sum| seen.push(sum.0));
    assert!(seen.is_empty(), "run, but not yet delivered");

    deliver_gpu_results::<Recorder>(&mut world);
    world.read_messages::<Sum>(reader, |sum| seen.push(sum.0));
    assert_eq!(seen, [7]);

    deliver_gpu_results::<Recorder>(&mut world);
    world.read_messages::<Sum>(reader, |sum| seen.push(sum.0));
    assert_eq!(seen, [7], "delivered once");
}

#[test]
fn results_arrive_in_the_order_their_jobs_ran() {
    let mut world = World::new();
    let reader = world.add_message_reader::<Sum>();
    let mut nodes = nodes();
    for value in [1, 2, 3] {
        queue(&mut nodes, "job", 0.1, value);
    }
    world.insert_resource(nodes);
    let mut device = Recorder::default();
    world
        .resource_mut::<GpuNodes<Recorder>>()
        .unwrap()
        .run_frame(&mut device);
    deliver_gpu_results::<Recorder>(&mut world);
    let mut seen = Vec::new();
    world.read_messages::<Sum>(reader, |sum| seen.push(sum.0));
    assert_eq!(seen, [1, 2, 3]);
}

#[test]
fn each_kind_of_result_is_its_own_message() {
    let mut world = World::new();
    let names = world.add_message_reader::<Name>();
    let mut nodes = nodes();
    queue(&mut nodes, "think", 0.1, 4);
    nodes.submit(0.1, |device: &mut Recorder| {
        device.ran.push("speak");
        Name("line")
    });
    world.insert_resource(nodes);
    let mut device = Recorder::default();
    world
        .resource_mut::<GpuNodes<Recorder>>()
        .unwrap()
        .run_frame(&mut device);
    deliver_gpu_results::<Recorder>(&mut world);

    assert_eq!(
        sums(&mut world),
        Vec::<u32>::new(),
        "no reader was registered for sums"
    );
    let mut seen = Vec::new();
    world.read_messages::<Name>(names, |name| seen.push(name.0));
    assert_eq!(seen, ["line"]);
}

#[test]
fn delivering_with_no_queue_in_the_world_does_nothing() {
    let mut world = World::new();
    deliver_gpu_results::<Recorder>(&mut world);
}

// --- from systems ---

struct Asked(u32);

fn ask(mut nodes: ResMut<GpuNodes<Recorder>>, mut asked: ResMut<Asked>) {
    asked.0 += 1;
    let value = asked.0;
    nodes.submit(0.1, move |device: &mut Recorder| {
        device.ran.push("asked");
        Sum(value * 10)
    });
}

struct Heard(Vec<u32>);

fn hear(mut sums: MessageReader<Sum>, mut heard: ResMut<Heard>) {
    heard.0.extend(sums.read().map(|sum| sum.0));
}

/// The whole loop a game runs: a system queues work, the host runs it after rendering, and a
/// system reads the result the frame after.
#[test]
fn a_system_queues_work_and_another_reads_the_result_next_frame() {
    let mut world = World::new();
    world.insert_resource(GpuNodes::<Recorder>::new(1.0));
    world.insert_resource(Asked(0));
    world.insert_resource(Heard(Vec::new()));
    let mut schedule = Schedule::new();
    schedule.add(hear);
    schedule.add(ask);
    schedule.build(&mut world).unwrap();
    let mut device = Recorder::default();

    let mut frame = |world: &mut World, device: &mut Recorder| {
        deliver_gpu_results::<Recorder>(world);
        schedule.run(world);
        // After the frame's render passes.
        world
            .resource_mut::<GpuNodes<Recorder>>()
            .unwrap()
            .run_frame(device);
    };

    frame(&mut world, &mut device);
    assert!(
        world.resource::<Heard>().unwrap().0.is_empty(),
        "nothing back in the first frame"
    );
    frame(&mut world, &mut device);
    assert_eq!(world.resource::<Heard>().unwrap().0, [10]);
    frame(&mut world, &mut device);
    assert_eq!(world.resource::<Heard>().unwrap().0, [10, 20]);
}

// --- a job that panics ---

/// A panic carries on to the host, as a system's does. The job is gone, the rest still wait, and
/// the queue goes on working. Panics abort on Wasm, so this runs natively only, as the crate's other
/// panic tests do.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_panicking_job_is_dropped_and_the_rest_still_run() {
    let mut nodes = nodes();
    queue(&mut nodes, "before", 0.1, 1);
    nodes.submit(0.1, |_device: &mut Recorder| -> Sum {
        panic!("the job failed")
    });
    queue(&mut nodes, "after", 0.1, 2);

    let mut device = Recorder::default();
    let panicked = catch_unwind(AssertUnwindSafe(|| nodes.run_frame(&mut device)));
    assert!(panicked.is_err());
    assert_eq!(device.ran, ["before"]);
    assert_eq!(nodes.waiting(), 1, "the one behind it");

    nodes.run_frame(&mut device);
    assert_eq!(device.ran, ["before", "after"]);
}
