//! Model jobs (M15 wave 2): a recipe's variants, each one job for a runner.
//!
//! Decided in `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline" (Q17: a small
//! [`Runner`] trait, with ComfyUI's HTTP API behind it; Q30: seeds from the recipe's id and seed)
//! and "Track G, M15 recipes" (a GPU-time budget per asset class sets how many variants are
//! made). Nothing here touches the network or a file: xtask's runner does, and tests use
//! [`Recording`].
//!
//! Before any job is sent, [`run_recipe`] checks everything that can stop a recipe: the bible's
//! text check, its class and place, its reference, its workflow template's hash and slots, and
//! its budget. One problem, and the runner is never called.

use crate::bible::Bible;
use crate::pipeline::Pipeline;
use crate::recipe::{Recipe, SlotName};
use engine_core::json::Json;
use engine_core::xxh3::xxh3_64_with_seed;
use std::collections::VecDeque;
use std::fmt;

/// The most variants one run of a recipe makes, whatever its budget, so a runner that reports no
/// time can't run for ever. The number is the builder's, not the owner's.
pub const MAX_VARIANTS: u32 = 256;

/// The seed of a recipe's variant: xxh3-64 of the recipe's id, seeded with the recipe's seed plus
/// the variant's number. A rerun asks for the same seeds; the outputs may still differ, so the
/// saved bytes stay the asset (`DECISIONS.md`, "Image and audio models, after the research").
pub fn variant_seed(recipe: &Recipe, variant: u32) -> u64 {
    xxh3_64_with_seed(
        recipe.id.as_bytes(),
        recipe.seed.wrapping_add(u64::from(variant)),
    )
}

/// Sets one input of one node. The slot was checked to resolve, so a miss changes nothing.
fn set(workflow: &mut Json, node: &str, input: &str, value: Json) {
    let Json::Object(nodes) = workflow else {
        return;
    };
    let Some((_, Json::Object(members))) = nodes.iter_mut().find(|(id, _)| id == node) else {
        return;
    };
    let Some((_, Json::Object(inputs))) = members.iter_mut().find(|(key, _)| key == "inputs")
    else {
        return;
    };
    if let Some((_, slot)) = inputs.iter_mut().find(|(key, _)| key == input) {
        *slot = value;
    }
}

/// A copy of a model recipe's workflow template with every slot filled: the prompt, the negative
/// prompt, this variant's seed, the size, and the reference image under the name the runner
/// knows it by. Everything else in the template is left as it was, in the same order.
///
/// Fails, in words, if the recipe is a code recipe, a slot doesn't resolve
/// ([`Recipe::workflow_problems`]), or the recipe names a reference and `reference` is none.
pub fn fill(
    recipe: &Recipe,
    workflow: &Json,
    seed: u64,
    reference: Option<&str>,
) -> Result<Json, Vec<String>> {
    let Some(model) = recipe.model() else {
        return Err(vec![format!(
            "the recipe `{}` is drawn in code, so it has no workflow to fill",
            recipe.id
        )]);
    };
    let problems = recipe.workflow_problems(workflow);
    if !problems.is_empty() {
        return Err(problems);
    }
    let number = |n: u32| Json::Number(n.to_string());
    let mut filled = workflow.clone();
    for (name, slot) in &model.slots {
        let value = match name {
            SlotName::Prompt => Some(Json::Str(model.prompt.clone())),
            SlotName::Negative => model.negative.clone().map(Json::Str),
            SlotName::Seed => Some(Json::Number(seed.to_string())),
            SlotName::Width => model.width.map(number),
            SlotName::Height => model.height.map(number),
            // Seconds, written without a fraction where there is none.
            SlotName::Seconds => model.seconds_ms.map(|ms| {
                Json::Number(if ms % 1000 == 0 {
                    (ms / 1000).to_string()
                } else {
                    format!("{}", f64::from(ms) / 1000.0)
                })
            }),
            SlotName::Reference => match reference {
                Some(name) => Some(Json::Str(name.to_string())),
                None => {
                    return Err(vec![format!(
                        "the recipe `{}` names a reference image, but none was given to fill its slot",
                        recipe.id
                    )]);
                }
            },
        };
        if let Some(value) = value {
            set(&mut filled, &slot.node, &slot.input, value);
        }
    }
    Ok(filled)
}

/// One variant's job: a filled workflow to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// The recipe's id.
    pub recipe: String,
    /// The variant's number, from 0.
    pub variant: u32,
    pub seed: u64,
    pub workflow: Json,
}

/// A file a job made, byte for byte as the runner gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// The runner's name for it.
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A finished job.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub outputs: Vec<Output>,
    /// How long the runner says the job ran, in seconds.
    pub gpu_seconds: f64,
}

