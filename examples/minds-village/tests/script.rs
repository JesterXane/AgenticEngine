//! Living Minds Phase 0 step 17: the showcase's script. The demo document's stills are the same
//! acts at fixed steps, natively and on the web, so both show the same moments. Each stage's
//! caption makes claims about seed 1's village, and these tests check them.

use engine_ecs::entity::Entity;
use engine_minds::inspect::inspect;
use engine_minds::pace::Pace;
use engine_minds::temperament::{Rate, Temperament};
use minds_village::script::{Act, STAGES, perform, play_to};
use minds_village::show::{Control, Showcase, dot_color};
use minds_village::sim::Figure;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// How many villagers the status line says fear the mill.
fn afraid(showcase: &Showcase) -> u32 {
    let status = showcase.status();
    status
        .split(" of 50 fear")
        .next()
        .and_then(|before| before.rsplit(' ').next())
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| panic!("no count in {status:?}"))
}

fn named(showcase: &Showcase, name: &str) -> Entity {
    showcase
        .village()
        .villagers()
        .iter()
        .find(|villager| villager.name == name)
        .unwrap_or_else(|| panic!("no villager called {name}"))
        .entity
}

fn multiplier(showcase: &Showcase, name: &str, rate: Rate) -> f32 {
    showcase
        .village()
        .world()
        .get::<Temperament>(named(showcase, name))
        .unwrap()
        .get(rate)
}

/// How a villager feels about the mill now.
fn mill_feeling(showcase: &Showcase, name: &str) -> f32 {
    let mill = showcase.village().region("mill");
    showcase.village().feeling(named(showcase, name), mill)
}

/// How frightening a villager's memory records the wolf as, from -1; 0 with no memory of it.
fn felt(showcase: &Showcase, name: &str) -> f32 {
    let view = inspect(showcase.village().world(), named(showcase, name)).unwrap();
    view.episodes
        .iter()
        .find(|episode| episode.what == "wolf_attack")
        .map_or(0.0, |episode| episode.felt)
}

/// How strongly a villager feels one of its moods now.
fn mood(showcase: &Showcase, name: &str, which: &str) -> f32 {
    let view = inspect(showcase.village().world(), named(showcase, name)).unwrap();
    view.moods
        .iter()
        .find(|(mood, _)| mood == which)
        .map_or(0.0, |&(_, level)| level)
}

/// How afraid a villager's mood is now.
fn afraid_mood(showcase: &Showcase, name: &str) -> f32 {
    mood(showcase, name, "afraid")
}

/// How intense a villager's memory of the wolf is now.
fn memory(showcase: &Showcase, name: &str) -> f32 {
    let view = inspect(showcase.village().world(), named(showcase, name)).unwrap();
    view.episodes
        .iter()
        .find(|episode| episode.what == "wolf_attack")
        .map_or(0.0, |episode| episode.intensity)
}

#[test]
fn the_stages_are_numbered_in_order_and_each_says_what_it_shows() {
    assert_eq!(STAGES.len(), 10);
    for (index, stage) in STAGES.iter().enumerate() {
        assert!(
            stage.name.starts_with(&format!("{:02}-", index + 1)),
            "{} is stage {}",
            stage.name,
            index + 1
        );
        assert!(stage.caption.len() > 30, "{} needs a caption", stage.name);
        assert!(stage.steps > 0);
    }
}

