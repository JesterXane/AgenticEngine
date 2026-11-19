//! Living Minds Phase 0 step 17: the showcase's picture and its controls, with no window: the
//! plan, the dots, the heatmap, the inspector's panel and the buttons, drawn into a scene and
//! checked through the test kit's recording backend.

use engine_minds::pace::Pace;
use engine_platform::input::{ActionMap, InputEvent, MouseButton, PointerKind};
use engine_render::backend::RenderBackend;
use engine_render::scene::Scene;
use engine_testkit::render::{RecordingBackend, describe};
use minds_village::plan::region_rect;
use minds_village::region_art::keeps;
use minds_village::show::{
    ACTS_LAYER, ActKind, Action, CASINGS_LAYER, Control, DOTS_LAYER, FIGURES_TEXTURE, HEAT_LAYER,
    REGIONS_LAYER, RING_EDGE_LAYER, RING_LAYER, ROADS_LAYER, SHADOWS_LAYER, SHADOWS_TEXTURE,
    SPEEDS, STRIPS_LAYER, Showcase, act_color, casing_color, dot_color, figure_cell,
    region_texture,
};
use minds_village::sim::Figure;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// What the scene draws, a line an item.
fn drawn(scene: &Scene) -> Vec<String> {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (1920.0, 1080.0)));
    describe(&backend.frames.pop().unwrap())
}

/// The sprites drawn on one layer of the world pass.
fn on_layer(lines: &[String], layer: i32) -> Vec<&String> {
    let prefix = format!("world layer {layer}: sprite ");
    lines
        .iter()
        .filter(|line| line.starts_with(&prefix))
        .collect()
}

/// A step with no input.
fn step(showcase: &mut Showcase) {
    let frame = ActionMap::<Action>::new().take_step();
    showcase.step(&frame);
}

fn steps(showcase: &mut Showcase, count: u32) {
    for _ in 0..count {
        step(showcase);
    }
}

/// The showcase after a first step and sync, as a window's first frame has it.
fn opened() -> Showcase {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    showcase.sync();
    showcase
}

// --- the plan ---

#[test]
fn the_plan_draws_every_road_region_and_villager() {
    let showcase = opened();
    let lines = drawn(showcase.scene());
    // Fourteen roads and thirteen places since the four insides (Nov 16).
    assert_eq!(on_layer(&lines, ROADS_LAYER).len(), 14, "{lines:#?}");
    assert_eq!(on_layer(&lines, REGIONS_LAYER).len(), 13);
    assert_eq!(on_layer(&lines, DOTS_LAYER).len(), 50);
    assert!(
        on_layer(&lines, HEAT_LAYER).is_empty(),
        "nobody feels anything about anywhere yet"
    );
    assert!(on_layer(&lines, RING_LAYER).is_empty(), "nobody is open");
}

/// Each region is named on the map, and a line says how the village stands.
#[test]
fn the_regions_are_named_and_a_line_says_how_things_stand() {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    let texts = showcase.sync();
    let strings: Vec<&str> = texts
        .set
        .iter()
        .map(|(_, spec)| spec.string.as_str())
        .collect();
    for name in [
        "market", "mill", "farm", "green", "ford", "smithy", "chapel", "orchard", "wood",
    ] {
        assert!(
            strings.contains(&name),
            "{name} isn't labelled: {strings:?}"
        );
    }
    assert!(strings.iter().any(|text| text.contains("Fear at the mill")));
    let status = showcase.status();
    assert!(status.contains("0 of 50 fear the mill"), "{status}");
    assert!(status.contains("speed 1x"), "{status}");
    // The status is shown as its two lines.
    for line in showcase.status_lines() {
        assert!(strings.contains(&line.as_str()), "{line:?} isn't shown");
    }
}

/// A calm villager's dot is pale and a frightened one's red, by how afraid of the mill it is.
#[test]
fn a_dot_reddens_with_fear_of_the_mill() {
    let (calm, uneasy, afraid) = (dot_color(0.0), dot_color(0.4), dot_color(0.9));
    assert!(calm.g > 0.7 && calm.b > 0.5, "{calm:?}");
    assert!(
        afraid.r > 0.8 && afraid.g < 0.3 && afraid.b < 0.3,
        "{afraid:?}"
    );
    assert!(uneasy.g < calm.g && uneasy.g > afraid.g, "in between");
    assert_eq!(dot_color(5.0), dot_color(1.0), "no redder than red");
    assert_eq!(dot_color(-1.0), calm, "fondness isn't fear");
}

// --- the controls ---

#[test]
fn the_wolf_button_sends_the_wolf() {
    let mut showcase = opened();
    showcase.act(Control::Wolf);
    step(&mut showcase);
    assert_eq!(showcase.village().attacks(), 1);
}

