//! Living Minds Phase 0 step 16: training the dialogue model to say what comes next in a text.
//! Built only with `--features train`. These run a model small enough for a test on the CPU; the
//! spike's real run is the 20M baseline on a GPU.

use std::sync::Mutex;

use engine_minds_nn::cpu;
use engine_minds_nn::dialogue::DialogueShape;
use engine_minds_nn::tokenizer::{Token, VOCABULARY};
use engine_minds_nn::train::{TrainSettings, Trainer, windows};

/// The real vocabulary, and little else.
const TINY: DialogueShape = DialogueShape {
    vocabulary: VOCABULARY,
    positions: 16,
    layers: 2,
    width: 32,
    heads: 4,
    feed_forward: 64,
};

/// Each window is twelve tokens to read and the one after each to say.
const LENGTH: usize = 12;
const TEXTS: usize = 8;

/// The CPU backend's seed is one for the whole process, so trainers are built one at a time.
static BUILDING: Mutex<()> = Mutex::new(());

/// Fast learning with no warm-up, so a few steps show.
fn settings() -> TrainSettings {
    TrainSettings {
        learning_rate: 3.0e-3,
        warmup_steps: 0,
        weight_decay: 0.0,
        clip: 1.0,
    }
}

fn trainer(settings: TrainSettings) -> Trainer {
    let _alone = BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Trainer::new(TINY, 7, settings, &cpu())
}

/// A text that says the same three letters over and over.
fn corpus() -> Vec<Token> {
    (0..600).map(|at| [97, 98, 99][at % 3]).collect()
}

/// Draws that step evenly through 0 to 1.
fn draws() -> impl FnMut() -> f64 {
    let mut at = 0_u32;
    move || {
        at += 1;
        (f64::from(at) * 0.618_034) % 1.0
    }
}

fn batch(draw: &mut impl FnMut() -> f64) -> Vec<Token> {
    windows(&corpus(), LENGTH, TEXTS, draw)
}

// --- cutting windows ---

#[test]
fn windows_are_runs_of_the_corpus() {
    let corpus: Vec<Token> = (0..1_000).collect();
    let mut draw = draws();
    let cut = windows(&corpus, LENGTH, TEXTS, &mut draw);
    assert_eq!(cut.len(), TEXTS * (LENGTH + 1));
    for window in cut.chunks(LENGTH + 1) {
        for pair in window.windows(2) {
            assert_eq!(pair[1], pair[0] + 1, "a window is a run of neighbours");
        }
    }
    let starts: Vec<Token> = cut.chunks(LENGTH + 1).map(|window| window[0]).collect();
    assert!(
        starts.iter().any(|&start| start != starts[0]),
        "from different places"
    );
}

#[test]
fn the_same_draws_cut_the_same_windows() {
    let corpus: Vec<Token> = (0..1_000).collect();
    assert_eq!(
        windows(&corpus, LENGTH, TEXTS, &mut draws()),
        windows(&corpus, LENGTH, TEXTS, &mut draws())
    );
}

/// The last window that fits can be cut, and nothing past it.
#[test]
fn a_window_never_runs_past_the_corpus() {
    let corpus: Vec<Token> = (0..20).collect();
    let last = windows(&corpus, LENGTH, 1, &mut || 0.999_999_9);
    assert_eq!(last, (7..20).collect::<Vec<Token>>());
    let first = windows(&corpus, LENGTH, 1, &mut || 0.0);
    assert_eq!(first, (0..13).collect::<Vec<Token>>());
}

#[test]
#[should_panic(expected = "13 tokens")]
fn a_corpus_shorter_than_a_window_is_refused() {
    let corpus: Vec<Token> = (0..12).collect();
    windows(&corpus, LENGTH, 1, &mut || 0.5);
}

// --- learning ---

/// Before any training a model has no idea, so its loss is about that of a guess among all
/// 8,448 tokens: the natural log of 8,448, which is 9.04.
#[test]
fn an_untrained_models_loss_is_about_a_guess() {
    let trainer = trainer(settings());
    let loss = trainer.loss(&batch(&mut draws()), TEXTS);
    assert!((loss - 9.04).abs() < 0.5, "{loss}");
}

