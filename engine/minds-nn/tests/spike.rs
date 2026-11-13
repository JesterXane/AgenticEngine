//! Living Minds Phase 0 step 16: the dialogue spike's pipeline, from a folder of fetched books to
//! a training run. Built only with `--features train`. Two made-up books stand in for the
//! corpus, and a model of a few thousand weights for the 20M baseline.

use std::path::PathBuf;
use std::sync::Mutex;

use engine_minds_nn::corpus::Manifest;
use engine_minds_nn::cpu;
use engine_minds_nn::dialogue::DialogueShape;
use engine_minds_nn::spike::{
    Draws, RunPlan, build_tokenizer, encode_corpus, fetch_plan, read_tokens, record, run, settle,
    verify, write_tokens,
};
use engine_minds_nn::tokenizer::{END, Token, VOCABULARY};
use engine_minds_nn::train::{TrainSettings, Trainer};

const MANIFEST: &str = r#"{
    "source": "made up for a test",
    "mirror": "rsync.example.org::books",
    "path": "{number}/pg{number}.txt",
    "books": [
        { "number": 1, "title": "The Miller", "author": "", "spelling": "modernised", "notes": "", "bytes": null, "sha256": null },
        { "number": 2, "title": "The Baker", "author": "", "spelling": "modernised", "notes": "", "bytes": null, "sha256": null }
    ]
}"#;

/// A book as Project Gutenberg wraps one.
fn wrapped(body: &str) -> String {
    format!(
        "The Project Gutenberg eBook\n\n*** START OF THE PROJECT GUTENBERG EBOOK X ***\n\n{body}\n\n*** END OF THE PROJECT GUTENBERG EBOOK X ***\n\nUpdated editions will replace the previous one.\n"
    )
}

fn miller() -> String {
    "The miller went to the mill and the mill was shut. ".repeat(30)
}

fn baker() -> String {
    "The baker baked the bread and the bread was good. ".repeat(30)
}

/// A new, empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "living-minds-spike-test-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A folder holding both books, as a fetch would leave it.
fn fetched(name: &str) -> (Manifest, PathBuf) {
    let folder = scratch(name);
    std::fs::write(folder.join("pg1.txt"), wrapped(&miller())).unwrap();
    std::fs::write(folder.join("pg2.txt"), wrapped(&baker())).unwrap();
    (Manifest::parse(MANIFEST).unwrap(), folder)
}

// --- fetching ---

/// A book not yet in the folder is fetched with rsync from the mirror; one already there is
/// left alone.
#[test]
fn only_missing_books_are_fetched() {
    let folder = scratch("plan");
    let manifest = Manifest::parse(MANIFEST).unwrap();
    let plan = fetch_plan(&manifest, &folder);
    assert_eq!(plan.len(), 2);
    assert_eq!(plan[0].book, 1);
    assert_eq!(plan[0].program, "rsync");
    let last_two = &plan[0].arguments[plan[0].arguments.len() - 2..];
    assert_eq!(last_two[0], "rsync.example.org::books/1/pg1.txt");
    assert!(last_two[1].ends_with("pg1.txt"), "{}", last_two[1]);
    assert!(
        plan.iter()
            .all(|fetch| !fetch.arguments.iter().any(|a| a.contains("gutenberg.org"))),
        "never the website"
    );

    std::fs::write(folder.join("pg1.txt"), "already here").unwrap();
    let plan = fetch_plan(&manifest, &folder);
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].book, 2);
}

#[test]
fn recording_fills_in_each_books_size_and_checksum() {
    let (mut manifest, folder) = fetched("record");
    record(&mut manifest, &folder).unwrap();
    for book in &manifest.books {
        assert!(book.sha256.is_some() && book.bytes.is_some());
    }
    assert_eq!(
        manifest.books[0].bytes,
        Some(wrapped(&miller()).len() as u64)
    );
    assert_eq!(verify(&manifest, &folder), Ok(()));
}

#[test]
fn a_changed_or_missing_book_fails_the_check_and_every_one_is_named() {
    let (mut manifest, folder) = fetched("verify");
    record(&mut manifest, &folder).unwrap();
    std::fs::write(folder.join("pg1.txt"), "something else").unwrap();
    std::fs::remove_file(folder.join("pg2.txt")).unwrap();
    let problems = verify(&manifest, &folder).unwrap_err();
    assert_eq!(problems.len(), 2, "{problems:#?}");
    assert!(problems[0].contains("book 1"), "{}", problems[0]);
    assert!(
        problems[1].contains("book 2") && problems[1].contains("pg2.txt"),
        "{}",
        problems[1]
    );
}

#[test]
fn a_book_that_is_not_there_cannot_be_recorded() {
    let (mut manifest, folder) = fetched("record-missing");
    std::fs::remove_file(folder.join("pg2.txt")).unwrap();
    let problems = record(&mut manifest, &folder).unwrap_err();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("pg2.txt"), "{}", problems[0]);
}

// --- the tokenizer and the tokens ---