#[test]
fn the_speed_button_steps_through_the_speeds() {
    let mut showcase = opened();
    assert_eq!(SPEEDS, [1, 8, 120]);
    assert_eq!(showcase.village().speed(), 1);
    showcase.act(Control::Speed);
    assert_eq!(showcase.village().speed(), 8);
    assert!(showcase.status().contains("speed 8x"));
    showcase.act(Control::Speed);
    assert_eq!(showcase.village().speed(), 120);
    showcase.act(Control::Speed);
    assert_eq!(showcase.village().speed(), 1);
}

#[test]
fn next_and_previous_open_villagers_in_turn_and_close_shuts_the_panel() {
    let mut showcase = opened();
    assert_eq!(showcase.opened(), None);
    showcase.act(Control::Next);
    assert_eq!(showcase.opened(), Some("alice"));
    showcase.act(Control::Next);
    assert_eq!(showcase.opened(), Some("agnes"));
    showcase.act(Control::Previous);
    assert_eq!(showcase.opened(), Some("alice"));
    showcase.act(Control::Previous);
    assert_eq!(showcase.opened(), Some("winifred"), "round to the last");
    showcase.act(Control::Next);
    assert_eq!(showcase.opened(), Some("alice"), "and round to the first");
    showcase.act(Control::Close);
    assert_eq!(showcase.opened(), None);
    showcase.act(Control::Previous);
    assert_eq!(
        showcase.opened(),
        Some("winifred"),
        "from nobody, previous is the last"
    );
}

/// A button does its thing when clicked: pressed and released inside it.
#[test]
fn a_click_on_a_button_presses_it() {
    let mut showcase = opened();
    let (x, y) = showcase.button_centre(Control::Wolf);
    let mut map = ActionMap::<Action>::new();
    for event in [
        InputEvent::PointerMoved {
            id: 0,
            kind: PointerKind::Mouse,
            x,
            y,
        },
        InputEvent::PointerDown {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x,
            y,
        },
        InputEvent::PointerUp {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x,
            y,
        },
    ] {
        map.handle(event);
    }
    showcase.step(&map.take_step());
    step(&mut showcase);
    assert_eq!(showcase.village().attacks(), 1);
    // A click on the map, away from every button, does nothing.
    let mut map = ActionMap::<Action>::new();
    for event in [
        InputEvent::PointerDown {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x: 300.0,
            y: 300.0,
        },
        InputEvent::PointerUp {
            id: 0,
            kind: PointerKind::Mouse,
            button: MouseButton::Left,
            x: 300.0,
            y: 300.0,
        },
    ] {
        map.handle(event);
    }
    showcase.step(&map.take_step());
    assert_eq!(showcase.village().attacks(), 1);
}

/// The buttons are drawn, each with its words.
#[test]
fn the_buttons_are_on_the_screen_with_their_words() {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    let texts = showcase.sync();
    let strings: Vec<&str> = texts
        .set
        .iter()
        .map(|(_, spec)| spec.string.as_str())
        .collect();
    for words in [
        "Wolf at the mill",
        "Speed: 1x",
        "Previous villager",
        "Next villager",
        "Close villager",
        "Heatmap: village",
        "Fall ill",
    ] {
        assert!(
            strings.contains(&words),
            "{words:?} isn't among {strings:?}"
        );
    }
    let lines = drawn(showcase.scene());
    let screen_sprites = lines
        .iter()
        .filter(|line| line.starts_with("screen") && line.contains(": sprite "))
        .count();
    assert_eq!(
        screen_sprites,
        7 * 9 + 4,
        "seven buttons, nine sprites each, the three text bands, the dark column, and no panel yet"
    );

    showcase.act(Control::Speed);
    showcase.act(Control::Heat);
    step(&mut showcase);
    let texts = showcase.sync();
    let strings: Vec<&str> = texts
        .set
        .iter()
        .map(|(_, spec)| spec.string.as_str())
        .collect();
    assert!(strings.contains(&"Speed: 8x"), "{strings:?}");
    // With nobody open the map shows the village's feelings either way, so the heatmap button's
    // words don't change (`the_heatmap_button_says_what_the_map_shows` covers what it says).
    assert!(
        !strings.iter().any(|text| text.starts_with("Heatmap: ")),
        "{strings:?}"
    );
}

// --- the inspector ---

/// An open villager has a ring round its dot and its mind on the panel.
#[test]
fn an_open_villager_has_a_ring_and_a_panel() {
    let mut showcase = opened();
    showcase.act(Control::Next);
    step(&mut showcase);
    step(&mut showcase);
    let texts = showcase.sync();
    let lines = drawn(showcase.scene());
    assert_eq!(on_layer(&lines, RING_LAYER).len(), 1);
    let strings: Vec<&str> = texts
        .set
        .iter()
        .map(|(_, spec)| spec.string.as_str())
        .collect();
    assert!(
        strings
            .iter()
            .any(|text| text.starts_with("alice, in farm")),
        "{strings:?}"
    );
    assert!(
        strings.iter().any(|text| text.starts_with("drives: fed ")),
        "{strings:?}"
    );
    let screen_sprites = lines
        .iter()
        .filter(|line| line.starts_with("screen") && line.contains(": sprite "))
        .count();
    assert_eq!(
        screen_sprites,
        8 * 9 + 4,
        "the panel as well as the seven buttons, the three text bands and the dark column"
    );

    showcase.act(Control::Close);
    step(&mut showcase);
    step(&mut showcase);
    showcase.sync();
    assert!(on_layer(&drawn(showcase.scene()), RING_LAYER).is_empty());
}