#[test]
fn training_lowers_the_loss() {
    let mut trainer = trainer(settings());
    let mut draw = draws();
    let held_back = batch(&mut draw);
    let before = trainer.loss(&held_back, TEXTS);
    let mut last = before;
    for _ in 0..40 {
        last = trainer.step(&batch(&mut draw), TEXTS);
    }
    let after = trainer.loss(&held_back, TEXTS);
    assert_eq!(trainer.steps(), 40);
    assert!(last.is_finite());
    assert!(after < before - 2.0, "from {before} to {after}");
}

#[test]
fn measuring_the_loss_changes_nothing() {
    let trainer = trainer(settings());
    let windows = batch(&mut draws());
    let first = trainer.loss(&windows, TEXTS);
    assert_eq!(trainer.loss(&windows, TEXTS), first);
    assert_eq!(trainer.steps(), 0);
}

/// The rate climbs to its full value over the warm-up, so the first steps don't throw the
/// weights about.
#[test]
fn the_learning_rate_warms_up() {
    let mut trainer = trainer(TrainSettings {
        learning_rate: 1.0e-3,
        warmup_steps: 4,
        ..settings()
    });
    let mut draw = draws();
    let mut rates = Vec::new();
    for _ in 0..6 {
        rates.push(trainer.learning_rate());
        trainer.step(&batch(&mut draw), TEXTS);
    }
    let expected = [0.25e-3, 0.5e-3, 0.75e-3, 1.0e-3, 1.0e-3, 1.0e-3];
    for (rate, expected) in rates.iter().zip(expected) {
        assert!((rate - expected).abs() < 1.0e-12, "{rates:?}");
    }
}

#[test]
#[should_panic(expected = "103 tokens don't divide into 8 windows")]
fn windows_that_do_not_divide_into_texts_are_refused() {
    let mut windows = batch(&mut draws());
    windows.pop();
    // Eight windows of thirteen tokens are 104; this is one short.
    trainer(settings()).step(&windows, TEXTS);
}

// --- checkpoints ---

fn scratch(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "living-minds-train-test-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// A run stopped and started again goes on as if it had never stopped: the same step count, the
/// same loss, and the same next step.
#[test]
fn a_checkpoint_resumes_where_it_left_off() {
    let folder = scratch("resume");
    let mut trainer = trainer(settings());
    let mut draw = draws();
    for _ in 0..5 {
        trainer.step(&batch(&mut draw), TEXTS);
    }
    trainer.save(&folder).unwrap();
    let mut resumed = Trainer::load(&folder, settings(), &cpu()).unwrap();
    assert_eq!(resumed.steps(), 5);
    assert_eq!(resumed.shape(), TINY);

    let next = batch(&mut draw);
    let held_back = batch(&mut draw);
    assert!((resumed.loss(&held_back, TEXTS) - trainer.loss(&held_back, TEXTS)).abs() < 1.0e-5);
    // The optimiser's memory came back too: the next step lands in the same place.
    trainer.step(&next, TEXTS);
    resumed.step(&next, TEXTS);
    let (went_on, came_back) = (
        trainer.loss(&held_back, TEXTS),
        resumed.loss(&held_back, TEXTS),
    );
    assert!(
        (went_on - came_back).abs() < 1.0e-4,
        "{went_on} against {came_back}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_folder_with_no_checkpoint_is_refused_with_the_reason() {
    let folder = scratch("missing");
    let error = Trainer::load(&folder, settings(), &cpu()).err().unwrap();
    assert!(error.contains("state.txt"), "{error}");
}

// --- the model it makes ---

#[test]
fn the_trained_model_writes_what_it_was_taught() {
    let mut trainer = trainer(settings());
    let mut draw = draws();
    for _ in 0..60 {
        trainer.step(&batch(&mut draw), TEXTS);
    }
    let model = trainer.model();
    let device = cpu();
    // After "abcab" the taught text goes on "cabc".
    let line = model.write(&[97, 98, 99, 97, 98], 4, 0.0, || 0.5, &device);
    assert_eq!(line, [99, 97, 98, 99], "{line:?}");
}
