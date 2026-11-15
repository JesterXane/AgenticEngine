//! M15 wave 2, the provenance step: one append-only log per asset (`DECISIONS.md`, 2026-11-10,
//! "Track G wave 2, M15 the asset pipeline", Q34 and Q35, and "Track G, M15 provenance layout,
//! and the model test's look and size", where the owner accepted the layout as drawn).

use engine_agent::bible::{Bible, Date};
use engine_agent::provenance::{
    Actor, Generated, Log, Weights, WeightsList, append, file_name, header, model_files,
};
use engine_agent::recipe::Recipe;
use engine_core::json;

const MINIMAL: &str = include_str!("fixtures/minimal.toml");
const BOTTLE: &str = include_str!("fixtures/recipes/test-bottle.recipe.toml");
const LAMP: &str = include_str!("fixtures/recipes/test-lamp.recipe.toml");
const WORKFLOW: &str = include_str!("fixtures/recipes/templates/sprite.api.json");

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const WORKFLOW_SHA: &str = "bb6d572870cfd8f12342d04c069f70f286830c9b505306c7d10296c16a545441";

const WEIGHTS: &str = "format = 1\n\n\
    [[weights]]\nfile = \"checkpoints/placeholder.safetensors\"\nsha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\n\
    licence = \"Apache-2.0\"\nlicence_read = \"2026-11-10\"\nsource = \"https://example.com/placeholder\"\n\n\
    [[weights]]\nfile = \"vae/other.safetensors\"\nsha256 = \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"\n\
    licence = \"A Test Licence (2024-07-05)\"\nlicence_read = \"2026-11-09\"\nsource = \"https://example.com/other\"\n";

fn bottle() -> Recipe {
    Recipe::parse(BOTTLE).unwrap()
}

fn bible() -> Bible {
    Bible::parse(MINIMAL).unwrap()
}

fn date(text: &str) -> Date {
    Date::parse(text).unwrap()
}

fn weights() -> WeightsList {
    match WeightsList::parse(WEIGHTS) {
        Ok(list) => list,
        Err(error) => panic!("{error}"),
    }
}

/// A `generated` event for variant `variant` of the bottle, with the first weights entry.
fn generated(list: &WeightsList, variant: u32, negative: Option<&str>) -> String {
    let used: Vec<&Weights> = list.all().iter().take(1).collect();
    Generated {
        date: date("2026-11-10"),
        variant,
        file: &format!("v{variant:03}.png"),
        sha256: SHA_B,
        seed: 12809555912427014150,
        gpu_seconds: 20.766,
        runner: "A \"test\" runner",
        workflow_sha256: WORKFLOW_SHA,
        prompt: "a squat glass bottle, side view, plain backdrop",
        negative,
        reference: None,
        weights: &used,
        width: 512,
        height: 768,
        bits: 8,
        color: "rgba",
    }
    .event()
}

fn refusal(text: &str) -> (usize, String) {
    match Log::parse(text) {
        Ok(log) => panic!("read as {log:?}"),
        Err(error) => (error.line, error.message),
    }
}

// ---------------------------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------------------------

#[test]
fn a_log_is_named_for_its_asset() {
    assert_eq!(file_name("test-bottle"), "test-bottle.prov.toml");
}

#[test]
fn a_model_assets_log_starts_as_the_owner_accepted_it() {
    let (recipe, bible) = (bottle(), bible());
    assert_eq!(
        header(&recipe, &bible),
        format!(
            "format = 1\nasset = \"test-bottle\"\nrecipe_hash = \"{:016x}\"\nroute = \"model\"\n\
             source_type = \"trainedAlgorithmicMedia\"\ndisclosure = \"graphics\"\n\n\
             [bible]\nname = \"minimal\"\nformat = 1\nhash = \"{:016x}\"\n",
            recipe.content_hash(),
            bible.content_hash()
        )
    );
}

