//! The dialogue spike's pipeline (`DECISIONS.md`, "Living Minds dialogue spike, step 16" and
//! "Living Minds dialogue corpus"): from the manifest to a folder of fetched books, a tokenizer,
//! the corpus as tokens, and a training run with checkpoints. Only with the crate's `train`
//! feature. The `dialogue-spike` program is the command line over these.
//!
//! - **Fetching** is rsync from the mirror the manifest names, a book at a time, and only for
//!   books not already in the folder. Nothing here reaches Project Gutenberg's website, which its
//!   robot policy keeps for people.
//! - **A run** takes steps until its step count or its time is up, logs as it goes, and saves a
//!   checkpoint every so often and at the end. A step's windows come from the run's seed and the
//!   step's number, so a run stopped and started again takes the steps it would have.

use std::path::Path;
use std::time::Instant;

use crate::corpus::{Manifest, strip_gutenberg};
use crate::tokenizer::{BpeTrainer, END, Token, Tokenizer};
use crate::train::{Trainer, windows};

/// One book to fetch: the program to run in the corpus folder, and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetch {
    /// The book's Project Gutenberg number.
    pub book: u32,
    pub program: String,
    /// The last two are where from, on the mirror, and the file's name in the folder. The name
    /// has no folder in front of it: rsync on Windows reads `C:` as a remote host, so the
    /// program is run from inside the corpus folder.
    pub arguments: Vec<String>,
}

/// What to run to fetch each book that isn't in `folder` yet.
pub fn fetch_plan(manifest: &Manifest, folder: &Path) -> Vec<Fetch> {
    manifest
        .books
        .iter()
        .filter(|book| !folder.join(book.file_name()).exists())
        .map(|book| Fetch {
            book: book.number,
            program: "rsync".to_owned(),
            arguments: vec![
                // Keep the file's time, and give up on a mirror that stops answering.
                "--times".to_owned(),
                "--timeout=120".to_owned(),
                manifest.rsync_source(book),
                book.file_name(),
            ],
        })
        .collect()
}

/// A book's file, or what is wrong with it.
fn read_book(folder: &Path, number: u32, name: &str) -> Result<Vec<u8>, String> {
    let path = folder.join(name);
    std::fs::read(&path).map_err(|error| format!("book {number}: {}: {error}", path.display()))
}

