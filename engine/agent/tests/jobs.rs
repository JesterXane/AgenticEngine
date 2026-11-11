//! M15 wave 2, the job step: a recipe's variants as jobs for a runner (`DECISIONS.md`,
//! 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q17 and Q30, and "Track G, M15
//! recipes"). No test here touches the network: the recording runner stands in.

use engine_agent::bible::Bible;
use engine_agent::job::{
    Finished, MAX_VARIANTS, Output, Plan, Recording, RunError, fill, run_recipe, variant_seed,
};
use engine_agent::pipeline::Pipeline;
use engine_agent::recipe::Recipe;
use engine_core::json::{self, Json};
use engine_core::xxh3::xxh3_64_with_seed;

const MINIMAL: &str = include_str!("fixtures/minimal.toml");
const BOTTLE: &str = include_str!("fixtures/recipes/test-bottle.recipe.toml");
const LAMP: &str = include_str!("fixtures/recipes/test-lamp.recipe.toml");
const WORKFLOW: &str = include_str!("fixtures/recipes/templates/sprite.api.json");
const PIPELINE: &str = include_str!("fixtures/recipes/pipeline.toml");

/// The SHA-256 of the workflow fixture as committed, which the bottle recipe names.
const WORKFLOW_SHA: &str = "bb6d572870cfd8f12342d04c069f70f286830c9b505306c7d10296c16a545441";
const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn recipe(text: &str) -> Recipe {
    match Recipe::parse(text) {
        Ok(recipe) => recipe,
        Err(error) => panic!("{error}\n{text}"),
    }
}

/// `text` with its one line that starts with `start` replaced by `with`.
fn swap(text: &str, start: &str, with: &str) -> String {
    assert_eq!(
        text.lines().filter(|line| line.starts_with(start)).count(),
        1,
        "{start:?} must name one line"
    );
    text.lines()
        .map(|line| if line.starts_with(start) { with } else { line })
        .map(|line| format!("{line}\n"))
        .collect()
}

/// The bottle recipe with a reference image and its slot.
fn bottle_with_reference(sha256: &str) -> Recipe {
    recipe(&swap(
        &swap(
            BOTTLE,
            "height = 768",
            &format!("height = 768\nreference = \"{sha256}\""),
        ),
        "height = { node",
        "height = { node = \"5\", input = \"height\" }\nreference = { node = \"12\", input = \"image\" }",
    ))
}

/// What a test run is given, owned so a [`Plan`] can borrow it.
struct Setup {
    recipe: Recipe,
    bible: Bible,
    pipeline: Pipeline,
    workflow: Json,
}

impl Setup {
    fn new(recipe: Recipe) -> Setup {
        Setup {
            recipe,
            bible: Bible::parse(MINIMAL).unwrap(),
            pipeline: Pipeline::parse(PIPELINE).unwrap(),
            workflow: json::parse(WORKFLOW).unwrap(),
        }
    }

    fn plan(&self) -> Plan<'_> {
        Plan {
            recipe: &self.recipe,
            bible: &self.bible,
            pipeline: &self.pipeline,
            keepers: &[],
            workflow: &self.workflow,
            workflow_sha256: WORKFLOW_SHA,
            reference: None,
            first_variant: 0,
        }
    }
}

/// The workflow fixture as compact text, with the bottle recipe's values and this seed in its
/// slots. Written out by hand from the fixture, so the test doesn't use the code it checks.
fn filled_bottle(seed: u64, image: &str) -> String {
    [
        r#"{"3":{"class_type":"ExampleSampler","inputs":{"seed":"#,
        &seed.to_string(),
        r#","steps":20,"model":["4",0],"positive":["6",0],"negative":["7",0],"latent_image":["5",0]}},"#,
        r#""4":{"class_type":"ExampleCheckpoint","inputs":{"name":"placeholder.safetensors"}},"#,
        r#""5":{"class_type":"ExampleLatent","inputs":{"width":512,"height":768,"batch_size":1}},"#,
        r#""6":{"class_type":"ExampleTextEncode","inputs":{"text":"a squat glass bottle, side view, plain backdrop","clip":["4",1]}},"#,
        r#""7":{"class_type":"ExampleTextEncode","inputs":{"text":"lettering, watermark","clip":["4",1]}},"#,
        r#""12":{"class_type":"ExampleLoadImage","inputs":{"image":""#,
        image,
        r#""}}}"#,
    ]
    .concat()
}