#[test]
fn a_code_assets_log_says_it_was_drawn_in_code() {
    let text = header(&Recipe::parse(LAMP).unwrap(), &bible());
    assert!(text.contains("\nroute = \"code\"\n"), "{text}");
    assert!(
        text.contains("\nsource_type = \"algorithmicMedia\"\n"),
        "{text}"
    );
    assert!(text.contains("\ndisclosure = \"code\"\n"), "{text}");
    let log = Log::parse(&text).unwrap();
    assert_eq!(
        (log.route.as_str(), log.disclosure.as_str()),
        ("code", "code")
    );
}

#[test]
fn a_generated_event_records_what_made_the_file() {
    assert_eq!(
        generated(&weights(), 0, Some("lettering, watermark")),
        "[[event]]\nkind = \"generated\"\nactor = \"tool\"\ndate = \"2026-11-10\"\nvariant = 0\n\
         file = \"v000.png\"\nsha256 = \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\"\n\
         seed = \"12809555912427014150\"\ngpu_seconds = 20.766\nrunner = \"A \\\"test\\\" runner\"\n\
         workflow_sha256 = \"bb6d572870cfd8f12342d04c069f70f286830c9b505306c7d10296c16a545441\"\n\
         prompt = \"a squat glass bottle, side view, plain backdrop\"\nnegative = \"lettering, watermark\"\n\
         weights = [\"placeholder.safetensors aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa Apache-2.0 (read 2026-11-10)\"]\n\
         width = 512\nheight = 768\nbits = 8\ncolor = \"rgba\"\n"
    );
    // No negative prompt and no reference: neither key is written.
    let plain = generated(&weights(), 3, None);
    assert!(!plain.contains("negative"), "{plain}");
    assert!(!plain.contains("reference"), "{plain}");
    assert!(
        plain.contains("\nvariant = 3\nfile = \"v003.png\"\n"),
        "{plain}"
    );
}

#[test]
fn a_reference_is_recorded_by_its_hash() {
    let list = weights();
    let used: Vec<&Weights> = list.all().iter().collect();
    let event = Generated {
        date: date("2026-11-10"),
        variant: 0,
        file: "v000.png",
        sha256: SHA_B,
        seed: 1,
        gpu_seconds: 1.0,
        runner: "runner",
        workflow_sha256: WORKFLOW_SHA,
        prompt: "p",
        negative: None,
        reference: Some(SHA_A),
        weights: &used,
        width: 1,
        height: 1,
        bits: 8,
        color: "rgb",
    }
    .event();
    assert!(
        event.contains(&format!("\nreference = \"{SHA_A}\"\n")),
        "{event}"
    );
    assert!(
        event.contains(&format!(
            "\nweights = [\"placeholder.safetensors {SHA_A} Apache-2.0 (read 2026-11-10)\", \"other.safetensors {SHA_B} A Test Licence (2024-07-05) (read 2026-11-09)\"]\n"
        )),
        "{event}"
    );
}