// --- the attack, on the map ---

/// The mill's wash on the map as it is drawn: its tint, premultiplied, if it has one. A region
/// the village feels nothing about has no wash.
fn mill_wash(lines: &[String]) -> Option<[f32; 4]> {
    let rect = region_rect("mill").expect("the mill is on the plan");
    let at = format!("at ({:.2}, {:.2})", rect.x, rect.y);
    let wash = on_layer(lines, HEAT_LAYER)
        .into_iter()
        .find(|line| line.contains(&at))?;
    let tint = wash.split_once(" tint (").unwrap().1;
    let parts: Vec<f32> = tint
        .trim_end_matches(')')
        .split(", ")
        .map(|part| part.parse().unwrap())
        .collect();
    Some([parts[0], parts[1], parts[2], parts[3]])
}

/// After the wolf comes, the mill is tinted red on the map, the dots of those who fear it
/// redden, and the line counts them. Before it the mill has no wash; other places do, since
/// kindness and quarrels move how the village feels about where they happen (Nov 14).
#[test]
fn after_the_attack_the_mill_is_red_and_the_frightened_are_counted() {
    let mut showcase = opened();
    // Four game minutes at eight times speed, so the mill is busy when the wolf comes.
    showcase.act(Control::Speed);
    steps(&mut showcase, 4 * 60 * 60 / 8);
    showcase.sync();
    assert_eq!(mill_wash(&drawn(showcase.scene())), None);

    showcase.act(Control::Wolf);
    // Four game minutes on (one before the slower needs of routines build 2, Nov 18), so the
    // news has spread far enough for the wash to show.
    steps(&mut showcase, 4 * 60 * 60 / 8);
    showcase.sync();
    let lines = drawn(showcase.scene());
    let wash = mill_wash(&lines).expect("the mill is felt about");
    // Red, premultiplied: more red than green or blue, and strong enough to see.
    assert!(
        wash[0] > wash[1] * 3.0 && wash[0] > wash[2] * 3.0 && wash[3] > 0.1,
        "{wash:?}"
    );

    let status = showcase.status();
    let afraid: u32 = status
        .split(" of 50 fear")
        .next()
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    // Those who saw it, and by four minutes on a few who have heard.
    assert!(afraid >= 9, "{status}");
    assert!(status.contains("1 wolf attack"), "{status}");
    let reddened = on_layer(&lines, DOTS_LAYER)
        .iter()
        .filter(|line| line.contains(" tint ("))
        .count();
    // A calm villager's figure keeps its own colours; a frightened one is tinted. The status
    // line counts those afraid past a threshold, so at least that many are tinted.
    assert!(
        reddened >= afraid as usize && reddened <= 50,
        "{reddened} figures are tinted and {afraid} villagers are afraid"
    );
}

/// Under fast-forward the red goes from the map.
#[test]
fn under_fast_forward_the_red_fades_from_the_map() {
    let mut showcase = opened();
    showcase.act(Control::Speed);
    steps(&mut showcase, 4 * 60 * 60 / 8);
    showcase.act(Control::Wolf);
    steps(&mut showcase, 2 * 60 * 60 / 8);
    showcase.act(Control::Speed);
    assert_eq!(showcase.village().speed(), 120);
    // The wolf's red is gone: nobody fears the mill at hour 4, and the wash is near nothing at
    // least once in hours 3 to 6. The wash is not steady after the wolf, since quarrels at the
    // mill sour it again for a while (`DECISIONS.md`, Nov 18, "the quietest of hours 3 to 6").
    let mut washes = Vec::new();
    for hour in 1..=6 {
        steps(&mut showcase, 3600 * 60 / 120);
        showcase.sync();
        if hour >= 3 {
            let wash = mill_wash(&drawn(showcase.scene())).map_or(0.0, |wash| wash[3]);
            washes.push(wash);
        }
        if hour == 4 {
            assert!(
                showcase.status().contains("0 of 50 fear the mill"),
                "{}",
                showcase.status()
            );
        }
    }
    let quietest = washes.iter().copied().fold(f32::INFINITY, f32::min);
    assert!(quietest <= 0.02, "hours 3 to 6: {washes:?}");
}

/// The status line wraps inside its column, not off the edge of the screen. Found on the first
/// real render.
#[test]
fn the_status_is_two_lines_in_its_column() {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    let texts = showcase.sync();
    let lines = showcase.status_lines();
    assert_eq!(lines.join("; "), showcase.status());
    assert!(lines[0].ends_with("speed 1x"), "{lines:?}");
    assert!(lines[1].starts_with("0 of 50 fear the mill"), "{lines:?}");
    for line in &lines {
        let (_, spec) = texts
            .set
            .iter()
            .find(|(_, spec)| &spec.string == line)
            .unwrap_or_else(|| panic!("{line:?} isn't shown"));
        let width = spec.max_width.expect("a width to wrap at");
        assert!(width > 300.0 && width <= 540.0, "{width}");
    }
}