// ---------------------------------------------------------------------------------------------
// Seeds
// ---------------------------------------------------------------------------------------------

#[test]
fn a_variants_seed_comes_from_the_recipes_id_and_seed() {
    let bottle = recipe(BOTTLE);
    for variant in [0, 1, 2, 19] {
        assert_eq!(
            variant_seed(&bottle, variant),
            xxh3_64_with_seed(b"test-bottle", 7 + u64::from(variant))
        );
    }
    assert_eq!(variant_seed(&bottle, 3), variant_seed(&bottle, 3));
    assert_ne!(variant_seed(&bottle, 0), variant_seed(&bottle, 1));

    let renamed = recipe(&swap(BOTTLE, "id =", "id = \"test-flask\""));
    assert_ne!(variant_seed(&renamed, 0), variant_seed(&bottle, 0));

    // Variant 1 of seed 7 and variant 0 of seed 8 ask for the same seed: the sum is what counts.
    let reseeded = recipe(&swap(BOTTLE, "seed = 7", "seed = 8"));
    assert_eq!(variant_seed(&reseeded, 0), variant_seed(&bottle, 1));
}

#[test]
fn the_largest_recipe_seed_wraps_instead_of_overflowing() {
    // The largest seed a file can hold: the format's integers are 64-bit and signed.
    const LAST: u64 = 9_223_372_036_854_775_807;
    let last = recipe(&swap(BOTTLE, "seed = 7", "seed = 9223372036854775807"));
    assert_eq!(last.seed, LAST);
    assert_eq!(
        variant_seed(&last, 5),
        xxh3_64_with_seed(b"test-bottle", LAST + 5)
    );
}

// ---------------------------------------------------------------------------------------------
// Filling the workflow
// ---------------------------------------------------------------------------------------------

#[test]
fn a_filled_workflow_is_the_template_with_its_slots_set_byte_for_byte() {
    let bottle = recipe(BOTTLE);
    let template = json::parse(WORKFLOW).unwrap();
    let filled = fill(&bottle, &template, 18446744073709551615, None).unwrap();
    assert_eq!(
        filled.to_text(),
        filled_bottle(u64::MAX, "placeholder.png"),
        "the largest seed is written in full, and the unmapped image input is left alone"
    );
    assert_eq!(
        template,
        json::parse(WORKFLOW).unwrap(),
        "the template isn't changed"
    );
    assert_eq!(
        fill(&bottle, &template, 0, None).unwrap().to_text(),
        filled_bottle(0, "placeholder.png")
    );
}

#[test]
fn a_reference_goes_in_under_the_runners_name_for_it() {
    let bottle = bottle_with_reference(SHA_A);
    let template = json::parse(WORKFLOW).unwrap();
    let filled = fill(&bottle, &template, 5, Some("uploaded/a.png")).unwrap();
    assert_eq!(filled.to_text(), filled_bottle(5, "uploaded/a.png"));
    assert_eq!(
        fill(&bottle, &template, 5, None),
        Err(vec![
            "the recipe `test-bottle` names a reference image, but none was given to fill its slot"
                .to_owned()
        ])
    );
}

#[test]
fn a_workflow_is_not_filled_when_a_slot_misses_it() {
    let moved = recipe(&swap(
        BOTTLE,
        "seed = { node",
        "seed = { node = \"30\", input = \"seed\" }",
    ));
    assert_eq!(
        fill(&moved, &json::parse(WORKFLOW).unwrap(), 1, None),
        Err(vec![
            "the `seed` slot names node \"30\", which the workflow doesn't have".to_owned()
        ])
    );
}

#[test]
fn a_code_recipe_has_no_workflow_to_fill() {
    assert_eq!(
        fill(&recipe(LAMP), &json::parse(WORKFLOW).unwrap(), 1, None),
        Err(vec![
            "the recipe `test-lamp` is drawn in code, so it has no workflow to fill".to_owned()
        ])
    );
}