#[test]
fn a_log_only_ever_grows() {
    let start = header(&bottle(), &bible());
    let one = append(&start, &generated(&weights(), 0, None));
    let two = append(&one, &generated(&weights(), 1, None));
    assert!(
        one.starts_with(&start),
        "what was there is kept byte for byte"
    );
    assert!(two.starts_with(&one));
    assert_eq!(&one[start.len()..start.len() + 11], "\n[[event]]\n");

    let log = Log::parse(&two).unwrap();
    let variants: Vec<Option<i64>> = log.events.iter().map(|e| e.integer("variant")).collect();
    assert_eq!(variants, [Some(0), Some(1)]);

    // A log without its last line end still gets a clean join.
    let ragged = append(start.trim_end(), &generated(&weights(), 0, None));
    assert_eq!(ragged, one);
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

#[test]
fn a_log_reads_back_what_was_written() {
    let (recipe, bible) = (bottle(), bible());
    let text = append(
        &header(&recipe, &bible),
        &generated(&weights(), 0, Some("lettering")),
    );
    let log = Log::parse(&text).unwrap();
    assert_eq!(log.asset, "test-bottle");
    assert_eq!(log.recipe_hash, format!("{:016x}", recipe.content_hash()));
    assert_eq!(log.route, "model");
    assert_eq!(log.source_type, "trainedAlgorithmicMedia");
    assert_eq!(log.disclosure, "graphics");
    assert_eq!(log.bible_name, "minimal");
    assert_eq!(log.bible_format, 1);
    assert_eq!(log.bible_hash, format!("{:016x}", bible.content_hash()));

    assert_eq!(log.events.len(), 1);
    let event = &log.events[0];
    assert_eq!(event.kind, "generated");
    assert_eq!(event.actor, Actor::Tool);
    assert_eq!(event.date, date("2026-11-10"));
    assert_eq!(event.text("file"), Some("v000.png"));
    assert_eq!(event.text("seed"), Some("12809555912427014150"));
    assert_eq!(event.text("runner"), Some("A \"test\" runner"));
    assert_eq!(event.integer("width"), Some(512));
    assert_eq!(event.text("width"), None);
    assert_eq!(event.text("missing"), None);
}

#[test]
fn an_owners_event_reads_only_as_the_owners() {
    let start = header(&bottle(), &bible());
    let owner = "[[event]]\nkind = \"selected\"\nactor = \"owner\"\ndate = \"2026-11-11\"\nvariant = 0\nmaster = \"test-bottle-1.png\"\nnote = \"best feet\"\n";
    let log = Log::parse(&append(&start, owner)).unwrap();
    assert_eq!(log.events[0].actor, Actor::Owner);
    assert_eq!(log.events[0].text("master"), Some("test-bottle-1.png"));

    // Each kind belongs to one actor: a tool can't have selected, and the owner doesn't generate.
    for (kind, actor, right) in [
        ("selected", "tool", "owner"),
        ("rejected", "agent", "owner"),
        ("note", "tool", "owner"),
        ("override", "agent", "owner"),
        ("changed", "tool", "owner"),
        ("generated", "owner", "tool"),
        ("shown", "owner", "tool"),
        ("critic", "owner", "agent"),
    ] {
        let event =
            format!("[[event]]\nkind = \"{kind}\"\nactor = \"{actor}\"\ndate = \"2026-11-11\"\n");
        let text = append(&start, &event);
        let (line, message) = refusal(&text);
        assert_eq!(
            message,
            format!("a `{kind}` event is the {right}'s, not the {actor}'s")
        );
        assert_eq!(line, text.lines().count() - 1, "the actor's line");
    }
}

#[test]
fn a_log_is_read_strictly() {
    let start = header(&bottle(), &bible());
    assert_eq!(
        refusal(&start.replace("format = 1\nasset", "format = 2\nasset")),
        (
            1,
            "format 2 isn't one this engine reads; it reads format 1".to_owned()
        )
    );
    assert_eq!(
        refusal(&start.replacen("format = 1\n", "", 1)),
        (1, "a provenance log starts with `format = 1`".to_owned())
    );
    assert_eq!(
        refusal(&start.replace("route = \"model\"", "route = \"model\"\nmood = \"fine\"")),
        (5, "unknown key `mood` in the top level".to_owned())
    );
    assert_eq!(
        refusal(&start.replace("route = \"model\"", "route = \"hand\"")),
        (4, "unknown route `hand` (one of model, code)".to_owned())
    );
    assert_eq!(
        refusal(&start.replace(
            "\n[bible]\nname = \"minimal\"\nformat = 1\n",
            "\n[bible]\nname = \"minimal\"\n"
        )),
        (8, "[bible] needs `format`".to_owned())
    );
    let event = |body: &str| append(&start, &format!("[[event]]\n{body}"));
    let (_, message) = refusal(&event(
        "kind = \"painted\"\nactor = \"tool\"\ndate = \"2026-11-10\"\n",
    ));
    assert_eq!(
        message,
        "unknown event kind `painted` (one of generated, cut, shown, critic, picked, selected, rejected, note, override, changed)"
    );
    let (_, message) = refusal(&event(
        "kind = \"shown\"\nactor = \"robot\"\ndate = \"2026-11-10\"\n",
    ));
    assert_eq!(message, "unknown actor `robot` (one of tool, agent, owner)");
    let (_, message) = refusal(&event("kind = \"shown\"\nactor = \"tool\"\n"));
    assert_eq!(message, "an event needs `date`");
    let (_, message) = refusal(&event(
        "kind = \"shown\"\nactor = \"tool\"\ndate = \"Nov 10\"\n",
    ));
    assert_eq!(message, "`Nov 10` isn't a date written YYYY-MM-DD");
    let (_, message) = refusal(&event("actor = \"tool\"\ndate = \"2026-11-10\"\n"));
    assert_eq!(message, "an event needs `kind`");
}

// ---------------------------------------------------------------------------------------------
// The weights list
// ---------------------------------------------------------------------------------------------

#[test]
fn the_weights_list_reads_each_files_hash_and_licence() {
    let list = weights();
    assert_eq!(list.all().len(), 2);
    let first = &list.all()[0];
    assert_eq!(first.file, "checkpoints/placeholder.safetensors");
    assert_eq!(first.name(), "placeholder.safetensors");
    assert_eq!(first.sha256, SHA_A);
    assert_eq!(first.licence, "Apache-2.0");
    assert_eq!(first.licence_read, date("2026-11-10"));
    assert_eq!(first.source, "https://example.com/placeholder");
    assert_eq!(
        first.line(),
        format!("placeholder.safetensors {SHA_A} Apache-2.0 (read 2026-11-10)")
    );
    assert!(WeightsList::parse("format = 1\n").unwrap().all().is_empty());
}

#[test]
fn the_weights_list_is_read_strictly() {
    let refusal = |text: &str| match WeightsList::parse(text) {
        Ok(list) => panic!("read as {list:?}"),
        Err(error) => (error.line, error.message),
    };
    assert_eq!(
        refusal("[[weights]]\nfile = \"a.safetensors\"\n"),
        (1, "a weights list starts with `format = 1`".to_owned())
    );
    assert_eq!(
        refusal(&WEIGHTS.replace("licence = \"Apache-2.0\"\n", "")).1,
        "[[weights]] needs `licence`"
    );
    assert_eq!(
        refusal(&WEIGHTS.replace(SHA_A, "abc")).1,
        "`sha256` must be 64 lowercase hex digits, not `abc`"
    );
    assert_eq!(
        refusal(&WEIGHTS.replace("2026-11-10", "yesterday")).1,
        "`yesterday` isn't a date written YYYY-MM-DD"
    );
    assert_eq!(
        refusal(&WEIGHTS.replace(
            "source = \"https://example.com/other\"\n",
            "source = \"x\"\nsize = 3\n"
        ))
        .1,
        "unknown key `size` in [[weights]]"
    );
    assert_eq!(
        refusal(&WEIGHTS.replace("vae/other.safetensors", "loras/placeholder.safetensors")).1,
        "two weights files are named `placeholder.safetensors`; a workflow names a file without its folder, so names must differ"
    );
    assert_eq!(
        refusal(&WEIGHTS.replace(
            "checkpoints/placeholder.safetensors",
            "../placeholder.safetensors"
        ))
        .1,
        "the weights file `../placeholder.safetensors` must be a path under ComfyUI's models folder, with `/` separators and no `.` or `..` parts"
    );
}

#[test]
fn a_workflows_model_files_are_the_weights_it_names() {
    let workflow = json::parse(WORKFLOW).unwrap();
    assert_eq!(model_files(&workflow), ["placeholder.safetensors"]);
    let more = json::parse(
        r#"{"1":{"class_type":"A","inputs":{"a":"x.safetensors","n":3,"link":["2",0]}},
            "2":{"class_type":"B","inputs":{"b":"y.GGUF","c":"x.safetensors","image":"ref.png","t":"a painted .safetensors sign"}},
            "3":{"class_type":"C","inputs":{"d":"z.ckpt","e":"w.pt","f":"v.pth","g":"u.sft","h":"s.bin"}}}"#,
    )
    .unwrap();
    assert_eq!(
        model_files(&more),
        [
            "x.safetensors",
            "y.GGUF",
            "z.ckpt",
            "w.pt",
            "v.pth",
            "u.sft",
            "s.bin"
        ],
        "each once, in the workflow's order; an image or a prompt isn't one"
    );
    assert!(model_files(&json::parse("[]").unwrap()).is_empty());
}

