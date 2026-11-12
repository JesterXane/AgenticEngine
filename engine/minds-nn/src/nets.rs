//! The mind networks' shapes (`DECISIONS.md`, "Living Minds mind networks, step 14";
//! `docs/spec/minds.md`, "Mind networks").
//!
//! Five networks, one set of weights shared by every NPC:
//!
//! - [`Encoder`]: what an NPC perceives, up to sixteen percepts, to a summary of 64 values.
//! - [`Core`]: the summary, the NPC's feelings and the time since its last tick, to a new latent
//!   state `h` of 128 values.
//! - [`Policy`] and [`CandidateEmbedding`]: `h` and the NPC's context to 128 values, which each
//!   candidate's 128 values are dotted with to score it.
//! - [`Salience`]: an event and its witness to three verdicts.
//!
//! This module holds the shapes only. Nothing is trained until Phase 2, and nothing here reads a
//! world: every input is a tensor whose columns the comments name, in the order decided.
//!
//! A table of learned vectors takes a row number. For the kind and affordance tables, a number
//! one past the last row means "none", and gives a vector of zeros.

use burn::module::{Module, ModuleVisitor, Param};
use burn::nn::transformer::{TransformerEncoderConfig, TransformerEncoderLayer};
use burn::nn::{Embedding, EmbeddingConfig, Gru, GruConfig, Linear, LinearConfig};
use burn::tensor::activation::{relu, sigmoid};
use burn::tensor::{Bool, Device, Int, Tensor, TensorData};

/// The most percepts an NPC has: `engine_minds::senses::MAX_PERCEPTS`.
pub const PERCEPTS: usize = 16;
/// A percept's described values, in this order: it is a player; the game's data names it; the
/// NPC has heard of it before; the NPC's trust in, affection for and fear of it (3); what it is
/// doing, undecided, idle, acting or going (4); it is asleep; its rank among the sixteen; then
/// twelve held for M13's sight and hearing, zeros for now.
pub const PERCEPT_VALUES: usize = 24;
/// The width of a kind's learned vector, which makes a percept's 32 values with the 24 above.
pub const KIND_VECTOR: usize = 8;
/// The width of a percept inside the encoder, and of its summary.
pub const SUMMARY: usize = 64;
/// An NPC's feelings, in this order: drives (8), moods (8), traits (16), and its feeling about
/// the region it is in.
pub const FEELINGS: usize = 33;
/// The width of the latent state `h`.
pub const HIDDEN: usize = 128;
/// The rest of the policy's context, in this order: how its last action ended, none, done or
/// failed (3); what it was last doing, idle, acting or going (3); seconds since it last chose,
/// scaled; how many candidates it has, nearby of 32 and journeys of 255 (2); inner weather (4)
/// and impulse (2), zeros until Phase 3.
pub const CHOOSING: usize = 15;
/// A candidate's described values, in this order: which kind, idle, an affordance or a journey
/// (3); the affordance's change to each drive (8) and each mood (8); how long it takes, scaled;
/// the doer's trust in, affection for and fear of the target (3); the target is a player; the
/// target is known; a journey's route cost, the feeling about its destination, and its hope.
pub const CANDIDATE_VALUES: usize = 28;
/// Which of a candidate's values says it offers an affordance.
pub const AFFORDANCE_COLUMN: usize = 1;
/// The width of an affordance's learned vector, which makes a candidate's 44 values.
pub const AFFORDANCE_VECTOR: usize = 16;
/// An event's described values, in this order: its change to the place feeling; its change to
/// each mood (8); its salience from the events document; it makes its subject known; it wakes
/// sleepers; it is about someone; that someone is a player; the witness is that someone; the
/// witness already knew them; the witness's trust in, affection for and fear of them (3); the
/// witness's drives (8), moods (8) and traits (16); its feeling about the event's region; how
/// many episodes it holds, of 8; its weakest episode's intensity now; it already remembers this
/// kind of event at this place; it already knew the region.
pub const EVENT_VALUES: usize = 56;
/// The width of an event kind's learned vector, which makes the salience net's 64 inputs.
pub const EVENT_VECTOR: usize = 8;
/// The salience net's verdicts, each from 0 to 1: store it, gossip it, how intense.
pub const VERDICTS: usize = 3;

/// The core's input: the summary, the feelings, and the seconds since the last tick.
const CORE_INPUT: usize = SUMMARY + FEELINGS + 1;
/// The policy's input: `h` and its context.
const POLICY_INPUT: usize = HIDDEN + FEELINGS + CHOOSING;