// --- pace: falling ill ---

fn strings(showcase: &mut Showcase) -> Vec<String> {
    showcase
        .sync()
        .set
        .iter()
        .map(|(_, spec)| spec.string.clone())
        .collect()
}

/// The seventh button makes the open villager fall ill, which halves its pace, and then says
/// "Recover". It always speaks for the villager that is open.
#[test]
fn the_ill_button_changes_the_open_villagers_pace() {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    assert!(strings(&mut showcase).contains(&"Fall ill".to_owned()));

    // With nobody open it does nothing.
    showcase.act(Control::Ill);
    let nobody_ill = showcase
        .village()
        .villagers()
        .iter()
        .all(|villager| !showcase.village().is_ill(villager.entity));
    assert!(nobody_ill);

    // The second villager, agnes, is a woman with no pace of her own.
    showcase.act(Control::Next);
    showcase.act(Control::Next);
    assert_eq!(showcase.opened(), Some("agnes"));
    showcase.act(Control::Ill);
    let agnes = showcase.village().villagers()[1].entity;
    assert!(showcase.village().is_ill(agnes));
    assert_eq!(
        showcase.village().pace(agnes),
        Pace::new(0.5, 0.5, 0.5, 0.5)
    );
    steps(&mut showcase, 2);
    let shown = strings(&mut showcase);
    assert!(shown.contains(&"Recover".to_owned()), "{shown:?}");
    assert!(
        shown.iter().any(|line| line.starts_with("pace: ")),
        "the panel shows her pace: {shown:?}"
    );

    // Another villager is open: the button speaks for that one.
    showcase.act(Control::Next);
    steps(&mut showcase, 2);
    assert!(strings(&mut showcase).contains(&"Fall ill".to_owned()));
    showcase.act(Control::Previous);
    steps(&mut showcase, 2);
    assert!(strings(&mut showcase).contains(&"Recover".to_owned()));

    // And she recovers.
    showcase.act(Control::Ill);
    assert!(!showcase.village().is_ill(agnes));
    assert_eq!(showcase.village().pace(agnes), Pace::STEADY);
    steps(&mut showcase, 2);
    assert!(strings(&mut showcase).contains(&"Fall ill".to_owned()));
}

/// An elder's panel shows the pace the people document gave her.
#[test]
fn an_elders_panel_shows_her_pace() {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    showcase.act(Control::Next);
    assert_eq!(showcase.opened(), Some("alice"));
    steps(&mut showcase, 2);
    let shown = strings(&mut showcase);
    assert!(
        shown
            .iter()
            .any(|line| line == "pace: drives x1.00, moods x0.50, places x0.50, memories x0.50"),
        "{shown:?}"
    );
}

// --- the villagers as figures ---

/// Each villager is drawn as its figure, a sprite of the figures' texture and not a dot, and
/// each of the four figures has its own cell of that texture.
#[test]
fn villagers_are_drawn_as_their_figures() {
    let showcase = opened();
    let lines = drawn(showcase.scene());
    let villagers = on_layer(&lines, DOTS_LAYER);
    assert_eq!(villagers.len(), 50);
    let figures = format!("sprite texture {FIGURES_TEXTURE}");
    for line in villagers {
        assert!(line.contains(&figures), "{line}");
    }
    let cells: Vec<_> = Figure::ALL.into_iter().map(figure_cell).collect();
    for (at, cell) in cells.iter().enumerate() {
        assert_eq!((cell.width, cell.height), (64.0, 96.0));
        assert_eq!(cell.y, 0.0);
        for other in &cells[at + 1..] {
            assert!((cell.x - other.x).abs() >= 64.0, "two figures share a cell");
        }
    }
    for (villager, node_figure) in showcase
        .village()
        .villagers()
        .iter()
        .zip(showcase.figures())
    {
        assert_eq!(villager.figure, node_figure, "{}", villager.name);
    }
}

/// A calm villager is drawn in its figure's own colours, and a frightened one reddened.
#[test]
fn a_calm_villager_keeps_its_figures_own_colours() {
    let calm = dot_color(0.0);
    assert_eq!((calm.r, calm.g, calm.b, calm.a), (1.0, 1.0, 1.0, 1.0));
}

// --- the regions' pictures ---