#[test]
fn every_model_file_a_workflow_names_must_be_listed() {
    let list = weights();
    let workflow = json::parse(WORKFLOW).unwrap();
    let used = list.for_workflow(&workflow).unwrap();
    assert_eq!(used.len(), 1);
    assert_eq!(used[0].file, "checkpoints/placeholder.safetensors");

    let unlisted =
        json::parse(&WORKFLOW.replace("placeholder.safetensors", "mystery.safetensors")).unwrap();
    assert_eq!(
        list.for_workflow(&unlisted),
        Err(vec![
            "the workflow loads `mystery.safetensors`, which the weights list doesn't have: add it with its SHA-256 and the licence it was read under".to_owned()
        ])
    );
}

#[test]
fn a_critic_event_records_what_was_measured_and_found() {
    use engine_agent::provenance::{CriticEvent, CriticOutcome};
    let findings = vec![
        "report palette.max_chroma: `palette.max_chroma` is pending: this image measures 0.258"
            .to_string(),
        "fail palette.no_pure_black: 0.50% of the image is \"pure\" black".to_string(),
    ];
    let event = CriticEvent {
        date: date("2026-11-11"),
        variant: 3,
        file: "v003.png",
        sha256: SHA_A,
        critic: "pixel",
        version: 1,
        bible_hash: "00000000000000aa",
        outcome: CriticOutcome::Fail,
        measures: &[
            ("lightness_low", 0.25),
            ("chroma_high", 1e-7),
            ("weight", 25500.0),
        ],
        findings: &findings,
        texts: &[],
    }
    .event();
    assert!(event.starts_with("[[event]]\nkind = \"critic\"\nactor = \"agent\"\n"));
    let log = Log::parse(&append(&header(&bottle(), &bible()), &event)).unwrap();
    let read = &log.events[0];
    assert_eq!((read.kind.as_str(), read.actor), ("critic", Actor::Agent));
    assert_eq!(read.date, date("2026-11-11"));
    assert_eq!(read.integer("variant"), Some(3));
    assert_eq!(read.text("file"), Some("v003.png"));
    assert_eq!(read.text("sha256"), Some(SHA_A));
    assert_eq!(read.text("critic"), Some("pixel"));
    assert_eq!(read.integer("version"), Some(1));
    assert_eq!(read.text("bible_hash"), Some("00000000000000aa"));
    assert_eq!(read.text("outcome"), Some("fail"));
    assert_eq!(read.number("lightness_low"), Some(0.25));
    assert_eq!(read.number("chroma_high"), Some(1e-7));
    assert_eq!(read.number("weight"), Some(25500.0));
    assert_eq!(
        read.number("variant"),
        None,
        "a whole number isn't a measure"
    );
    assert_eq!(
        read.texts("findings"),
        Some(findings.iter().map(String::as_str).collect())
    );
}

