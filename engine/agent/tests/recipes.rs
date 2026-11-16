//! M15 wave 2, the recipe step: a recipe is a brief for one asset, as data (`DECISIONS.md`,
//! 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q14 to Q16, and "Track G, M15 recipes").
//!
//! The fixtures are test data for the minimal bible, not game content. The workflow template is
//! written by hand in the shape ComfyUI's API format is documented to have (node ids as string
//! keys, each with `class_type` and `inputs`; a link is `[node id, output index]`:
//! `docs/design/g-asset-pipeline.md`, sources CU4 and CU7). Its class names are placeholders.

use engine_agent::bible::Bible;
use engine_agent::check::Outcome;
use engine_agent::color::Oklab;
use engine_agent::doc;
use engine_agent::layers::Target;
use engine_agent::pipeline::Pipeline;
use engine_agent::recipe::{FORMAT_VERSION, Kind, Param, Recipe, Route, Slot, SlotName};
use engine_core::json::{self, Json};

const MINIMAL: &str = include_str!("fixtures/minimal.toml");
const BOTTLE: &str = include_str!("fixtures/recipes/test-bottle.recipe.toml");
const LAMP: &str = include_str!("fixtures/recipes/test-lamp.recipe.toml");
const WORKFLOW: &str = include_str!("fixtures/recipes/templates/sprite.api.json");
const PIPELINE: &str = include_str!("fixtures/recipes/pipeline.toml");

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SHA_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

fn minimal() -> Bible {
    Bible::parse(MINIMAL).unwrap()
}

fn recipe(text: &str) -> Recipe {
    match Recipe::parse(text) {
        Ok(recipe) => recipe,
        Err(error) => panic!("{error}\n{text}"),
    }
}

/// The line and message a recipe is refused with.
fn refusal(text: &str) -> (usize, String) {
    match Recipe::parse(text) {
        Ok(recipe) => panic!("read as {recipe:?}\n{text}"),
        Err(error) => (error.line, error.message),
    }
}

/// The 1-based line of the first line of `text` that starts with `start`.
fn line_of(text: &str, start: &str) -> usize {
    text.lines()
        .position(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("no line starts with {start:?}"))
        + 1
}