// ---------------------------------------------------------------------------------------------
// Running a recipe
// ---------------------------------------------------------------------------------------------

#[test]
fn variants_are_made_in_order_until_the_budget_is_spent() {
    let setup = Setup::new(recipe(BOTTLE));
    let mut runner = Recording::new();
    // The class's budget is 60 seconds: jobs start at 0, 25 and 50 seconds spent.
    runner.seconds_per_job = 25.0;
    let run = run_recipe(&mut runner, &setup.plan()).unwrap();

    assert_eq!(run.budget, 60);
    assert_eq!(run.spent, 75.0);
    assert_eq!(run.error, None);
    assert_eq!(run.runner, "recording runner");
    assert_eq!(runner.described, 1);
    assert!(runner.uploads.is_empty());

    let numbers: Vec<u32> = run.variants.iter().map(|v| v.number).collect();
    assert_eq!(numbers, [0, 1, 2]);
    assert_eq!(runner.jobs.len(), 3);
    for (variant, job) in run.variants.iter().zip(&runner.jobs) {
        let seed = variant_seed(&setup.recipe, variant.number);
        assert_eq!(
            (job.recipe.as_str(), job.variant, job.seed),
            ("test-bottle", variant.number, seed)
        );
        assert_eq!(
            job.workflow.to_text(),
            filled_bottle(seed, "placeholder.png")
        );
        assert_eq!(variant.seed, seed);
        assert_eq!(
            variant.workflow, job.workflow,
            "the variant keeps what was sent"
        );
        assert_eq!(variant.gpu_seconds, 25.0);
        assert_eq!(
            variant.outputs,
            [Output {
                name: format!("test-bottle-{}.png", variant.number),
                bytes: seed.to_le_bytes().to_vec(),
            }]
        );
    }
}

#[test]
fn one_variant_is_always_made_and_a_run_stops_once_the_budget_is_met() {
    let cases: [(f64, u32); 5] = [(60.0, 1), (59.5, 2), (500.0, 1), (30.0, 2), (20.0, 3)];
    for (seconds, jobs) in cases {
        let setup = Setup::new(recipe(BOTTLE));
        let mut runner = Recording::new();
        runner.seconds_per_job = seconds;
        let run = run_recipe(&mut runner, &setup.plan()).unwrap();
        assert_eq!(run.variants.len(), jobs as usize, "{seconds} seconds a job");
        assert_eq!(run.spent, seconds * f64::from(jobs));
    }
}

#[test]
fn a_rerun_carries_on_from_the_number_it_is_given() {
    // Variants 0 to 6 already wait for a pick, so this run starts at 7 (`DECISIONS.md`,
    // 2026-11-10, "Track G, M15 the model test's setup, picks and pushing": a rerun adds
    // variants after the existing ones, with the numbering carrying on).
    let setup = Setup::new(recipe(BOTTLE));
    let mut runner = Recording::new();
    runner.seconds_per_job = 25.0;
    let plan = Plan {
        first_variant: 7,
        ..setup.plan()
    };
    let run = run_recipe(&mut runner, &plan).unwrap();

    let numbers: Vec<u32> = run.variants.iter().map(|v| v.number).collect();
    assert_eq!(numbers, [7, 8, 9], "the budget is this run's own");
    assert_eq!(run.spent, 75.0);
    for (variant, job) in run.variants.iter().zip(&runner.jobs) {
        assert_eq!(job.variant, variant.number);
        assert_eq!(variant.seed, variant_seed(&setup.recipe, variant.number));
        assert_eq!(
            job.seed, variant.seed,
            "a variant's seed follows its number"
        );
        assert_eq!(
            variant.outputs[0].name,
            format!("test-bottle-{}.png", variant.number)
        );
    }

    // The first variant of a run is always made, whatever its number.
    let mut slow = Recording::new();
    slow.seconds_per_job = 500.0;
    let run = run_recipe(&mut slow, &plan).unwrap();
    assert_eq!(run.variants.len(), 1);
    assert_eq!(run.variants[0].number, 7);
}

