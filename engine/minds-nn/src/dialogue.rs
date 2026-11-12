//! The dialogue model's shape (`DECISIONS.md`, "Living Minds dialogue spike, step 16"): a
//! decoder-only transformer that scores the next token of a text.
//!
//! - **The baseline** the owner approved is [`DialogueShape::BASELINE`]: 5 layers at 512 wide,
//!   each with self-attention of 8 heads and a feed-forward of 2,048, norms first; 8,448 tokens;
//!   64 learned positions; and the output layer is the token embedding again. 20,121,088
//!   weights.
//! - **A position sees only what comes before it,** so one pass over a text trains every
//!   position at once.
//! - **[`DialogueModel::write`]** writes a line a token at a time, keeping what it has worked out
//!   for the tokens so far.
//!
//! This module is the shape and how a line is drawn from it. Training is in `train`, behind the
//! crate's `train` feature.

use burn::module::Module;
use burn::nn::attention::generate_autoregressive_mask;
use burn::nn::transformer::{
    TransformerEncoder, TransformerEncoderConfig, TransformerEncoderInput,
};
use burn::nn::{Embedding, EmbeddingConfig, Initializer, LayerNorm, LayerNormConfig};
use burn::tensor::activation::softmax;
use burn::tensor::{Device, Int, Tensor, TensorData};

use crate::nets::MakeWeights;
use crate::tokenizer::{BPE_TOKENS, END, Token, VOCABULARY};

/// How big a dialogue model is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogueShape {
    /// How many tokens it knows.
    pub vocabulary: usize,
    /// The longest text it can read, in tokens.
    pub positions: usize,
    pub layers: usize,
    /// The width of a token inside the model.
    pub width: usize,
    /// Attention heads in each layer. The width must divide by it.
    pub heads: usize,
    /// The width of each layer's feed-forward.
    pub feed_forward: usize,
}

impl DialogueShape {
    /// The 20M baseline the owner approved.
    pub const BASELINE: DialogueShape = DialogueShape {
        vocabulary: VOCABULARY,
        positions: 64,
        layers: 5,
        width: 512,
        heads: 8,
        feed_forward: 2_048,
    };

    /// How many weights a model of this shape has.
    pub const fn weights(&self) -> usize {
        let (width, wide) = (self.width, self.feed_forward);
        // Four projections with a bias each: query, key, value and output.
        let attention = 4 * (width * width + width);
        let feed_forward = width * wide + wide + wide * width + width;
        // Two layer norms, each a scale and a shift.
        let norms = 2 * 2 * width;
        self.layers * (attention + feed_forward + norms)
            + self.vocabulary * width
            + self.positions * width
            // The final norm.
            + 2 * width
    }
}

/// The dialogue model: token and position embeddings, the layers, a final norm, and the token
/// embedding again to score the next token.
#[derive(Module, Debug)]
pub struct DialogueModel {
    tokens: Embedding,
    positions: Embedding,
    layers: TransformerEncoder,
    norm: LayerNorm,
    vocabulary: usize,
    position_count: usize,
}

impl DialogueModel {
    /// A model with random weights on `device`. Burn makes each layer's weights when they are
    /// first used.
    pub fn new(shape: DialogueShape, device: &Device) -> DialogueModel {
        // Small starting embeddings, since the same table also scores the output.
        let small = Initializer::Normal {
            mean: 0.0,
            std: 0.02,
        };
        // Dropout is a training setting; the spike trains without it.
        let layers = TransformerEncoderConfig::new(
            shape.width,
            shape.feed_forward,
            shape.heads,
            shape.layers,
        )
        .with_dropout(0.0)
        .with_norm_first(true);
        DialogueModel {
            tokens: EmbeddingConfig::new(shape.vocabulary, shape.width)
                .with_initializer(small.clone())
                .init(device),
            positions: EmbeddingConfig::new(shape.positions, shape.width)
                .with_initializer(small)
                .init(device),
            layers: layers.init(device),
            norm: LayerNormConfig::new(shape.width).init(device),
            vocabulary: shape.vocabulary,
            position_count: shape.positions,
        }
    }

    /// A model whose random weights come from `seed`, all made before this returns. The seed is
    /// the device's; on the CPU backend that is one for the whole process, so don't build on two
    /// threads at once.
    pub fn seeded(shape: DialogueShape, seed: u64, device: &Device) -> DialogueModel {
        device.seed(seed);
        let model = DialogueModel::new(shape, device);
        model.visit(&mut MakeWeights);
        model
    }

    /// The longest text the model can read, in tokens.
    pub fn positions(&self) -> usize {
        self.position_count
    }

    /// Tokens `[texts, length]` as what goes into the layers, `[texts, length, width]`: each
    /// token's embedding and its position's, added.
    fn embed(&self, tokens: Tensor<2, Int>) -> Tensor<3> {
        let [_, length] = tokens.dims();
        assert!(
            length <= self.position_count,
            "a text of {length} tokens is longer than the model's {} positions",
            self.position_count
        );
        let places = Tensor::<1, Int>::arange(0..length as i64, &tokens.device());
        self.tokens.forward(tokens) + self.positions.forward(places.unsqueeze_dim::<2>(0))
    }

