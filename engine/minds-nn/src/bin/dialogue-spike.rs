//! The dialogue spike's command line (`DECISIONS.md`, "Living Minds dialogue spike, step 16";
//! `docs/spec/minds.md`, "Dialogue spike"). Built only with the crate's `train` feature:
//!
//! ```text
//! cargo run -p engine-minds-nn --release --features train,gpu --bin dialogue-spike -- <command>
//! ```
//!
//! - `fetch <manifest> <folder>`: rsync each book not yet in the folder from the manifest's
//!   mirror, then check the books that have a checksum and record the ones that don't, writing
//!   the manifest back if any were recorded. It needs `rsync` on the `PATH`.
//! - `check <manifest> <folder>`: check every book against the manifest, fetching nothing.
//! - `tokenizer <manifest> <folder> <out>`: learn the tokenizer from the books.
//! - `tokens <manifest> <folder> <tokenizer> <out>`: write the corpus as tokens.
//! - `train <tokens> <checkpoint folder> [--device cpu|gpu|cuda] [--minutes <n>] [--steps <n>]
//!   [--texts <n>] [--seed <n>] [--held-back <part>]`: train the 20M baseline, starting from the folder's checkpoint
//!   if it has one. It needs `--minutes`, `--steps` or both. Each log line is printed and added to
//!   `log.txt` in the folder.
//! - `write <checkpoint folder> <tokenizer> [--device cpu|gpu|cuda] [--prompt <text>] [--lines <n>]
//!   [--tokens <n>] [--temperature <t>] [--seed <n>]`: write lines from a checkpoint.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use engine_minds_nn::corpus::Manifest;
use engine_minds_nn::dialogue::DialogueShape;
use engine_minds_nn::spike::{
    Draws, RunPlan, build_tokenizer, encode_corpus, fetch_plan, read_tokens, run, settle, verify,
    write_tokens,
};
use engine_minds_nn::tokenizer::{BPE_TOKENS, Tokenizer};
use engine_minds_nn::train::{TrainSettings, Trainer};
use engine_minds_nn::{Device, cpu, device_name};

/// Which device to run on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Cpu,
    /// Burn's wgpu backend.
    Gpu,
    /// Burn's CUDA backend.
    Cuda,
}

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq)]
enum Command {
    Fetch {
        manifest: PathBuf,
        folder: PathBuf,
    },
    Check {
        manifest: PathBuf,
        folder: PathBuf,
    },
    Tokenizer {
        manifest: PathBuf,
        folder: PathBuf,
        out: PathBuf,
    },
    Tokens {
        manifest: PathBuf,
        folder: PathBuf,
        tokenizer: PathBuf,
        out: PathBuf,
    },
    Train {
        tokens: PathBuf,
        checkpoint: PathBuf,
        device: Which,
        minutes: Option<f64>,
        steps: Option<u64>,
        texts: usize,
        seed: u64,
        /// How much of the corpus's end is never trained on.
        held_back: f64,
    },
    Write {
        checkpoint: PathBuf,
        tokenizer: PathBuf,
        device: Which,
        prompt: String,
        lines: usize,
        tokens: usize,
        temperature: f32,
        seed: u64,
    },
}

const USAGE: &str = "usage: dialogue-spike fetch <manifest> <folder> | check <manifest> <folder> | tokenizer <manifest> <folder> <out> | tokens <manifest> <folder> <tokenizer> <out> | train <tokens> <checkpoint folder> [--device cpu|gpu|cuda] [--minutes <n>] [--steps <n>] [--texts <n>] [--seed <n>] | write <checkpoint folder> <tokenizer> [--device cpu|gpu|cuda] [--prompt <text>] [--lines <n>] [--tokens <n>] [--temperature <t>] [--seed <n>]";

/// The `--flag value` pairs of a command line.
type Flags<'a> = Vec<(&'a str, &'a str)>;

/// Splits arguments into the plain ones and the `--flag value` pairs.
fn split(args: &[String]) -> Result<(Vec<&str>, Flags<'_>), String> {
    let (mut plain, mut flags) = (Vec::new(), Vec::new());
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if let Some(flag) = arg.strip_prefix("--") {
            let value = rest.next().ok_or(format!("--{flag} takes a value"))?;
            flags.push((flag, value.as_str()));
        } else {
            plain.push(arg.as_str());
        }
    }
    Ok((plain, flags))
}

/// A flag's value, parsed, or `otherwise` if the flag wasn't given.
fn flag<T: std::str::FromStr>(
    flags: &[(&str, &str)],
    name: &str,
    otherwise: T,
) -> Result<T, String> {
    match flags.iter().find(|(flag, _)| *flag == name) {
        None => Ok(otherwise),
        Some((_, value)) => value
            .parse()
            .map_err(|_| format!("--{name} can't be {value:?}")),
    }
}