#[test]
fn a_run_near_the_last_number_stops_at_it() {
    let setup = Setup::new(recipe(BOTTLE));
    let mut runner = Recording::new();
    runner.seconds_per_job = 0.0;
    let plan = Plan {
        first_variant: u32::MAX - 2,
        ..setup.plan()
    };
    let run = run_recipe(&mut runner, &plan).unwrap();
    let numbers: Vec<u32> = run.variants.iter().map(|v| v.number).collect();
    assert_eq!(numbers, [u32::MAX - 2, u32::MAX - 1, u32::MAX]);
}

#[test]
fn a_recipes_own_budget_replaces_its_classs() {
    let own = recipe(&swap(BOTTLE, "seed = 7", "seed = 7\ngpu_seconds = 10"));
    let setup = Setup::new(own);
    let mut runner = Recording::new();
    runner.seconds_per_job = 4.0;
    let run = run_recipe(&mut runner, &setup.plan()).unwrap();
    assert_eq!(run.budget, 10);
    assert_eq!(
        run.variants.len(),
        3,
        "jobs start at 0, 4 and 8 seconds spent"
    );
}

#[test]
fn a_runner_that_reports_no_time_is_capped() {
    let setup = Setup::new(recipe(BOTTLE));
    let mut runner = Recording::new();
    runner.seconds_per_job = 0.0;
    let run = run_recipe(&mut runner, &setup.plan()).unwrap();
    assert_eq!(MAX_VARIANTS, 256);
    assert_eq!(run.variants.len(), 256);
    assert_eq!(run.variants.last().unwrap().number, 255);
    assert_eq!(run.error, None);
}

#[test]
fn a_reference_is_given_to_the_runner_once_before_the_jobs() {
    let mut setup = Setup::new(bottle_with_reference(SHA_B));
    setup.pipeline = Pipeline::parse("format = 1\n[gpu_seconds]\nprop = 2\n").unwrap();
    let image = [1u8, 2, 3];
    let keepers = [SHA_B];
    let plan = Plan {
        keepers: &keepers,
        reference: Some((SHA_B, &image[..])),
        ..setup.plan()
    };
    let mut runner = Recording::new();
    let run = run_recipe(&mut runner, &plan).unwrap();

    assert_eq!(runner.uploads, [(format!("{SHA_B}.png"), image.to_vec())]);
    assert_eq!(run.variants.len(), 2);
    let name = Recording::uploaded_name(&format!("{SHA_B}.png"));
    for job in &runner.jobs {
        assert_eq!(job.workflow.to_text(), filled_bottle(job.seed, &name));
    }
}

#[test]
fn a_job_that_fails_ends_the_run_and_keeps_what_was_made() {
    let setup = Setup::new(recipe(BOTTLE));
    let mut runner = Recording::new();
    runner.seconds_per_job = 1.0;
    let first = Finished {
        outputs: vec![Output {
            name: "a.png".to_owned(),
            bytes: vec![9],
        }],
        gpu_seconds: 2.5,
    };
    runner.reply(Ok(first.clone()));
    runner.reply(Err(RunError::Failed("out of memory".to_owned())));
    let run = run_recipe(&mut runner, &setup.plan()).unwrap();

    assert_eq!(runner.jobs.len(), 2, "no job follows the failed one");
    assert_eq!(run.variants.len(), 1);
    assert_eq!(run.variants[0].outputs, first.outputs);
    assert_eq!(run.spent, 2.5);
    assert_eq!(
        run.error,
        Some(RunError::Failed("out of memory".to_owned()))
    );
    assert_eq!(
        run.error.unwrap().to_string(),
        "the job failed: out of memory"
    );
}

#[test]
fn a_job_that_makes_no_file_ends_the_run() {
    let setup = Setup::new(recipe(BOTTLE));
    let mut runner = Recording::new();
    runner.reply(Ok(Finished {
        outputs: Vec::new(),
        gpu_seconds: 3.0,
    }));
    let run = run_recipe(&mut runner, &setup.plan()).unwrap();
    assert!(run.variants.is_empty());
    assert_eq!(run.spent, 0.0);
    assert_eq!(run.error, Some(RunError::NoOutputs));
    assert_eq!(runner.jobs.len(), 1);
}