#[test]
fn a_critic_event_with_nothing_found_passes() {
    use engine_agent::provenance::{CriticEvent, CriticOutcome};
    assert_eq!(
        [
            CriticOutcome::Pass,
            CriticOutcome::Report,
            CriticOutcome::Fail
        ]
        .map(CriticOutcome::name),
        ["pass", "report", "fail"]
    );
    let event = CriticEvent {
        date: date("2026-11-11"),
        variant: 0,
        file: "v000.png",
        sha256: SHA_B,
        critic: "pixel",
        version: 1,
        bible_hash: "00000000000000aa",
        outcome: CriticOutcome::Pass,
        measures: &[("pure_black", 0.0)],
        findings: &[],
        texts: &[],
    }
    .event();
    assert!(!event.contains("findings"), "{event}");
    let log = Log::parse(&append(&header(&bottle(), &bible()), &event)).unwrap();
    assert_eq!(log.events[0].text("outcome"), Some("pass"));
    assert_eq!(log.events[0].number("pure_black"), Some(0.0));
    assert_eq!(log.events[0].texts("findings"), None);
}

// ---------------------------------------------------------------------------------------------
// What the critics made of a file, read back from its log
// ---------------------------------------------------------------------------------------------

const BIBLE_NOW: &str = "00000000000000aa";
const FAILS: &str = "fail palette.no_pure_black: 0.50% of the image is \"pure\" black";
const REPORTS: &str =
    "report palette.max_chroma: `palette.max_chroma` is pending: this image measures 0.258";