/// A region the owner kept pictures for shows the one the seed picks, and a region with none
/// stays a plain rectangle. Each name has a dark strip behind it, so it reads over a picture.
#[test]
fn a_region_shows_the_kept_picture_the_seed_picks() {
    let showcase = opened();
    let lines = drawn(showcase.scene());
    let regions = on_layer(&lines, REGIONS_LAYER);
    // Thirteen since the four insides became places of their own (Nov 16).
    assert_eq!(regions.len(), 13);
    let mut pictured = 0;
    for name in showcase.village().regions() {
        let texture = region_texture(1, name);
        assert_eq!(texture.is_some(), keeps(name) > 0, "{name}");
        if let Some(texture) = texture {
            pictured += 1;
            let shows = format!("sprite texture {texture} at ");
            assert_eq!(
                regions.iter().filter(|line| line.contains(&shows)).count(),
                1,
                "{name}: {regions:#?}"
            );
        }
    }
    assert!(pictured >= 7, "{pictured} regions have pictures");
    // Another seed, another village: some region shows a different keep.
    let differs = showcase
        .village()
        .regions()
        .iter()
        .any(|name| region_texture(1, name) != region_texture(2, name));
    assert!(differs);
    assert_eq!(
        on_layer(&lines, STRIPS_LAYER).len(),
        13,
        "a strip behind every name, thirteen since the four insides (Nov 16)"
    );
}

// --- the figures' shadows ---

/// Each villager has a soft dark shadow behind its figure, at the figure's own place, so a pale
/// figure reads on a pale picture. It goes where the figure goes.
#[test]
fn every_figure_has_a_shadow_at_its_own_place() {
    let mut showcase = opened();
    for round in 0..2 {
        let lines = drawn(showcase.scene());
        let place = |line: &String| {
            line.split(" at (")
                .nth(1)
                .unwrap()
                .split(')')
                .next()
                .unwrap()
                .to_owned()
        };
        let mut figures: Vec<String> = on_layer(&lines, DOTS_LAYER)
            .into_iter()
            .map(place)
            .collect();
        let shadows = on_layer(&lines, SHADOWS_LAYER);
        assert_eq!(shadows.len(), 50);
        let texture = format!("sprite texture {SHADOWS_TEXTURE} at ");
        assert!(
            shadows.iter().all(|line| line.contains(&texture)),
            "{shadows:#?}"
        );
        let mut under: Vec<String> = shadows.into_iter().map(place).collect();
        figures.sort();
        under.sort();
        assert_eq!(figures, under, "round {round}");
        // And again once villagers have walked.
        steps(&mut showcase, 600);
        showcase.sync();
    }
}

// --- what the independent review of the stills found (Nov 12) ---

/// The tint tells a little fear from a lot: a villager the status counts as afraid (from 0.25,
/// since Nov 14: a quarrel seen at the mill sours it by 0.1 and is not fear) is visibly tinted,
/// and one who fears the mill by half is clearly paler than one who fears it wholly.
#[test]
fn the_tint_tells_a_little_fear_from_a_lot() {
    let (calm, counted, half, whole) = (
        dot_color(0.24),
        dot_color(0.26),
        dot_color(0.5),
        dot_color(1.0),
    );
    assert_eq!(
        calm,
        dot_color(0.0),
        "under the status's threshold: no tint"
    );
    assert!(
        counted.g < 0.8,
        "counted as afraid, and it shows: {counted:?}"
    );
    assert!(half.g < counted.g - 0.2, "{half:?}");
    assert!(
        whole.g < half.g - 0.3,
        "half and whole differ: {half:?} {whole:?}"
    );
}

/// The ring round the open villager is above the figures, so a crowd can't hide it. The bars
/// behind the names are under the figures, so a villager walking in at the top of a region
/// isn't hidden by one (the reviewer's second pass found the open villager dimmed under a bar).
#[test]
fn the_ring_is_above_the_figures_and_the_name_bars_under_them() {
    const {
        assert!(RING_LAYER > DOTS_LAYER);
        // The bars are over the heat and under the figures; the names themselves are over all.
        assert!(STRIPS_LAYER > HEAT_LAYER && STRIPS_LAYER < SHADOWS_LAYER);
        assert!(SHADOWS_LAYER < DOTS_LAYER);
    };
}

/// The heatmap button says what the map shows: the open villager's feelings only when it is set
/// to those and a villager is open, and the village's otherwise.
#[test]
fn the_heatmap_button_says_what_the_map_shows() {
    let mut showcase = Showcase::new(1);
    let said = |showcase: &mut Showcase| {
        steps(showcase, 2);
        let shown = strings(showcase);
        shown
            .into_iter()
            .find(|line| line.starts_with("Heatmap: "))
            .expect("the heatmap button")
    };
    assert_eq!(said(&mut showcase), "Heatmap: village", "nobody is open");
    showcase.act(Control::Next);
    assert_eq!(said(&mut showcase), "Heatmap: open villager");
    showcase.act(Control::Heat);
    assert_eq!(said(&mut showcase), "Heatmap: village");
    showcase.act(Control::Heat);
    assert_eq!(said(&mut showcase), "Heatmap: open villager");
    showcase.act(Control::Close);
    assert_eq!(
        said(&mut showcase),
        "Heatmap: village",
        "nobody is open again"
    );
}