#[test]
fn run_errors_say_what_happened() {
    assert_eq!(
        RunError::Transport("connection refused".to_owned()).to_string(),
        "the runner couldn't be reached: connection refused"
    );
    assert_eq!(
        RunError::Refused("node 2 needs `images`".to_owned()).to_string(),
        "the runner refused the job: node 2 needs `images`"
    );
    assert_eq!(
        RunError::NoOutputs.to_string(),
        "the job finished without making a file"
    );
}

// ---------------------------------------------------------------------------------------------
// What stops a run before the runner is called
// ---------------------------------------------------------------------------------------------

/// The problems a plan is refused with, after checking the runner was never called.
fn refused(setup: &Setup, plan: &Plan<'_>) -> Vec<String> {
    assert!(!plan.problems().is_empty(), "{:?}", setup.recipe.id);
    let mut runner = Recording::new();
    let problems = run_recipe(&mut runner, plan).unwrap_err();
    assert_eq!(runner.described, 0);
    assert!(runner.uploads.is_empty());
    assert!(runner.jobs.is_empty());
    assert_eq!(problems, plan.problems());
    problems
}

#[test]
fn the_fixture_plan_has_no_problems() {
    let setup = Setup::new(recipe(BOTTLE));
    assert_eq!(setup.plan().problems(), [] as [String; 0]);
}

#[test]
fn a_failing_text_check_stops_the_job_before_it_is_sent() {
    let mut setup = Setup::new(recipe(&swap(
        BOTTLE,
        "negative = \"",
        "negative = \"otherword\"",
    )));
    // The minimal bible, plus one approved rule: only approved rules stop a job.
    setup.bible = Bible::parse(&format!(
        "{MINIMAL}\n[[subjects.rule]]\nid = \"no-other-term\"\napplies_to = [\"prompt\"]\nforbid = [\"otherword\"]\nsource = \"A test term, not a real rule.\"\nstatus = \"approved\"\ndecided = \"2026-11-20\"\ndecision = \"A test decision\"\n"
    ))
    .unwrap();
    assert_eq!(
        refused(&setup, &setup.plan()),
        ["the prompt uses the forbidden term \"otherword\""]
    );

    // The minimal bible's own rule is only proposed, so its word reports and the job runs.
    let mut proposed = Setup::new(recipe(&swap(
        BOTTLE,
        "negative = \"",
        "negative = \"forbiddenword\"",
    )));
    proposed.pipeline = Pipeline::parse("format = 1\n[gpu_seconds]\nprop = 1\n").unwrap();
    assert!(
        !proposed
            .recipe
            .check_text(&proposed.bible)
            .findings
            .is_empty()
    );
    let run = run_recipe(&mut Recording::new(), &proposed.plan()).unwrap();
    assert_eq!(run.variants.len(), 1);
}

#[test]
fn a_changed_workflow_file_stops_the_job() {
    let setup = Setup::new(recipe(BOTTLE));
    let plan = Plan {
        workflow_sha256: SHA_A,
        ..setup.plan()
    };
    assert_eq!(
        refused(&setup, &plan),
        [format!(
            "the workflow `templates/sprite.api.json` has the SHA-256 {SHA_A}, but the recipe names {WORKFLOW_SHA}"
        )]
    );
}

#[test]
fn a_slot_that_misses_the_workflow_stops_the_job() {
    let setup = Setup::new(recipe(&swap(
        BOTTLE,
        "seed = { node",
        "seed = { node = \"30\", input = \"seed\" }",
    )));
    assert_eq!(
        refused(&setup, &setup.plan()),
        ["the `seed` slot names node \"30\", which the workflow doesn't have"]
    );
}

#[test]
fn a_recipe_with_no_budget_stops_the_job() {
    let mut setup = Setup::new(recipe(BOTTLE));
    setup.pipeline = Pipeline::parse("format = 1\n").unwrap();
    let problems = refused(&setup, &setup.plan());
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("the recipe `test-bottle` has no GPU-time budget"),
        "{problems:?}"
    );
}