    /// What comes out of the layers, `[texts, length, width]`, as a score for every token,
    /// `[texts, length, vocabulary]`: the final norm, then the token embedding again.
    fn score(&self, hidden: Tensor<3>) -> Tensor<3> {
        let [texts, length, width] = hidden.dims();
        let table = self.tokens.weight.val().transpose();
        self.norm
            .forward(hidden)
            .reshape([texts * length, width])
            .matmul(table)
            .reshape([texts, length, self.vocabulary])
    }

    /// Scores the next token after each position of each text: tokens `[texts, length]` to
    /// scores `[texts, length, vocabulary]`. A position sees only the tokens up to it. Panics
    /// if a text is longer than the model's positions.
    pub fn forward(&self, tokens: Tensor<2, Int>) -> Tensor<3> {
        let [texts, length] = tokens.dims();
        let mask = generate_autoregressive_mask(texts, length, &tokens.device());
        let hidden = self
            .layers
            .forward(TransformerEncoderInput::new(self.embed(tokens)).mask_attn(mask));
        self.score(hidden)
    }

    /// Writes a line after `prefix`, a token at a time, on `device`, which must be the one the
    /// model is on. It stops after `most` tokens, at the end token, which it doesn't keep, or
    /// when the prefix and the line fill the model's positions.
    ///
    /// Each token is drawn from the learned tokens and the end token in proportion to
    /// e^(score / temperature), with one number from `draw`, from 0 up to 1. At a temperature of
    /// 0 it is the likeliest token and nothing is drawn. An entity's token is never drawn here:
    /// pretraining never sees one. With no prefix, the line starts from the end token, which
    /// also stands between texts in training.
    pub fn write(
        &self,
        prefix: &[Token],
        most: usize,
        temperature: f32,
        draw: impl FnMut() -> f32,
        device: &Device,
    ) -> Vec<Token> {
        self.write_inner(prefix, most, temperature, draw, device, true)
    }

    /// [`write`](DialogueModel::write) with the end token never drawn, so the line is always
    /// `most` tokens long unless the model's positions stop it. For timing a line: two timings
    /// then measure the same work, whatever the weights.
    pub fn write_full(
        &self,
        prefix: &[Token],
        most: usize,
        temperature: f32,
        draw: impl FnMut() -> f32,
        device: &Device,
    ) -> Vec<Token> {
        self.write_inner(prefix, most, temperature, draw, device, false)
    }

    /// A copy of this model on `device`, with the same weights.
    pub fn on(&self, device: &Device) -> DialogueModel {
        self.clone().to_device(device)
    }

    fn write_inner(
        &self,
        prefix: &[Token],
        most: usize,
        temperature: f32,
        mut draw: impl FnMut() -> f32,
        device: &Device,
        may_end: bool,
    ) -> Vec<Token> {
        let end = usize::from(END);
        let mut text: Vec<i64> = if prefix.is_empty() {
            vec![i64::from(END)]
        } else {
            prefix.iter().map(|&token| i64::from(token)).collect()
        };
        let allowed = BPE_TOKENS.min(self.vocabulary);
        let mut cache = self.layers.new_autoregressive_cache();
        let mut line = Vec::new();
        while line.len() < most && text.len() < self.position_count {
            let length = text.len();
            let tokens =
                Tensor::<2, Int>::from_data(TensorData::new(text.clone(), [1, length]), device);
            let mask = generate_autoregressive_mask(1, length, device);
            // The cache holds what was worked out for the tokens before this one.
            let hidden = self.layers.forward_autoregressive_inference(
                TransformerEncoderInput::new(self.embed(tokens)).mask_attn(mask),
                &mut cache,
            );
            let last = self
                .score(hidden.narrow(1, length - 1, 1))
                .reshape([self.vocabulary])
                .narrow(0, 0, allowed);
            let next = if temperature > 0.0 {
                let mut chances = softmax(last / temperature, 0)
                    .into_data_as::<f32>()
                    .try_into_vec::<f32>()
                    .expect("chances read as f32");
                if !may_end && let Some(chance) = chances.get_mut(end) {
                    *chance = 0.0;
                }
                // The draw is scaled to what the chances now add up to.
                let total: f32 = chances.iter().sum();
                land(&chances, draw() * total)
            } else {
                let scores = last
                    .into_data_as::<f32>()
                    .try_into_vec::<f32>()
                    .expect("scores read as f32");
                (0..scores.len())
                    .filter(|&token| may_end || token != end)
                    .max_by(|&a, &b| scores[a].total_cmp(&scores[b]))
                    .unwrap_or(end)
            };
            if next == end {
                if may_end {
                    break;
                }
                // Rounding landed a draw on the end token it may not take.
                continue;
            }
            line.push(next as Token);
            text.push(next as i64);
        }
        line
    }
}

/// The place in `chances`, which add up to 1, that a draw from 0 up to 1 lands on.
fn land(chances: &[f32], draw: f32) -> usize {
    let mut left = draw;
    for (place, &chance) in chances.iter().enumerate() {
        if left < chance {
            return place;
        }
        left -= chance;
    }
    // Rounding can leave a sliver past the last chance.
    chances.len().saturating_sub(1)
}