/// Why a runner couldn't finish what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// The runner couldn't be reached, or answered in a way that couldn't be read.
    Transport(String),
    /// The runner refused the job before running it, as for a workflow that fails its checks.
    Refused(String),
    /// The job started and didn't succeed.
    Failed(String),
    /// The job finished and made no file.
    NoOutputs,
}

impl fmt::Display for RunError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RunError::Transport(message) => write!(f, "the runner couldn't be reached: {message}"),
            RunError::Refused(message) => write!(f, "the runner refused the job: {message}"),
            RunError::Failed(message) => write!(f, "the job failed: {message}"),
            RunError::NoOutputs => write!(f, "the job finished without making a file"),
        }
    }
}

impl std::error::Error for RunError {}

/// What runs model jobs. ComfyUI's HTTP API is the first one (in xtask); [`Recording`] stands in
/// for it in tests.
pub trait Runner {
    /// The runner's name and version, for provenance.
    fn describe(&mut self) -> Result<String, RunError>;

    /// Gives the runner an input image under `name`, and returns the name a workflow should use
    /// for it.
    fn upload(&mut self, name: &str, bytes: &[u8]) -> Result<String, RunError>;

    /// Runs one job to its end.
    fn run(&mut self, job: &Job) -> Result<Finished, RunError>;
}

/// Everything a run of one recipe needs. The caller reads the files and takes their SHA-256s;
/// this crate doesn't.
#[derive(Clone, Copy, Debug)]
pub struct Plan<'a> {
    pub recipe: &'a Recipe,
    pub bible: &'a Bible,
    pub pipeline: &'a Pipeline,
    /// The SHA-256s of earlier assets of the same game that the owner selected.
    pub keepers: &'a [&'a str],
    /// The workflow template the recipe names, parsed.
    pub workflow: &'a Json,
    /// The SHA-256 of that template's file, as read.
    pub workflow_sha256: &'a str,
    /// The reference image the recipe names, if it names one: its SHA-256 and its bytes.
    pub reference: Option<(&'a str, &'a [u8])>,
    /// The number of the first variant this run makes: 0 for a recipe's first run, and one past
    /// the last existing variant for a rerun, so numbers and their seeds carry on.
    pub first_variant: u32,
}

/// One variant a run made.
#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    /// The variant's number, from 0.
    pub number: u32,
    pub seed: u64,
    /// The workflow as it was sent.
    pub workflow: Json,
    pub outputs: Vec<Output>,
    pub gpu_seconds: f64,
}

/// What a run of one recipe made.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The runner's own description, for provenance.
    pub runner: String,
    /// The recipe's GPU-time budget, in seconds.
    pub budget: u32,
    /// The GPU time the variants took, in seconds.
    pub spent: f64,
    pub variants: Vec<Variant>,
    /// What stopped the run early, if anything did. The variants before it are kept.
    pub error: Option<RunError>,
}

impl Plan<'_> {
    /// What stops this run before any job is sent, in words; empty when nothing does.
    pub fn problems(&self) -> Vec<String> {
        let recipe = self.recipe;
        let Some(model) = recipe.model() else {
            return vec![format!(
                "the recipe `{}` is drawn in code, so a model runner has nothing to run",
                recipe.id
            )];
        };
        let mut problems = recipe.problems(self.bible, self.keepers);
        if self.workflow_sha256 != model.workflow_sha256 {
            problems.push(format!(
                "the workflow `{}` has the SHA-256 {}, but the recipe names {}",
                model.workflow, self.workflow_sha256, model.workflow_sha256
            ));
        }
        problems.extend(recipe.workflow_problems(self.workflow));
        match (model.reference.as_deref(), self.reference) {
            (Some(named), Some((given, _))) if named != given => problems.push(format!(
                "the reference image has the SHA-256 {given}, but the recipe names {named}"
            )),
            (Some(named), None) => problems.push(format!(
                "the recipe names the reference {named}, but no image was given for it"
            )),
            (None, Some(_)) => {
                problems.push("a reference image was given, but the recipe names none".to_string())
            }
            _ => {}
        }
        if let Err(problem) = self.pipeline.gpu_seconds(recipe) {
            problems.push(problem);
        }
        problems
    }
}