/// Three notes under the map say what the marks mean, how many have arrived at the mill and at
/// the ford, and who is open, as what figure, and whether ill.
#[test]
fn the_notes_under_the_map_say_what_the_picture_cannot() {
    let mut showcase = Showcase::new(1);
    showcase.act(Control::Speed);
    steps(&mut showcase, 900);
    let [legend, arrived, open] = showcase.notes();
    assert!(legend.contains("Redder") && legend.contains("heatmap") && legend.contains("ring"));
    // The wash is not only red any more: kindness makes a place liked (Nov 14).
    assert!(legend.contains("red fear, green liking"), "{legend}");
    // Whose feeling the wash is: the village's, or the open villager's (the review of build
    // 10's stills found a caption that read an open villager's wash as the village's).
    assert!(
        legend.contains("how the village or the open villager feels about it"),
        "{legend}"
    );
    // And the third note says what a line between two villagers is.
    const LINES: &str = " A line joins two villagers while one does something to the other: red a quarrel, green a kindness, blue making peace.";
    let mill = showcase.village().region("mill");
    let ford = showcase.village().region("ford");
    let (before_mill, before_ford) = (
        showcase.village().arrivals(mill),
        showcase.village().arrivals(ford),
    );
    assert_eq!(
        arrived,
        format!(
            "Arrived so far: {before_mill} at the mill, {before_ford} at the ford (the long way round)."
        )
    );
    assert!(before_mill > 0);
    // After a wolf the note counts what came before it and what has come since, so the bend in
    // the villagers' paths can be read off one still.
    showcase.act(Control::Wolf);
    steps(&mut showcase, 900);
    assert_eq!(
        showcase.notes()[1],
        format!(
            "Arrived before the wolf: {before_mill} at the mill, {before_ford} at the ford. Since: {} at the mill, {} at the ford (the long way round).",
            showcase.village().arrivals(mill) - before_mill,
            showcase.village().arrivals(ford) - before_ford
        )
    );
    assert_eq!(open, format!("Nobody is open.{LINES}"));

    showcase.act(Control::Next);
    assert_eq!(
        showcase.notes()[2],
        format!("Open: alice, an elder.{LINES}")
    );
    showcase.act(Control::Next);
    showcase.act(Control::Ill);
    assert_eq!(
        showcase.notes()[2],
        format!("Open: agnes, a woman, ill.{LINES}")
    );
    // And they are on the screen.
    steps(&mut showcase, 2);
    let shown = strings(&mut showcase);
    for note in showcase.notes() {
        assert!(shown.contains(&note), "{note:?} isn't shown: {shown:?}");
    }
}

/// Each note is one line: the notes are 24 pixels apart, so one that wraps is drawn over the
/// next. (A longer legend did exactly that in a still, Nov 14.) Checked with the font the
/// showcase draws with, for every villager open and for one of them ill.
#[test]
fn each_note_under_the_map_fits_on_one_line() {
    use engine_render::text::{Font, layout};
    let font = Font::parse(include_str!("../../../assets/fonts/noto-sans.msdf.txt")).unwrap();
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    let one_line = |showcase: &mut Showcase| {
        let texts = showcase.sync();
        for note in showcase.notes() {
            let Some((_, spec)) = texts.set.iter().find(|(_, spec)| spec.string == note) else {
                continue; // unchanged since the last sync, and checked then
            };
            let laid = layout(&font, spec).unwrap();
            assert_eq!(laid.lines, 1, "{note:?} wraps");
        }
    };
    one_line(&mut showcase);
    let names: Vec<String> = showcase
        .village()
        .villagers()
        .iter()
        .map(|villager| villager.name.clone())
        .collect();
    for name in &names {
        assert!(showcase.open_named(name));
        one_line(&mut showcase);
    }
    let longest = names.iter().max_by_key(|name| name.len()).unwrap();
    assert!(showcase.open_named(longest));
    showcase.act(Control::Ill);
    assert!(showcase.notes()[2].contains(", ill."));
    one_line(&mut showcase);
    // And after the wolf, when the second note is at its longest.
    showcase.act(Control::Wolf);
    step(&mut showcase);
    assert!(showcase.notes()[1].starts_with("Arrived before the wolf"));
    one_line(&mut showcase);
}

// --- acts between villagers (Living Minds Phase 1 step 2d, build 10) ---

fn name(showcase: &Showcase, villager: usize) -> &str {
    &showcase.village().villagers()[villager].name
}