/// A `critic` event for `v000.png`, whose hash is `SHA_A`.
fn critic_event(
    critic: &str,
    version: u32,
    bible_hash: &str,
    outcome: engine_agent::provenance::CriticOutcome,
    findings: &[&str],
) -> String {
    let findings: Vec<String> = findings.iter().map(|f| f.to_string()).collect();
    engine_agent::provenance::CriticEvent {
        date: date("2026-11-11"),
        variant: 0,
        file: "v000.png",
        sha256: SHA_A,
        critic,
        version,
        bible_hash,
        outcome,
        measures: &[],
        findings: &findings,
        texts: &[],
    }
    .event()
}

fn log_with(events: &[String]) -> Log {
    let mut text = header(&bottle(), &bible());
    for event in events {
        text = append(&text, event);
    }
    Log::parse(&text).unwrap()
}

#[test]
fn a_files_verdict_is_the_worst_its_critics_made_of_it() {
    use engine_agent::provenance::CriticOutcome::{Fail, Pass, Report};
    let both = [("pixel", 1), ("halo", 1)];
    let log = log_with(&[
        critic_event("pixel", 1, BIBLE_NOW, Fail, &[REPORTS, FAILS]),
        critic_event("halo", 1, BIBLE_NOW, Pass, &[]),
    ]);
    let verdict = log.verdict("v000.png", SHA_A, BIBLE_NOW, &both).unwrap();
    assert_eq!(verdict.outcome, Fail);
    assert_eq!(verdict.findings, [REPORTS, FAILS]);
    assert_eq!(verdict.failed, ["pixel"], "the critics that failed it");
    assert_eq!(verdict.fails(), [FAILS], "only what an approved rule said");

    let log = log_with(&[
        critic_event("pixel", 1, BIBLE_NOW, Report, &[REPORTS]),
        critic_event("halo", 1, BIBLE_NOW, Pass, &[]),
    ]);
    let verdict = log.verdict("v000.png", SHA_A, BIBLE_NOW, &both).unwrap();
    assert_eq!(verdict.outcome, Report);
    assert_eq!(verdict.findings, [REPORTS]);
    assert!(verdict.failed.is_empty() && verdict.fails().is_empty());

    let log = log_with(&[critic_event("pixel", 1, BIBLE_NOW, Pass, &[])]);
    let verdict = log
        .verdict("v000.png", SHA_A, BIBLE_NOW, &[("pixel", 1)])
        .unwrap();
    assert_eq!(verdict.outcome, Pass);
    assert!(verdict.findings.is_empty());
}

#[test]
fn a_file_has_no_verdict_until_every_critic_measured_it_under_this_bible() {
    use engine_agent::provenance::CriticOutcome::Report;
    let log = log_with(&[critic_event("pixel", 1, BIBLE_NOW, Report, &[REPORTS])]);
    let pixel = [("pixel", 1)];
    assert!(log.verdict("v000.png", SHA_A, BIBLE_NOW, &pixel).is_some());
    // The halo critic hasn't looked yet.
    assert_eq!(
        log.verdict("v000.png", SHA_A, BIBLE_NOW, &[("pixel", 1), ("halo", 1)]),
        None
    );
    // Another bible, another file, other bytes, or a newer critic: not measured.
    assert_eq!(
        log.verdict("v000.png", SHA_A, "00000000000000bb", &pixel),
        None
    );
    assert_eq!(log.verdict("v001.png", SHA_A, BIBLE_NOW, &pixel), None);
    assert_eq!(log.verdict("v000.png", SHA_B, BIBLE_NOW, &pixel), None);
    assert_eq!(
        log.verdict("v000.png", SHA_A, BIBLE_NOW, &[("pixel", 2)]),
        None
    );
    // Asking no critic is no verdict, not a pass.
    assert_eq!(log.verdict("v000.png", SHA_A, BIBLE_NOW, &[]), None);
}

