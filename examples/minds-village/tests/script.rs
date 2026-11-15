//! Living Minds Phase 0 step 17, and Phase 1 step 2d, build 10: the showcase's script. The
//! demo document's stills are the same acts at fixed steps, natively and on the web, so both
//! show the same moments. Each stage's caption makes claims about seed 1's village, and these
//! tests check them: the wolf's ten in the first pass, and the seven of the second pass over
//! the same run, for what the villagers do to each other.

use engine_ecs::entity::Entity;
use engine_minds::feelings::Moods;
use engine_minds::inspect::inspect;
use engine_minds::pace::Pace;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::temperament::{Rate, Temperament};
use minds_village::script::{Act, SECOND_PASS, STAGES, pass_start, perform, play_to};
use minds_village::show::{ActKind, Control, Showcase, dot_color};
use minds_village::sim::Figure;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// How many villagers the status line says fear the mill: a feeling of -0.25 or worse.
fn afraid(showcase: &Showcase) -> u32 {
    let status = showcase.status();
    status
        .split(" of 50 fear")
        .next()
        .and_then(|before| before.rsplit(' ').next())
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| panic!("no count in {status:?}"))
}

/// How many like the mill at least a little less than nothing: a feeling under -0.05.
fn soured(showcase: &Showcase) -> usize {
    let mill = showcase.village().region("mill");
    showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| showcase.village().feeling(villager.entity, mill) < -0.05)
        .count()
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

/// The region a villager is in.
fn at(showcase: &Showcase, name: &str) -> String {
    let village = showcase.village();
    village.regions()[usize::from(village.place(named(showcase, name)).region.0)].clone()
}

/// Where a villager is walking to and how far along the road it is, if it is on one.
fn walking(showcase: &Showcase, name: &str) -> Option<(String, f32)> {
    let village = showcase.village();
    village
        .place(named(showcase, name))
        .toward
        .map(|(next, along)| (village.regions()[usize::from(next.0)].clone(), along))
}

/// The place whose picture a villager's figure stands in as it is drawn, or none if it is on a
/// road between two. A walker goes from its spot in one picture to where the road leaves it,
/// along the road, and on to its spot in the next, so it is inside a picture for much of a walk.
fn drawn_in(showcase: &Showcase, name: &str) -> Option<String> {
    use minds_village::plan::{dot_position, region_rect};
    let village = showcase.village();
    let index = village
        .villagers()
        .iter()
        .position(|villager| villager.name == name)
        .expect("a villager of that name");
    let place = village.place(named(showcase, name));
    let rect = |region: engine_minds::geography::RegionId| {
        region_rect(&village.regions()[usize::from(region.0)]).expect("a rectangle")
    };
    let (x, y) = dot_position(
        rect(place.region),
        place.toward.map(|(next, along)| (rect(next), along)),
        index,
    );
    village
        .regions()
        .iter()
        .find(|region| {
            let held = region_rect(region).expect("a rectangle");
            x >= held.x && x <= held.x + held.width && y >= held.y && y <= held.y + held.height
        })
        .cloned()
}

/// Those walking to a region now, by name.
fn walking_to(showcase: &Showcase, region: &str) -> Vec<String> {
    showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| walking(showcase, &villager.name).is_some_and(|(to, _)| to == region))
        .map(|villager| villager.name.clone())
        .collect()
}

/// A row of a villager's panel, in the short form the showcase shows.
fn panel_has(showcase: &Showcase, name: &str, row: &str) {
    let panel = inspect(showcase.village().world(), named(showcase, name))
        .unwrap()
        .brief();
    assert!(
        panel.iter().any(|held| held == row),
        "no {row:?} in {panel:#?}"
    );
}

/// Everyone in a region, by name.
fn those_at(showcase: &Showcase, region: &str) -> Vec<String> {
    showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| at(showcase, &villager.name) == region)
        .map(|villager| villager.name.clone())
        .collect()
}

/// What a villager remembers: each memory's kind, whom it is about and how strong it is now.
fn episodes(showcase: &Showcase, name: &str) -> Vec<(String, Option<String>, f32)> {
    let view = inspect(showcase.village().world(), named(showcase, name)).unwrap();
    view.episodes
        .iter()
        .map(|held| (held.what.clone(), held.who.clone(), held.intensity))
        .collect()
}

/// How strongly a villager remembers something of this kind about this villager, if it does.
fn remembers(showcase: &Showcase, name: &str, what: &str, about: &str) -> Option<f32> {
    episodes(showcase, name)
        .into_iter()
        .find(|(kind, who, _)| kind == what && who.as_deref() == Some(about))
        .map(|(_, _, intensity)| intensity)
}

/// How frightening a villager's memory records the wolf as, from -1; 0 with no memory of it.
fn felt(showcase: &Showcase, name: &str) -> f32 {
    let view = inspect(showcase.village().world(), named(showcase, name)).unwrap();
    view.episodes
        .iter()
        .find(|episode| episode.what == "wolf_attack")
        .map_or(0.0, |episode| episode.felt)
}