/// How many rows each table of learned vectors has, from a game's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tables {
    /// The kinds in the world document.
    pub kinds: usize,
    /// The affordances in the affordances document.
    pub affordances: usize,
    /// The kinds in the events document. The table has one more row, for a one-off.
    pub event_kinds: usize,
}

/// What a batch of NPCs perceives.
#[derive(Clone, Debug)]
pub struct Percepts {
    /// `[npcs, 16, 24]`: each percept's described values ([`PERCEPT_VALUES`]).
    pub values: Tensor<3>,
    /// `[npcs, 16]`: each percept's row in the kind table, or one past the last for no kind.
    pub kinds: Tensor<2, Int>,
    /// `[npcs, 16]`: whether the slot holds a percept. An empty slot's contents are ignored.
    pub present: Tensor<2, Bool>,
}

/// What a batch of NPCs could do next.
#[derive(Clone, Debug)]
pub struct Candidates {
    /// `[npcs, candidates, 28]`: each candidate's described values ([`CANDIDATE_VALUES`]).
    pub values: Tensor<3>,
    /// `[npcs, candidates]`: each candidate's row in the affordance table. It counts only for a
    /// candidate whose [`AFFORDANCE_COLUMN`] is 1.
    pub affordances: Tensor<2, Int>,
}

/// A batch of events, each with the NPC witnessing it.
#[derive(Clone, Debug)]
pub struct Events {
    /// `[events, 56]`: each event's described values ([`EVENT_VALUES`]).
    pub values: Tensor<2>,
    /// `[events]`: each event's row in the event kind table. The last row is a one-off's.
    pub kinds: Tensor<1, Int>,
}

/// A tick's input for a batch of NPCs.
#[derive(Clone, Debug)]
pub struct Tick {
    pub percepts: Percepts,
    /// `[npcs, 33]` ([`FEELINGS`]).
    pub feelings: Tensor<2>,
    /// `[npcs, 1]`: seconds since each NPC's last tick, scaled.
    pub elapsed: Tensor<2>,
    /// `[npcs, 128]`: each NPC's latent state before the tick.
    pub h: Tensor<2>,
    /// `[npcs, 15]` ([`CHOOSING`]).
    pub choosing: Tensor<2>,
    pub candidates: Candidates,
}

/// A tick's output.
#[derive(Clone, Debug)]
pub struct Ticked {
    /// `[npcs, 128]`: each NPC's new latent state.
    pub h: Tensor<2>,
    /// `[npcs, candidates]`: each candidate's score. The two-layer draw in `engine-minds` turns
    /// scores into a choice.
    pub scores: Tensor<2>,
}

/// A table of learned vectors, or nothing for a game whose data has no rows for it.
fn table(rows: usize, width: usize, device: &Device) -> Option<Embedding> {
    (rows > 0).then(|| EmbeddingConfig::new(rows, width).init(device))
}

/// Each row number's learned vector, `[a, b, width]`. A number past the last row gives zeros.
fn learned(table: &Option<Embedding>, rows: usize, width: usize, row: Tensor<2, Int>) -> Tensor<3> {
    let [a, b] = row.dims();
    match table {
        None => Tensor::zeros([a, b, width], &row.device()),
        Some(table) => {
            let has = row.clone().lower_elem(rows as i64).float();
            table.forward(row.clamp_max(rows as i64 - 1)) * has.unsqueeze_dim::<3>(2)
        }
    }
}

/// The perception encoder: Linear 32 → 64, one self-attention block at 64 wide, and the mean over
/// the percepts present.
#[derive(Module, Debug)]
pub struct Encoder {
    kinds: Option<Embedding>,
    kind_rows: usize,
    embed: Linear,
    block: TransformerEncoderLayer,
}

impl Encoder {
    fn new(kinds: usize, device: &Device) -> Encoder {
        // Four heads and a feed-forward of 128, layer norms applied first, as decided. Dropout is
        // a training setting; at 0 the block computes the same thing every time.
        let block = TransformerEncoderConfig::new(SUMMARY, 2 * SUMMARY, 4, 1)
            .with_dropout(0.0)
            .with_norm_first(true);
        Encoder {
            kinds: table(kinds, KIND_VECTOR, device),
            kind_rows: kinds,
            embed: LinearConfig::new(PERCEPT_VALUES + KIND_VECTOR, SUMMARY).init(device),
            block: TransformerEncoderLayer::new(&block, device),
        }
    }

