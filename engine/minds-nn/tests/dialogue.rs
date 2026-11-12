//! Living Minds Phase 0 step 16: the dialogue model's shape (`DECISIONS.md`, "Living Minds
//! dialogue spike, step 16"). A decoder-only transformer whose weights here are random: these
//! tests pin the baseline's size and check what holds whatever the weights are.

use std::sync::Mutex;

use burn::module::Module;
use burn::tensor::{Device, Int, Tensor, TensorData};
use engine_minds_nn::cpu;
use engine_minds_nn::dialogue::{DialogueModel, DialogueShape};
use engine_minds_nn::tokenizer::{BPE_TOKENS, END, Token, Tokenizer, VOCABULARY};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A model small enough to run in a test: the real vocabulary, so the token rules are the real
/// ones, and little else.
const TINY: DialogueShape = DialogueShape {
    vocabulary: VOCABULARY,
    positions: 16,
    layers: 2,
    width: 32,
    heads: 4,
    feed_forward: 64,
};

/// The CPU backend's seed is one for the whole process, so models are built one at a time.
static BUILDING: Mutex<()> = Mutex::new(());

fn model(seed: u64) -> DialogueModel {
    let _alone = BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    DialogueModel::seeded(TINY, seed, &cpu())
}

fn tokens(rows: &[&[Token]], device: &Device) -> Tensor<2, Int> {
    let width = rows[0].len();
    let flat: Vec<i64> = rows
        .iter()
        .flat_map(|row| row.iter().map(|&token| i64::from(token)))
        .collect();
    Tensor::from_data(TensorData::new(flat, [rows.len(), width]), device)
}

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

// --- the size ---

/// The baseline the owner approved, counted by Burn: five layers at 512 wide, a feed-forward of
/// 2,048, 8,448 tokens, 64 positions, and the output layer the token embedding again.
#[test]
fn the_baseline_is_the_size_that_was_approved() {
    let baseline = DialogueShape::BASELINE;
    assert_eq!(
        (baseline.vocabulary, baseline.positions, baseline.layers),
        (8_448, 64, 5)
    );
    assert_eq!(
        (baseline.width, baseline.heads, baseline.feed_forward),
        (512, 8, 2_048)
    );
    assert_eq!(baseline.weights(), 20_121_088);
    // Burn doesn't make a layer's weights until they are used, so counting them is cheap.
    let model = DialogueModel::new(baseline, &cpu());
    assert_eq!(model.num_params(), 20_121_088);
}

#[test]
fn a_shapes_count_is_what_burn_counts() {
    assert_eq!(model(1).num_params(), TINY.weights());
}

// --- what it computes ---

#[test]
fn it_scores_every_token_at_every_position() {
    let device = cpu();
    let scores = model(1).forward(tokens(&[&[10, 20, 30, 40], &[50, 60, 70, 80]], &device));
    assert_eq!(scores.dims(), [2, 4, VOCABULARY]);
    assert!(read(scores).iter().all(|score| score.is_finite()));
}

/// A position's scores depend only on the tokens up to it: what comes later can't be seen.
#[test]
fn a_position_cannot_see_what_comes_after_it() {
    let device = cpu();
    let model = model(1);
    let a = read(model.forward(tokens(&[&[10, 20, 30, 40, 50]], &device)));
    let b = read(model.forward(tokens(&[&[10, 20, 30, 99, 77]], &device)));
    let upto = 3 * VOCABULARY;
    assert!(
        furthest(&a[..upto], &b[..upto]) < 1.0e-5,
        "the first three positions agree"
    );
    assert!(
        furthest(&a[upto..], &b[upto..]) > 1.0e-4,
        "the fourth saw a different token"
    );
}

/// Where a token sits matters: the same token scores differently at another position.
#[test]
fn position_matters() {
    let device = cpu();
    let scores = read(model(1).forward(tokens(&[&[10, 10]], &device)));
    assert!(furthest(&scores[..VOCABULARY], &scores[VOCABULARY..]) > 1.0e-4);
}

#[test]
fn a_texts_scores_do_not_depend_on_its_batch() {
    let device = cpu();
    let model = model(1);
    let together = read(model.forward(tokens(&[&[10, 20, 30], &[40, 50, 60]], &device)));
    let alone = read(model.forward(tokens(&[&[40, 50, 60]], &device)));
    assert!(furthest(&together[3 * VOCABULARY..], &alone) < 1.0e-5);
}

#[test]
#[should_panic(expected = "16 positions")]
#[cfg(not(target_arch = "wasm32"))]
fn a_text_longer_than_its_positions_is_refused() {
    let long: Vec<Token> = (0..17).collect();
    model(1).forward(tokens(&[&long], &cpu()));
}