/// How intense a villager's memory of the wolf is now; 0 with none.
fn memory(showcase: &Showcase, name: &str) -> f32 {
    episodes(showcase, name)
        .into_iter()
        .find(|(what, _, _)| what == "wolf_attack")
        .map_or(0.0, |(_, _, intensity)| intensity)
}

/// How strongly a villager feels one of its moods now: 0 is afraid, 1 cheerful.
fn mood(showcase: &Showcase, name: &str, which: usize) -> f32 {
    showcase
        .village()
        .world()
        .get::<Moods>(named(showcase, name))
        .unwrap()
        .get(which)
}

const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

/// What one villager thinks of another; nothing if it holds no regard for them.
fn regard(showcase: &Showcase, of: &str, toward: &str) -> Option<Regard> {
    showcase
        .village()
        .world()
        .get::<Relationships>(named(showcase, of))
        .unwrap()
        .toward(named(showcase, toward))
}

/// The lines drawn now, as who is doing what to whom, in name order.
fn lines(showcase: &Showcase) -> Vec<(String, String, ActKind)> {
    let villagers = showcase.village().villagers();
    let mut lines: Vec<_> = showcase
        .act_lines()
        .iter()
        .map(|line| {
            (
                villagers[line.from].name.clone(),
                villagers[line.to].name.clone(),
                line.kind,
            )
        })
        .collect();
    lines.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    lines
}

/// The open villager's panel ends on the screen: 1080 logical pixels down.
fn on_the_screen(showcase: &Showcase) {
    let bottom = showcase.panel_bottom().expect("a villager is open");
    assert!(
        bottom <= 1080.0,
        "{:?}'s panel ends at {bottom}",
        showcase.opened()
    );
}

fn line(from: &str, to: &str, kind: ActKind) -> (String, String, ActKind) {
    (from.to_owned(), to.to_owned(), kind)
}

/// Plays a stage as `play_to` does, and notes each act between two villagers as it begins: the
/// step of the pass it began at, who, to whom and what.
fn play_noting(
    showcase: &mut Showcase,
    index: usize,
    begun: &mut Vec<(u64, String, String, ActKind)>,
) {
    for &act in STAGES[index].acts {
        perform(showcase, act);
    }
    for _ in 0..STAGES[index].steps {
        let before = lines(showcase);
        showcase.step_alone();
        for now in lines(showcase) {
            if !before.contains(&now) {
                begun.push((showcase.village().steps(), now.0, now.1, now.2));
            }
        }
    }
}

#[test]
fn the_stages_are_numbered_in_order_and_each_says_what_it_shows() {
    assert_eq!(STAGES.len(), 17);
    assert_eq!(SECOND_PASS, 10);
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
    // Both passes run at eight times speed from their first stage, and send the wolf at four
    // game minutes: step 1,800.
    for pass in [0, SECOND_PASS] {
        assert_eq!(STAGES[pass].acts, [Act::Press(Control::Speed)]);
    }
    assert_eq!(STAGES[1].acts, [Act::Press(Control::Wolf)]);
    assert_eq!(STAGES[0].steps, 1_800);
    assert_eq!(
        STAGES[15].acts,
        [Act::Press(Control::Close), Act::Press(Control::Wolf)]
    );
    let before_it: u64 = STAGES[SECOND_PASS..15]
        .iter()
        .map(|stage| stage.steps)
        .sum();
    assert_eq!(before_it, 1_800);
}

/// The nine who saw the wolf, in seed 1's village.
const WITNESSES: [&str; 9] = [
    "bridget", "giles", "isabel", "luke", "margery", "patience", "peter", "tabitha", "winifred",
];