    /// Each NPC's summary of what it perceives, `[npcs, 64]`. An NPC that perceives nothing gets
    /// zeros.
    pub fn forward(&self, percepts: Percepts) -> Tensor<2> {
        let Percepts {
            values,
            kinds,
            present,
        } = percepts;
        let kinds = learned(&self.kinds, self.kind_rows, KIND_VECTOR, kinds);
        let embedded = self.embed.forward(Tensor::cat(vec![values, kinds], 2));
        // The block's mask marks the slots to leave out.
        let attended = self
            .block
            .forward(embedded, Some(present.clone().bool_not()), None);
        let here = present.float().unsqueeze_dim::<3>(2);
        let count = here.clone().sum_dim(1).clamp_min(1.0);
        ((attended * here).sum_dim(1) / count).squeeze_dim::<2>(1)
    }
}

/// The mind core: a GRU, 98 → 128.
#[derive(Module, Debug)]
pub struct Core {
    gru: Gru,
}

impl Core {
    fn new(device: &Device) -> Core {
        Core {
            gru: GruConfig::new(CORE_INPUT, HIDDEN, true).init(device),
        }
    }

    /// Each NPC's new latent state, `[npcs, 128]`, from its summary `[npcs, 64]`, feelings
    /// `[npcs, 33]`, seconds since its last tick `[npcs, 1]` and state before `[npcs, 128]`.
    pub fn forward(
        &self,
        summary: Tensor<2>,
        feelings: Tensor<2>,
        elapsed: Tensor<2>,
        h: Tensor<2>,
    ) -> Tensor<2> {
        // One step of a sequence one long.
        let input = Tensor::cat(vec![summary, feelings, elapsed], 1).unsqueeze_dim::<3>(1);
        self.gru.forward(input, Some(h)).squeeze_dim::<2>(1)
    }
}

/// The decision policy: an MLP, 176 → 256 → 128.
#[derive(Module, Debug)]
pub struct Policy {
    hidden: Linear,
    out: Linear,
}

impl Policy {
    fn new(device: &Device) -> Policy {
        Policy {
            hidden: LinearConfig::new(POLICY_INPUT, 2 * HIDDEN).init(device),
            out: LinearConfig::new(2 * HIDDEN, HIDDEN).init(device),
        }
    }

    /// What each NPC wants, `[npcs, 128]`, to be dotted with each candidate: from its latent
    /// state `[npcs, 128]`, feelings `[npcs, 33]` and the rest of its context `[npcs, 15]`.
    pub fn forward(&self, h: Tensor<2>, feelings: Tensor<2>, choosing: Tensor<2>) -> Tensor<2> {
        let input = Tensor::cat(vec![h, feelings, choosing], 1);
        self.out.forward(relu(self.hidden.forward(input)))
    }
}

/// What turns a candidate into 128 values: Linear 44 → 128.
#[derive(Module, Debug)]
pub struct CandidateEmbedding {
    affordances: Option<Embedding>,
    affordance_rows: usize,
    embed: Linear,
}

impl CandidateEmbedding {
    fn new(affordances: usize, device: &Device) -> CandidateEmbedding {
        CandidateEmbedding {
            affordances: table(affordances, AFFORDANCE_VECTOR, device),
            affordance_rows: affordances,
            embed: LinearConfig::new(CANDIDATE_VALUES + AFFORDANCE_VECTOR, HIDDEN).init(device),
        }
    }

    /// Each candidate's 128 values, `[npcs, candidates, 128]`.
    pub fn embed(&self, candidates: Candidates) -> Tensor<3> {
        let Candidates {
            values,
            affordances,
        } = candidates;
        let offers = values.clone().narrow(2, AFFORDANCE_COLUMN, 1);
        let affordances = learned(
            &self.affordances,
            self.affordance_rows,
            AFFORDANCE_VECTOR,
            affordances,
        ) * offers;
        self.embed
            .forward(Tensor::cat(vec![values, affordances], 2))
    }

    /// Each candidate's score, `[npcs, candidates]`: its 128 values dotted with what its NPC
    /// wants, `[npcs, 128]`.
    pub fn score(&self, embedded: Tensor<3>, wants: Tensor<2>) -> Tensor<2> {
        embedded
            .matmul(wants.unsqueeze_dim::<3>(2))
            .squeeze_dim::<2>(2)
    }
}

/// The salience net: an MLP, 64 → 96 → 40 → 3.
#[derive(Module, Debug)]
pub struct Salience {
    kinds: Embedding,
    kind_rows: usize,
    first: Linear,
    second: Linear,
    out: Linear,
}