/// Records each fetched book's size and checksum in the manifest. A book whose file isn't there
/// is a problem; the others are still recorded.
pub fn record(manifest: &mut Manifest, folder: &Path) -> Result<(), Vec<String>> {
    let mut problems = Vec::new();
    for book in &mut manifest.books {
        match read_book(folder, book.number, &book.file_name()) {
            Ok(file) => book.record(&file),
            Err(problem) => problems.push(problem),
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Checks every book's file against the manifest. Every book that is missing, changed or was
/// never recorded is a problem.
pub fn verify(manifest: &Manifest, folder: &Path) -> Result<(), Vec<String>> {
    let problems: Vec<String> = manifest
        .books
        .iter()
        .filter_map(|book| {
            read_book(folder, book.number, &book.file_name())
                .and_then(|file| book.check(&file))
                .err()
        })
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// Each book's own text, without Project Gutenberg's header and licence, handed to `each`.
fn each_text(manifest: &Manifest, folder: &Path, mut each: impl FnMut(&str)) -> Result<(), String> {
    for book in &manifest.books {
        let file = read_book(folder, book.number, &book.file_name())?;
        each(strip_gutenberg(&String::from_utf8_lossy(&file)));
    }
    Ok(())
}

/// Learns a tokenizer of up to `tokens` tokens from the books in `folder`.
pub fn build_tokenizer(
    manifest: &Manifest,
    folder: &Path,
    tokens: usize,
) -> Result<Tokenizer, String> {
    let mut trainer = BpeTrainer::default();
    each_text(manifest, folder, |text| trainer.feed(text))?;
    Ok(trainer.finish(tokens))
}

/// The corpus as tokens: each book's text, in the manifest's order, with the end token after
/// each.
pub fn encode_corpus(
    manifest: &Manifest,
    folder: &Path,
    tokenizer: &Tokenizer,
) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    each_text(manifest, folder, |text| {
        tokens.extend(tokenizer.encode(text));
        tokens.push(END);
    })?;
    Ok(tokens)
}

/// Saves tokens to a file, two bytes a token, low byte first.
pub fn write_tokens(file: &Path, tokens: &[Token]) -> Result<(), String> {
    let bytes: Vec<u8> = tokens
        .iter()
        .flat_map(|token| token.to_le_bytes())
        .collect();
    std::fs::write(file, bytes).map_err(|error| format!("{}: {error}", file.display()))
}

/// Loads tokens saved by [`write_tokens`].
pub fn read_tokens(file: &Path) -> Result<Vec<Token>, String> {
    let bytes = std::fs::read(file).map_err(|error| format!("{}: {error}", file.display()))?;
    if !bytes.len().is_multiple_of(2) {
        return Err(format!(
            "{} has an odd number of bytes, so it isn't a file of tokens",
            file.display()
        ));
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Token::from_le_bytes(*pair))
        .collect())
}

/// Numbers from 0 up to 1 for cutting a step's windows, from the run's seed and the step's
/// number alone. SplitMix64: fast and well spread, and nothing here needs to be unguessable.
#[derive(Clone, Debug)]
pub struct Draws {
    state: u64,
}

impl Draws {
    pub fn new(seed: u64, step: u64) -> Draws {
        // Where a step's numbers start is the seed and the step stirred all the way through,
        // so one step's run of numbers is nowhere near the next step's. Starting a step's
        // numbers a fixed stride after the step before's, as this did until Nov 13, made each
        // step's numbers the last step's moved along by one: 63 of a step's 64 windows had
        // just been trained on.
        Draws {
            state: Draws::mix(Draws::mix(seed).wrapping_add(step)),
        }
    }

    /// SplitMix64's stir: every bit of the number changes about half the bits of the result.
    fn mix(mut mixed: u64) -> u64 {
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        Draws::mix(self.state)
    }

    /// The next number, from 0 up to 1.
    #[expect(
        clippy::should_implement_trait,
        reason = "these never run out, so an iterator's Option would only be unwrapped"
    )]
    pub fn next(&mut self) -> f64 {
        // The top 53 bits, which is all an f64 holds exactly.
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// How a run goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunPlan {
    /// The seed of the windows each step cuts.
    pub seed: u64,
    /// Windows a step.
    pub texts: usize,
    /// Tokens a window reads.
    pub length: usize,
    /// The run stops once its step count, over every time it was started, reaches this.
    pub most_steps: Option<u64>,
    /// This start of the run stops once it has gone on this long.
    pub most_seconds: Option<f64>,
    /// Steps between checkpoints. One is always saved at the end.
    pub checkpoint_every: u64,
    /// Steps between log lines.
    pub log_every: u64,
    /// How much of the corpus's end is held back: never trained on, and measured at each
    /// checkpoint. From 0, for none, up to a half.
    pub held_back: f64,
}

/// The most batches of held-back windows a measurement reads: enough for a steady number,
/// few enough to cost a run little (my judgment).
const HELD_BACK_BATCHES: usize = 8;

/// A corpus as the part training reads and the part held back: the last `held_back` of its
/// tokens, rounded down. The end of the corpus is the last books of the manifest.
pub fn split(corpus: &[Token], held_back: f64) -> (&[Token], &[Token]) {
    let held = (corpus.len() as f64 * held_back.clamp(0.0, 1.0)) as usize;
    corpus.split_at(corpus.len() - held)
}

/// The windows a step trains on: cut from the part of the corpus that isn't held back, where
/// the run's seed and the step's number say.
pub fn step_windows(corpus: &[Token], plan: &RunPlan, step: u64) -> Vec<Token> {
    let (kept, _) = split(corpus, plan.held_back);
    let mut draws = Draws::new(plan.seed, step);
    windows(kept, plan.length, plan.texts, &mut || draws.next())
}

/// The held-back windows a measurement reads, a batch to a list: the same ones every time,
/// spread evenly through the held-back part. None if the plan holds nothing back.
fn held_back_batches(corpus: &[Token], plan: &RunPlan) -> Vec<Vec<Token>> {
    let (_, held) = split(corpus, plan.held_back);
    let window = plan.length + 1;
    if held.len() < window {
        return Vec::new();
    }
    let starts = held.len() - window + 1;
    // No more windows than there are places to start one.
    let batches = HELD_BACK_BATCHES.min((starts / plan.texts).max(1));
    let all = batches * plan.texts;
    (0..batches)
        .map(|batch| {
            (0..plan.texts)
                .flat_map(|text| {
                    let start = (batch * plan.texts + text) * (starts - 1) / (all - 1).max(1);
                    held[start..start + window].iter().copied()
                })
                .collect()
        })
        .collect()
}

/// The model's loss on the held-back part of the corpus, which it never trains on: the mean
/// over the same windows every time. Nothing if the plan holds nothing back.
pub fn held_back_loss(trainer: &Trainer, corpus: &[Token], plan: &RunPlan) -> Option<f32> {
    let batches = held_back_batches(corpus, plan);
    if batches.is_empty() {
        return None;
    }
    let total: f64 = batches
        .iter()
        .map(|batch| f64::from(trainer.loss(batch, plan.texts)))
        .sum();
    Some((total / batches.len() as f64) as f32)
}

/// What one start of a run did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunDone {
    /// Steps taken this time.
    pub steps: u64,
    /// Tokens read this time: a token for each position of each window.
    pub tokens: u64,
    /// How long it went on.
    pub seconds: f64,
    /// The loss of its last step, or not a number if it took none.
    pub last_loss: f32,
    /// The loss on the held-back text at the end, if the plan holds any back.
    pub held_back_loss: Option<f32>,
}