/// The first pass tells the wolf's story: an ordinary day, the wolf, two witnesses of two
/// traits, the news spreading, an elder's mind, the long way round, an ill witness and a well
/// one an hour on, and the fear gone.
#[test]
fn the_first_pass_plays_the_wolfs_story() {
    let mut showcase = Showcase::new(1);
    let (mill, ford) = (
        showcase.village().region("mill"),
        showcase.village().region("ford"),
    );

    // 1, an ordinary day.
    play_to(&mut showcase, 0);
    assert_eq!(showcase.village().attacks(), 0);
    assert_eq!(afraid(&showcase), 0, "nobody fears the mill");
    assert_eq!(soured(&showcase), 20, "twenty like it a little less");
    let before_the_wolf = showcase.village().arrivals(mill);
    assert_eq!(before_the_wolf, 68, "a busy mill");
    assert_eq!(
        showcase.village().arrivals(ford),
        0,
        "and nobody by the ford"
    );
    // The three lines the caption names.
    assert_eq!(
        lines(&showcase),
        [
            line("isabel", "tabitha", ActKind::Quarrel),
            line("margery", "giles", ActKind::Peace),
            line("martha", "thomas", ActKind::Peace),
        ]
    );
    assert_eq!(at(&showcase, "martha"), "green");
    assert_eq!(at(&showcase, "thomas"), "green");
    for name in ["margery", "giles", "isabel", "tabitha"] {
        assert_eq!(at(&showcase, name), "mill", "{name}");
    }
    // The third caption: Winifred was 0.8 cheerful when the wolf came.
    let her_cheer = mood(&showcase, "winifred", CHEERFUL);
    assert!((her_cheer - 0.8).abs() < 0.05, "{her_cheer}");

    // 2, the wolf.
    play_to(&mut showcase, 1);
    assert_eq!(showcase.village().attacks(), 1);
    assert_eq!(afraid(&showcase), 9);
    // Tabitha, the third who was leaving, is on the road to the market, counted at the mill,
    // and Isabel is still in the middle of a quarrel with her. Six are comforting Peter.
    assert_eq!(at(&showcase, "tabitha"), "mill");
    let (to, along) = walking(&showcase, "tabitha").expect("tabitha is walking");
    assert_eq!(to, "market");
    assert!((0.4..0.7).contains(&along), "{along}");
    assert_eq!(drawn_in(&showcase, "tabitha").as_deref(), Some("market"));
    assert_eq!(at(&showcase, "isabel"), "mill");
    assert!(walking(&showcase, "isabel").is_none());
    let now = lines(&showcase);
    assert!(
        now.contains(&line("isabel", "tabitha", ActKind::Quarrel)),
        "{now:?}"
    );
    let comforting = now
        .iter()
        .filter(|(_, to, kind)| to == "peter" && *kind == ActKind::Kindness)
        .count();
    assert_eq!(comforting, 6, "{now:?}");
    // The nine who saw it are the nine who fear the mill, and each remembers the attack.
    let reddened: Vec<String> = showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| mill_feeling(&showcase, &villager.name) <= -0.25)
        .map(|villager| villager.name.clone())
        .collect();
    assert_eq!(reddened, WITNESSES);
    for name in WITNESSES {
        // Bridget's trait halves how vivid a memory is: hers is the faintest, at 0.45.
        assert!(memory(&showcase, name) > 0.4, "{name} saw it");
    }
    // Nobody else remembers it: the figures at the mill that are not red came in after.
    let remembering = showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| memory(&showcase, &villager.name) > 0.0)
        .count();
    assert_eq!(remembering, 9);
    // Two of the nine were leaving as it came, and are in the market.
    let gone: Vec<&str> = WITNESSES
        .into_iter()
        .filter(|name| at(&showcase, name) != "mill")
        .collect();
    assert_eq!(gone, ["patience", "peter"]);
    assert_eq!(at(&showcase, "patience"), "market");
    assert_eq!(at(&showcase, "peter"), "market");
    // The wash is faint, since it is the mean over all fifty and nine fear.
    let wash_when_seen = showcase.village().village_feeling(mill).unwrap();
    assert!(
        (-0.3..=-0.1).contains(&wash_when_seen),
        "nine of fifty afraid: {wash_when_seen}"
    );
    // The green lines in the market are villagers comforting Peter.
    let comforting_peter = lines(&showcase)
        .iter()
        .filter(|(_, to, kind)| to == "peter" && *kind == ActKind::Kindness)
        .count();
    assert!(comforting_peter >= 4, "{:?}", lines(&showcase));
    // Winifred fears the mill least of the nine.
    for name in WITNESSES {
        assert!(
            mill_feeling(&showcase, name) <= mill_feeling(&showcase, "winifred"),
            "{name}"
        );
    }

    // 3 and 4, two witnesses of two traits. The event's fright is 0.9.
    play_to(&mut showcase, 2);
    assert_eq!(showcase.opened(), Some("winifred"));
    on_the_screen(&showcase);
    // The panel's row for the attack: how it felt, and how strongly it is remembered.
    panel_has(
        &showcase,
        "winifred",
        "  wolf_attack about wolf: felt -0.64, intensity 0.90",
    );
    assert_eq!(
        showcase.village().trait_of(named(&showcase, "winifred")),
        Some("unreserved")
    );
    let her_fright = multiplier(&showcase, "winifred", Rate::Fright);
    assert!((her_fright - 0.71).abs() < 0.01, "{her_fright}");
    let recorded = felt(&showcase, "winifred");
    assert!((recorded + 0.64).abs() < 0.01, "0.9 x 0.71: {recorded}");
    let winifred = mill_feeling(&showcase, "winifred");
    assert!(
        (winifred + 0.54).abs() < 0.01,
        "the caption's -0.54: {winifred}"
    );
    assert!(winifred > recorded, "her cheer dulled it: {winifred}");

    play_to(&mut showcase, 3);
    assert_eq!(showcase.opened(), Some("patience"));
    on_the_screen(&showcase);
    assert_eq!(
        showcase.village().trait_of(named(&showcase, "patience")),
        Some("needy")
    );
    assert!((multiplier(&showcase, "patience", Rate::Fright) - 2.0).abs() < 0.01);
    let patience = mill_feeling(&showcase, "patience");
    assert!(patience < -0.95, "as afraid as can be: {patience}");
    assert_eq!(at(&showcase, "patience"), "market");
    // And the map tells the two apart: Winifred's figure is clearly paler than Patience's.
    let (pale, red) = (dot_color(-winifred), dot_color(-patience));
    assert!(pale.g > red.g + 0.3, "{pale:?} against {red:?}");

    // 5, the news spreads, and Isabel is ill.
    play_to(&mut showcase, 4);
    assert_eq!(showcase.opened(), None);
    // The two red lines: Giles with Walter at the farm, and Margery at the mill with Hugh,
    // who is walking to the market.
    assert_eq!(
        lines(&showcase),
        [
            line("giles", "walter", ActKind::Quarrel),
            line("margery", "hugh", ActKind::Quarrel),
        ]
    );
    assert_eq!(at(&showcase, "giles"), "farm");
    assert_eq!(at(&showcase, "walter"), "farm");
    assert!(walking(&showcase, "giles").is_none() && walking(&showcase, "walter").is_none());
    assert_eq!(at(&showcase, "margery"), "mill");
    assert!(walking(&showcase, "margery").is_none());
    assert_eq!(at(&showcase, "hugh"), "mill");
    assert_eq!(drawn_in(&showcase, "hugh").as_deref(), Some("market"));
    assert_eq!(
        walking(&showcase, "hugh").expect("hugh is walking").0,
        "market"
    );
    assert!(showcase.village().is_ill(named(&showcase, "isabel")));
    assert!(!showcase.village().is_ill(named(&showcase, "peter")));
    assert_eq!(
        afraid(&showcase),
        33,
        "thirty-three fear it, as the caption says"
    );
    // The wash is deeper than in the second still, now the fear is in most heads.
    let wash_when_heard = showcase.village().village_feeling(mill).unwrap();
    assert!(
        wash_when_heard < wash_when_seen - 0.1,
        "{wash_when_heard} when most have heard, {wash_when_seen} when nine had seen"
    );
    // Those who saw it are hardly talked down: every one of the nine still fears it.
    for name in WITNESSES {
        assert!(mill_feeling(&showcase, name) < -0.5, "{name}");
    }

    // 6, an elder's mind.
    play_to(&mut showcase, 5);
    assert_eq!(showcase.opened(), Some("giles"));
    // His latest choice: the quarrel of the fifth still, at under one chance in a hundred.
    panel_has(
        &showcase,
        "giles",
        "last choice, at 359.3 s: quarrel with walter under 1% (of 33)",
    );
    let giles = showcase
        .village()
        .villagers()
        .iter()
        .find(|villager| villager.name == "giles")
        .unwrap();
    assert_eq!(giles.figure, Figure::Elder);
    assert_eq!(
        showcase.village().pace(giles.entity),
        Pace::new(1.0, 0.5, 0.5, 0.5)
    );
    assert!(memory(&showcase, "giles") > 0.3, "he saw it");
    // His panel lists a few of those he has a regard for and of his beliefs, and counts the
    // rest.
    let panel = inspect(showcase.village().world(), giles.entity)
        .unwrap()
        .brief();
    assert!(panel.iter().any(|row| row.starts_with("last choice, at ")));
    for title in ["relationships:", "beliefs:", "episodes:"] {
        assert!(
            panel.iter().any(|row| row == title),
            "no {title} in {panel:#?}"
        );
    }
    assert_eq!(
        panel.iter().filter(|row| row.starts_with("  and ")).count(),
        2,
        "{panel:#?}"
    );
    assert!(
        panel.len() <= 30,
        "the panel has to fit: {} rows",
        panel.len()
    );
    on_the_screen(&showcase);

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
    // The seventh caption's counts. Since the wolf: forty at the mill, nineteen by the ford. In
    // the last two game minutes: seven and seven, where thirty-four came to the mill every two
    // minutes before the wolf.
    assert_eq!(
        (
            showcase.village().arrivals(mill) - before_the_wolf,
            showcase.village().arrivals(ford)
        ),
        (40, 19),
        "at the mill and by the ford since the wolf"
    );
    assert_eq!(
        (by_mill, by_ford),
        (7, 7),
        "at the mill and by the ford in the last two game minutes"
    );
    assert_eq!(before_the_wolf / 2, 34);
    assert_eq!(afraid(&showcase), 50, "all fifty fear the mill");
    // The picture at this instant: nobody is at the mill or the ford, Isaac is on the road
    // from the farm to the ford, and Luke is comforting Hester in the market.
    assert!(those_at(&showcase, "mill").is_empty());
    assert!(those_at(&showcase, "ford").is_empty());
    assert_eq!(walking_to(&showcase, "ford"), ["isaac"]);
    assert_eq!(at(&showcase, "isaac"), "farm");
    assert_eq!(drawn_in(&showcase, "isaac").as_deref(), Some("farm"));
    assert_eq!(
        lines(&showcase),
        [line("luke", "hester", ActKind::Kindness)]
    );
    assert_eq!(at(&showcase, "luke"), "market");
    assert_eq!(at(&showcase, "hester"), "market");
    // The second caption: the wash is lighter there than in the fifth and seventh stills.
    let wash_at_six_minutes = showcase.village().village_feeling(mill).unwrap();
    assert!(
        wash_at_six_minutes < wash_when_heard - 0.05,
        "{wash_at_six_minutes} at six minutes, {wash_when_heard} at two"
    );

    // 8 and 9, an hour on: the ill witness and a well one whose trait treats memories alike.
    play_to(&mut showcase, 7);
    assert_eq!(showcase.village().speed(), 120);
    assert_eq!(showcase.opened(), Some("isabel"));
    on_the_screen(&showcase);
    for rate in [Rate::MemoriesFade, Rate::Vividness] {
        let (isabel, peter) = (
            multiplier(&showcase, "isabel", rate),
            multiplier(&showcase, "peter", rate),
        );
        assert!(
            (isabel - peter).abs() < 0.01,
            "{}: {isabel} and {peter}",
            rate.name()
        );
    }
    let ill = memory(&showcase, "isabel");
    assert!((ill - 0.19).abs() < 0.01, "the caption's 0.19: {ill}");
    // Nobody fears the mill; the wash on it is her own feeling, which her panel gives.
    assert_eq!(afraid(&showcase), 0);
    let hers = mill_feeling(&showcase, "isabel");
    assert!((hers + 0.16).abs() < 0.005, "the caption's -0.16: {hers}");
    // She has set off for the green and is halfway through the walk, which so far has taken
    // her across the market to its edge: her figure is still inside the market's picture.
    assert_eq!(at(&showcase, "isabel"), "market");
    assert_eq!(drawn_in(&showcase, "isabel").as_deref(), Some("market"));
    let (next, along) = showcase
        .village()
        .place(named(&showcase, "isabel"))
        .toward
        .expect("isabel is walking");
    assert_eq!(showcase.village().regions()[usize::from(next.0)], "green");
    assert!((along - 0.5).abs() < 0.1, "{along}");
    assert_eq!(afraid(&showcase), 0, "nobody fears the mill any more");
    assert_eq!(soured(&showcase), 50, "fifty like it a little less");
    let wash_an_hour_on = showcase.village().village_feeling(mill).unwrap();
    assert!(
        (-0.2..-0.05).contains(&wash_an_hour_on),
        "still faintly red: {wash_an_hour_on}"
    );

    play_to(&mut showcase, 8);
    assert_eq!(showcase.opened(), Some("peter"));
    on_the_screen(&showcase);
    // He no longer remembers the wolf at all, and she still does.
    assert_eq!(memory(&showcase, "peter"), 0.0);
    assert!(memory(&showcase, "isabel") > 0.15);
    assert!(showcase.village().is_ill(named(&showcase, "isabel")));
    assert!(!showcase.village().is_ill(named(&showcase, "peter")));
    // A mind holds eight memories, and his are all newer ones.
    let his = episodes(&showcase, "peter");
    assert_eq!(his.len(), 8, "{his:#?}");

    // 10, the fear fades.
    play_to(&mut showcase, 9);
    assert_eq!(showcase.opened(), None);
    assert_eq!(afraid(&showcase), 0);
    // The note's counts since the wolf, and who is where at this instant.
    assert_eq!(
        (
            showcase.village().arrivals(mill) - before_the_wolf,
            showcase.village().arrivals(ford)
        ),
        (2122, 180)
    );
    let (mut standing, mut leaving) = (Vec::new(), Vec::new());
    for name in those_at(&showcase, "mill") {
        if walking(&showcase, &name).is_some() {
            leaving.push(name);
        } else {
            standing.push(name);
        }
    }
    assert_eq!(standing, ["joan", "oliver"]);
    assert_eq!(leaving, ["dorothy", "luke", "will"]);
    assert_eq!(walking_to(&showcase, "mill"), ["agnes", "edmund", "rose"]);
    // Of the six walkers, three are drawn on a road and three inside a place's picture.
    let on_a_road: Vec<&str> = ["dorothy", "luke", "will", "agnes", "edmund", "rose"]
        .into_iter()
        .filter(|name| drawn_in(&showcase, name).is_none())
        .collect();
    assert_eq!(on_a_road, ["will", "agnes", "edmund"]);
    let before = showcase.village().arrivals(mill);
    for _ in 0..450 {
        showcase.step_alone();
    }
    assert!(
        showcase.village().arrivals(mill) - before > 100,
        "villagers come to the mill again"
    );
}