#[test]
fn a_critics_latest_event_is_the_one_that_counts() {
    use engine_agent::provenance::CriticOutcome::{Fail, Pass};
    let log = log_with(&[
        critic_event("pixel", 1, BIBLE_NOW, Fail, &[FAILS]),
        critic_event("pixel", 1, BIBLE_NOW, Pass, &[]),
    ]);
    let verdict = log
        .verdict("v000.png", SHA_A, BIBLE_NOW, &[("pixel", 1)])
        .unwrap();
    assert_eq!(verdict.outcome, Pass);
    assert!(verdict.findings.is_empty() && verdict.failed.is_empty());
}

#[test]
fn a_critic_event_can_carry_texts_of_its_own() {
    use engine_agent::provenance::{CriticEvent, CriticOutcome};
    let event = CriticEvent {
        date: date("2026-11-11"),
        variant: 0,
        file: "v000.png",
        sha256: SHA_A,
        critic: "cast",
        version: 1,
        bible_hash: BIBLE_NOW,
        outcome: CriticOutcome::Pass,
        measures: &[("overlap", 0.75)],
        texts: &[
            ("cast_hash", "00000000000000ff"),
            ("nearest", "lamp \"1\".png"),
        ],
        findings: &[],
    }
    .event();
    assert!(
        event.ends_with(
            "overlap = 0.75\ncast_hash = \"00000000000000ff\"\nnearest = \"lamp \\\"1\\\".png\"\n"
        ),
        "{event}"
    );
    let log = log_with(&[event]);
    assert_eq!(log.events[0].text("cast_hash"), Some("00000000000000ff"));
    assert_eq!(log.events[0].text("nearest"), Some("lamp \"1\".png"));
    assert_eq!(log.events[0].number("overlap"), Some(0.75));
}

// ---------------------------------------------------------------------------------------------
// A generated sound
// ---------------------------------------------------------------------------------------------

#[test]
fn a_sound_recipes_log_names_its_disclosure_kind_as_sound() {
    let chime = Recipe::parse(include_str!("fixtures/recipes/test-chime.recipe.toml")).unwrap();
    let text = header(&chime, &bible());
    assert!(
        text.contains(
            "route = \"model\"\nsource_type = \"trainedAlgorithmicMedia\"\ndisclosure = \"sound\"\n"
        ),
        "{text}"
    );
    // A picture's still says graphics.
    assert!(header(&bottle(), &bible()).contains("disclosure = \"graphics\""));
}

#[test]
fn a_generated_sound_records_what_made_it_and_what_it_is() {
    use engine_agent::provenance::GeneratedSound;
    let list = weights();
    let files: Vec<&engine_agent::provenance::Weights> = list.all().iter().collect();
    let event = GeneratedSound {
        date: date("2026-11-11"),
        variant: 2,
        file: "v002.flac",
        sha256: SHA_A,
        seed: 18446744073709551615,
        gpu_seconds: 3.5,
        runner: "a test",
        workflow_sha256: WORKFLOW_SHA,
        prompt: "a small bell",
        negative: Some("music"),
        weights: &files,
        format: "flac",
        rate: 44_100,
        channels: 2,
        bits: 16,
        frames: 66_150,
    }
    .event();
    assert!(
        event.starts_with("[[event]]\nkind = \"generated\"\nactor = \"tool\"\n"),
        "{event}"
    );
    assert!(
        event.ends_with(
            "format = \"flac\"\nrate = 44100\nchannels = 2\nbits = 16\nframes = 66150\n"
        ),
        "{event}"
    );
    let log = Log::parse(&append(&header(&bottle(), &bible()), &event)).unwrap();
    let read = &log.events[0];
    assert_eq!((read.kind.as_str(), read.actor), ("generated", Actor::Tool));
    assert_eq!(read.integer("variant"), Some(2));
    assert_eq!(read.text("file"), Some("v002.flac"));
    assert_eq!(read.text("sha256"), Some(SHA_A));
    assert_eq!(read.text("seed"), Some("18446744073709551615"));
    assert_eq!(read.text("format"), Some("flac"));
    assert_eq!(read.integer("rate"), Some(44_100));
    assert_eq!(read.integer("frames"), Some(66_150));
    // It has no picture's fields.
    assert_eq!(read.integer("width"), None);
    assert_eq!(read.text("color"), None);
    assert!(read.texts("weights").is_some_and(|w| !w.is_empty()));
}

