//! The village's picture, without a GPU: where things are laid out, and what each stage's frame draws.

use ecs_family::draw::{
    ARC_DOT, DEBT_APART, DEBT_CLEARANCE, DESPAWN_REACH, FamilyView, HEAD_ALONE, HEAD_OFF_LINES,
    LOG_LINES, LOG_WRAP, MAP, VIEWPORT, WEB, WEB_RADIUS, caption, chord_points, counters_text,
    debt_paths, head_points, lineage_rects, log_text, map_point, name_plate, refusal_label_rect,
    tree_slot, web_slot,
};
use ecs_family::sim::{HOME_CORNERS, REPAINT_CREST, REPAINT_FAMILY, REPAINT_STEP, SQUARE_RADIUS};
use ecs_family::{DESPAWN_STEP, REFUSE_STEP, STAGES, Village};
use engine_render::scene::Visual;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn run_to(village: &mut Village, step: u64) {
    while village.step_number() < step {
        village.step();
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt()
}

#[test]
fn every_tree_slot_has_room_for_its_name_in_its_own_column() {
    let mut slots = Vec::new();
    for family in 0..4u8 {
        let left = 20.0 + 290.0 * f64::from(family);
        for place in 0..12 {
            let (x, y) = tree_slot(family, place);
            // A name starts 14 units right of its node and runs about 60 more, at most.
            assert!(
                x - 10.0 >= left && x + 74.0 <= left + 282.0,
                "{family} {place} at {x}"
            );
            assert!((110.0..=500.0).contains(&y), "{family} {place} at {y}");
            slots.push((x, y));
        }
    }
    for (i, a) in slots.iter().enumerate() {
        for b in &slots[i + 1..] {
            let apart = distance(*a, *b);
            assert!(apart >= 40.0, "{a:?} and {b:?} are {apart:.0} apart");
        }
    }
}

#[test]
fn the_map_holds_every_home_and_the_square() {
    let inside = |(x, y): (f64, f64)| {
        x > MAP.0 + 10.0 && x < MAP.0 + MAP.2 - 10.0 && y > MAP.1 + 30.0 && y < MAP.1 + MAP.3 - 10.0
    };
    for (cx, cy) in HOME_CORNERS {
        for (dx, dy) in [(-36.0, -24.0), (36.0, 24.0)] {
            assert!(inside(map_point((cx + dx, cy + dy))));
        }
    }
    for edge in [(SQUARE_RADIUS, 0.0), (0.0, -SQUARE_RADIUS)] {
        assert!(inside(map_point(edge)));
    }
}

#[test]
fn the_web_holds_every_villager_with_room_for_their_names() {
    let slots: Vec<((f64, f64), f64)> = (0..48).map(web_slot).collect();
    for pair in slots.windows(2) {
        // Names run outward along radii; neighbours this far apart don't touch at 15 points.
        assert!(distance(pair[0].0, pair[1].0) >= 21.0);
    }
    let center = (WEB.0 + WEB.2 / 2.0, WEB.1 + WEB.3 / 2.0 + 10.0);
    // A name reaches about 70 units past the ring; all of it stays in the panel.
    for ((x, y), _) in &slots {
        let (dx, dy) = ((x - center.0) / WEB_RADIUS, (y - center.1) / WEB_RADIUS);
        let (fx, fy) = (x + dx * 70.0, y + dy * 70.0);
        assert!(fx > WEB.0 && fx < WEB.0 + WEB.2 && fy > WEB.1 + 30.0 && fy < WEB.1 + WEB.3);
    }
}

#[test]
fn a_chord_stays_inside_the_ring_and_is_continuous() {
    let center = (WEB.0 + WEB.2 / 2.0, WEB.1 + WEB.3 / 2.0 + 10.0);
    for (a, b) in [(0, 24), (3, 9), (10, 40)] {
        let points = chord_points(a, b);
        assert!(points.iter().all(|p| distance(*p, center) <= WEB_RADIUS));
        for pair in points.windows(2) {
            let gap = distance(pair[0], pair[1]);
            assert!(gap <= ARC_DOT, "dots {gap:.2} apart leave a gap");
        }
    }
}

#[test]
fn every_debt_keeps_clear_of_everyone_elses_dot_and_name() {
    let village = Village::new();
    let people = village.villagers();
    let debts = village.debts();
    let paths = debt_paths(&debts, &people);
    let mut all_marks: Vec<Vec<(f64, f64)>> = Vec::new();
    for (&(from, to), path) in debts.iter().zip(&paths) {
        let mut marks: Vec<(f64, f64)> = Vec::new();
        for &((x, y), length, angle) in &path.dashes {
            let (dx, dy) = (
                engine_core::math::cos(angle) * length / 2.0,
                engine_core::math::sin(angle) * length / 2.0,
            );
            marks.extend([(x - dx, y - dy), (x, y), (x + dx, y + dy)]);
        }
        marks.push(path.head.0);
        for (i, v) in people.iter().enumerate() {
            let (left, top, width, height) = name_plate(v);
            let middle = tree_slot(v.family, v.place);
            for &mark in &marks {
                let own = i == from || i == to;
                if own && distance(mark, middle) < 20.0 {
                    continue;
                }
                let (x, y) = mark;
                let inside = x > left && x < left + width && y > top && y < top + height;
                assert!(
                    !inside,
                    "{}'s debt crosses {}'s name at ({x:.0}, {y:.0})",
                    people[from].name, v.name
                );
                if !own {
                    let away = distance(mark, middle);
                    assert!(
                        away >= DEBT_CLEARANCE - 0.5,
                        "{}'s debt passes {away:.0} from {}",
                        people[from].name,
                        v.name
                    );
                }
            }
        }
        // The arrowhead is past halfway along its path, toward the lender: the dash nearest it is in the
        // path's second half.
        let lender = tree_slot(people[to].family, people[to].place);
        let head = path.head.0;
        let nearest = path
            .dashes
            .iter()
            .enumerate()
            .min_by(|x, y| distance(x.1.0, head).total_cmp(&distance(y.1.0, head)))
            .map(|(i, _)| i)
            .unwrap_or(0);
        assert!(
            nearest * 2 >= path.dashes.len(),
            "{}'s arrowhead is at dash {nearest} of {}",
            people[from].name,
            path.dashes.len()
        );
        // Its arrowhead keeps clear of everyone but its own two, so it can't seem to point at them.
        for (i, v) in people.iter().enumerate() {
            if i != from && i != to {
                assert!(
                    distance(head, tree_slot(v.family, v.place)) >= HEAD_ALONE - 0.5,
                    "{}'s arrowhead sits by {}",
                    people[from].name,
                    v.name
                );
            }
        }
        // No two debts run together, except where they meet at their lender.
        for other in &all_marks {
            for &mark in &marks {
                if distance(mark, lender) > 30.0 {
                    for &theirs in other {
                        assert!(
                            distance(mark, theirs) >= DEBT_APART - 3.0,
                            "{}'s debt runs into another at {mark:?}",
                            people[from].name
                        );
                    }
                }
            }
        }
        all_marks.push(marks);
    }
}

#[test]
fn each_stage_has_its_own_caption() {
    let captions: Vec<&str> = STAGES.iter().map(|(_, step)| caption(*step)).collect();
    for (i, a) in captions.iter().enumerate() {
        assert!(!captions[i + 1..].contains(a), "{a}");
    }
}

/// The screen pass's sprites of one size, with their tints' red and green.
fn sprites_sized(view: &FamilyView, size: f64) -> Vec<(f32, f32)> {
    view.scene()
        .frame(1.0, VIEWPORT)
        .screen
        .items
        .iter()
        .filter_map(|item| match &item.visual {
            Visual::Sprite(s) if s.size == (size, size) => Some((s.tint.r, s.tint.g)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_despawn_turns_cut_friendships_red_and_leaves_the_rest() {
    let mut village = Village::new();
    let mut view = FamilyView::new();
    view.sync(&village);
    let people = village.villagers();
    let _ = &people;
    let dots = |pair: &(usize, usize)| chord_points(pair.0, pair.1).len();
    let all: usize = village.friendships().iter().map(dots).sum();
    let arcs = sprites_sized(&view, ARC_DOT);
    assert_eq!(arcs.len(), all, "every friendship's curve");
    run_to(&mut village, DESPAWN_STEP + 1);
    view.sync(&village);
    let arcs = sprites_sized(&view, ARC_DOT);
    let red = arcs.iter().filter(|(r, g)| *r > *g * 3.0).count();
    assert_eq!(arcs.len(), all, "cut curves still show");
    let cut: usize = village.cut_friendships().iter().map(dots).sum();
    assert_eq!(red, cut);
}

#[test]
fn the_refusal_shows_only_once_tried() {
    let texts = |view: &FamilyView| {
        view.scene()
            .frame(1.0, VIEWPORT)
            .screen
            .items
            .iter()
            .filter(|item| matches!(item.visual, Visual::Text { .. }))
            .count()
    };
    let mut village = Village::new();
    let mut view = FamilyView::new();
    run_to(&mut village, REFUSE_STEP);
    view.sync(&village);
    let before = texts(&view);
    run_to(&mut village, REFUSE_STEP + 1);
    view.sync(&village);
    assert_eq!(texts(&view), before + 1, "the refusal's label");
}

#[test]
fn a_sleeping_villager_still_draws_on_its_home() {
    let mut village = Village::new();
    let mut view = FamilyView::new();
    let night = STAGES
        .iter()
        .find(|(name, _)| *name == "6-night")
        .expect("a night still");
    run_to(&mut village, night.1);
    view.sync(&village);
    let frame = view.scene().frame(1.0, VIEWPORT);
    for v in village.villagers().iter().filter(|v| v.alive) {
        let (x, y) = map_point(v.home);
        let drawn: Vec<i32> = frame
            .screen
            .items
            .iter()
            .filter(|item| {
                let t = item.transform.apply((0.0, 0.0));
                (t.0 - x).abs() < 0.5 && (t.1 - y).abs() < 0.5
            })
            .map(|item| item.layer)
            .collect();
        let top = drawn.iter().max().copied().unwrap_or(-1);
        assert!(
            top >= 3,
            "{} sleeps under their home: layers {drawn:?}",
            v.name
        );
    }
    assert!(counters_text(&village).contains("asleep 36"));
}

#[test]
fn the_key_fits_above_the_frames_bottom_and_below_the_log() {
    use ecs_family::draw::{KEY_AT, KEY_SIZE, LINE_EM, LOG_AT, LOG_SIZE, key_text};
    let line = f64::from(KEY_SIZE) * LINE_EM;
    let bottom = KEY_AT.1 + key_text().lines().count() as f64 * line;
    assert!(bottom <= VIEWPORT.1 - 20.0, "the key ends at {bottom:.0}");
    let log_bottom = LOG_AT.1 + LOG_LINES as f64 * f64::from(LOG_SIZE) * LINE_EM;
    assert!(
        log_bottom <= KEY_AT.1,
        "the log's room ends at {log_bottom:.0}"
    );
}

#[test]
fn every_stages_log_fits_its_column_above_the_key() {
    let mut village = Village::new();
    for (name, step) in STAGES.iter().chain(&[("end", ecs_family::END_STEP)]) {
        run_to(&mut village, *step);
        let log = log_text(&village);
        let lines: Vec<&str> = log.lines().collect();
        assert!(lines.len() <= LOG_LINES, "{name}: {} lines", lines.len());
        // About 8 units a character at 16 points, measured on these renders; the column is 620 wide.
        for line in lines {
            assert!(line.chars().count() <= LOG_WRAP, "{name}: {line}");
            assert!(line.chars().count() as f64 * 8.0 <= 620.0, "{name}: {line}");
        }
    }
}

#[test]
fn a_chord_keeps_clear_of_the_other_dots_on_the_ring() {
    let village = Village::new();
    for (a, b) in village.friendships() {
        for (i, point) in chord_points(a, b).iter().enumerate() {
            for other in (0..48).filter(|o| *o != a && *o != b) {
                let (dot, _) = web_slot(other);
                assert!(
                    distance(*point, dot) >= 8.0,
                    "the chord {a}-{b} passes {other}'s dot at point {i}"
                );
            }
        }
    }
}

/// Every lineage line but those of the given villager, as rectangles.
fn other_lines(people: &[ecs_family::Villager], except: usize) -> Vec<(f64, f64, f64, f64)> {
    let mut rects = Vec::new();
    for (child, v) in people.iter().enumerate() {
        if let (_, Some(place)) = ecs_family::sim::lineage_of(v.place) {
            let parent = child - v.place + place;
            // Its siblings' lines share its parent's trunk, so they count as its own.
            let siblings = ecs_family::sim::lineage_of(people[except].place)
                .1
                .map(|place| except - people[except].place + place);
            if child != except && parent != except && Some(parent) != siblings {
                rects.extend(lineage_rects(child, parent, people));
            }
        }
    }
    rects
}

#[test]
fn debts_cross_other_lineage_lines_but_never_follow_them_and_heads_keep_off_them() {
    let village = Village::new();
    let people = village.villagers();
    let debts = village.debts();
    for (&(from, _), path) in debts.iter().zip(debt_paths(&debts, &people)) {
        let rects = other_lines(&people, from);
        let near = |p: (f64, f64), margin: f64| {
            rects.iter().any(|(l, t, w, h)| {
                p.0 > l - margin && p.0 < l + w + margin && p.1 > t - margin && p.1 < t + h + margin
            })
        };
        // Three dashes in a row beside a line would be following it.
        let beside: Vec<bool> = path
            .dashes
            .iter()
            .map(|(middle, _, _)| near(*middle, 4.0))
            .collect();
        for run in beside.windows(3) {
            assert!(
                !run.iter().all(|b| *b),
                "{}'s debt follows a lineage line",
                people[from].name
            );
        }
        for point in head_points(path.head) {
            assert!(
                !near(point, HEAD_OFF_LINES - 0.5),
                "{}'s arrowhead sits on a lineage line",
                people[from].name
            );
        }
    }
}

#[test]
fn no_red_ring_touches_a_live_villager() {
    let mut village = Village::new();
    let mut view = FamilyView::new();
    run_to(&mut village, STAGES[2].1);
    view.sync(&village);
    let live: Vec<(f64, f64)> = village
        .villagers()
        .iter()
        .filter(|v| v.alive)
        .map(|v| map_point(v.at))
        .collect();
    let frame = view.scene().frame(1.0, VIEWPORT);
    let mut red = 0;
    for item in &frame.screen.items {
        if let Visual::Sprite(s) = &item.visual
            && s.tint.r > s.tint.g * 3.0
            && s.size.0 > 20.0
            && s.size.0 < 30.0
        {
            let at = item.transform.apply((0.0, 0.0));
            if at.0 < MAP.0 {
                continue;
            }
            red += 1;
            for dot in &live {
                assert!(
                    distance(at, *dot) >= f64::from(DESPAWN_REACH) - 0.5,
                    "a red ring at {at:?}"
                );
            }
        }
    }
    assert!(red > 0, "some despawn rings show");
}

#[test]
fn every_arrowhead_keeps_clear_of_bystanders_and_no_debt_runs_under_the_refusal_label() {
    let village = Village::new();
    let people = village.villagers();
    let debts = village.debts();
    let lender = &people[village.lender()];
    let paths = debt_paths(&debts, &people);
    let label = refusal_label_rect(tree_slot(lender.family, lender.place), &paths, &people);
    for (&(from, to), path) in debts.iter().zip(&paths) {
        for point in head_points(path.head) {
            for (i, v) in people.iter().enumerate() {
                if i != from && i != to {
                    assert!(
                        distance(point, tree_slot(v.family, v.place)) >= HEAD_ALONE - 0.5,
                        "{}'s arrowhead reaches toward {}",
                        people[from].name,
                        v.name
                    );
                }
            }
        }
        for ((x, y), _, _) in &path.dashes {
            let under =
                *x > label.0 && *x < label.0 + label.2 && *y > label.1 && *y < label.1 + label.3;
            assert!(
                !under,
                "{}'s debt runs under the refusal's label",
                people[from].name
            );
        }
    }
}

#[test]
fn the_counters_name_each_feature_the_demo_added_with_its_count() {
    let mut village = Village::new();
    run_to(&mut village, DESPAWN_STEP + 1);
    let text = counters_text(&village);
    for part in [
        "gone (Removed<InSquare>)",
        "Changed<Position>: ",
        "Added<InSquare>: ",
        "Home hooks: 48 homes taken, 12 freed",
        "crests read through IsA from 4 family prefabs",
        "Up<ChildOf> read 36 surnames this step (sleepers skipped)",
        "cascade visited 36 villagers, parents first (sleepers skipped)",
        "arrived in the last 30 steps, ",
        "query 'Name, (Owes, $l), $l: InSquare': ",
    ] {
        assert!(
            text.contains(part),
            "{part:?} in
{text}"
        );
    }
}

#[test]
fn the_repaint_recolours_every_dot_of_the_family_and_no_other() {
    let mut village = Village::new();
    let mut view = FamilyView::new();
    run_to(&mut village, REPAINT_STEP + 1);
    view.sync(&village);
    let frame = view.scene().frame(1.0, VIEWPORT);
    let tint_at = |(x, y): (f64, f64)| {
        frame
            .screen
            .items
            .iter()
            .filter(|item| {
                let t = item.transform.apply((0.0, 0.0));
                (t.0 - x).abs() < 0.5 && (t.1 - y).abs() < 0.5
            })
            .filter_map(|item| match &item.visual {
                Visual::Sprite(s) => Some((item.layer, (s.tint.r, s.tint.g, s.tint.b))),
                _ => None,
            })
            .max_by_key(|(layer, _)| *layer)
            .map(|(_, tint)| tint)
    };
    let lender = village.lender();
    // The lender's dot sits under the red ring of his refused despawn.
    for (_, v) in village
        .villagers()
        .iter()
        .enumerate()
        .filter(|(i, v)| v.alive && *i != lender)
    {
        let tint = tint_at(tree_slot(v.family, v.place)).expect("a dot");
        let want = if v.family == REPAINT_FAMILY {
            REPAINT_CREST
        } else {
            ecs_family::draw::family_color(v.family)
        };
        assert_eq!(tint, (want[0], want[1], want[2]), "{}'s dot", v.name);
    }
}

#[test]
fn every_ring_name_ends_clear_of_its_dot() {
    use ecs_family::draw::{NAME_SIZE, WEB_NODE, text_width, web_name};
    let village = Village::new();
    for (i, v) in village.villagers().iter().enumerate() {
        let ((x, y), angle) = web_slot(i);
        let (c, s) = (engine_core::math::cos(angle), engine_core::math::sin(angle));
        let name = web_name(i, v.name);
        // The name runs from its translation along its rotation, as wide as the font lays it out.
        let width = text_width(v.name, NAME_SIZE);
        let (dx, dy) = (
            engine_core::math::cos(name.rotation),
            engine_core::math::sin(name.rotation),
        );
        let (sx, sy) = name.translation;
        let near = [(sx, sy), (sx + dx * width, sy + dy * width)]
            .iter()
            .map(|(ex, ey)| (ex - x) * c + (ey - y) * s)
            .fold(f64::INFINITY, f64::min);
        assert!(
            near - WEB_NODE / 2.0 >= 5.0,
            "{}'s name comes within {:.1} of its dot",
            v.name,
            near - WEB_NODE / 2.0
        );
    }
}
