//! Living Minds Phase 0 step 13: a real GPU job through an ECS GPU node. A matrix product is
//! queued as a job, run on Burn's wgpu device when the host runs the frame, and its result read
//! from a message at the next frame, where it matches the same product on the CPU.
//!
//! Built only with `--features gpu`, and it needs a machine with a GPU that wgpu can use.

use burn::tensor::{Device, Tensor, TensorData};
use engine_ecs::gpu_node::{GpuNodes, deliver_gpu_results};
use engine_ecs::world::World;
use engine_minds_nn::{cpu, gpu};

/// A side of the square matrices multiplied.
const SIDE: usize = 64;

/// The product, as a message.
struct Product(Vec<f32>);

/// A matrix of small values that differ from cell to cell.
fn matrix() -> Vec<f32> {
    (0..SIDE * SIDE)
        .map(|cell| ((cell * 7 % 23) as f32 - 11.0) / 16.0)
        .collect()
}

/// The matrix times itself, on `device`.
fn square(values: &[f32], device: &Device) -> Vec<f32> {
    let matrix = Tensor::<2>::from_data(TensorData::new(values.to_vec(), [SIDE, SIDE]), device);
    matrix
        .clone()
        .matmul(matrix)
        .into_data_as::<f32>()
        .try_into_vec::<f32>()
        .unwrap()
}

#[test]
fn a_matrix_product_runs_on_the_gpu_through_a_node_and_matches_the_cpu() {
    let values = matrix();
    let on_the_cpu = square(&values, &cpu());

    let mut world = World::new();
    let reader = world.add_message_reader::<Product>();
    world.insert_resource(GpuNodes::<Device>::new(1.0));
    world
        .resource_mut::<GpuNodes<Device>>()
        .unwrap()
        .submit(0.5, move |device: &mut Device| {
            Product(square(&values, device))
        });

    // The host's part: run the frame's jobs on the GPU device, then deliver at the next frame.
    let mut device = gpu();
    eprintln!("the device the job ran on: {:?}", device.identity());
    let report = world
        .resource_mut::<GpuNodes<Device>>()
        .unwrap()
        .run_frame(&mut device);
    assert_eq!((report.ran, report.waiting), (1, 0));
    deliver_gpu_results::<Device>(&mut world);

    let mut on_the_gpu = Vec::new();
    world.read_messages::<Product>(reader, |product| on_the_gpu = product.0.clone());
    assert_eq!(on_the_gpu.len(), SIDE * SIDE);
    let furthest = on_the_gpu
        .iter()
        .zip(&on_the_cpu)
        .map(|(gpu, cpu)| (gpu - cpu).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        furthest < 1.0e-3,
        "the GPU and CPU products differ by up to {furthest}"
    );
    assert!(
        on_the_cpu.iter().any(|&value| value.abs() > 0.1),
        "and it isn't all zeros"
    );
}