/// The script tells the showcase's story: an ordinary day, the wolf, two witnesses of two
/// traits, the news spreading, an elder's mind, the long way round, an ill witness and a well
/// one an hour on, and the fear gone.
#[test]
fn the_script_plays_the_showcases_story() {
    let mut showcase = Showcase::new(1);
    let (mill, ford) = (
        showcase.village().region("mill"),
        showcase.village().region("ford"),
    );

    // 1, an ordinary day.
    play_to(&mut showcase, 0);
    assert_eq!(showcase.village().attacks(), 0);
    assert_eq!(afraid(&showcase), 0);
    assert!(showcase.village().arrivals(mill) > 30, "a busy mill");
    let before_the_wolf = showcase.village().arrivals(mill);
    assert_eq!(
        showcase.village().arrivals(ford),
        0,
        "and nobody by the ford"
    );

    // The third caption: she was about half cheerful when the wolf came, and he more so.
    let (her_cheer, his_cheer) = (
        mood(&showcase, "dorothy", "cheerful"),
        mood(&showcase, "thomas", "cheerful"),
    );
    assert!((her_cheer - 0.5).abs() < 0.05, "{her_cheer}");
    assert!(
        his_cheer > her_cheer + 0.2,
        "{his_cheer} against {her_cheer}"
    );

    // 2, the wolf: the stage's own acts and steps, stopping after the first step to read what
    // the wolf alone did to Dorothy. The third caption: her trait halves the event's 0.9 and
    // her cheer takes a quarter off again, to -0.34.
    assert_eq!(STAGES[1].steps, 45);
    for &act in STAGES[1].acts {
        perform(&mut showcase, act);
    }
    showcase.step_alone();
    let dorothy_at_once = mill_feeling(&showcase, "dorothy");
    assert!(
        (dorothy_at_once + 0.45 * (1.0 - 0.5 * her_cheer)).abs() < 0.005,
        "{dorothy_at_once} with her cheer at {her_cheer}"
    );
    assert!((dorothy_at_once + 0.34).abs() < 0.005, "{dorothy_at_once}");
    for _ in 1..STAGES[1].steps {
        showcase.step_alone();
    }
    assert_eq!(showcase.village().attacks(), 1);
    let saw_it = afraid(&showcase);
    assert!(saw_it >= 5, "{saw_it} saw it");
    // The caption: the pale figures at the mill were not there when the wolf came. Nobody at
    // the mill who isn't afraid of it remembers the attack.
    let mut pale_at_the_mill = 0;
    for villager in showcase.village().villagers() {
        let there = showcase.village().place(villager.entity).region == mill;
        if there && showcase.village().feeling(villager.entity, mill) > -0.05 {
            pale_at_the_mill += 1;
            assert_eq!(memory(&showcase, &villager.name), 0.0, "{}", villager.name);
        }
    }
    assert!(pale_at_the_mill >= 1, "somebody walked in after the attack");
    // The caption: the thirteen who saw it are reddened, and some of them were leaving. Everyone
    // who fears the mill this soon remembers the attack, and not all of them stand at the mill.
    let mut reddened = 0;
    let mut reddened_and_gone = 0;
    for villager in showcase.village().villagers() {
        if showcase.village().feeling(villager.entity, mill) < -0.05 {
            reddened += 1;
            assert!(memory(&showcase, &villager.name) > 0.0, "{}", villager.name);
            let place = showcase.village().place(villager.entity);
            if place.region != mill || place.toward.is_some() {
                reddened_and_gone += 1;
            }
        }
    }
    assert_eq!((reddened, saw_it), (13, 13));
    assert_eq!(reddened_and_gone, 4, "on the roads out, or just arrived");
    // The caption: the wash is faint, since it is the mean over all fifty and thirteen fear.
    let wash_when_seen = showcase.village().village_feeling(mill).unwrap();
    assert!(
        (-0.3..=-0.1).contains(&wash_when_seen),
        "thirteen of fifty afraid: {wash_when_seen}"
    );

    // 3 and 4, two witnesses of two traits. The event's fright is 0.9.
    play_to(&mut showcase, 2);
    assert_eq!(showcase.opened(), Some("dorothy"));
    assert_eq!(
        showcase.village().trait_of(named(&showcase, "dorothy")),
        Some("fearless")
    );
    assert!((multiplier(&showcase, "dorothy", Rate::Fright) - 0.5).abs() < 0.01);
    // Half of 0.9 for her trait, and a little less for her cheer (the owner's choice, Nov 13:
    // a witness's mood changes how an event lands).
    let dorothy = mill_feeling(&showcase, "dorothy");
    assert!(
        (-0.45..=-0.35).contains(&dorothy),
        "a little less than half of 0.9: {dorothy}"
    );
    assert!(memory(&showcase, "dorothy") > 0.5, "she saw it");
    // Her memory keeps the event's own strength, halved by her trait alone.
    let recorded = felt(&showcase, "dorothy");
    assert!((recorded + 0.45).abs() < 0.01, "half of 0.9: {recorded}");
    assert!(
        dorothy > recorded,
        "{dorothy} against her memory's {recorded}"
    );
    // And talk has raised it since the wolf, to the panel's -0.41.
    assert!(
        (dorothy + 0.41).abs() < 0.005,
        "the caption's -0.41: {dorothy}"
    );
    assert!(
        dorothy < dorothy_at_once - 0.05,
        "{dorothy} six seconds on, {dorothy_at_once} at once"
    );
    let her_mood = afraid_mood(&showcase, "dorothy");
    assert!(
        (her_mood - 0.65).abs() < 0.01,
        "the caption's 0.65: {her_mood}"
    );

    play_to(&mut showcase, 3);
    assert_eq!(showcase.opened(), Some("thomas"));
    assert_eq!(
        showcase.village().trait_of(named(&showcase, "thomas")),
        Some("hapless")
    );
    assert!((multiplier(&showcase, "thomas", Rate::Fright) - 2.0).abs() < 0.01);
    let thomas = mill_feeling(&showcase, "thomas");
    assert!(thomas < -0.95, "as afraid as can be: {thomas}");
    // The third caption: she fears the mill less than half as much as he does, and her mood is
    // higher than his all the same, since he was the more cheerful and neither trait changes
    // how far a mood swings.
    assert!(
        (0.3..0.5).contains(&(dorothy / thomas)),
        "{dorothy} against {thomas}"
    );
    let his_mood = afraid_mood(&showcase, "thomas");
    assert!(
        (his_mood - 0.53).abs() < 0.01,
        "the caption's 0.53: {his_mood}"
    );
    assert!(her_mood > his_mood + 0.05, "{her_mood} against {his_mood}");
    for name in ["dorothy", "thomas"] {
        assert!((multiplier(&showcase, name, Rate::MoodSwing) - 1.0).abs() < 0.01);
    }
    // And the map tells the two apart: Dorothy's figure is clearly paler than Thomas's.
    let (pale, red) = (dot_color(-dorothy), dot_color(-thomas));
    assert!(pale.g > red.g + 0.3, "{pale:?} against {red:?}");

    // 5, the news spreads, and joan is ill.
    play_to(&mut showcase, 4);
    assert_eq!(showcase.opened(), None);
    assert!(showcase.village().is_ill(named(&showcase, "joan")));
    assert!(!showcase.village().is_ill(named(&showcase, "tabitha")));
    let heard = afraid(&showcase);
    assert_eq!(
        heard, 50,
        "all fifty fear it at least a little, as the caption says"
    );
    assert!(heard >= saw_it + 15, "{heard} now fear it, {saw_it} saw it");
    // The caption: the wash is deeper than in the second still, now the fear is in every head
    // (the owner's choice, Nov 13: the village's heat is the mean over every villager).
    let wash_when_heard = showcase.village().village_feeling(mill).unwrap();
    assert!(
        wash_when_heard < wash_when_seen - 0.1,
        "{wash_when_heard} when all have heard, {wash_when_seen} when thirteen had seen"
    );

    // 6, an elder's mind.
    play_to(&mut showcase, 5);
    assert_eq!(showcase.opened(), Some("alice"));
    let alice = showcase
        .village()
        .villagers()
        .iter()
        .find(|villager| villager.name == "alice")
        .unwrap();
    assert_eq!(alice.figure, Figure::Elder);
    assert_eq!(
        showcase.village().pace(alice.entity),
        Pace::new(1.0, 0.5, 0.5, 0.5)
    );
    assert!(memory(&showcase, "alice") > 0.3, "she saw it");
    // Her own feeling about the mill is close to the village's, as the caption says.
    let own = mill_feeling(&showcase, "alice");
    let village = showcase.village().village_feeling(mill).unwrap();
    assert!(
        (own - village).abs() < 0.15,
        "{own} against the village's {village}"
    );

    // 7, the long way round. The still is six game minutes after the attack. Traffic through
    // the mill takes a few minutes to stop, so what the still claims is measured over its last
    // two: the stage's own act, then its steps in two halves.
    assert_eq!(STAGES[6].acts, [Act::Press(Control::Close)]);
    assert_eq!(STAGES[6].steps, 1_800);
    showcase.act(Control::Close);
    for _ in 0..900 {
        showcase.step_alone();
    }
    let (mill_then, ford_then) = (
        showcase.village().arrivals(mill),
        showcase.village().arrivals(ford),
    );
    for _ in 0..900 {
        showcase.step_alone();
    }
    assert_eq!(showcase.opened(), None);
    let by_mill = showcase.village().arrivals(mill) - mill_then;
    let by_ford = showcase.village().arrivals(ford) - ford_then;
    // The seventh caption's counts. Since the wolf: forty-six at the mill, seventeen by the
    // ford. In the last two game minutes: seven and five, where some thirty came to the mill
    // every two minutes before the wolf.
    assert_eq!(
        (
            showcase.village().arrivals(mill) - before_the_wolf,
            showcase.village().arrivals(ford)
        ),
        (46, 17),
        "at the mill and by the ford since the wolf"
    );
    assert_eq!(
        (by_mill, by_ford),
        (7, 5),
        "at the mill and by the ford in the last two game minutes"
    );
    assert!(
        (28..=36).contains(&(before_the_wolf / 2)),
        "{before_the_wolf} in the four minutes before the wolf"
    );
    let at_the_mill = showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| showcase.village().place(villager.entity).region == mill)
        .count();
    assert_eq!(at_the_mill, 0, "nobody stands at the mill");
    assert_eq!(afraid(&showcase), 50);
    // The second caption: the wash is lighter there than in the fifth and seventh stills.
    let wash_at_six_minutes = showcase.village().village_feeling(mill).unwrap();
    assert!(
        wash_at_six_minutes < wash_when_heard - 0.05,
        "{wash_at_six_minutes} at six minutes, {wash_when_heard} at two"
    );

    // 8 and 9, an hour on: the ill witness and a well one whose trait treats memories alike.
    play_to(&mut showcase, 7);
    assert_eq!(showcase.village().speed(), 120);
    assert_eq!(showcase.opened(), Some("joan"));
    for rate in [Rate::MemoriesFade, Rate::Vividness] {
        let (joan, tabitha) = (
            multiplier(&showcase, "joan", rate),
            multiplier(&showcase, "tabitha", rate),
        );
        assert!(
            (joan - tabitha).abs() < 0.1,
            "{}: {joan} and {tabitha}",
            rate.name()
        );
    }
    play_to(&mut showcase, 8);
    assert_eq!(showcase.opened(), Some("tabitha"));
    // The eighth and ninth captions' numbers, as the panels print them.
    assert!((memory(&showcase, "joan") - 0.30).abs() < 0.005);
    assert!((memory(&showcase, "tabitha") - 0.10).abs() < 0.005);
    assert!((felt(&showcase, "joan") + 0.90).abs() < 0.005);
    assert!((felt(&showcase, "tabitha") + 1.00).abs() < 0.005);
    let (ill, well) = (memory(&showcase, "joan"), memory(&showcase, "tabitha"));
    assert!(ill > 0.2, "joan's memory is still strong: {ill}");
    assert!(
        well * 2.5 < ill && well * 3.5 > ill,
        "joan's is about three times tabitha's: {well} against {ill}"
    );

    // 10, the fear fades.
    play_to(&mut showcase, 9);
    assert_eq!(showcase.opened(), None);
    assert_eq!(afraid(&showcase), 0);
    let before = showcase.village().arrivals(mill);
    for _ in 0..450 {
        showcase.step_alone();
    }
    assert!(
        showcase.village().arrivals(mill) - before > 100,
        "the mill is busy again"
    );
}

#[test]
fn the_script_plays_the_same_every_time() {
    let play = || {
        let mut showcase = Showcase::new(1);
        (0..STAGES.len())
            .map(|stage| {
                play_to(&mut showcase, stage);
                (showcase.village().steps(), showcase.status())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(play(), play());
}