#[test]
fn a_code_recipe_is_not_a_model_job() {
    let setup = Setup::new(recipe(LAMP));
    assert_eq!(
        refused(&setup, &setup.plan()),
        ["the recipe `test-lamp` is drawn in code, so a model runner has nothing to run"]
    );
}

#[test]
fn a_reference_must_be_given_allowed_and_the_one_named() {
    let setup = Setup::new(bottle_with_reference(SHA_B));
    let image = [1u8, 2, 3];
    let keepers = [SHA_B];

    // Named and kept, but no image given.
    let missing = Plan {
        keepers: &keepers,
        ..setup.plan()
    };
    assert_eq!(
        refused(&setup, &missing),
        [format!(
            "the recipe names the reference {SHA_B}, but no image was given for it"
        )]
    );

    // Given, but not an exemplar or a kept asset.
    let not_kept = Plan {
        reference: Some((SHA_B, &image[..])),
        ..setup.plan()
    };
    assert_eq!(
        refused(&setup, &not_kept),
        [format!(
            "the reference {SHA_B} is neither one of the bible's exemplars nor an asset the owner kept"
        )]
    );

    // Kept, but the image given is another one.
    let other = Plan {
        keepers: &keepers,
        reference: Some((SHA_A, &image[..])),
        ..setup.plan()
    };
    assert_eq!(
        refused(&setup, &other),
        [format!(
            "the reference image has the SHA-256 {SHA_A}, but the recipe names {SHA_B}"
        )]
    );

    // An image given to a recipe that names none.
    let plain = Setup::new(recipe(BOTTLE));
    let extra = Plan {
        reference: Some((SHA_A, &image[..])),
        ..plain.plan()
    };
    assert_eq!(
        refused(&plain, &extra),
        ["a reference image was given, but the recipe names none"]
    );
}

#[test]
fn every_problem_is_reported_together() {
    let mut setup = Setup::new(recipe(&swap(
        &swap(BOTTLE, "class =", "class = \"creature\""),
        "seed = { node",
        "seed = { node = \"30\", input = \"seed\" }",
    )));
    setup.pipeline = Pipeline::parse("format = 1\n").unwrap();
    let plan = Plan {
        workflow_sha256: SHA_A,
        ..setup.plan()
    };
    let problems = refused(&setup, &plan);
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert_eq!(problems[0], "the bible has no asset class `creature`");
    assert!(problems[1].starts_with("the workflow `templates/sprite.api.json` has the SHA-256"));
    assert_eq!(
        problems[2],
        "the `seed` slot names node \"30\", which the workflow doesn't have"
    );
    assert!(problems[3].starts_with("the recipe `test-bottle` has no GPU-time budget"));
}

#[test]
fn a_sounds_length_goes_into_its_slot_in_seconds() {
    let chime = recipe(include_str!("fixtures/recipes/test-chime.recipe.toml"));
    let template = json::parse(include_str!("fixtures/recipes/templates/sound.api.json")).unwrap();
    let filled = fill(&chime, &template, 9, None).unwrap();
    let input = |node: &str, name: &str| {
        filled
            .get(node)
            .and_then(|n| n.get("inputs"))
            .and_then(|i| i.get(name))
            .cloned()
            .unwrap()
    };
    assert_eq!(input("11", "seconds").to_text(), "1.5");
    assert_eq!(input("3", "seed").to_text(), "9");
    assert_eq!(
        input("6", "text").as_str(),
        Some("a small bell struck once, dry, close")
    );
    assert_eq!(input("7", "text").as_str(), Some("music, voices"));
    // Whole seconds are written whole.
    let whole = recipe(&swap(
        include_str!("fixtures/recipes/test-chime.recipe.toml"),
        "seconds = 1.5",
        "seconds = 3",
    ));
    let filled = fill(&whole, &template, 9, None).unwrap();
    let seconds = filled
        .get("11")
        .and_then(|n| n.get("inputs"))
        .and_then(|i| i.get("seconds"))
        .unwrap();
    assert_eq!(seconds.to_text(), "3");
}