/// The tokenizer learns from the books' own text, not from Project Gutenberg's wrapping.
#[test]
fn the_tokenizer_learns_from_the_books_and_not_their_wrapping() {
    let (manifest, folder) = fetched("tokenizer");
    let tokenizer = build_tokenizer(&manifest, &folder, 400).unwrap();
    assert!(tokenizer.len() > 257 && tokenizer.len() <= 400);
    let learned: Vec<String> = (257..tokenizer.len() as Token)
        .map(|token| String::from_utf8_lossy(tokenizer.bytes_of(token).unwrap()).into_owned())
        .collect();
    assert!(learned.iter().any(|word| word == " mill"), "{learned:?}");
    assert!(learned.iter().any(|word| word == " bread"), "{learned:?}");
    assert!(
        !learned.iter().any(|word| word.contains("Gutenberg")),
        "{learned:?}"
    );
}

/// The corpus as tokens is each book's text, with the end token after each.
#[test]
fn the_corpus_is_each_books_text_with_an_end_after_it() {
    let (manifest, folder) = fetched("encode");
    let tokenizer = build_tokenizer(&manifest, &folder, 400).unwrap();
    let tokens = encode_corpus(&manifest, &folder, &tokenizer).unwrap();
    assert_eq!(tokens.iter().filter(|&&token| token == END).count(), 2);
    assert_eq!(*tokens.last().unwrap(), END);
    let first_end = tokens.iter().position(|&token| token == END).unwrap();
    assert_eq!(tokenizer.decode(&tokens[..first_end]), miller().trim());
    assert_eq!(tokenizer.decode(&tokens[first_end + 1..]), baker().trim());
}

#[test]
fn tokens_save_to_a_file_and_load_the_same() {
    let folder = scratch("tokens");
    let file = folder.join("corpus.tokens");
    let tokens: Vec<Token> = vec![0, 1, 255, 256, 257, 8_191, 8_447];
    write_tokens(&file, &tokens).unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().len(),
        14,
        "two bytes a token"
    );
    assert_eq!(read_tokens(&file).unwrap(), tokens);

    std::fs::write(&file, [1, 2, 3]).unwrap();
    assert!(read_tokens(&file).unwrap_err().contains("odd"));
    assert!(read_tokens(&folder.join("nothing.tokens")).is_err());
}

// --- draws ---

/// The windows a step trains on come from the run's seed and the step's number, so a run that
/// is stopped and started again cuts the same windows it would have.
#[test]
fn a_steps_draws_depend_only_on_the_seed_and_the_step() {
    let mut first = Draws::new(7, 100);
    let a: Vec<f64> = (0..5).map(|_| first.next()).collect();
    let mut again = Draws::new(7, 100);
    let b: Vec<f64> = (0..5).map(|_| again.next()).collect();
    assert_eq!(a, b);
    assert!(a.iter().all(|draw| (0.0..1.0).contains(draw)));
    assert_ne!(
        a,
        (0..5)
            .map(|_| Draws::new(7, 101).next())
            .collect::<Vec<_>>()
    );
    let mut other_seed = Draws::new(8, 100);
    assert_ne!(a[0], other_seed.next());
    // Spread out, not bunched: over many draws the mean is near a half.
    let mut many = Draws::new(1, 0);
    let mean = (0..10_000).map(|_| many.next()).sum::<f64>() / 10_000.0;
    assert!((mean - 0.5).abs() < 0.02, "{mean}");
}

/// Each step cuts its own windows. The first real run (Nov 13) showed they didn't: a step's
/// draws were the step before's moved along by one, so 63 of a step's 64 windows had just been
/// trained on, and the loss fell to 0.6 on text the model could not write a line of.
#[test]
fn no_two_steps_share_a_draw() {
    for seed in [0, 1, 7, u64::MAX] {
        let mut seen = std::collections::HashSet::new();
        for step in 0..200 {
            let mut draws = Draws::new(seed, step);
            for _ in 0..64 {
                let draw = draws.next();
                assert!(
                    seen.insert(draw.to_bits()),
                    "seed {seed}: step {step} drew {draw} again"
                );
            }
        }
    }
}

/// A run is not a step of another seed's run moved along either.
#[test]
fn no_two_seeds_share_a_draw() {
    let mut seen = std::collections::HashSet::new();
    for seed in 0..50 {
        for step in 0..20 {
            let mut draws = Draws::new(seed, step);
            for _ in 0..64 {
                assert!(
                    seen.insert(draws.next().to_bits()),
                    "seed {seed} step {step}"
                );
            }
        }
    }
}

// --- a run ---

const TINY: DialogueShape = DialogueShape {
    vocabulary: VOCABULARY,
    positions: 16,
    layers: 1,
    width: 16,
    heads: 2,
    feed_forward: 32,
};

static BUILDING: Mutex<()> = Mutex::new(());

fn trainer() -> Trainer {
    let _alone = BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Trainer::new(
        TINY,
        7,
        TrainSettings {
            learning_rate: 3.0e-3,
            warmup_steps: 0,
            weight_decay: 0.0,
            clip: 1.0,
        },
        &cpu(),
    )
}