/// While one villager does something to another, a line joins the two, coloured by what the
/// act is. At the speed the showcase opens at, with the slower needs of routines build 2 and the
/// households of build 3 (Nov 18), seed 1's first is Giles comforting Daniel, from step 1,446 for
/// the 8 seconds a comfort takes; with each villager's own sleep timing of build 5 and villagers
/// turning away from what has no room (Nov 18) the first two at once, since the habits of build 6, are Margery
/// comforting Francis beside Peter quarrelling with Barnaby, from step 140,044, until Margery's ends
/// at 140,171.
#[test]
fn an_act_between_two_villagers_is_drawn_as_a_line_between_them() {
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    assert!(showcase.act_lines().is_empty());
    assert!(on_layer(&drawn(showcase.scene()), ACTS_LAYER).is_empty());
    // Up to step 1,445 nothing yet; a step later the first comfort has begun.
    steps(&mut showcase, 1444);
    assert!(showcase.act_lines().is_empty());
    step(&mut showcase);
    let named = |showcase: &Showcase| -> Vec<(String, String, ActKind)> {
        showcase
            .act_lines()
            .iter()
            .map(|line| {
                (
                    name(showcase, line.from).to_owned(),
                    name(showcase, line.to).to_owned(),
                    line.kind,
                )
            })
            .collect()
    };
    let first = ("giles".to_owned(), "daniel".to_owned(), ActKind::Kindness);
    assert_eq!(named(&showcase), std::slice::from_ref(&first));
    assert_eq!(on_layer(&drawn(showcase.scene()), ACTS_LAYER).len(), 1);
    // It lasts its 8 seconds, to step 1,926, and then its line is gone.
    steps(&mut showcase, 479);
    assert_eq!(named(&showcase), std::slice::from_ref(&first));
    step(&mut showcase);
    assert!(named(&showcase).is_empty());
    assert!(on_layer(&drawn(showcase.scene()), ACTS_LAYER).is_empty());
    // Two at once from step 140,044, until Margery's ends at 140,171.
    steps(&mut showcase, 140_044 - 1926);
    let margery = (
        "margery".to_owned(),
        "francis".to_owned(),
        ActKind::Kindness,
    );
    let peter = ("peter".to_owned(), "barnaby".to_owned(), ActKind::Quarrel);
    assert_eq!(named(&showcase), [margery, peter.clone()]);
    assert_eq!(on_layer(&drawn(showcase.scene()), ACTS_LAYER).len(), 2);
    steps(&mut showcase, 140_171 - 140_044);
    assert_eq!(named(&showcase), [peter]);
    assert_eq!(on_layer(&drawn(showcase.scene()), ACTS_LAYER).len(), 1);
}

/// A talk is not an act done to someone: it changes only the talker, and has no line.
#[test]
fn a_talk_has_no_line() {
    let mut showcase = Showcase::new(1);
    // Two game seconds in, villagers are already talking, and nobody has yet done anything
    // to anyone.
    steps(&mut showcase, 120);
    assert!(showcase.village().summary().acting > 0);
    assert!(showcase.act_lines().is_empty());
}

#[test]
fn a_line_is_coloured_by_what_the_act_is() {
    let colors = [
        act_color(ActKind::Quarrel),
        act_color(ActKind::Kindness),
        act_color(ActKind::Peace),
        act_color(ActKind::Other),
    ];
    for (at, color) in colors.iter().enumerate() {
        for other in &colors[at + 1..] {
            assert_ne!(color, other);
        }
    }
    // A quarrel is the red one, a kindness the green, making peace the blue.
    let (quarrel, kindness, peace) = (colors[0], colors[1], colors[2]);
    assert!(quarrel.r > quarrel.g && quarrel.r > quarrel.b);
    assert!(kindness.g > kindness.r && kindness.g > kindness.b);
    assert!(peace.b > peace.r && peace.b > peace.g);
}

#[test]
fn the_lines_are_above_the_figures_and_under_the_ring() {
    const {
        assert!(ACTS_LAYER > DOTS_LAYER && ACTS_LAYER < RING_LAYER);
    };
}

/// The ring is pale (241, 235, 192 as drawn), and on a pale picture it was nearly lost: the
/// second review of build 10's stills found its left arc almost invisible on cloud and on
/// grass. So it has a dark ring under it, a little larger, that shows as an edge round it.
#[test]
fn the_ring_has_a_dark_edge_under_it() {
    const {
        assert!(RING_EDGE_LAYER > ACTS_LAYER && RING_EDGE_LAYER < RING_LAYER);
    };
    let mut showcase = Showcase::new(1);
    step(&mut showcase);
    assert!(on_layer(&drawn(showcase.scene()), RING_EDGE_LAYER).is_empty());
    assert!(showcase.open_named("martha"));
    step(&mut showcase);
    // The ring and its edge are shown when the showcase next syncs its texts.
    showcase.sync();
    let sprite = |layer: i32| -> (f64, f64, engine_render::color::Color, (f64, f64)) {
        let frame = showcase.scene().frame(1.0, (1920.0, 1080.0));
        let found = frame
            .world
            .items
            .iter()
            .find_map(|item| match &item.visual {
                engine_render::scene::Visual::Sprite(sprite) if item.layer == layer => {
                    Some((sprite.size.0, sprite.size.1, sprite.tint, sprite.anchor))
                }
                _ => None,
            });
        found.expect("a sprite on the layer")
    };
    let (ring, edge) = (sprite(RING_LAYER), sprite(RING_EDGE_LAYER));
    // Six pixels wider and taller, about the same middle, and dark.
    assert!((edge.0 - ring.0 - 6.0).abs() < 0.01 && (edge.1 - ring.1 - 6.0).abs() < 0.01);
    assert_eq!(edge.3, ring.3);
    assert!(edge.2.r < 0.1 && edge.2.g < 0.1 && edge.2.b < 0.1 && edge.2.a > 0.8);
    // Drawn at the same place as the ring.
    let frame = drawn(showcase.scene());
    let place = |layer: i32| -> String {
        let line = on_layer(&frame, layer)[0];
        let at = line.find(" at (").expect("a place");
        line[at..line[at..].find(')').unwrap() + at + 1].to_owned()
    };
    assert_eq!(place(RING_EDGE_LAYER), place(RING_LAYER));
    // And gone with it.
    showcase.act(Control::Close);
    step(&mut showcase);
    showcase.sync();
    assert!(on_layer(&drawn(showcase.scene()), RING_EDGE_LAYER).is_empty());
}

