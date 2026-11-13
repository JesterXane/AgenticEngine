//! Living Minds Phase 0 step 16: Burn's CUDA backend, which the dialogue spike trains through
//! (`DECISIONS.md`, "Living Minds dialogue spike, step 16"). Built only with
//! `--features cuda,train`, and it needs an NVIDIA GPU and CUDA 12.x's `nvcc` and NVRTC on the
//! `PATH`.

use std::sync::Mutex;

use burn::tensor::{Device, Int, Tensor, TensorData};
use engine_minds_nn::dialogue::{DialogueModel, DialogueShape};
use engine_minds_nn::tokenizer::{Token, VOCABULARY};
use engine_minds_nn::train::{TrainSettings, Trainer};
use engine_minds_nn::{cpu, cuda, device_name};

/// A model small enough for a test, with the real vocabulary.
const TINY: DialogueShape = DialogueShape {
    vocabulary: VOCABULARY,
    positions: 16,
    layers: 2,
    width: 32,
    heads: 4,
    feed_forward: 64,
};

/// Burn's seeds are one for a process and a backend, so models are built one at a time.
static BUILDING: Mutex<()> = Mutex::new(());

fn read<const D: usize>(tensor: Tensor<D>) -> Vec<f32> {
    tensor.into_data_as::<f32>().try_into_vec::<f32>().unwrap()
}

fn furthest(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

fn tokens(rows: &[&[Token]], device: &Device) -> Tensor<2, Int> {
    let width = rows[0].len();
    let flat: Vec<i64> = rows
        .iter()
        .flat_map(|row| row.iter().map(|&token| i64::from(token)))
        .collect();
    Tensor::from_data(TensorData::new(flat, [rows.len(), width]), device)
}

/// A matrix times itself, on `device`.
fn square(device: &Device) -> Vec<f32> {
    const SIDE: usize = 64;
    let values: Vec<f32> = (0..SIDE * SIDE)
        .map(|cell| ((cell * 7 % 23) as f32 - 11.0) / 16.0)
        .collect();
    let matrix = Tensor::<2>::from_data(TensorData::new(values, [SIDE, SIDE]), device);
    read(matrix.clone().matmul(matrix))
}

#[test]
fn a_matrix_product_on_cuda_matches_the_cpu() {
    let (on_cuda, on_the_cpu) = (square(&cuda()), square(&cpu()));
    assert!(
        furthest(&on_cuda, &on_the_cpu) < 1.0e-3,
        "{}",
        furthest(&on_cuda, &on_the_cpu)
    );
}

/// A report can say which card trained: CUDA's device has a name, and it isn't the CPU's.
#[test]
fn the_cuda_device_has_a_name() {
    let name = device_name(&cuda());
    assert!(!name.is_empty());
    assert_ne!(name, device_name(&cpu()));
    assert_ne!(name, "unknown device");
}

/// The dialogue model gives the same scores on CUDA as on the CPU, and a position still
/// cannot see what comes after it there.
#[test]
fn the_dialogue_model_scores_the_same_on_cuda_and_stays_causal() {
    let _alone = BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let on_the_cpu = DialogueModel::seeded(TINY, 3, &cpu());
    let on_cuda = on_the_cpu.clone().on(&cuda());
    let text: &[&[Token]] = &[&[10, 20, 30, 40, 50], &[7, 300, 4_000, 8_000, 12]];
    let a = read(on_the_cpu.forward(tokens(text, &cpu())));
    let b = read(on_cuda.forward(tokens(text, &cuda())));
    assert!(furthest(&a, &b) < 1.0e-3, "{}", furthest(&a, &b));

    let changed: &[&[Token]] = &[&[10, 20, 30, 99, 77], &[7, 300, 4_000, 8_000, 12]];
    let c = read(on_cuda.forward(tokens(changed, &cuda())));
    let upto = 3 * VOCABULARY;
    assert!(
        furthest(&b[..upto], &c[..upto]) < 1.0e-5,
        "the first three agree"
    );
    assert!(furthest(&b[upto..5 * VOCABULARY], &c[upto..5 * VOCABULARY]) > 1.0e-4);
}

/// Training runs on CUDA: steps on a text of three repeating tokens lower the loss.
#[test]
fn training_on_cuda_lowers_the_loss() {
    let _alone = BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // The other training tests' settings: a fast rate and no warm-up, so forty steps show.
    let settings = TrainSettings {
        learning_rate: 3.0e-3,
        warmup_steps: 0,
        weight_decay: 0.0,
        clip: 1.0,
    };
    let mut trainer = Trainer::new(TINY, 5, settings, &cuda());
    // Four windows of sixteen tokens and the one after: 11, 12, 13 over and over.
    let windows: Vec<Token> = (0..4 * 17).map(|at| 11 + (at % 3) as Token).collect();
    let before = trainer.loss(&windows, 4);
    for _ in 0..40 {
        trainer.step(&windows, 4);
    }
    let after = trainer.loss(&windows, 4);
    assert!(after < before - 1.0, "{before} before, {after} after");
}
