//! Training the dialogue model to say what comes next in a text (`DECISIONS.md`, "Living Minds
//! dialogue spike, step 16"). Only with the crate's `train` feature, which turns on Burn's
//! autodiff and optimisers; a game never compiles it.
//!
//! - **A window** is a run of the corpus one token longer than the model reads: every token but
//!   the last is read, and the one after each is what the model should say.
//! - **A step** scores a batch of windows, measures how wrong the scores are (cross-entropy),
//!   and moves the weights against it with AdamW.
//! - **A checkpoint** is the weights, the optimiser's memory and the step count in a folder, so
//!   a run stopped and started again goes on as if it had not stopped.
//!
//! The settings are the spike's own (my judgment): they are what the report lists, not a
//! decision about the shipped model.

use std::path::Path;

use burn::module::Module;
use burn::nn::loss::{CrossEntropyLoss, CrossEntropyLossConfig};
use burn::optim::grad_clipping::GradientClippingConfig;
use burn::optim::{AdamWConfig, GradientsParams, ModuleOptimizer, OptimizerRecord};
use burn::tensor::{Device, Int, Tensor, TensorData};

use crate::dialogue::{DialogueModel, DialogueShape};
use crate::tokenizer::Token;

/// The checkpoint's weights file, its optimiser file and its state file.
const WEIGHTS: &str = "weights";
const OPTIMISER: &str = "optimiser";
const STATE: &str = "state.txt";
/// The first line of a checkpoint's state file.
const HEADER: &str = "living-minds-dialogue-checkpoint 1";

/// How a run learns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainSettings {
    /// How far a step moves the weights, once warmed up.
    pub learning_rate: f64,
    /// Steps over which the rate climbs evenly to its full value. 0 starts at full.
    pub warmup_steps: u64,
    /// How hard AdamW pulls weights toward zero.
    pub weight_decay: f32,
    /// The most a step's whole gradient may measure; a larger one is scaled down to it.
    pub clip: f32,
}

impl Default for TrainSettings {
    /// The spike's settings.
    fn default() -> TrainSettings {
        TrainSettings {
            learning_rate: 3.0e-4,
            warmup_steps: 500,
            weight_decay: 0.01,
            clip: 1.0,
        }
    }
}

/// Cuts `texts` windows from a corpus, each `length + 1` tokens, one after another in one list.
/// Each starts where a number from `draw`, from 0 up to 1, lands among the starts that fit.
/// Panics if the corpus is shorter than a window.
pub fn windows(
    corpus: &[Token],
    length: usize,
    texts: usize,
    draw: &mut impl FnMut() -> f64,
) -> Vec<Token> {
    let window = length + 1;
    assert!(
        corpus.len() >= window,
        "a corpus of {} tokens is shorter than a window of {window} tokens",
        corpus.len()
    );
    let starts = corpus.len() - window + 1;
    let mut cut = Vec::with_capacity(texts * window);
    for _ in 0..texts {
        let start = ((draw().clamp(0.0, 1.0) * starts as f64) as usize).min(starts - 1);
        cut.extend_from_slice(&corpus[start..start + window]);
    }
    cut
}

/// A training run: a model, its optimiser and how many steps it has taken.
pub struct Trainer {
    /// The model. Only ever empty inside a step, while the optimiser holds it.
    model: Option<DialogueModel>,
    optimiser: ModuleOptimizer,
    loss: CrossEntropyLoss,
    shape: DialogueShape,
    settings: TrainSettings,
    steps: u64,
    /// The device, with autodiff on.
    device: Device,
}

fn optimiser(settings: &TrainSettings) -> ModuleOptimizer {
    AdamWConfig::new()
        .with_weight_decay(settings.weight_decay)
        .with_grad_clipping(Some(GradientClippingConfig::Norm(settings.clip)))
        .init()
}

impl Trainer {
    /// A new run on `device`, from a model whose random weights come from `seed`.
    pub fn new(
        shape: DialogueShape,
        seed: u64,
        settings: TrainSettings,
        device: &Device,
    ) -> Trainer {
        let device = device.clone().autodiff();
        Trainer {
            model: Some(DialogueModel::seeded(shape, seed, &device)),
            optimiser: optimiser(&settings),
            loss: CrossEntropyLossConfig::new().init(&device),
            shape,
            settings,
            steps: 0,
            device,
        }
    }

    fn held(&self) -> &DialogueModel {
        self.model
            .as_ref()
            .expect("the model is only out during a step")
    }

    pub fn shape(&self) -> DialogueShape {
        self.shape
    }

    /// How many steps the run has taken.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// The rate the next step uses: climbing evenly over the warm-up, then the full rate.
    pub fn learning_rate(&self) -> f64 {
        let warmup = self.settings.warmup_steps;
        if self.steps >= warmup {
            self.settings.learning_rate
        } else {
            self.settings.learning_rate * (self.steps + 1) as f64 / warmup as f64
        }
    }