// ---------------------------------------------------------------------------------------------
// Code-drawn assets (`DECISIONS.md`, 2026-11-10, Q36, and 2026-11-11, "Track G, M15 code-drawn
// assets, and what comes next")
// ---------------------------------------------------------------------------------------------

#[test]
fn a_code_drawn_render_records_its_function_seed_and_source() {
    use engine_agent::provenance::GeneratedCode;
    let lamp = Recipe::parse(LAMP).unwrap();
    let code = lamp.code().unwrap();
    let event = GeneratedCode {
        date: date("2026-11-11"),
        variant: 3,
        file: "v003.png",
        sha256: SHA_A,
        seed: 18446744073709551615,
        function: &code.function,
        params: &code.params_text(),
        commit: "0123456789abcdef0123456789abcdef01234567",
        uncommitted: true,
        width: 256,
        height: 128,
        bits: 8,
        color: "rgba",
    }
    .event();
    assert!(
        event.starts_with("[[event]]\nkind = \"generated\"\nactor = \"tool\"\ndate = \"2026-11-11\"\nvariant = 3\nfile = \"v003.png\"\n"),
        "{event}"
    );
    let log = Log::parse(&append(&header(&lamp, &bible()), &event)).unwrap();
    assert_eq!(log.route, "code");
    let read = &log.events[0];
    assert_eq!((read.kind.as_str(), read.actor), ("generated", Actor::Tool));
    assert_eq!(read.text("sha256"), Some(SHA_A));
    // Written as text, as a model's seed is.
    assert_eq!(read.text("seed"), Some("18446744073709551615"));
    assert_eq!(read.text("function"), Some("test_art::lamp"));
    assert_eq!(
        read.text("params"),
        Some("{ arms = 3, glow = 0.5, label = \"east\", lit = true, rings = [1, 2] }")
    );
    assert_eq!(
        read.text("commit"),
        Some("0123456789abcdef0123456789abcdef01234567")
    );
    // The source had changes that no commit holds: the record says so, and packaging for a
    // store refuses it.
    assert_eq!(read.flag("uncommitted"), Some(true));
    assert_eq!(
        (
            read.integer("width"),
            read.integer("height"),
            read.text("color")
        ),
        (Some(256), Some(128), Some("rgba"))
    );
    // It has none of a model's fields.
    assert_eq!(read.text("prompt"), None);
    assert_eq!(read.text("runner"), None);
    assert!(read.texts("weights").is_none());
}

#[test]
fn a_keep_of_a_code_drawn_variant_records_the_chosen_seed() {
    use engine_agent::provenance::{OwnerKind, OwnerMark};
    let kept = OwnerMark {
        date: date("2026-11-11"),
        kind: OwnerKind::Selected,
        variant: 2,
        sheet: "lamps",
        master: None,
        seed: Some(18446744073709551615),
        note: None,
        over: None,
        subjects: &[],
    }
    .event();
    assert!(
        kept.contains("\nseed = \"18446744073709551615\"\n"),
        "{kept}"
    );
    assert!(
        !kept.contains("master ="),
        "nothing is copied to the masters"
    );
    let lamp = Recipe::parse(LAMP).unwrap();
    let log = Log::parse(&append(&header(&lamp, &bible()), &kept)).unwrap();
    assert_eq!(log.events[0].text("seed"), Some("18446744073709551615"));
    assert_eq!(log.chosen_seed(), Some(18446744073709551615));
    // The latest keep with a seed is the choice; a keep without one (a model's) is not.
    let later = OwnerMark {
        date: date("2026-11-12"),
        kind: OwnerKind::Selected,
        variant: 5,
        sheet: "lamps",
        master: None,
        seed: Some(7),
        note: None,
        over: None,
        subjects: &[],
    }
    .event();
    let both = Log::parse(&append(&append(&header(&lamp, &bible()), &kept), &later)).unwrap();
    assert_eq!(both.chosen_seed(), Some(7));
    assert_eq!(
        Log::parse(&header(&lamp, &bible())).unwrap().chosen_seed(),
        None
    );
}