fn which(flags: &[(&str, &str)]) -> Result<Which, String> {
    match flag(flags, "device", "cpu".to_owned())?.as_str() {
        "cpu" => Ok(Which::Cpu),
        "gpu" => Ok(Which::Gpu),
        "cuda" => Ok(Which::Cuda),
        other => Err(format!("--device is cpu, gpu or cuda, not {other:?}")),
    }
}

/// Only these flags, or an error naming the one that isn't known.
fn only(flags: &[(&str, &str)], known: &[&str]) -> Result<(), String> {
    match flags.iter().find(|(flag, _)| !known.contains(flag)) {
        Some((flag, _)) => Err(format!("unknown flag --{flag}")),
        None => Ok(()),
    }
}

fn parse(args: &[String]) -> Result<Command, String> {
    let (plain, flags) = split(args)?;
    let path = PathBuf::from;
    match plain.as_slice() {
        ["fetch", manifest, folder] => {
            only(&flags, &[])?;
            Ok(Command::Fetch {
                manifest: path(manifest),
                folder: path(folder),
            })
        }
        ["check", manifest, folder] => {
            only(&flags, &[])?;
            Ok(Command::Check {
                manifest: path(manifest),
                folder: path(folder),
            })
        }
        ["tokenizer", manifest, folder, out] => {
            only(&flags, &[])?;
            Ok(Command::Tokenizer {
                manifest: path(manifest),
                folder: path(folder),
                out: path(out),
            })
        }
        ["tokens", manifest, folder, tokenizer, out] => {
            only(&flags, &[])?;
            Ok(Command::Tokens {
                manifest: path(manifest),
                folder: path(folder),
                tokenizer: path(tokenizer),
                out: path(out),
            })
        }
        ["train", tokens, checkpoint] => {
            only(
                &flags,
                &["device", "minutes", "steps", "texts", "seed", "held-back"],
            )?;
            // The owner's choice for the spike (Nov 13): 2% is held back unless a run says.
            let held_back = flag(&flags, "held-back", 0.02_f64)?;
            if !(0.0..=0.5).contains(&held_back) {
                return Err(format!(
                    "--held-back is from 0 to 0.5 of the corpus, not {held_back}"
                ));
            }
            let minutes = flag(&flags, "minutes", f64::NAN)?;
            let steps = flag(&flags, "steps", 0_u64)?;
            let command = Command::Train {
                tokens: path(tokens),
                checkpoint: path(checkpoint),
                device: which(&flags)?,
                minutes: (!minutes.is_nan()).then_some(minutes),
                steps: (steps > 0).then_some(steps),
                texts: flag(&flags, "texts", 64)?,
                seed: flag(&flags, "seed", 1)?,
                held_back,
            };
            if minutes.is_nan() && steps == 0 {
                return Err(
                    "train needs --minutes, --steps or both, so it knows when to stop".to_owned(),
                );
            }
            Ok(command)
        }
        ["write", checkpoint, tokenizer] => {
            only(
                &flags,
                &["device", "prompt", "lines", "tokens", "temperature", "seed"],
            )?;
            Ok(Command::Write {
                checkpoint: path(checkpoint),
                tokenizer: path(tokenizer),
                device: which(&flags)?,
                prompt: flag(&flags, "prompt", String::new())?,
                lines: flag(&flags, "lines", 10)?,
                tokens: flag(&flags, "tokens", 24)?,
                temperature: flag(&flags, "temperature", 0.8)?,
                seed: flag(&flags, "seed", 1)?,
            })
        }
        _ => Err(USAGE.to_owned()),
    }
}

fn device(which: Which) -> Result<Device, String> {
    match which {
        Which::Cpu => Ok(cpu()),
        Which::Gpu => {
            #[cfg(feature = "gpu")]
            {
                Ok(engine_minds_nn::gpu())
            }
            #[cfg(not(feature = "gpu"))]
            {
                Err("this build has no GPU backend; build with --features train,gpu".to_owned())
            }
        }
        Which::Cuda => {
            #[cfg(feature = "cuda")]
            {
                Ok(engine_minds_nn::cuda())
            }
            #[cfg(not(feature = "cuda"))]
            {
                Err("this build has no CUDA backend; build with --features train,cuda".to_owned())
            }
        }
    }
}

fn manifest_at(file: &Path) -> Result<Manifest, String> {
    let text =
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    Manifest::parse(&text)
        .map_err(|errors| format!("{}:\n  {}", file.display(), errors.join("\n  ")))
}

fn all(problems: Vec<String>) -> String {
    problems.join("\n")
}