    /// How wrong the model is about `texts` windows, as one number on the device: the
    /// cross-entropy of what it says comes next against what does, over every position.
    fn measure(&self, model: &DialogueModel, windows: &[Token], texts: usize) -> Tensor<1> {
        assert!(
            texts > 0 && windows.len().is_multiple_of(texts) && windows.len() / texts >= 2,
            "{} tokens don't divide into {texts} windows",
            windows.len()
        );
        let window = windows.len() / texts;
        let length = window - 1;
        assert!(
            length <= self.shape.positions,
            "a window reads {length} tokens, more than the model's {} positions; {texts} windows of {} would be {} tokens",
            self.shape.positions,
            self.shape.positions + 1,
            texts * (self.shape.positions + 1)
        );
        let (mut read, mut say) = (Vec::new(), Vec::new());
        for one in windows.chunks(window) {
            read.extend(one[..length].iter().map(|&token| i64::from(token)));
            say.extend(one[1..].iter().map(|&token| i64::from(token)));
        }
        let read =
            Tensor::<2, Int>::from_data(TensorData::new(read, [texts, length]), &self.device);
        let say = Tensor::<1, Int>::from_data(TensorData::new(say, [texts * length]), &self.device);
        let scores = model
            .forward(read)
            .reshape([texts * length, self.shape.vocabulary]);
        self.loss.forward(scores, say)
    }

    /// The model's loss on `texts` windows, without learning from them.
    pub fn loss(&self, windows: &[Token], texts: usize) -> f32 {
        // Outside training mode, so nothing is kept for a backward pass.
        let model = self.held().valid();
        let loss = self.measure(&model, windows, texts);
        read_one(loss)
    }

    /// One step: learns from `texts` windows, given one after another in one list, and gives
    /// the loss it had on them before the weights moved. Panics if the list doesn't divide into
    /// `texts` windows that fit the model.
    pub fn step(&mut self, windows: &[Token], texts: usize) -> f32 {
        let rate = self.learning_rate();
        let model = self
            .model
            .take()
            .expect("the model is only out during a step");
        let loss = self.measure(&model, windows, texts);
        let gradients = GradientsParams::from_grads(loss.backward(), &model);
        self.model = Some(self.optimiser.step(rate, model, gradients));
        self.steps += 1;
        read_one(loss)
    }

    /// The model as it is now, for writing lines: a copy that keeps nothing for training.
    pub fn model(&self) -> DialogueModel {
        self.held().valid()
    }

    /// Saves the run to a folder: the weights, the optimiser's memory, and a state file with
    /// the step count and the shape.
    pub fn save(&self, folder: &Path) -> Result<(), String> {
        std::fs::create_dir_all(folder)
            .map_err(|error| format!("{}: {error}", folder.display()))?;
        self.held()
            .clone()
            .save_file(folder.join(WEIGHTS))
            .map_err(|error| format!("the weights: {error:?}"))?;
        self.optimiser
            .to_record()
            .save(folder.join(OPTIMISER))
            .map_err(|error| format!("the optimiser: {error:?}"))?;
        let shape = self.shape;
        let state = format!(
            "{HEADER}\nsteps {}\nvocabulary {}\npositions {}\nlayers {}\nwidth {}\nheads {}\nfeed_forward {}\n",
            self.steps,
            shape.vocabulary,
            shape.positions,
            shape.layers,
            shape.width,
            shape.heads,
            shape.feed_forward
        );
        // Written last, so a folder with a state file has everything else.
        std::fs::write(folder.join(STATE), state)
            .map_err(|error| format!("{}: {error}", folder.join(STATE).display()))
    }

    /// Loads a run saved by [`save`](Trainer::save) onto `device`, to go on with `settings`.
    pub fn load(
        folder: &Path,
        settings: TrainSettings,
        device: &Device,
    ) -> Result<Trainer, String> {
        let state_file = folder.join(STATE);
        let state = std::fs::read_to_string(&state_file)
            .map_err(|error| format!("no checkpoint: {}: {error}", state_file.display()))?;
        let mut lines = state.lines();
        if lines.next() != Some(HEADER) {
            return Err(format!(
                "{} doesn't start with `{HEADER}`",
                state_file.display()
            ));
        }
        let mut number = |name: &str| -> Result<u64, String> {
            lines
                .next()
                .and_then(|line| line.strip_prefix(name))
                .and_then(|rest| rest.trim().parse().ok())
                .ok_or_else(|| format!("{} has no `{name}` line", state_file.display()))
        };
        let steps = number("steps")?;
        let shape = DialogueShape {
            vocabulary: number("vocabulary")? as usize,
            positions: number("positions")? as usize,
            layers: number("layers")? as usize,
            width: number("width")? as usize,
            heads: number("heads")? as usize,
            feed_forward: number("feed_forward")? as usize,
        };
        let device = device.clone().autodiff();
        let model = DialogueModel::new(shape, &device)
            .try_load_file(folder.join(WEIGHTS))
            .map_err(|error| format!("the weights: {error:?}"))?;
        let record = OptimizerRecord::load(folder.join(OPTIMISER))
            .map_err(|error| format!("the optimiser: {error:?}"))?;
        Ok(Trainer {
            model: Some(model),
            optimiser: optimiser(&settings).load_record(record),
            loss: CrossEntropyLossConfig::new().init(&device),
            shape,
            settings,
            steps,
            device,
        })
    }
}

/// A one-number tensor's number.
fn read_one(tensor: Tensor<1>) -> f32 {
    tensor
        .into_data_as::<f32>()
        .try_into_vec::<f32>()
        .ok()
        .and_then(|values| values.first().copied())
        .unwrap_or(f32::NAN)
}