/// Runs a model recipe: checks the plan, gives the runner the reference image if there is one,
/// then makes variants until the recipe's GPU-time budget is spent.
///
/// A plan with any problem ([`Plan::problems`]) fails with them, and the runner is never called.
/// Otherwise the run's first variant ([`Plan::first_variant`]) is always made, and another is
/// started while the time this run has spent is under the budget, so a run may go over by at most
/// one job. A job that fails, or makes no file, ends the run with what was made before it.
/// [`MAX_VARIANTS`] caps a run.
pub fn run_recipe<R: Runner>(runner: &mut R, plan: &Plan<'_>) -> Result<Run, Vec<String>> {
    let problems = plan.problems();
    if !problems.is_empty() {
        return Err(problems);
    }
    let recipe = plan.recipe;
    let budget = plan
        .pipeline
        .gpu_seconds(recipe)
        .map_err(|problem| vec![problem])?;
    let mut run = Run {
        runner: String::new(),
        budget,
        spent: 0.0,
        variants: Vec::new(),
        error: None,
    };
    match runner.describe() {
        Ok(description) => run.runner = description,
        Err(error) => {
            run.error = Some(error);
            return Ok(run);
        }
    }
    let mut reference = None;
    if let Some((sha256, bytes)) = plan.reference {
        match runner.upload(&format!("{sha256}.png"), bytes) {
            Ok(name) => reference = Some(name),
            Err(error) => {
                run.error = Some(error);
                return Ok(run);
            }
        }
    }
    let first = plan.first_variant;
    // Inclusive, so a run that starts near the last number still reaches it.
    let last = first.saturating_add(MAX_VARIANTS - 1);
    for number in first..=last {
        if number > first && run.spent >= f64::from(budget) {
            break;
        }
        let seed = variant_seed(recipe, number);
        let workflow = fill(recipe, plan.workflow, seed, reference.as_deref())?;
        let job = Job {
            recipe: recipe.id.clone(),
            variant: number,
            seed,
            workflow,
        };
        let finished = match runner.run(&job) {
            Ok(finished) if finished.outputs.is_empty() => Err(RunError::NoOutputs),
            other => other,
        };
        match finished {
            Ok(finished) => {
                run.spent += finished.gpu_seconds;
                run.variants.push(Variant {
                    number,
                    seed,
                    workflow: job.workflow,
                    outputs: finished.outputs,
                    gpu_seconds: finished.gpu_seconds,
                });
            }
            Err(error) => {
                run.error = Some(error);
                break;
            }
        }
    }
    Ok(run)
}

/// A runner that runs nothing and records what it was asked, for tests. Each job gets the next
/// queued reply, or else one output named `<recipe>-<variant>.png` holding the job's seed, after
/// [`Recording::seconds_per_job`] seconds.
#[derive(Clone, Debug)]
pub struct Recording {
    /// What [`Runner::describe`] answers.
    pub description: String,
    /// The time an unqueued job reports.
    pub seconds_per_job: f64,
    /// How many times it was asked to describe itself.
    pub described: u32,
    /// The images it was given, in order: the name asked for and the bytes.
    pub uploads: Vec<(String, Vec<u8>)>,
    /// The jobs it was given, in order.
    pub jobs: Vec<Job>,
    replies: VecDeque<Result<Finished, RunError>>,
}

impl Default for Recording {
    fn default() -> Recording {
        Recording {
            description: "recording runner".to_string(),
            seconds_per_job: 1.0,
            described: 0,
            uploads: Vec::new(),
            jobs: Vec::new(),
            replies: VecDeque::new(),
        }
    }
}

impl Recording {
    pub fn new() -> Recording {
        Recording::default()
    }

    /// Queues the answer to the next job that has none queued yet.
    pub fn reply(&mut self, reply: Result<Finished, RunError>) {
        self.replies.push_back(reply);
    }

    /// The name [`Runner::upload`] answers for an image asked for as `name`.
    pub fn uploaded_name(name: &str) -> String {
        format!("uploaded/{name}")
    }

    /// What an unqueued job answers.
    pub fn default_reply(&self, job: &Job) -> Finished {
        Finished {
            outputs: vec![Output {
                name: format!("{}-{}.png", job.recipe, job.variant),
                bytes: job.seed.to_le_bytes().to_vec(),
            }],
            gpu_seconds: self.seconds_per_job,
        }
    }
}

impl Runner for Recording {
    fn describe(&mut self) -> Result<String, RunError> {
        self.described += 1;
        Ok(self.description.clone())
    }

    fn upload(&mut self, name: &str, bytes: &[u8]) -> Result<String, RunError> {
        self.uploads.push((name.to_string(), bytes.to_vec()));
        Ok(Recording::uploaded_name(name))
    }

    fn run(&mut self, job: &Job) -> Result<Finished, RunError> {
        self.jobs.push(job.clone());
        match self.replies.pop_front() {
            Some(reply) => reply,
            None => Ok(self.default_reply(job)),
        }
    }
}