// --- writing a line ---

/// With no chance in it, a line is the likeliest token each time, and the cached way of writing
/// one gives the same tokens as scoring the whole text again for each.
#[test]
fn the_likeliest_line_is_the_same_cached_or_not() {
    let device = cpu();
    let model = model(3);
    let prefix: Vec<Token> = vec![72, 101, 108];
    let line = model.write(&prefix, 6, 0.0, || 0.5, &device);
    assert!(!line.is_empty() && line.len() <= 6);

    let mut text = prefix.clone();
    for &written in &line {
        let scores = read(model.forward(tokens(&[&text], &device)));
        let last = &scores[(text.len() - 1) * VOCABULARY..];
        // The likeliest among what a line may hold: the learned tokens and the end.
        let likeliest = (0..BPE_TOKENS)
            .max_by(|&a, &b| last[a].total_cmp(&last[b]))
            .unwrap();
        assert_eq!(usize::from(written), likeliest);
        text.push(written);
    }
}

/// A line never holds an entity's token, which pretraining never sees, and stops at the end
/// token without keeping it.
#[test]
fn a_line_holds_only_learned_tokens() {
    let device = cpu();
    let model = model(3);
    let mut draws = (0..).map(|n| (n as f32 * 0.37).fract());
    for _ in 0..8 {
        let line = model.write(&[72, 101], 10, 1.0, || draws.next().unwrap(), &device);
        assert!(line.len() <= 10);
        assert!(
            line.iter()
                .all(|&token| token != END && !Tokenizer::is_entity(token))
        );
    }
}

/// A prefix and its line together never pass the model's positions.
#[test]
fn a_line_stops_at_the_models_positions() {
    let device = cpu();
    let prefix: Vec<Token> = (0..12).collect();
    let line = model(3).write(&prefix, 100, 1.0, || 0.3, &device);
    assert!(
        line.len() <= TINY.positions - prefix.len(),
        "{}",
        line.len()
    );
}

#[test]
fn the_same_draws_write_the_same_line() {
    let device = cpu();
    let model = model(3);
    let write = || {
        let mut draws = (0..).map(|n| (n as f32 * 0.61).fract());
        model.write(&[72, 101], 8, 0.9, || draws.next().unwrap(), &device)
    };
    assert_eq!(write(), write());
}

/// A hotter temperature spreads the draw: the same draws pick different tokens.
#[test]
fn temperature_changes_what_is_drawn() {
    let device = cpu();
    let model = model(3);
    let write = |temperature: f32| {
        let mut draws = (0..).map(|n| (n as f32 * 0.61 + 0.2).fract());
        model.write(
            &[72, 101],
            8,
            temperature,
            || draws.next().unwrap(),
            &device,
        )
    };
    assert_ne!(write(0.0), write(5.0));
}

// --- seeds ---

#[test]
fn the_same_seed_gives_the_same_model() {
    let device = cpu();
    let (a, b) = (model(5), model(5));
    let input = || tokens(&[&[10, 20, 30]], &device);
    assert_eq!(read(a.forward(input())), read(b.forward(input())));
    assert!(furthest(&read(a.forward(input())), &read(model(6).forward(input()))) > 1.0e-4);
}

// --- for timing, and for callers that don't name Burn ---

/// A line written for timing is always as long as asked: the end token is never drawn, so two
/// timings measure the same work.
#[test]
fn a_full_line_is_always_the_length_asked() {
    let device = cpu();
    let model = model(3);
    let mut draws = (0..).map(|n| (n as f32 * 0.37).fract());
    for _ in 0..6 {
        let line = model.write_full(&[72, 101], 9, 1.0, || draws.next().unwrap(), &device);
        assert_eq!(line.len(), 9);
        assert!(
            line.iter()
                .all(|&token| token != END && !Tokenizer::is_entity(token))
        );
    }
    assert_eq!(
        model.write_full(&[72, 101], 9, 0.0, || 0.5, &device).len(),
        9
    );
    // The model's positions still stop it.
    let prefix: Vec<Token> = (0..12).collect();
    assert_eq!(
        model.write_full(&prefix, 100, 1.0, || 0.3, &device).len(),
        4
    );
}

#[test]
fn a_model_copied_to_a_device_is_the_same_model() {
    let device = cpu();
    let model = model(5);
    let copy = model.on(&device);
    let input = || tokens(&[&[10, 20, 30]], &device);
    assert_eq!(read(copy.forward(input())), read(model.forward(input())));
}