fn execute(command: Command) -> Result<(), String> {
    match command {
        Command::Fetch { manifest, folder } => {
            let mut listed = manifest_at(&manifest)?;
            std::fs::create_dir_all(&folder)
                .map_err(|error| format!("{}: {error}", folder.display()))?;
            let plan = fetch_plan(&listed, &folder);
            println!("{} of {} books to fetch", plan.len(), listed.books.len());
            for fetch in &plan {
                println!(
                    "book {}: {} {}",
                    fetch.book,
                    fetch.program,
                    fetch.arguments.join(" ")
                );
                let status = std::process::Command::new(&fetch.program)
                    .args(&fetch.arguments)
                    .current_dir(&folder)
                    .status()
                    .map_err(|error| format!("could not run {}: {error}", fetch.program))?;
                if !status.success() {
                    return Err(format!(
                        "book {}: {} failed: {status}",
                        fetch.book, fetch.program
                    ));
                }
            }
            let recorded = settle(&mut listed, &folder).map_err(all)?;
            if recorded > 0 {
                std::fs::write(&manifest, listed.to_json())
                    .map_err(|error| format!("{}: {error}", manifest.display()))?;
                println!(
                    "Recorded {recorded} books' sizes and checksums in {}.",
                    manifest.display()
                );
            }
            println!(
                "Every book is in {} and matches the manifest.",
                folder.display()
            );
            Ok(())
        }
        Command::Check { manifest, folder } => {
            let listed = manifest_at(&manifest)?;
            verify(&listed, &folder).map_err(all)?;
            println!("All {} books match the manifest.", listed.books.len());
            Ok(())
        }
        Command::Tokenizer {
            manifest,
            folder,
            out,
        } => {
            let listed = manifest_at(&manifest)?;
            verify(&listed, &folder).map_err(all)?;
            let tokenizer = build_tokenizer(&listed, &folder, BPE_TOKENS)?;
            std::fs::write(&out, tokenizer.to_text())
                .map_err(|error| format!("{}: {error}", out.display()))?;
            println!(
                "A tokenizer of {} tokens is in {}.",
                tokenizer.len(),
                out.display()
            );
            Ok(())
        }
        Command::Tokens {
            manifest,
            folder,
            tokenizer,
            out,
        } => {
            let listed = manifest_at(&manifest)?;
            verify(&listed, &folder).map_err(all)?;
            let text = std::fs::read_to_string(&tokenizer)
                .map_err(|error| format!("{}: {error}", tokenizer.display()))?;
            let tokenizer = Tokenizer::from_text(&text)?;
            let tokens = encode_corpus(&listed, &folder, &tokenizer)?;
            write_tokens(&out, &tokens)?;
            println!("{} tokens are in {}.", tokens.len(), out.display());
            Ok(())
        }
        Command::Train {
            tokens,
            checkpoint,
            device: which,
            minutes,
            steps,
            texts,
            seed,
            held_back,
        } => {
            let device = device(which)?;
            let corpus = read_tokens(&tokens)?;
            let settings = TrainSettings::default();
            let mut trainer = if checkpoint.join("state.txt").exists() {
                Trainer::load(&checkpoint, settings, &device)?
            } else {
                Trainer::new(DialogueShape::BASELINE, seed, settings, &device)
            };
            let shape = trainer.shape();
            println!(
                "Training {} weights on {} from step {}, on {} tokens.",
                shape.weights(),
                device_name(&device),
                trainer.steps(),
                corpus.len()
            );
            std::fs::create_dir_all(&checkpoint)
                .map_err(|error| format!("{}: {error}", checkpoint.display()))?;
            let mut log_file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(checkpoint.join("log.txt"))
                .map_err(|error| format!("{}: {error}", checkpoint.join("log.txt").display()))?;
            let plan = RunPlan {
                seed,
                texts,
                length: shape.positions,
                most_steps: steps,
                most_seconds: minutes.map(|minutes| minutes * 60.0),
                checkpoint_every: 500,
                log_every: 50,
                held_back,
            };
            let (kept, held) = engine_minds_nn::spike::split(&corpus, held_back);
            println!(
                "Training on {} tokens; the last {} are held back and measured at each checkpoint.",
                kept.len(),
                held.len()
            );
            let done = run(&mut trainer, &corpus, &plan, &checkpoint, &mut |line| {
                println!("{line}");
                // A log line that can't be written is no reason to stop a run.
                let _ = writeln!(log_file, "{line}");
            })?;
            println!(
                "Took {} steps over {} tokens in {:.0} s; the run is at step {}, its last loss {:.3}.",
                done.steps,
                done.tokens,
                done.seconds,
                trainer.steps(),
                done.last_loss
            );
            if let Some(loss) = done.held_back_loss {
                println!("Its loss on the held-back text is {loss:.3}.");
            }
            Ok(())
        }
        Command::Write {
            checkpoint,
            tokenizer,
            device: which,
            prompt,
            lines,
            tokens,
            temperature,
            seed,
        } => {
            let device = device(which)?;
            let text = std::fs::read_to_string(&tokenizer)
                .map_err(|error| format!("{}: {error}", tokenizer.display()))?;
            let tokenizer = Tokenizer::from_text(&text)?;
            let trainer = Trainer::load(&checkpoint, TrainSettings::default(), &device)?;
            let model = trainer.model();
            // The end of the prompt, if it is longer than leaves room for the line.
            let mut prefix = tokenizer.encode(&prompt);
            let room = model.positions().saturating_sub(tokens).max(1);
            if prefix.len() > room {
                prefix.drain(..prefix.len() - room);
            }
            println!(
                "From step {} of the run, at temperature {temperature}:",
                trainer.steps()
            );
            for line in 0..lines {
                let mut draws = Draws::new(seed, line as u64);
                let written = model.write(
                    &prefix,
                    tokens,
                    temperature,
                    || draws.next() as f32,
                    &device,
                );
                println!("{:>3}: {prompt}{}", line + 1, tokenizer.decode(&written));
            }
            Ok(())
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse(&args).and_then(execute) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn fetch_takes_a_manifest_and_a_folder() {
        assert_eq!(
            parse(&args(&["fetch", "corpus.json", "books"])),
            Ok(Command::Fetch {
                manifest: "corpus.json".into(),
                folder: "books".into()
            })
        );
        assert!(
            parse(&args(&["fetch", "corpus.json"]))
                .unwrap_err()
                .starts_with("usage:")
        );
    }

    #[test]
    fn train_needs_to_know_when_to_stop() {
        let error = parse(&args(&["train", "corpus.tokens", "run"])).unwrap_err();
        assert!(error.contains("--minutes"), "{error}");
        assert_eq!(
            parse(&args(&[
                "train",
                "corpus.tokens",
                "run",
                "--minutes",
                "30",
                "--device",
                "gpu"
            ])),
            Ok(Command::Train {
                tokens: "corpus.tokens".into(),
                checkpoint: "run".into(),
                device: Which::Gpu,
                minutes: Some(30.0),
                steps: None,
                texts: 64,
                seed: 1,
                held_back: 0.02,
            })
        );
    }

    /// A run holds back 2% of the corpus unless it says otherwise (the owner's choice for the
    /// spike, Nov 13), and never more than half.
    #[test]
    fn a_run_says_how_much_text_it_holds_back() {
        let held = |value: &str| {
            parse(&args(&[
                "train",
                "t",
                "run",
                "--steps",
                "5",
                "--held-back",
                value,
            ]))
        };
        assert!(
            matches!(held("0"), Ok(Command::Train { held_back, .. }) if held_back == 0.0),
            "{:?}",
            held("0")
        );
        assert!(
            matches!(held("0.1"), Ok(Command::Train { held_back, .. }) if held_back == 0.1),
            "{:?}",
            held("0.1")
        );
        for bad in ["0.9", "-0.1"] {
            let error = held(bad).unwrap_err();
            assert!(error.contains("--held-back"), "{error}");
        }
    }

    /// The spike trains through CUDA (`DECISIONS.md`, "Living Minds dialogue spike, step 16").
    #[test]
    fn a_run_can_ask_for_cuda() {
        let parsed = parse(&args(&[
            "train",
            "corpus.tokens",
            "run",
            "--steps",
            "5",
            "--device",
            "cuda",
        ]));
        assert!(
            matches!(
                parsed,
                Ok(Command::Train {
                    device: Which::Cuda,
                    ..
                })
            ),
            "{parsed:?}"
        );
    }

    #[test]
    fn write_has_its_defaults() {
        assert_eq!(
            parse(&args(&[
                "write",
                "run",
                "spike.bpe",
                "--prompt",
                "Good morrow, "
            ])),
            Ok(Command::Write {
                checkpoint: "run".into(),
                tokenizer: "spike.bpe".into(),
                device: Which::Cpu,
                prompt: "Good morrow, ".to_owned(),
                lines: 10,
                tokens: 24,
                temperature: 0.8,
                seed: 1,
            })
        );
    }

    #[test]
    fn a_flag_that_is_wrong_is_named() {
        let unknown = parse(&args(&["train", "t", "run", "--hours", "2"])).unwrap_err();
        assert!(unknown.contains("--hours"), "{unknown}");
        let bad = parse(&args(&["train", "t", "run", "--steps", "many"])).unwrap_err();
        assert!(bad.contains("--steps") && bad.contains("many"), "{bad}");
        let device = parse(&args(&[
            "train", "t", "run", "--steps", "5", "--device", "tpu",
        ]));
        assert!(device.unwrap_err().contains("cpu, gpu or cuda"));
        assert!(
            parse(&args(&["train", "t", "run", "--steps"]))
                .unwrap_err()
                .contains("takes a value")
        );
    }
}