impl Salience {
    fn new(event_kinds: usize, device: &Device) -> Salience {
        // One more row than the document's kinds, for a one-off.
        let rows = event_kinds + 1;
        Salience {
            kinds: EmbeddingConfig::new(rows, EVENT_VECTOR).init(device),
            kind_rows: rows,
            first: LinearConfig::new(EVENT_VALUES + EVENT_VECTOR, 96).init(device),
            second: LinearConfig::new(96, 40).init(device),
            out: LinearConfig::new(40, VERDICTS).init(device),
        }
    }

    /// Each event's verdicts, `[events, 3]`, each from 0 to 1: store it, gossip it, how intense.
    pub fn forward(&self, events: Events) -> Tensor<2> {
        let Events { values, kinds } = events;
        // A row past the table is taken as the last one, a one-off.
        let rows = kinds.clamp_max(self.kind_rows as i64 - 1);
        let kinds = self
            .kinds
            .forward(rows.unsqueeze_dim::<2>(1))
            .squeeze_dim::<2>(1);
        let input = Tensor::cat(vec![values, kinds], 1);
        let hidden = relu(self.second.forward(relu(self.first.forward(input))));
        sigmoid(self.out.forward(hidden))
    }
}

/// The mind's networks: one set of weights for every NPC.
#[derive(Module, Debug)]
pub struct MindNets {
    pub encoder: Encoder,
    pub core: Core,
    pub policy: Policy,
    pub candidates: CandidateEmbedding,
    pub salience: Salience,
}

/// Makes every weight it visits, since Burn otherwise makes each when it is first used.
pub(crate) struct MakeWeights;

impl ModuleVisitor for MakeWeights {
    fn visit_float<const D: usize>(&mut self, param: &Param<Tensor<D>>) {
        let _made = param.val();
    }
}

impl MindNets {
    /// Networks with random weights on `device`, sized for a game's tables. Burn makes each
    /// layer's weights when they are first used.
    pub fn new(tables: Tables, device: &Device) -> MindNets {
        MindNets {
            encoder: Encoder::new(tables.kinds, device),
            core: Core::new(device),
            policy: Policy::new(device),
            candidates: CandidateEmbedding::new(tables.affordances, device),
            salience: Salience::new(tables.event_kinds, device),
        }
    }

    /// Networks whose random weights come from `seed`, all made before this returns, so the same
    /// seed gives the same networks whatever is built or run afterwards.
    ///
    /// The seed is the device's, and on the CPU backend that is one seed for the whole process
    /// (`burn-flex` 0.22.1, `backend.rs`), so don't build on two threads at once.
    pub fn seeded(tables: Tables, seed: u64, device: &Device) -> MindNets {
        device.seed(seed);
        let nets = MindNets::new(tables, device);
        nets.visit(&mut MakeWeights);
        nets
    }

    /// One mind tick for a batch of NPCs: the encoder, then the core, then the policy scoring
    /// each candidate from the new latent state.
    pub fn tick(&self, tick: Tick) -> Ticked {
        let summary = self.encoder.forward(tick.percepts);
        let h = self
            .core
            .forward(summary, tick.feelings.clone(), tick.elapsed, tick.h);
        let wants = self.policy.forward(h.clone(), tick.feelings, tick.choosing);
        let scores = self
            .candidates
            .score(self.candidates.embed(tick.candidates), wants);
        Ticked { h, scores }
    }
}

/// A tick's input for a batch of NPCs as plain numbers, row after row, for a caller that keeps
/// minds in components and doesn't name a tensor. Each list is the tensor of the same name in
/// [`Tick`], flattened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TickValues {
    pub npcs: usize,
    /// How many candidates each NPC has.
    pub candidates: usize,
    /// `npcs × 16 × 24`.
    pub percepts: Vec<f32>,
    /// `npcs × 16`.
    pub percept_kinds: Vec<i64>,
    /// `npcs × 16`.
    pub present: Vec<bool>,
    /// `npcs × 33`.
    pub feelings: Vec<f32>,
    /// `npcs`.
    pub elapsed: Vec<f32>,
    /// `npcs × 128`.
    pub h: Vec<f32>,
    /// `npcs × 15`.
    pub choosing: Vec<f32>,
    /// `npcs × candidates × 28`.
    pub candidate_values: Vec<f32>,
    /// `npcs × candidates`.
    pub affordances: Vec<i64>,
}

/// A tick's output as plain numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TickedValues {
    /// `npcs × 128`.
    pub h: Vec<f32>,
    /// `npcs × candidates`.
    pub scores: Vec<f32>,
}