/// `text` with the one line that starts with `start` replaced by `with` (which may be several
/// lines, or empty to drop it).
fn swap(text: &str, start: &str, with: &str) -> String {
    let at = line_of(text, start);
    assert_eq!(
        text.lines().filter(|line| line.starts_with(start)).count(),
        1,
        "{start:?} must name one line"
    );
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        if i + 1 == at {
            if !with.is_empty() {
                out.push_str(with);
                out.push('\n');
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn workflow() -> Json {
    json::parse(WORKFLOW).unwrap()
}

/// A bible with one asset class, one place, one exemplar, and whatever else `body` adds.
fn bible(body: &str) -> Bible {
    let text = format!(
        "format = 1\nname = \"test\"\nstyles = [\"hand_painted\"]\n\n\
         [places.test-room]\nscript = {{ status = \"pending\", check = \"pixel\" }}\n\n\
         [classes.prop]\nstyle = \"hand_painted\"\n\n\
         [[exemplar]]\npath = \"refs/bottle.png\"\nsha256 = \"{SHA_A}\"\nrole = \"a test reference\"\nowner_date = \"2026-11-09\"\n\n\
         {body}"
    );
    match Bible::parse(&text) {
        Ok(bible) => bible,
        Err(error) => panic!("{error}\n{text}"),
    }
}

const APPROVED: &str =
    "status = \"approved\"\ndecided = \"2026-11-20\"\ndecision = \"A test decision\"\n";
const PROPOSED: &str = "status = \"proposed\"\n";

/// A subject rule that forbids `term` in briefs, prompts and asset names.
fn forbid(term: &str, status: &str) -> String {
    format!(
        "[[subjects.rule]]\nid = \"no-test-term\"\napplies_to = [\"brief\", \"prompt\", \"asset-name\"]\nforbid = [\"{term}\"]\nsource = \"A test term, not a real rule.\"\n{status}"
    )
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

#[test]
fn the_model_fixture_reads() {
    let recipe = recipe(BOTTLE);
    assert_eq!(recipe.id, "test-bottle");
    assert_eq!(recipe.kind, Kind::Image);
    assert_eq!(recipe.class, "prop");
    assert_eq!(recipe.place.as_deref(), Some("test-room"));
    assert_eq!(recipe.brief, "A squat glass bottle, seen from the side.");
    assert_eq!(recipe.citations, ["A test source, not a real one."]);
    assert_eq!(recipe.seed, 7);
    assert_eq!(recipe.gpu_seconds, None);
    let Route::Model(model) = &recipe.route else {
        panic!("{:?}", recipe.route);
    };
    assert_eq!(recipe.model(), Some(model));
    assert_eq!(model.workflow, "templates/sprite.api.json");
    assert_eq!(
        model.workflow_sha256,
        "bb6d572870cfd8f12342d04c069f70f286830c9b505306c7d10296c16a545441"
    );
    assert_eq!(
        model.prompt,
        "a squat glass bottle, side view, plain backdrop"
    );
    assert_eq!(model.negative.as_deref(), Some("lettering, watermark"));
    assert_eq!((model.width, model.height), (Some(512), Some(768)));
    assert_eq!(model.reference, None);
    let slot = |node: &str, input: &str| Slot {
        node: node.to_owned(),
        input: input.to_owned(),
    };
    let slots: Vec<(SlotName, Slot)> = model
        .slots
        .iter()
        .map(|(name, slot)| (*name, slot.clone()))
        .collect();
    assert_eq!(
        slots,
        [
            (SlotName::Prompt, slot("6", "text")),
            (SlotName::Negative, slot("7", "text")),
            (SlotName::Seed, slot("3", "seed")),
            (SlotName::Width, slot("5", "width")),
            (SlotName::Height, slot("5", "height")),
        ]
    );
}

#[test]
fn the_code_fixture_reads() {
    let recipe = recipe(LAMP);
    assert_eq!(recipe.id, "test-lamp");
    assert_eq!(recipe.place, None, "a place may be left out");
    assert!(recipe.citations.is_empty(), "so may citations");
    assert_eq!(recipe.gpu_seconds, Some(5));
    assert_eq!(recipe.model(), None);
    let Route::Code(code) = &recipe.route else {
        panic!("{:?}", recipe.route);
    };
    assert_eq!(code.function, "test_art::lamp");
    // Parameters come in key order, as the document keeps them.
    assert_eq!(
        code.params,
        [
            ("arms".to_owned(), Param::Int(3)),
            ("glow".to_owned(), Param::Float(0.5)),
            ("label".to_owned(), Param::Str("east".to_owned())),
            ("lit".to_owned(), Param::Bool(true)),
            (
                "rings".to_owned(),
                Param::List(vec![Param::Int(1), Param::Int(2)])
            ),
        ]
    );
}

#[test]
fn a_code_recipes_params_may_be_left_out_or_nested() {
    let none = recipe(&swap(LAMP, "params =", ""));
    let Route::Code(code) = &none.route else {
        panic!("{:?}", none.route);
    };
    assert!(code.params.is_empty());

    let nested = recipe(&swap(LAMP, "params =", "params = { shade = { tilt = 2 } }"));
    let Route::Code(code) = &nested.route else {
        panic!("{:?}", nested.route);
    };
    assert_eq!(
        code.params,
        [(
            "shade".to_owned(),
            Param::Table(vec![("tilt".to_owned(), Param::Int(2))])
        )]
    );

    let (line, message) = refusal(&swap(LAMP, "params =", "params = 3"));
    assert_eq!(line, line_of(LAMP, "params ="));
    assert_eq!(message, "`params` must be a table");
}

#[test]
fn a_recipe_reads_the_same_after_its_file_is_rewritten() {
    for text in [BOTTLE, LAMP] {
        let first = recipe(text);
        let rewritten = doc::write(&doc::parse(text).unwrap());
        assert_ne!(
            rewritten, text,
            "the writer drops comments and reorders keys"
        );
        let second = recipe(&rewritten);
        assert_eq!(second, first);
        assert_eq!(second.content_hash(), first.content_hash());
    }
}

#[test]
fn the_content_hash_follows_the_content() {
    let first = recipe(BOTTLE);
    assert_eq!(
        first.content_hash(),
        doc::content_hash(&doc::parse(BOTTLE).unwrap()),
        "it is the document's hash"
    );
    let spaced = recipe(&BOTTLE.replace(" = ", "   =   "));
    assert_eq!(spaced.content_hash(), first.content_hash());
    let reseeded = recipe(&swap(BOTTLE, "seed = 7", "seed = 8"));
    assert_ne!(reseeded.content_hash(), first.content_hash());
    assert_ne!(reseeded, first);
}

#[test]
fn a_recipes_file_is_named_for_its_id() {
    assert_eq!(recipe(BOTTLE).file_name(), "test-bottle.recipe.toml");
    assert_eq!(recipe(LAMP).file_name(), "test-lamp.recipe.toml");
}

// ---------------------------------------------------------------------------------------------
// What a recipe file may hold
// ---------------------------------------------------------------------------------------------

#[test]
fn a_recipe_starts_with_its_format() {
    assert_eq!(FORMAT_VERSION, 1);
    let (line, message) = refusal(&swap(BOTTLE, "format = 1", ""));
    assert_eq!(
        (line, message.as_str()),
        (1, "a recipe starts with `format = 1`")
    );
    let (line, message) = refusal(&swap(BOTTLE, "format = 1", "format = 2"));
    assert_eq!(line, line_of(BOTTLE, "format = 1"));
    assert_eq!(
        message,
        "format 2 isn't one this engine reads; it reads format 1"
    );
}

#[test]
fn an_unknown_key_names_its_line() {
    // What to replace, with what, the unknown key, where it is, and how its line starts.
    let cases = [
        (
            "seed = 7",
            "seed = 7\nvariants = 20",
            "variants",
            "the top level",
            "variants",
        ),
        (
            "width = 512",
            "width = 512\nsteps = 20",
            "steps",
            "[model]",
            "steps",
        ),
        (
            "seed = { node",
            "seed = { node = \"3\", input = \"seed\" }\nsteps = { node = \"3\", input = \"steps\" }",
            "steps",
            "[model.slots]",
            "steps",
        ),
        (
            "seed = { node",
            "seed = { node = \"3\", input = \"seed\", output = 0 }",
            "output",
            "the `seed` slot",
            "seed = { node",
        ),
    ];
    for (start, with, key, place, line_start) in cases {
        let text = swap(BOTTLE, start, with);
        let (line, message) = refusal(&text);
        assert_eq!(message, format!("unknown key `{key}` in {place}"));
        assert_eq!(line, line_of(&text, line_start), "{message}");
    }
    let text = swap(
        LAMP,
        "function =",
        "function = \"test_art::lamp\"\nversion = 2",
    );
    let (line, message) = refusal(&text);
    assert_eq!(message, "unknown key `version` in [code]");
    assert_eq!(line, line_of(&text, "version"));
}

#[test]
fn every_top_level_value_is_needed_except_place_citations_and_the_budget() {
    // `seed = 7` is spelled out, since the seed's slot line starts with `seed =` too.
    let needed = [
        ("id", "id ="),
        ("kind", "kind ="),
        ("class", "class ="),
        ("route", "route ="),
        ("brief", "brief ="),
        ("seed", "seed = 7"),
    ];
    for (key, start) in needed {
        let (line, message) = refusal(&swap(BOTTLE, start, ""));
        assert_eq!(message, format!("the top level needs `{key}`"));
        assert_eq!(line, 1);
    }
    for key in ["place", "citations"] {
        recipe(&swap(BOTTLE, &format!("{key} ="), ""));
    }
}

#[test]
fn a_recipes_kind_is_image_or_audio() {
    // Audio recipes are read since 2026-11-11 (`the_audio_fixture_reads` below). A picture's
    // recipe called audio is refused for the size it gives.
    let text = swap(BOTTLE, "kind =", "kind = \"audio\"");
    let (line, message) = refusal(&text);
    assert_eq!(line, line_of(&text, "[model]"));
    assert_eq!(message, "an audio recipe gives no `width`");
    let (_, message) = refusal(&swap(BOTTLE, "kind =", "kind = \"video\""));
    assert_eq!(message, "unknown kind `video` (one of image, audio)");
}

#[test]
fn the_route_decides_which_section_a_recipe_has() {
    // A model recipe without its section, and with the other one.
    let no_model: String = BOTTLE
        .lines()
        .take_while(|line| !line.starts_with("[model]"))
        .map(|line| format!("{line}\n"))
        .collect();
    let (line, message) = refusal(&no_model);
    assert_eq!(message, "a `model` recipe needs `[model]`");
    assert_eq!(line, line_of(BOTTLE, "route ="));

    let both = format!("{BOTTLE}\n[code]\nfunction = \"test_art::lamp\"\n");
    let (line, message) = refusal(&both);
    assert_eq!(message, "a `model` recipe has no `[code]`");
    assert_eq!(line, line_of(&both, "[code]"));

    // A code recipe without its section, and with the other one.
    let no_code: String = LAMP
        .lines()
        .take_while(|line| !line.starts_with("[code]"))
        .map(|line| format!("{line}\n"))
        .collect();
    let (line, message) = refusal(&no_code);
    assert_eq!(message, "a `code` recipe needs `[code]`");
    assert_eq!(line, line_of(LAMP, "route ="));

    let as_code = swap(BOTTLE, "route =", "route = \"code\"");
    let (line, message) = refusal(&format!(
        "{as_code}\n[code]\nfunction = \"test_art::lamp\"\n"
    ));
    assert_eq!(message, "a `code` recipe has no `[model]`");
    assert_eq!(line, line_of(BOTTLE, "[model]"));

    let (line, message) = refusal(&swap(BOTTLE, "route =", "route = \"hand\""));
    assert_eq!(message, "unknown route `hand` (one of model, code)");
    assert_eq!(line, line_of(BOTTLE, "route ="));
}

#[test]
fn values_are_checked_as_they_are_read() {
    let cases: [(&str, &str, &str); 14] = [
        (
            "id =",
            "id = \"Test Bottle\"",
            "the id `Test Bottle` must be lowercase",
        ),
        (
            "class =",
            "class = \"Prop\"",
            "the class `Prop` must be lowercase",
        ),
        (
            "place =",
            "place = \"Test Room\"",
            "the place `Test Room` must be lowercase",
        ),
        ("brief =", "brief = \"  \"", "`brief` must not be blank"),
        (
            "citations =",
            "citations = [\"\"]",
            "a citation must not be blank",
        ),
        (
            "citations =",
            "citations = [3]",
            "`citations` must be an array of strings",
        ),
        ("seed = 7", "seed = -1", "`seed` must be 0 or more"),
        ("seed = 7", "seed = \"7\"", "`seed` must be an integer"),
        (
            "seed = 7",
            "seed = 7\ngpu_seconds = 0",
            "`gpu_seconds` must be a whole number from 1 to 4294967295",
        ),
        ("prompt = \"", "prompt = \"\"", "`prompt` must not be blank"),
        (
            "negative = \"",
            "negative = \" \"",
            "`negative` must not be blank",
        ),
        (
            "width = 512",
            "width = 0",
            "`width` must be a whole number from 1 to 4294967295",
        ),
        (
            "height = 768",
            "height = 4294967296",
            "`height` must be a whole number from 1 to 4294967295",
        ),
        (
            "workflow_sha256 =",
            "workflow_sha256 = \"BB6D\"",
            "`workflow_sha256` must be 64 lowercase hex digits, not `BB6D`",
        ),
    ];
    for (start, with, expected) in cases {
        let text = swap(BOTTLE, start, with);
        let (line, message) = refusal(&text);
        assert!(message.starts_with(expected), "{message}");
        let changed = with.lines().last().unwrap();
        assert_eq!(line, line_of(&text, changed), "{message}");
    }
}

#[test]
fn a_workflow_path_stays_inside_the_art_folder() {
    for path in [
        "../templates/sprite.api.json",
        "/templates/sprite.api.json",
        "C:/art/sprite.api.json",
        "templates\\\\sprite.api.json",
        "templates//sprite.api.json",
        "./sprite.api.json",
        "templates/sprite.api.toml",
        "",
    ] {
        let text = swap(BOTTLE, "workflow =", &format!("workflow = \"{path}\""));
        let (line, message) = refusal(&text);
        assert_eq!(line, line_of(&text, "workflow ="), "{path}");
        assert!(
            message.contains("must be relative to the art folder"),
            "{path}: {message}"
        );
    }
    recipe(&swap(BOTTLE, "workflow =", "workflow = \"a/b/c.json\""));
}

#[test]
fn a_reference_is_a_hash_with_its_own_slot() {
    let with_reference = swap(
        &swap(
            BOTTLE,
            "height = 768",
            &format!("height = 768\nreference = \"{SHA_A}\""),
        ),
        "height = { node",
        "height = { node = \"5\", input = \"height\" }\nreference = { node = \"12\", input = \"image\" }",
    );
    let read = recipe(&with_reference);
    let model = read.model().unwrap();
    assert_eq!(model.reference.as_deref(), Some(SHA_A));
    assert_eq!(model.slots[&SlotName::Reference].node, "12");

    let text = swap(
        BOTTLE,
        "height = 768",
        "height = 768\nreference = \"bottle.png\"",
    );
    let (line, message) = refusal(&text);
    assert_eq!(line, line_of(&text, "reference ="));
    assert_eq!(
        message,
        "`reference` must be 64 lowercase hex digits, not `bottle.png`"
    );
}

#[test]
fn slots_and_values_go_together() {
    let slots_line = line_of(BOTTLE, "[model.slots]");

    // The prompt and the seed always need a slot.
    for name in ["prompt", "seed"] {
        let (line, message) = refusal(&swap(BOTTLE, &format!("{name} = {{ node"), ""));
        assert_eq!(message, format!("`[model.slots]` needs `{name}`"));
        assert_eq!(line, slots_line);
    }

    // A value without its slot.
    for name in ["negative", "width", "height"] {
        let text = swap(BOTTLE, &format!("{name} = {{ node"), "");
        let (line, message) = refusal(&text);
        assert_eq!(
            message,
            format!("`[model]` gives `{name}`, so `[model.slots]` needs `{name}`")
        );
        assert_eq!(line, slots_line);
    }

    // A slot without its value.
    for (name, value) in [
        ("negative", "negative = \""),
        ("width", "width = 512"),
        ("height", "height = 768"),
    ] {
        let text = swap(BOTTLE, value, "");
        let (line, message) = refusal(&text);
        assert_eq!(
            message,
            format!("`[model.slots]` maps `{name}`, but `[model]` gives no `{name}`")
        );
        assert_eq!(line, line_of(&text, &format!("{name} = {{ node")));
    }
    let text = swap(
        BOTTLE,
        "seed = { node",
        "seed = { node = \"3\", input = \"seed\" }\nreference = { node = \"12\", input = \"image\" }",
    );
    let (line, message) = refusal(&text);
    assert_eq!(
        message,
        "`[model.slots]` maps `reference`, but `[model]` gives no `reference`"
    );
    assert_eq!(line, line_of(&text, "reference = { node"));

    // No section at all.
    let no_slots: String = BOTTLE
        .lines()
        .take_while(|line| !line.starts_with("[model.slots]"))
        .map(|line| format!("{line}\n"))
        .collect();
    let (line, message) = refusal(&no_slots);
    assert_eq!(message, "[model] needs `slots`");
    assert_eq!(line, line_of(BOTTLE, "[model]"));
}

#[test]
fn a_slot_names_a_node_and_an_input() {
    let cases = [
        (
            "seed = { input = \"seed\" }",
            "the `seed` slot needs `node`",
        ),
        ("seed = { node = \"3\" }", "the `seed` slot needs `input`"),
        (
            "seed = { node = 3, input = \"seed\" }",
            "`node` must be a string",
        ),
        (
            "seed = { node = \"\", input = \"seed\" }",
            "`node` must not be blank",
        ),
        (
            "seed = { node = \"3\", input = \" \" }",
            "`input` must not be blank",
        ),
        ("seed = \"3.seed\"", "`seed` must be a table"),
        (
            "seed = { node = \"5\", input = \"width\" }",
            "the `seed` and `width` slots both set input `width` of node \"5\"",
        ),
    ];
    for (with, expected) in cases {
        let text = swap(BOTTLE, "seed = { node", with);
        let (line, message) = refusal(&text);
        assert_eq!(message, expected);
        // Slots are read in a fixed order, so the clash is found at the later one, `width`.
        let at = if expected.contains("both set") {
            line_of(&text, "width = { node")
        } else {
            text.lines().position(|line| line == with).unwrap() + 1
        };
        assert_eq!(line, at, "{message}");
    }
}

// ---------------------------------------------------------------------------------------------
// The workflow template
// ---------------------------------------------------------------------------------------------

#[test]
fn every_slot_resolves_in_the_fixture_workflow() {
    assert_eq!(
        recipe(BOTTLE).workflow_problems(&workflow()),
        [] as [String; 0]
    );
}

#[test]
fn a_code_recipe_has_no_workflow_to_check() {
    assert_eq!(
        recipe(LAMP).workflow_problems(&workflow()),
        [] as [String; 0]
    );
    assert_eq!(
        recipe(LAMP).workflow_problems(&Json::Null),
        [] as [String; 0]
    );
}

#[test]
fn a_slot_that_misses_the_workflow_is_named() {
    let problems =
        |start: &str, with: &str| recipe(&swap(BOTTLE, start, with)).workflow_problems(&workflow());
    assert_eq!(
        problems(
            "seed = { node",
            "seed = { node = \"30\", input = \"seed\" }"
        ),
        ["the `seed` slot names node \"30\", which the workflow doesn't have"]
    );
    assert_eq!(
        problems(
            "seed = { node",
            "seed = { node = \"3\", input = \"noise\" }"
        ),
        ["the `seed` slot names input `noise`, which node \"3\" doesn't have"]
    );
    assert_eq!(
        problems(
            "prompt = { node",
            "prompt = { node = \"3\", input = \"positive\" }"
        ),
        [
            "the `prompt` slot names input `positive` of node \"3\", which is wired to node \"6\"; a slot sets a value, not a wire"
        ]
    );
    // Every miss is reported, in slot order.
    let both = recipe(&swap(
        &swap(
            BOTTLE,
            "seed = { node",
            "seed = { node = \"30\", input = \"seed\" }",
        ),
        "negative = { node",
        "negative = { node = \"70\", input = \"text\" }",
    ))
    .workflow_problems(&workflow());
    assert_eq!(
        both,
        [
            "the `negative` slot names node \"70\", which the workflow doesn't have",
            "the `seed` slot names node \"30\", which the workflow doesn't have",
        ]
    );
}

#[test]
fn a_workflow_that_is_not_in_api_format_is_refused() {
    let recipe = recipe(BOTTLE);
    assert_eq!(
        recipe.workflow_problems(&json::parse("[]").unwrap()),
        ["the workflow must be an object of nodes by id (ComfyUI's API format), not an array"]
    );
    // The format the ComfyUI editor saves has `nodes` as a list, not nodes by id.
    let editor = json::parse(r#"{"nodes": [], "links": []}"#).unwrap();
    assert_eq!(
        recipe.workflow_problems(&editor),
        ["the workflow's node \"nodes\" must be an object with `inputs`, not an array"]
    );
    let no_inputs = json::parse(&WORKFLOW.replacen("\"inputs\"", "\"widgets\"", 1)).unwrap();
    assert_eq!(
        recipe.workflow_problems(&no_inputs),
        ["the workflow's node \"3\" must be an object with `inputs`, not an object without them"]
    );
    let repeated = json::parse(&WORKFLOW.replacen("\"4\":", "\"3\":", 1)).unwrap();
    assert_eq!(
        recipe.workflow_problems(&repeated),
        ["the workflow has two nodes with the id \"3\""]
    );
}

// ---------------------------------------------------------------------------------------------
// Against the bible
// ---------------------------------------------------------------------------------------------

#[test]
fn the_fixtures_fit_the_minimal_bible() {
    for text in [BOTTLE, LAMP] {
        let recipe = recipe(text);
        assert_eq!(recipe.problems(&minimal(), &[]), [] as [String; 0]);
        assert!(!recipe.check_text(&minimal()).failed());
    }
}

#[test]
fn a_recipe_resolves_rules_as_its_class_place_and_asset() {
    let recipe = recipe(BOTTLE);
    assert_eq!(
        recipe.target(),
        Target {
            place: Some("test-room"),
            class: Some("prop"),
            asset: Some("test-bottle"),
        }
    );
    assert_eq!(
        self::recipe(LAMP).target(),
        Target {
            place: None,
            class: Some("prop"),
            asset: Some("test-lamp"),
        }
    );
}

#[test]
fn a_class_or_place_the_bible_lacks_stops_the_recipe() {
    let bible = minimal();
    let other_class = recipe(&swap(BOTTLE, "class =", "class = \"creature\""));
    assert_eq!(
        other_class.problems(&bible, &[]),
        ["the bible has no asset class `creature`"]
    );
    let other_place = recipe(&swap(BOTTLE, "place =", "place = \"cellar\""));
    assert_eq!(
        other_place.problems(&bible, &[]),
        ["the bible has no place `cellar`"]
    );
}

#[test]
fn a_reference_must_be_an_exemplar_or_an_asset_the_owner_kept() {
    let with = |sha: &str| {
        recipe(&swap(
            &swap(
                BOTTLE,
                "height = 768",
                &format!("height = 768\nreference = \"{sha}\""),
            ),
            "height = { node",
            "height = { node = \"5\", input = \"height\" }\nreference = { node = \"12\", input = \"image\" }",
        ))
    };
    let bible = bible("");
    assert_eq!(
        with(SHA_A).problems(&bible, &[]),
        [] as [String; 0],
        "an exemplar"
    );
    assert_eq!(
        with(SHA_B).problems(&bible, &[SHA_C, SHA_B]),
        [] as [String; 0],
        "a kept asset"
    );
    assert_eq!(
        with(SHA_B).problems(&bible, &[SHA_C]),
        [format!(
            "the reference {SHA_B} is neither one of the bible's exemplars nor an asset the owner kept"
        )]
    );
    assert_eq!(with(SHA_B).problems(&bible, &[]).len(), 1);
}

#[test]
fn a_failing_text_check_stops_the_recipe() {
    let bible = bible(&forbid("forbiddenword", APPROVED));
    let cases = [
        (
            "brief =",
            "brief = \"A bottle with a Forbiddenword label.\"",
            "brief",
        ),
        (
            "prompt = \"",
            "prompt = \"a bottle, forbiddenword\"",
            "prompt",
        ),
        ("negative = \"", "negative = \"forbiddenword\"", "prompt"),
    ];
    for (start, with, kind) in cases {
        let recipe = recipe(&swap(BOTTLE, start, with));
        let report = recipe.check_text(&bible);
        assert!(report.failed(), "{with}");
        assert_eq!(report.findings.len(), 1, "{report:?}");
        assert_eq!(report.findings[0].rule, "subjects.no-test-term");
        assert_eq!(report.findings[0].outcome, Outcome::Fail);
        assert_eq!(
            recipe.problems(&bible, &[]),
            [format!(
                "the {kind} uses the forbidden term \"forbiddenword\""
            )],
            "{with}"
        );
    }
    // The id is checked as an asset name.
    let named = recipe(&swap(BOTTLE, "id =", "id = \"forbiddenword\""));
    assert_eq!(
        named.problems(&bible, &[]),
        ["the asset-name uses the forbidden term \"forbiddenword\""]
    );
    // The fixture itself passes.
    let clean = recipe(BOTTLE);
    assert!(clean.check_text(&bible).findings.is_empty());
    assert_eq!(clean.problems(&bible, &[]), [] as [String; 0]);
}

#[test]
fn a_rule_that_is_not_approved_reports_without_stopping_the_recipe() {
    let bible = bible(&forbid("forbiddenword", PROPOSED));
    let recipe = recipe(&swap(
        BOTTLE,
        "prompt = \"",
        "prompt = \"a bottle, forbiddenword\"",
    ));
    let report = recipe.check_text(&bible);
    assert!(!report.failed());
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].outcome, Outcome::Report);
    assert_eq!(recipe.problems(&bible, &[]), [] as [String; 0]);
}

#[test]
fn a_recipes_citations_answer_a_rule_that_asks_for_a_source() {
    let rule = format!(
        "[[subjects.rule]]\nid = \"cite-bottles\"\napplies_to = [\"brief\", \"prompt\"]\ncite_when = [\"bottle\"]\nsource = \"A test term, not a real rule.\"\n{APPROVED}"
    );
    let bible = bible(&rule);
    let cited = recipe(BOTTLE);
    assert!(cited.check_text(&bible).findings.is_empty());
    assert_eq!(cited.problems(&bible, &[]), [] as [String; 0]);

    let uncited = recipe(&swap(BOTTLE, "citations =", ""));
    assert_eq!(
        uncited.problems(&bible, &[]),
        [
            "the brief mentions \"bottle\" but cites no source",
            "the prompt mentions \"bottle\" but cites no source",
        ]
    );
}

// ---------------------------------------------------------------------------------------------
// The GPU-time budget
// ---------------------------------------------------------------------------------------------

fn pipeline(text: &str) -> Pipeline {
    match Pipeline::parse(text) {
        Ok(pipeline) => pipeline,
        Err(error) => panic!("{error}\n{text}"),
    }
}

#[test]
fn a_class_gives_its_recipes_their_gpu_seconds() {
    let pipeline = pipeline(PIPELINE);
    assert_eq!(pipeline.class_gpu_seconds("prop"), Some(60));
    assert_eq!(pipeline.class_gpu_seconds("creature"), None);
    assert_eq!(pipeline.gpu_seconds(&recipe(BOTTLE)), Ok(60));
}

#[test]
fn a_recipe_may_override_its_class() {
    assert_eq!(pipeline(PIPELINE).gpu_seconds(&recipe(LAMP)), Ok(5));
    let no_classes = pipeline("format = 1\n");
    assert_eq!(no_classes.gpu_seconds(&recipe(LAMP)), Ok(5));
}

#[test]
fn a_recipe_with_no_budget_anywhere_is_an_error() {
    let other = recipe(&swap(BOTTLE, "class =", "class = \"creature\""));
    assert_eq!(
        pipeline(PIPELINE).gpu_seconds(&other),
        Err(
            "the recipe `test-bottle` has no GPU-time budget: give its class `creature` one under `[gpu_seconds]` in the pipeline settings, or the recipe its own `gpu_seconds`"
                .to_owned()
        )
    );
}

#[test]
fn pipeline_settings_are_read_strictly() {
    let refusal = |text: &str| match Pipeline::parse(text) {
        Ok(pipeline) => panic!("read as {pipeline:?}\n{text}"),
        Err(error) => (error.line, error.message),
    };
    assert_eq!(
        refusal("[gpu_seconds]\nprop = 60\n"),
        (1, "pipeline settings start with `format = 1`".to_owned())
    );
    assert_eq!(
        refusal("format = 3\n"),
        (
            1,
            "format 3 isn't one this engine reads; it reads format 1".to_owned()
        )
    );
    assert_eq!(
        refusal("format = 1\nrunner = \"comfy\"\n"),
        (2, "unknown key `runner` in the top level".to_owned())
    );
    assert_eq!(
        refusal("format = 1\n[gpu_seconds]\nprop = 0\n"),
        (
            3,
            "`prop` must be a whole number from 1 to 4294967295".to_owned()
        )
    );
    assert_eq!(
        refusal("format = 1\n[gpu_seconds]\nprop = 1.5\n"),
        (3, "`prop` must be an integer".to_owned())
    );
    let (line, message) = refusal("format = 1\n[gpu_seconds]\nProp = 60\n");
    assert_eq!(line, 3);
    assert!(
        message.starts_with("the class `Prop` must be lowercase"),
        "{message}"
    );
    assert_eq!(
        refusal("format = 1\ngpu_seconds = 60\n"),
        (2, "`gpu_seconds` must be a table".to_owned())
    );
}

#[test]
fn a_budget_for_a_class_the_bible_lacks_is_reported() {
    let pipeline = pipeline("format = 1\n[gpu_seconds]\nprop = 60\ncreature = 90\nbeast = 30\n");
    assert_eq!(pipeline.unknown_classes(&minimal()), ["beast", "creature"]);
    assert!(
        self::pipeline(PIPELINE)
            .unknown_classes(&minimal())
            .is_empty()
    );
}

// ---------------------------------------------------------------------------------------------
// The subject rules a recipe touches
// ---------------------------------------------------------------------------------------------

#[test]
fn a_recipe_touches_a_subjects_rule_by_its_class_or_its_words() {
    // `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q33, and 2026-11-11,
    // "Track G, M15 sensitive subjects on the contact sheet".
    let rules = "[[subjects.rule]]\nid = \"props\"\napplies_to = [\"brief\"]\nclasses = [\"prop\"]\nsource = \"Source P\"\nrationale = \"Props are looked at.\"\nstatus = \"proposed\"\n\
[[subjects.rule]]\nid = \"glass\"\napplies_to = [\"brief\", \"prompt\"]\ncite_when = [\"glass bottle\"]\nsource = \"Source G\"\nstatus = \"proposed\"\n\
[[subjects.rule]]\nid = \"zebras\"\napplies_to = [\"brief\"]\nforbid = [\"zebra\"]\nsource = \"Source Z\"\nstatus = \"proposed\"\n\
[[subjects.rule]]\nid = \"names\"\napplies_to = [\"asset-name\"]\nforbid = [\"squat\"]\nsource = \"Source N\"\nstatus = \"proposed\"\n\
[[never_do.rule]]\nid = \"never\"\napplies_to = [\"brief\"]\nforbid = [\"bottle\"]\nstatus = \"proposed\"\n";
    let bible = bible(rules);
    let touched = recipe(BOTTLE).subject_rules(&bible);
    let keys: Vec<&str> = touched.iter().map(|t| t.rule.as_str()).collect();
    // By class, and by a term in the brief though the recipe cites a source. Not the rule whose
    // word it doesn't use, nor the one that reads only names, nor a never-do rule.
    assert_eq!(keys, ["subjects.props", "subjects.glass"]);
    assert_eq!(touched[0].why, "its class is `prop`");
    assert_eq!(touched[0].source, "Source P");
    assert_eq!(touched[0].rationale, "Props are looked at.");
    assert_eq!(touched[1].why, "its brief mentions \"glass bottle\"");
    assert_eq!(touched[1].source, "Source G");
    // A recipe of the class that also uses a rule's word is named for its class, once.
    let both = "[[subjects.rule]]\nid = \"props\"\napplies_to = [\"brief\"]\nclasses = [\"prop\"]\nforbid = [\"bottle\"]\nsource = \"Source P\"\nstatus = \"proposed\"\n";
    let touched = recipe(BOTTLE).subject_rules(&self::bible(both));
    assert_eq!(touched.len(), 1);
    assert_eq!(touched[0].why, "its class is `prop`");
    // With no subject rules nothing is touched.
    assert!(recipe(BOTTLE).subject_rules(&self::bible("")).is_empty());
}

// ---------------------------------------------------------------------------------------------
// Audio recipes
// ---------------------------------------------------------------------------------------------

const CHIME: &str = include_str!("fixtures/recipes/test-chime.recipe.toml");

#[test]
fn the_audio_fixture_reads() {
    // `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q22: audio recipes.
    let chime = recipe(CHIME);
    assert_eq!(chime.kind, Kind::Audio);
    let model = chime.model().unwrap();
    assert_eq!(model.workflow, "templates/sound.api.json");
    // A sound's length is given in seconds and kept in milliseconds.
    assert_eq!(model.seconds_ms, Some(1500));
    assert_eq!(
        (model.width, model.height, model.reference.clone()),
        (None, None, None)
    );
    let seconds = model.slots.get(&SlotName::Seconds).unwrap();
    assert_eq!(
        (seconds.node.as_str(), seconds.input.as_str()),
        ("11", "seconds")
    );
    // Its slots resolve in its own template.
    let template =
        engine_core::json::parse(include_str!("fixtures/recipes/templates/sound.api.json"))
            .unwrap();
    assert_eq!(chime.workflow_problems(&template), [] as [String; 0]);
    assert_eq!(chime.problems(&minimal(), &[]), [] as [String; 0]);
}

#[test]
fn a_sound_has_a_length_and_a_picture_has_a_size() {
    // Whole seconds are read too.
    let whole = recipe(&swap(CHIME, "seconds = 1.5", "seconds = 2"));
    assert_eq!(whole.model().unwrap().seconds_ms, Some(2000));
    // The length is optional: a template may fix it.
    let fixed = swap(&swap(CHIME, "seconds = 1.5", ""), "seconds = { node", "");
    assert_eq!(recipe(&fixed).model().unwrap().seconds_ms, None);
    let (_, said) = refusal(&swap(CHIME, "seconds = 1.5", "seconds = 0"));
    assert!(said.contains("`seconds` must be above 0"), "{said}");
    let (_, said) = refusal(&swap(CHIME, "seconds = 1.5", "seconds = \"long\""));
    assert!(said.contains("seconds"), "{said}");
    // A sound has no width, height or reference image.
    let sized = swap(
        &swap(CHIME, "seconds = 1.5", "seconds = 1.5\nwidth = 512"),
        "seconds = { node",
        "seconds = { node = \"11\", input = \"seconds\" }\nwidth = { node = \"11\", input = \"batch_size\" }",
    );
    let (_, said) = refusal(&sized);
    assert!(said.contains("an audio recipe gives no `width`"), "{said}");
    // And a picture has no length.
    let timed = swap(
        &swap(BOTTLE, "height = 768", "height = 768\nseconds = 2"),
        "height = { node",
        "height = { node = \"5\", input = \"height\" }\nseconds = { node = \"3\", input = \"steps\" }",
    );
    let (_, said) = refusal(&timed);
    assert!(
        said.contains("only an audio recipe gives `seconds`"),
        "{said}"
    );
    // The length and its slot go together, as every other value does.
    let (_, said) = refusal(&swap(CHIME, "seconds = { node", ""));
    assert!(
        said.contains("`[model]` gives `seconds`, so `[model.slots]` needs `seconds`"),
        "{said}"
    );
}

#[test]
fn a_code_recipes_params_have_one_written_form() {
    // What a code-drawn render's record holds, so two records of the same call read the same.
    let lamp = recipe(LAMP);
    let code = lamp.code().unwrap();
    assert_eq!(code.function, "test_art::lamp");
    assert_eq!(
        code.params_text(),
        "{ arms = 3, glow = 0.5, label = \"east\", lit = true, rings = [1, 2] }"
    );
    let none = recipe(&swap(LAMP, "params =", ""));
    assert_eq!(none.code().unwrap().params_text(), "{}");
    let nested = recipe(&swap(
        LAMP,
        "params =",
        "params = { shade = { tilt = 2, warm = 1.0 }, a = [] }",
    ));
    assert_eq!(
        nested.code().unwrap().params_text(),
        "{ a = [], shade = { tilt = 2, warm = 1.0 } }"
    );
    // A model recipe has no code call.
    assert!(recipe(BOTTLE).code().is_none());
}

// ---------------------------------------------------------------------------------------------
// A colour target (`DECISIONS.md`, 2026-11-15, "Track G, M15: a colour target on a recipe, and
// contact sheets ranked by it", and "Track G, M15's colour target: the details")
// ---------------------------------------------------------------------------------------------

/// A colour target for the bottle: two wanted colours, and one to avoid.
const TARGET: &str = "\n[colour_target]\n\
    colours = [{ l = 0.55, a = 0.02, b = 0.04 }, { l = 0.35, a = 0.01, b = 0.03 }]\n\
    near = 0.06\n\
    share = 0.6\n\
    \n[colour_target.avoid]\n\
    colours = [{ l = 0.6, a = 0.12, b = 0.1 }]\n\
    near = 0.08\n\
    share = 0.02\n";

/// The bottle with `target` after it.
fn targeted(target: &str) -> String {
    format!("{BOTTLE}{target}")
}

#[test]
fn a_recipe_without_a_colour_target_has_none() {
    assert_eq!(recipe(BOTTLE).colour_target, None);
    assert_eq!(recipe(LAMP).colour_target, None);
}

#[test]
fn a_colour_target_reads_its_colours_its_distance_and_its_share() {
    let bottle = recipe(&targeted(TARGET));
    let target = bottle.colour_target.as_ref().expect("a colour target");
    assert_eq!(
        target.colours,
        [
            Oklab {
                l: 0.55,
                a: 0.02,
                b: 0.04
            },
            Oklab {
                l: 0.35,
                a: 0.01,
                b: 0.03
            },
        ]
    );
    assert_eq!((target.near, target.share), (0.06, 0.6));
    let avoid = target.avoid.as_ref().expect("colours to avoid");
    assert_eq!(
        avoid.colours,
        [Oklab {
            l: 0.6,
            a: 0.12,
            b: 0.1
        }]
    );
    assert_eq!((avoid.near, avoid.share), (0.08, 0.02));
    // The avoid list is optional, and whole numbers read as numbers.
    let plain = recipe(&targeted(
        "\n[colour_target]\ncolours = [{ l = 1, a = 0, b = 0 }]\nnear = 0.05\nshare = 1\n",
    ));
    let target = plain.colour_target.unwrap();
    assert_eq!(target.avoid, None);
    assert_eq!(
        (target.colours[0].l, target.near, target.share),
        (1.0, 0.05, 1.0)
    );
    // The target is part of the recipe's content.
    assert_ne!(
        recipe(&targeted(TARGET)).content_hash(),
        recipe(BOTTLE).content_hash()
    );
}

#[test]
fn a_code_recipe_may_have_a_colour_target() {
    let lamp = recipe(&format!("{LAMP}{TARGET}"));
    assert!(lamp.colour_target.is_some());
}

#[test]
fn a_colour_target_is_read_strictly() {
    let line = |text: &str, start: &str| line_of(text, start);
    // `near` is needed; so are the colours and the share.
    for key in ["colours", "near", "share"] {
        let first = TARGET
            .lines()
            .find(|l| l.starts_with(&format!("{key} = ")))
            .unwrap();
        let text = targeted(&TARGET.replacen(&format!("{first}\n"), "", 1));
        let (at, said) = refusal(&text);
        assert!(said.contains(&format!("needs `{key}`")), "{key}: {said}");
        assert!(at > 0, "{key}");
    }
    let cases: [(&str, &str, &str); 9] = [
        ("colours = [{", "colours = []", "at least one colour"),
        (
            "colours = [{",
            "colours = [{ l = 0.5, a = 0.0 }]",
            "needs `b`",
        ),
        (
            "colours = [{",
            "colours = [{ l = 0.5, a = 0.0, b = 0.0, c = 1.0 }]",
            "unknown key `c`",
        ),
        (
            "colours = [{",
            "colours = [{ l = 1.5, a = 0.0, b = 0.0 }]",
            "`l` must be from 0 to 1",
        ),
        (
            "colours = [{",
            "colours = [{ l = 0.5, a = 0.7, b = 0.0 }]",
            "`a` must be from -0.5 to 0.5",
        ),
        ("colours = [{", "colours = [\"grey\"]", "must be a table"),
        ("near = ", "near = 0.0", "`near` must be above 0"),
        ("share = ", "share = 1.5", "`share` must be from 0 to 1"),
        ("share = ", "share = \"most\"", "`share` must be a number"),
    ];
    for (start, with, want) in cases {
        // Each case changes the wanted colours' line only, so the avoid list stays valid.
        let text = targeted(&TARGET.replacen(
            TARGET.lines().find(|l| l.starts_with(start)).unwrap(),
            with,
            1,
        ));
        let (at, said) = refusal(&text);
        assert!(said.contains(want), "{with}: {said}");
        assert_eq!(at, line(&text, with), "{with}");
    }
    // The avoid list is read the same way.
    let text = targeted(&TARGET.replace("share = 0.02", "share = -0.1"));
    let (_, said) = refusal(&text);
    assert!(said.contains("`share` must be from 0 to 1"), "{said}");
    let text = targeted(&format!("{TARGET}extra = 1\n"));
    let (at, said) = refusal(&text);
    assert!(said.contains("unknown key `extra`"), "{said}");
    assert_eq!(at, line(&text, "extra = 1"));
    let text = targeted(&TARGET.replace("near = 0.06", "near = 0.06\nwant = 1"));
    let (_, said) = refusal(&text);
    assert!(said.contains("unknown key `want`"), "{said}");
}

#[test]
fn only_a_picture_has_a_colour_target() {
    let text = format!("{CHIME}{TARGET}");
    let (at, said) = refusal(&text);
    assert!(
        said.contains("only an image recipe has a `[colour_target]`"),
        "{said}"
    );
    assert_eq!(at, line_of(&text, "[colour_target]"));
}
