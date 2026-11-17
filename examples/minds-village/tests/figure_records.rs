//! Living Minds showcase: the four code-drawn villager figures, handed to the asset pipeline's
//! code route (`DECISIONS.md`, 2026-11-11, "Track G, M15 code-drawn assets, and what comes
//! next": a game's own test renders the asset and hands the picture to the engine's helper,
//! which runs the critics and writes the asset's log; 2026-11-12, "Living Minds showcase art,
//! the follow-ups": the villagers are code-drawn, a few figures).
//!
//! This test writes into the showcase's art folder: each new render to `art/variants/<id>/`
//! (git-ignored) and each figure's log to `art/masters/figure/<id>.prov.toml` (committed). A
//! render already recorded adds nothing, so running it again leaves the folder as it was.
//! Native only: it reads and writes files and asks git for the source's commit.
#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use engine_agent::bible::Date;
use engine_agent::provenance::Log;
use engine_agent::recipe::Recipe;
use engine_render::image::Image;
use engine_testkit::asset::{Source, record_code_renders};
use minds_village::figures::{draw, draw_traveller};
use minds_village::show::figure_seed;
use minds_village::sim::Figure;

/// How many seeds of each figure went on its contact sheet, counting on from the first offered.
const SEEDS: u64 = 6;

/// The first seed of each figure offered on the contact sheet. The owner chose among these six
/// (Nov 12: man 16, woman 25, child 35, elder 42), and the recipe now carries the chosen one.
fn first_seed(figure: Figure) -> u64 {
    match figure {
        Figure::Man => 11,
        Figure::Woman => 21,
        Figure::Child => 31,
        Figure::Elder => 41,
    }
}

fn art() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("art")
}

/// Today's date, from the machine's clock: the day a new render is recorded.
fn today() -> Date {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_secs()
        / 86_400;
    // Days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    Date {
        year: year as u16,
        month: month as u8,
        day: day as u8,
    }
}

fn recipe(figure: Figure) -> (String, Recipe) {
    let id = format!("villager-{}", figure.name());
    let path = art().join(format!("recipes/figure/{id}.recipe.toml"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let recipe = Recipe::parse(&text).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
    (id, recipe)
}

/// Each figure has a code recipe that names the function that draws it and which figure it is.
#[test]
fn each_figure_has_a_code_recipe() {
    for figure in Figure::ALL {
        let (id, recipe) = recipe(figure);
        assert_eq!(recipe.id, id);
        assert_eq!(
            recipe.seed,
            figure_seed(figure),
            "the showcase draws {id} with its recipe's seed"
        );
        let code = recipe
            .code()
            .unwrap_or_else(|| panic!("{id} isn't a code recipe"));
        assert_eq!(code.function, "minds_village::figures::draw");
        assert_eq!(
            code.params_text(),
            format!("{{ figure = \"{}\" }}", figure.name())
        );
    }
}

/// The pipeline holds a record of each figure as it is drawn now: the six seeds offered on its
/// contact sheet, each measured by the critics, the recipe's own among them.
#[test]
fn the_pipeline_has_a_record_of_each_figure_as_drawn_now() {
    let source = Source::from_git(&art()).expect("the showcase is in a git repository");
    for figure in Figure::ALL {
        let (id, recipe) = recipe(figure);
        assert!(
            (first_seed(figure)..first_seed(figure) + SEEDS).contains(&recipe.seed),
            "{id} carries a seed that was never offered: {}",
            recipe.seed
        );
        let pictures: Vec<(u64, Image)> = (first_seed(figure)..first_seed(figure) + SEEDS)
            .map(|seed| (seed, draw(figure, seed)))
            .collect();
        let renders: Vec<(u64, &Image)> = pictures
            .iter()
            .map(|(seed, image)| (*seed, image))
            .collect();
        let recorded = record_code_renders(&art(), &id, &renders, &source, today())
            .unwrap_or_else(|problem| panic!("{id}: {problem}"));
        assert_eq!(
            recorded.added.len() + recorded.already,
            SEEDS as usize,
            "{id}: {recorded:?}"
        );
        let log = std::fs::read_to_string(&recorded.log).unwrap();
        assert!(Log::parse(&log).is_ok(), "{id}'s log reads");
        assert!(
            recorded
                .log
                .ends_with(format!("masters/figure/{id}.prov.toml")),
            "{}",
            recorded.log.display()
        );
    }
}

/// The first seed of the player's figure offered on its contact sheet (Nov 16).
const TRAVELLER_FIRST_SEED: u64 = 51;

/// The player's figure, a traveller, has a code recipe naming the function that draws its sheet
/// (`DECISIONS.md`, Nov 16, "map build 8, the player's figure").
#[test]
fn the_traveller_has_a_code_recipe() {
    let path = art().join("recipes/figure/traveller.recipe.toml");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let recipe = Recipe::parse(&text).unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
    assert_eq!(recipe.id, "traveller");
    let code = recipe.code().expect("a code recipe");
    assert_eq!(code.function, "minds_village::figures::draw_traveller");
    assert_eq!(
        recipe.seed,
        minds_village::show::traveller_seed(),
        "the showcase draws the traveller with its recipe's seed"
    );
    assert!(
        (TRAVELLER_FIRST_SEED..TRAVELLER_FIRST_SEED + SEEDS).contains(&recipe.seed),
        "the traveller carries a seed that was never offered: {}",
        recipe.seed
    );
}

/// The pipeline holds a record of the traveller's sheet as drawn now: the six seeds offered on
/// its contact sheet, each measured by the critics.
#[test]
fn the_pipeline_has_a_record_of_the_traveller_as_drawn_now() {
    let source = Source::from_git(&art()).expect("the showcase is in a git repository");
    let pictures: Vec<(u64, Image)> = (TRAVELLER_FIRST_SEED..TRAVELLER_FIRST_SEED + SEEDS)
        .map(|seed| (seed, draw_traveller(seed)))
        .collect();
    let renders: Vec<(u64, &Image)> = pictures
        .iter()
        .map(|(seed, image)| (*seed, image))
        .collect();
    let recorded = record_code_renders(&art(), "traveller", &renders, &source, today())
        .unwrap_or_else(|problem| panic!("traveller: {problem}"));
    assert_eq!(
        recorded.added.len() + recorded.already,
        SEEDS as usize,
        "{recorded:?}"
    );
    let log = std::fs::read_to_string(&recorded.log).unwrap();
    assert!(Log::parse(&log).is_ok(), "the traveller's log reads");
    assert!(
        recorded.log.ends_with("masters/figure/traveller.prov.toml"),
        "{}",
        recorded.log.display()
    );
}

/// The owner kept the traveller's seed 51 on its contact sheet (Nov 17), and the showcase draws
/// the traveller with the kept seed.
#[test]
fn the_traveller_is_drawn_with_the_seed_the_owner_kept() {
    let path = art().join("masters/figure/traveller.prov.toml");
    let log = Log::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        log.chosen_seed(),
        Some(51),
        "the owner's keep is in the log"
    );
    assert_eq!(
        minds_village::show::traveller_seed(),
        51,
        "the showcase draws the kept seed"
    );
}