/// Runs training until the plan's step count or time is up, saving checkpoints to `folder` and
/// handing each log line to `log`. A plan with neither limit is refused.
pub fn run(
    trainer: &mut Trainer,
    corpus: &[Token],
    plan: &RunPlan,
    folder: &Path,
    log: &mut impl FnMut(&str),
) -> Result<RunDone, String> {
    if plan.most_steps.is_none() && plan.most_seconds.is_none() {
        return Err("a run needs a limit: a step count, a time, or both".to_owned());
    }
    if !(0.0..=0.5).contains(&plan.held_back) {
        return Err(format!(
            "the held-back part is from 0 to a half of the corpus, not {}",
            plan.held_back
        ));
    }
    let (_, held) = split(corpus, plan.held_back);
    if plan.held_back > 0.0 && held.len() < plan.length + 1 {
        return Err(format!(
            "the held-back part is {} tokens, shorter than a window of {}",
            held.len(),
            plan.length + 1
        ));
    }
    let began = Instant::now();
    let mut done = RunDone {
        steps: 0,
        tokens: 0,
        seconds: 0.0,
        last_loss: f32::NAN,
        held_back_loss: None,
    };
    let (mut lately, mut lately_steps, mut lately_began) = (0.0_f64, 0_u64, Instant::now());
    loop {
        let out_of_steps = plan.most_steps.is_some_and(|most| trainer.steps() >= most);
        let out_of_time = plan
            .most_seconds
            .is_some_and(|most| began.elapsed().as_secs_f64() >= most);
        if out_of_steps || out_of_time {
            break;
        }
        let batch = step_windows(corpus, plan, trainer.steps());
        let rate = trainer.learning_rate();
        done.last_loss = trainer.step(&batch, plan.texts);
        done.steps += 1;
        done.tokens += (plan.texts * plan.length) as u64;
        lately += f64::from(done.last_loss);
        lately_steps += 1;

        let step = trainer.steps();
        if plan.log_every > 0 && step.is_multiple_of(plan.log_every) {
            let seconds = lately_began.elapsed().as_secs_f64().max(1.0e-9);
            let speed = (lately_steps * (plan.texts * plan.length) as u64) as f64 / seconds;
            log(&format!(
                "step {step} loss {:.3} rate {rate:.2e} tokens/s {speed:.0} elapsed {:.0} s",
                lately / lately_steps as f64,
                began.elapsed().as_secs_f64()
            ));
            (lately, lately_steps, lately_began) = (0.0, 0, Instant::now());
        }
        if plan.checkpoint_every > 0 && step.is_multiple_of(plan.checkpoint_every) {
            trainer.save(folder)?;
            if let Some(loss) = held_back_loss(trainer, corpus, plan) {
                log(&format!(
                    "step {step} held-back loss {loss:.3} elapsed {:.0} s",
                    began.elapsed().as_secs_f64()
                ));
            }
        }
    }
    trainer.save(folder)?;
    done.held_back_loss = held_back_loss(trainer, corpus, plan);
    done.seconds = began.elapsed().as_secs_f64();
    Ok(done)
}

/// Settles the manifest after a fetch: a book that has a checksum is checked against it, and one
/// that has none gets its size and checksum recorded. Gives how many were newly recorded. A book
/// that is missing or changed is a problem, and its record is left as it was.
pub fn settle(manifest: &mut Manifest, folder: &Path) -> Result<usize, Vec<String>> {
    let (mut recorded, mut problems) = (0, Vec::new());
    for book in &mut manifest.books {
        match read_book(folder, book.number, &book.file_name()) {
            Err(problem) => problems.push(problem),
            Ok(file) if book.sha256.is_some() => {
                if let Err(problem) = book.check(&file) {
                    problems.push(problem);
                }
            }
            Ok(file) => {
                book.record(&file);
                recorded += 1;
            }
        }
    }
    if problems.is_empty() {
        Ok(recorded)
    } else {
        Err(problems)
    }
}