fn plan(steps: u64) -> RunPlan {
    RunPlan {
        seed: 7,
        texts: 4,
        length: 12,
        most_steps: Some(steps),
        most_seconds: None,
        checkpoint_every: 4,
        log_every: 2,
    }
}

fn corpus() -> Vec<Token> {
    (0..600).map(|at| [97, 98, 99][at % 3]).collect()
}

/// A run takes the steps asked, logs as it goes and leaves a checkpoint behind.
#[test]
fn a_run_takes_its_steps_logs_them_and_leaves_a_checkpoint() {
    let folder = scratch("run");
    let mut trainer = trainer();
    let mut log = Vec::new();
    let done = run(&mut trainer, &corpus(), &plan(10), &folder, &mut |line| {
        log.push(line.to_owned())
    })
    .unwrap();
    assert_eq!(done.steps, 10);
    assert_eq!(trainer.steps(), 10);
    assert_eq!(done.tokens, 10 * 4 * 12, "a token for each position read");
    assert!(done.last_loss.is_finite() && done.seconds >= 0.0);
    assert!(
        folder.join("state.txt").exists(),
        "the checkpoint at the end"
    );
    // A line every two steps, each with the step, the loss, the rate and the speed.
    assert_eq!(log.len(), 5, "{log:#?}");
    assert!(log[0].starts_with("step 2 "), "{}", log[0]);
    for line in &log {
        for part in ["loss ", "rate ", "tokens/s "] {
            assert!(line.contains(part), "{line}");
        }
    }
}

/// A run stopped and started again takes the same steps as one that never stopped.
#[test]
fn a_run_resumed_from_its_checkpoint_matches_one_that_never_stopped() {
    let (straight, halves) = (scratch("straight"), scratch("halves"));
    let corpus = corpus();
    let mut quiet = |_: &str| {};

    let mut whole = trainer();
    run(&mut whole, &corpus, &plan(8), &straight, &mut quiet).unwrap();

    let mut first = trainer();
    run(&mut first, &corpus, &plan(4), &halves, &mut quiet).unwrap();
    let settings = TrainSettings {
        learning_rate: 3.0e-3,
        warmup_steps: 0,
        weight_decay: 0.0,
        clip: 1.0,
    };
    let mut second = Trainer::load(&halves, settings, &cpu()).unwrap();
    assert_eq!(second.steps(), 4);
    // `most_steps` is the run's total, so this goes on to step 8.
    run(&mut second, &corpus, &plan(8), &halves, &mut quiet).unwrap();
    assert_eq!(second.steps(), 8);

    let held_back: Vec<Token> = corpus[..4 * 13].to_vec();
    let (a, b) = (whole.loss(&held_back, 4), second.loss(&held_back, 4));
    assert!((a - b).abs() < 1.0e-3, "{a} against {b}");
}

/// A run with a time limit stops when the time is up, however many steps that was.
#[test]
fn a_run_stops_when_its_time_is_up() {
    let folder = scratch("timed");
    let mut trainer = trainer();
    let timed = RunPlan {
        most_steps: None,
        most_seconds: Some(0.0),
        ..plan(0)
    };
    let done = run(&mut trainer, &corpus(), &timed, &folder, &mut |_| {}).unwrap();
    assert_eq!(done.steps, 0, "no time, no steps");
    assert!(
        folder.join("state.txt").exists(),
        "and still a checkpoint to resume from"
    );
}

#[test]
fn a_run_with_no_limit_at_all_is_refused() {
    let folder = scratch("endless");
    let endless = RunPlan {
        most_steps: None,
        most_seconds: None,
        ..plan(0)
    };
    let error = run(&mut trainer(), &corpus(), &endless, &folder, &mut |_| {}).unwrap_err();
    assert!(error.contains("limit"), "{error}");
}

// --- after a fetch ---

/// After a fetch, a book with a checksum is checked against it and one without gets one, so a
/// later fetch of more books doesn't quietly accept a changed one.
#[test]
fn settling_checks_recorded_books_and_records_new_ones() {
    let (mut manifest, folder) = fetched("settle");
    // Only the first book is recorded so far.
    let file = std::fs::read(folder.join("pg1.txt")).unwrap();
    manifest.books[0].record(&file);
    let first = manifest.books[0].sha256.clone();

    assert_eq!(settle(&mut manifest, &folder), Ok(1), "one newly recorded");
    assert_eq!(manifest.books[0].sha256, first);
    assert!(manifest.books[1].sha256.is_some());
    assert_eq!(
        settle(&mut manifest, &folder),
        Ok(0),
        "nothing new the second time"
    );

    std::fs::write(folder.join("pg1.txt"), "changed").unwrap();
    let problems = settle(&mut manifest, &folder).unwrap_err();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("book 1"), "{}", problems[0]);
    assert_eq!(
        manifest.books[0].sha256, first,
        "a changed book's record is kept"
    );
}