/// The second pass stops the same village at other moments, for what its villagers do to each
/// other: a quarrel, who saw it, a word of peace, a tale, a making up, kindness after the wolf,
/// and a belief.
#[test]
fn the_second_pass_plays_what_the_villagers_do_to_each_other() {
    let mut showcase = Showcase::new(1);
    let mut begun = Vec::new();

    // 11, a quarrel.
    play_noting(&mut showcase, 10, &mut begun);
    assert_eq!(showcase.village().steps(), 400);
    assert_eq!(
        lines(&showcase),
        [line("thomas", "martha", ActKind::Quarrel)]
    );
    let at_the_mill = those_at(&showcase, "mill");
    assert_eq!(
        at_the_mill.len(),
        7,
        "the two and five others: {at_the_mill:?}"
    );
    for name in ["thomas", "martha", "clement", "kit", "matthew"] {
        assert!(at_the_mill.iter().any(|there| there == name), "{name}");
    }
    // Of the five others, two stand there and three are walking out, still counted there.
    let (mut standing, mut leaving) = (Vec::new(), Vec::new());
    for name in &at_the_mill {
        if walking(&showcase, name).is_some() {
            leaving.push(name.as_str());
        } else {
            standing.push(name.as_str());
        }
    }
    assert_eq!(standing, ["clement", "martha", "matthew", "thomas"]);
    assert_eq!(leaving, ["alice", "kit", "oliver"]);
    // Kit is still inside the mill's picture; Alice and Oliver are in the next one's already.
    assert_eq!(drawn_in(&showcase, "kit").as_deref(), Some("mill"));
    assert_eq!(drawn_in(&showcase, "alice").as_deref(), Some("farm"));
    assert_eq!(drawn_in(&showcase, "oliver").as_deref(), Some("market"));
    // The thirteenth caption: Ellen set on Giles at the farm before this, with sixteen others
    // there.
    let ellen_on_giles = begun
        .iter()
        .find(|(_, from, to, kind)| from == "ellen" && to == "giles" && *kind == ActKind::Quarrel)
        .expect("ellen set on giles");
    assert!(
        (270..=285).contains(&ellen_on_giles.0),
        "{ellen_on_giles:?}"
    );

    // 12, an onlooker.
    play_noting(&mut showcase, 11, &mut begun);
    assert_eq!(showcase.opened(), Some("matthew"));
    on_the_screen(&showcase);
    assert!(lines(&showcase).is_empty(), "the quarrel is done");
    assert!(remembers(&showcase, "matthew", "saw_quarrel", "thomas").is_some());
    assert!(remembers(&showcase, "matthew", "saw_set_on", "martha").is_some());
    // Martha is the villager he is fondest of.
    let of_martha = regard(&showcase, "matthew", "martha").expect("he knows her");
    assert!((of_martha.trust - 0.70).abs() < 0.005, "{of_martha:?}");
    assert!((of_martha.affection - 0.72).abs() < 0.005, "{of_martha:?}");
    let world = showcase.village().world();
    let fondest = world
        .get::<Relationships>(named(&showcase, "matthew"))
        .unwrap()
        .iter()
        .map(|(_, held)| held.affection)
        .fold(0.0, f32::max);
    assert_eq!(fondest, of_martha.affection);
    // He had no regard for Thomas to lose.
    assert_eq!(
        regard(&showcase, "matthew", "thomas"),
        Some(Regard::default())
    );
    // The three others saw it too, and the two remember their own sides of it.
    for name in ["clement", "judith", "kit"] {
        assert!(
            remembers(&showcase, name, "saw_quarrel", "thomas").is_some(),
            "{name}"
        );
    }
    assert!(remembers(&showcase, "martha", "was_wronged", "thomas").is_some());
    assert!(remembers(&showcase, "thomas", "quarrelled", "martha").is_some());

    // 13, a word of peace. On the way, at a game minute in, the tale of Matthew's kindness has
    // reached more than twenty villagers (the fourteenth caption).
    for &act in STAGES[12].acts {
        perform(&mut showcase, act);
    }
    for _ in 0..5 {
        showcase.step_alone();
    }
    assert_eq!(showcase.village().steps(), 450);
    let heard_of_matthew = showcase
        .village()
        .villagers()
        .iter()
        .filter(|villager| {
            remembers(&showcase, &villager.name, "heard_kindness", "matthew").is_some()
        })
        .count();
    assert!(heard_of_matthew > 20, "{heard_of_matthew}");
    for _ in 5..STAGES[12].steps {
        let before = lines(&showcase);
        showcase.step_alone();
        for now in lines(&showcase) {
            if !before.contains(&now) {
                begun.push((showcase.village().steps(), now.0, now.1, now.2));
            }
        }
    }
    assert_eq!(showcase.village().steps(), 600);
    assert_eq!(showcase.opened(), None);
    assert_eq!(
        lines(&showcase),
        [
            line("anne", "hugh", ActKind::Quarrel),
            line("francis", "ellen", ActKind::Peace),
            line("hugh", "anne", ActKind::Quarrel),
            line("matthew", "martha", ActKind::Peace),
        ]
    );
    assert_eq!(those_at(&showcase, "orchard"), ["anne", "hugh"]);
    assert_eq!(at(&showcase, "francis"), "farm");
    assert_eq!(at(&showcase, "matthew"), "mill");
    assert_eq!(at(&showcase, "martha"), "mill");
    // Ellen is already on the road from the farm to the mill, most of the way along it.
    let ellen = showcase.village().place(named(&showcase, "ellen"));
    let (next, along) = ellen.toward.expect("ellen is walking");
    assert_eq!(showcase.village().regions()[usize::from(next.0)], "mill");
    assert!(along > 0.7, "most of the way there: {along}");
    assert_eq!(drawn_in(&showcase, "ellen").as_deref(), Some("mill"));
    // The clock: 0:00:59 at the twelfth still and 0:01:20 here, twenty-one seconds on.
    assert_eq!(showcase.village().steps(), 600);
    assert!(
        showcase.status().starts_with("0:01:20 game time"),
        "{}",
        showcase.status()
    );
    // A word of peace needs the quarrel to have been seen: Francis saw Ellen's.
    assert!(
        remembers(&showcase, "francis", "saw_quarrel", "ellen").is_some()
            || remembers(&showcase, "francis", "saw_set_on", "ellen").is_some()
    );

    // 14, a tale.
    play_noting(&mut showcase, 13, &mut begun);
    assert_eq!(showcase.opened(), Some("dorothy"));
    on_the_screen(&showcase);
    assert_eq!(at(&showcase, "dorothy"), "smithy");
    assert!(remembers(&showcase, "dorothy", "heard_quarrel", "thomas").is_some());
    assert!(remembers(&showcase, "dorothy", "heard_kindness", "matthew").is_some());
    // She did not see it herself.
    assert!(remembers(&showcase, "dorothy", "saw_quarrel", "thomas").is_none());
    // Matthew comforted Martha in the first ten seconds.
    let first = &begun[0];
    assert_eq!(
        (first.1.as_str(), first.2.as_str(), first.3),
        ("matthew", "martha", ActKind::Kindness)
    );
    assert!(first.0 < 75, "ten game seconds are 75 steps: {first:?}");

    // The fourteenth caption: the "nan" among Dorothy's beliefs is a villager, a child.
    assert!(
        showcase
            .village()
            .villagers()
            .iter()
            .any(|villager| villager.name == "nan" && villager.figure == Figure::Child)
    );
    let dorothy = inspect(showcase.village().world(), named(&showcase, "dorothy"))
        .unwrap()
        .brief();
    assert!(
        dorothy.iter().any(|row| row.starts_with("  nan, seen ")),
        "{dorothy:#?}"
    );

    // 15, making up, at the moment of the first still. On the way, once Francis has done (his
    // word takes 8 game seconds, to step 625): Ellen is at the mill and it came to nothing,
    // as the thirteenth caption says. Neither remembers a word between them.
    for &act in STAGES[14].acts {
        perform(&mut showcase, act);
    }
    for _ in 0..40 {
        showcase.step_alone();
    }
    assert_eq!(showcase.village().steps(), 650);
    assert_eq!(at(&showcase, "ellen"), "mill");
    assert_eq!(at(&showcase, "francis"), "farm");
    assert!(remembers(&showcase, "ellen", "was_urged", "francis").is_none());
    assert!(remembers(&showcase, "francis", "had_a_word", "ellen").is_none());
    // Where Martha, who was still at the mill when Matthew had done (step 642), was urged.
    assert!(remembers(&showcase, "martha", "was_urged", "matthew").is_some());
    for _ in 40..STAGES[14].steps {
        let before = lines(&showcase);
        showcase.step_alone();
        for now in lines(&showcase) {
            if !before.contains(&now) {
                begun.push((showcase.village().steps(), now.0, now.1, now.2));
            }
        }
    }
    assert_eq!(showcase.village().steps(), 1_800);
    assert!(lines(&showcase).contains(&line("martha", "thomas", ActKind::Peace)));
    assert_eq!(at(&showcase, "martha"), "green");
    // Martha is open, and her panel says what the caption quotes from it.
    assert_eq!(showcase.opened(), Some("martha"));
    on_the_screen(&showcase);
    let panel = inspect(showcase.village().world(), named(&showcase, "martha"))
        .unwrap()
        .brief();
    for row in [
        "doing: make_up with thomas, since 239.2 s",
        "  was_wronged about thomas: felt -0.35, intensity 0.61",
        "  was_urged about matthew: felt +0.00, intensity 0.46",
        "last choice, at 239.2 s: make_up with thomas 3% (of 39)",
    ] {
        assert!(
            panel.iter().any(|held| held == row),
            "no {row:?} in {panel:#?}"
        );
    }
    assert!(
        panel
            .iter()
            .any(|row| row.starts_with("  comforted about matthew:")),
        "{panel:#?}"
    );
    // The one she is fondest of is listed first.
    let fondest = panel
        .iter()
        .position(|row| row == "relationships:")
        .unwrap()
        + 1;
    assert!(
        panel[fondest].starts_with("  matthew: "),
        "{}",
        panel[fondest]
    );
    // Three minutes after he set on her, and after two words from Matthew.
    let started = |from: &str, to: &str, kind: ActKind| -> Vec<u64> {
        begun
            .iter()
            .filter(|(_, doer, target, what)| doer == from && target == to && *what == kind)
            .map(|(step, _, _, _)| *step)
            .collect()
    };
    let set_on = started("thomas", "martha", ActKind::Quarrel);
    let made_up = started("martha", "thomas", ActKind::Peace);
    assert_eq!((set_on.len(), made_up.len()), (1, 1));
    let minutes_between = (made_up[0] - set_on[0]) as f64 / 450.0;
    assert!((3.0..3.3).contains(&minutes_between), "{minutes_between}");
    assert_eq!(started("matthew", "martha", ActKind::Peace).len(), 2);

    // 16, kindness after the wolf. Peter saw it on his way out of the mill and was in the
    // market within a game second (eight steps are 1.07), as afraid as a villager can be. Six
    // seconds after it he was still 0.92 afraid.
    for &act in STAGES[15].acts {
        perform(&mut showcase, act);
    }
    showcase.step_alone();
    assert_eq!(at(&showcase, "peter"), "mill");
    assert_eq!(
        walking(&showcase, "peter").expect("peter is walking").0,
        "market"
    );
    for _ in 1..7 {
        showcase.step_alone();
    }
    assert_eq!(at(&showcase, "peter"), "market");
    let came_in = mood(&showcase, "peter", AFRAID);
    assert!(came_in > 0.985, "as afraid as a villager can be: {came_in}");
    // Bess first sees him at the twenty-fifth step, 3.3 game seconds after the wolf, and her
    // belief of him then is what her panel still nearly says at the seventeenth still.
    let believed = |showcase: &Showcase| -> Option<String> {
        inspect(showcase.village().world(), named(showcase, "bess"))
            .unwrap()
            .lines()
            .into_iter()
            .find(|row| row.starts_with("  peter, seen "))
    };
    for _ in 7..24 {
        showcase.step_alone();
    }
    assert_eq!(believed(&showcase), None);
    showcase.step_alone();
    let first = believed(&showcase).expect("bess has seen peter");
    assert!(first.contains("afraid 0.97"), "{first}");
    for _ in 25..45 {
        showcase.step_alone();
    }
    assert_eq!(at(&showcase, "peter"), "market");
    let six_seconds_on = mood(&showcase, "peter", AFRAID);
    assert!((six_seconds_on - 0.92).abs() < 0.01, "{six_seconds_on}");
    for _ in 45..STAGES[15].steps {
        showcase.step_alone();
    }
    assert_eq!(showcase.village().steps(), 1_875);
    let now = lines(&showcase);
    assert_eq!(now.len(), 8, "{now:?}");
    assert!(
        now.iter()
            .all(|(_, to, kind)| to == "peter" && *kind == ActKind::Kindness),
        "{now:?}"
    );
    assert!(now.iter().any(|(from, _, _)| from == "bess"));
    assert_eq!(afraid(&showcase), 9, "the nine who saw it");
    // Making up cleared the quarrel from both.
    assert!(remembers(&showcase, "martha", "was_wronged", "thomas").is_none());
    assert!(remembers(&showcase, "thomas", "quarrelled", "martha").is_none());
    // Those in the market who saw no wolf have caught little of the fear so far.
    let caught = those_at(&showcase, "market")
        .iter()
        .filter(|name| memory(&showcase, name) == 0.0)
        .map(|name| mood(&showcase, name, AFRAID))
        .fold(0.0, f32::max);
    assert!(caught > 0.0 && caught <= 0.06, "{caught}");

    // 17, a belief.
    play_noting(&mut showcase, 16, &mut begun);
    assert_eq!(showcase.opened(), Some("bess"));
    assert_eq!(at(&showcase, "bess"), "market");
    let panel = inspect(showcase.village().world(), named(&showcase, "bess"))
        .unwrap()
        .brief();
    on_the_screen(&showcase);
    let of_peter = panel
        .iter()
        .find(|row| row.starts_with("  peter, seen "))
        .unwrap_or_else(|| panic!("no belief of peter in {panel:#?}"));
    assert!(of_peter.contains("afraid 0.96"), "{of_peter}");
    let is = mood(&showcase, "peter", AFRAID);
    assert!(is < 0.005, "he is not afraid at all: {is}");
    // His figure is red for his fear of the mill, the place, which comfort leaves alone.
    let of_the_mill = mill_feeling(&showcase, "peter");
    assert!((of_the_mill + 0.96).abs() < 0.005, "{of_the_mill}");
    // And a tenth villager fears the mill by now, who was told.
    assert_eq!(afraid(&showcase), 10);
    // Bess is a child, and her panel gives a child's pace.
    let bess = showcase
        .village()
        .villagers()
        .iter()
        .find(|villager| villager.name == "bess")
        .unwrap();
    assert_eq!(bess.figure, Figure::Child);
    panel_has(
        &showcase,
        "bess",
        "pace: drives x1.00, moods x2.00, places x2.00, memories x2.00",
    );
}

#[test]
fn the_script_plays_the_same_every_time() {
    let play = || {
        let mut showcase = Showcase::new(1);
        (0..STAGES.len())
            .map(|stage| {
                if stage == pass_start(stage) {
                    showcase = Showcase::new(1);
                }
                play_to(&mut showcase, stage);
                (showcase.village().steps(), showcase.status())
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(play(), play());
}