impl TickValues {
    /// What is wrong with the lists' lengths, if anything: the first that doesn't fit.
    pub fn problem(&self) -> Option<String> {
        let (npcs, candidates) = (self.npcs, self.candidates);
        let lengths = [
            (
                "percepts",
                self.percepts.len(),
                npcs * PERCEPTS * PERCEPT_VALUES,
            ),
            ("percept_kinds", self.percept_kinds.len(), npcs * PERCEPTS),
            ("present", self.present.len(), npcs * PERCEPTS),
            ("feelings", self.feelings.len(), npcs * FEELINGS),
            ("elapsed", self.elapsed.len(), npcs),
            ("h", self.h.len(), npcs * HIDDEN),
            ("choosing", self.choosing.len(), npcs * CHOOSING),
            (
                "candidate_values",
                self.candidate_values.len(),
                npcs * candidates * CANDIDATE_VALUES,
            ),
            ("affordances", self.affordances.len(), npcs * candidates),
        ];
        lengths
            .into_iter()
            .find(|(_, has, needs)| has != needs)
            .map(|(name, has, needs)| format!("{name} has {has} values and needs {needs}"))
    }

    /// The same input as tensors on `device`. Panics if a list's length doesn't fit.
    pub fn upload(&self, device: &Device) -> Tick {
        if let Some(problem) = self.problem() {
            panic!("a tick's values don't fit: {problem}");
        }
        let (npcs, candidates) = (self.npcs, self.candidates);
        Tick {
            percepts: Percepts {
                values: Tensor::from_data(
                    TensorData::new(self.percepts.clone(), [npcs, PERCEPTS, PERCEPT_VALUES]),
                    device,
                ),
                kinds: Tensor::from_data(
                    TensorData::new(self.percept_kinds.clone(), [npcs, PERCEPTS]),
                    device,
                ),
                present: Tensor::from_data(
                    TensorData::new(self.present.clone(), [npcs, PERCEPTS]),
                    device,
                ),
            },
            feelings: Tensor::from_data(
                TensorData::new(self.feelings.clone(), [npcs, FEELINGS]),
                device,
            ),
            elapsed: Tensor::from_data(TensorData::new(self.elapsed.clone(), [npcs, 1]), device),
            h: Tensor::from_data(TensorData::new(self.h.clone(), [npcs, HIDDEN]), device),
            choosing: Tensor::from_data(
                TensorData::new(self.choosing.clone(), [npcs, CHOOSING]),
                device,
            ),
            candidates: Candidates {
                values: Tensor::from_data(
                    TensorData::new(
                        self.candidate_values.clone(),
                        [npcs, candidates, CANDIDATE_VALUES],
                    ),
                    device,
                ),
                affordances: Tensor::from_data(
                    TensorData::new(self.affordances.clone(), [npcs, candidates]),
                    device,
                ),
            },
        }
    }
}

/// A tensor's values, read back from its device.
fn read<const D: usize>(tensor: Tensor<D>) -> Vec<f32> {
    tensor
        .into_data_as::<f32>()
        .try_into_vec::<f32>()
        .expect("a float tensor read as f32")
}

impl MindNets {
    /// One mind tick from plain numbers to plain numbers: the values go to `device`, which must
    /// be the one the networks are on, the tick runs, and the results are read back. Panics if a
    /// list's length doesn't fit.
    pub fn tick_values(&self, values: &TickValues, device: &Device) -> TickedValues {
        let ticked = self.tick(values.upload(device));
        TickedValues {
            h: read(ticked.h),
            scores: read(ticked.scores),
        }
    }

    /// The salience net's verdicts from plain numbers, three for each event: `values` is
    /// `events × 56` and `kinds` one row number for each event.
    pub fn judge_values(&self, values: &[f32], kinds: &[i64], device: &Device) -> Vec<f32> {
        let events = kinds.len();
        assert_eq!(
            values.len(),
            events * EVENT_VALUES,
            "each event has {EVENT_VALUES} values"
        );
        read(self.salience.forward(Events {
            values: Tensor::from_data(
                TensorData::new(values.to_vec(), [events, EVENT_VALUES]),
                device,
            ),
            kinds: Tensor::from_data(TensorData::new(kinds.to_vec(), [events]), device),
        }))
    }
}

impl MindNets {
    /// A copy of these networks on `device`, with the same weights.
    pub fn on(&self, device: &Device) -> MindNets {
        self.clone().to_device(device)
    }
}