/// A red line on a wash of fear, or a green one on a wash of liking, is nearly the wash's own
/// colour (the review of build 10's stills measured a quarrel's line at 240, 114, 95 on a wash
/// of 222, 108, 86). So each line has a dark casing under it, wider than the line by two pixels
/// a side, that reads on any wash.
#[test]
fn each_line_has_a_dark_casing_under_it() {
    const {
        assert!(CASINGS_LAYER > DOTS_LAYER && CASINGS_LAYER < ACTS_LAYER);
    };
    let dark = casing_color();
    assert!(dark.r < 0.1 && dark.g < 0.1 && dark.b < 0.1 && dark.a > 0.8);
    let mut showcase = Showcase::new(1);
    steps(&mut showcase, 1445);
    assert!(on_layer(&drawn(showcase.scene()), CASINGS_LAYER).is_empty());
    // The first comfort begins (routines build 2's slower needs, Nov 18), and later two at
    // once: a casing for each.
    step(&mut showcase);
    let frame = drawn(showcase.scene());
    let (lines, casings) = (
        on_layer(&frame, ACTS_LAYER),
        on_layer(&frame, CASINGS_LAYER),
    );
    assert_eq!((lines.len(), casings.len()), (1, 1));
    // The casing is the line's rectangle grown by two pixels on every side, turned as it is.
    let sprite = |layer: i32| -> (f64, f64, engine_render::color::Color) {
        let frame = showcase.scene().frame(1.0, (1920.0, 1080.0));
        let found = frame
            .world
            .items
            .iter()
            .find_map(|item| match &item.visual {
                engine_render::scene::Visual::Sprite(sprite) if item.layer == layer => {
                    Some((sprite.size.0, sprite.size.1, sprite.tint))
                }
                _ => None,
            });
        found.expect("a sprite on the layer")
    };
    let (line, casing) = (sprite(ACTS_LAYER), sprite(CASINGS_LAYER));
    assert!(
        (casing.0 - line.0 - 4.0).abs() < 0.01,
        "{line:?} {casing:?}"
    );
    assert!(
        (casing.1 - line.1 - 4.0).abs() < 0.01,
        "{line:?} {casing:?}"
    );
    assert_eq!(casing.2, dark);
    steps(&mut showcase, 140_044 - 1446);
    assert_eq!(on_layer(&drawn(showcase.scene()), CASINGS_LAYER).len(), 2);
    // When a line goes, its casing goes with it.
    steps(&mut showcase, 140_171 - 140_044);
    assert_eq!(on_layer(&drawn(showcase.scene()), ACTS_LAYER).len(), 1);
    assert_eq!(on_layer(&drawn(showcase.scene()), CASINGS_LAYER).len(), 1);
}

/// The open villager's panel ends on the screen, whoever is open. With acts between villagers
/// a mind soon holds thirty relationships, sixteen beliefs and eight memories, and the long
/// form of its view ran off the bottom of the first stills taken with them; the showcase's
/// panel shows the short form (Living Minds Phase 1 step 2d, build 10).
#[test]
fn an_open_villagers_panel_ends_on_the_screen() {
    let mut showcase = Showcase::new(1);
    assert_eq!(showcase.panel_bottom(), None, "nobody is open");
    // Thirty-two game minutes at eight times speed, by when minds are full (two before the
    // slower needs of routines build 2, Nov 18).
    showcase.act(Control::Speed);
    steps(&mut showcase, 32 * 60 * 60 / 8);
    let names: Vec<String> = showcase
        .village()
        .villagers()
        .iter()
        .map(|villager| villager.name.clone())
        .collect();
    let mut tallest: f64 = 0.0;
    for name in &names {
        assert!(showcase.open_named(name));
        steps(&mut showcase, 2);
        let bottom = showcase.panel_bottom().expect("someone is open");
        assert!(bottom <= 1080.0, "{name}'s panel ends at {bottom}");
        tallest = tallest.max(bottom);
    }
    // And it is a panel worth the room: the fullest comes within a hundred pixels of the bottom.
    assert!(tallest > 980.0, "{tallest}");
}
