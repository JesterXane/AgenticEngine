//! The Family tree's village, headless (`DECISIONS.md`, "ECS Phase 2 showcase, Family tree", and "ECS
//! Phase 2 demo, how the village shows them"): its lineages and social web, each cleanup policy at its
//! stage, the square's reactive query, the dawn bell's staggered wakes, and the prefabs, hooks,
//! messages, removals, change filters, `Up`, cascade and query variables the demo added.

use ecs_family::sim::{CRESTS, REPAINT_CREST, REPAINT_FAMILY, REPAINT_STEP, SPOT_GAP};
use ecs_family::{
    BELL_FAMILIES, DESPAWN_STEP, DUSK_STEP, FAMILIES, REFUSE_STEP, STAGES, SURNAMES, Village,
    bell_step,
};
use engine_ecs::relation::IsA;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn run_to(village: &mut Village, step: u64) {
    while village.step_number() < step {
        village.step();
    }
}

#[test]
fn the_village_starts_with_four_lineages_a_web_and_debts() {
    let village = Village::new();
    let people = village.villagers();
    assert_eq!(people.len(), 48);
    for family in 0..FAMILIES {
        let members: Vec<_> = people.iter().filter(|v| v.family == family).collect();
        assert_eq!(members.len(), 12);
        let by_generation = |g: u8| members.iter().filter(|v| v.generation == g).count();
        assert_eq!(
            (by_generation(0), by_generation(1), by_generation(2)),
            (1, 3, 8)
        );
    }
    // Every child's parent is one generation up, in its own family.
    let lineage = village.lineage();
    assert_eq!(lineage.len(), 4 * 11);
    for (child, parent) in &lineage {
        assert_eq!(people[*child].family, people[*parent].family);
        assert_eq!(people[*child].generation, people[*parent].generation + 1);
    }
    assert!(village.friendships().len() >= 24);
    let lender = village.lender();
    assert!(village.debts().iter().all(|(_, to)| *to == lender));
    assert!(village.debts().len() >= 4);
}

#[test]
fn the_same_timeline_reaches_the_same_hash() {
    let mut one = Village::new();
    let mut two = Village::new();
    run_to(&mut one, 500);
    run_to(&mut two, 500);
    assert_eq!(one.hash(), two.hash());
    assert_ne!(one.hash(), Village::new().hash(), "it moved");
}

#[test]
fn walkers_entering_and_leaving_the_square_fire_the_reactive_query() {
    let mut village = Village::new();
    run_to(&mut village, STAGES[1].1);
    let tally = village.tally();
    let inside = village.villagers().iter().filter(|v| v.in_square).count() as u64;
    assert!(inside >= 10, "a busy square: {inside}");
    assert_eq!(
        tally.arrivals - tally.departures,
        inside,
        "each arrival and departure rang once"
    );
    run_to(&mut village, DESPAWN_STEP - 1);
    let tally = village.tally();
    let inside = village.villagers().iter().filter(|v| v.in_square).count() as u64;
    assert_eq!(tally.arrivals - tally.departures, inside);
}

#[test]
fn despawning_a_lineage_head_takes_the_lineage_and_cuts_its_friendships() {
    let mut village = Village::new();
    run_to(&mut village, DESPAWN_STEP - 1);
    let friendships = village.friendships().len();
    let to_cut = village
        .friendships()
        .iter()
        .filter(|(a, b)| village.villagers()[*a].family == 0 || village.villagers()[*b].family == 0)
        .count();
    let debts = village.debts().len();
    assert!(to_cut > 0);
    run_to(&mut village, DESPAWN_STEP + 1);
    let people = village.villagers();
    assert_eq!(people.iter().filter(|v| v.alive).count(), 36);
    assert!(people.iter().filter(|v| v.family == 0).all(|v| !v.alive));
    assert_eq!(village.ghosts().len(), 12, "ChildOf despawned all twelve");
    assert_eq!(village.friendships().len(), friendships - to_cut);
    assert_eq!(
        village.cut_friendships().len(),
        to_cut,
        "Friends removed the pairs"
    );
    assert!(village.debts().len() < debts, "their debts went with them");
    assert!(village.debts().iter().all(|(from, _)| people[*from].alive));
}

#[test]
fn the_lender_cant_leave_while_anyone_owes_them() {
    let mut village = Village::new();
    run_to(&mut village, REFUSE_STEP + 1);
    let lender = village.lender();
    assert!(village.villagers()[lender].alive, "the despawn was refused");
    let refusal = village.refusal().expect("refused");
    assert!(
        refusal.contains(village.villagers()[lender].name),
        "{refusal}"
    );
    for (from, _) in village.debts() {
        assert!(
            refusal.contains(village.villagers()[from].name),
            "{refusal}"
        );
    }
}

#[test]
fn at_dusk_everyone_sleeps_and_queries_skip_them() {
    let mut village = Village::new();
    run_to(&mut village, DUSK_STEP + 2);
    let people = village.villagers();
    assert!(people.iter().filter(|v| v.alive).all(|v| v.asleep));
    assert!(
        people.iter().filter(|v| v.alive).all(|v| !v.in_square),
        "all home by dusk"
    );
    assert_eq!(
        village.tally().walked_last_step,
        0,
        "the walk system reached no sleeper"
    );
}

#[test]
fn the_dawn_bell_wakes_each_family_in_turn() {
    let mut village = Village::new();
    for (turn, family) in BELL_FAMILIES.iter().enumerate() {
        let step = bell_step(turn);
        run_to(&mut village, step - 1);
        let awake = |v: &Village| {
            v.villagers()
                .iter()
                .filter(|p| p.alive && p.family == *family && !p.asleep)
                .count()
        };
        assert_eq!(awake(&village), 0, "family {family} sleeps before its bell");
        run_to(&mut village, step);
        assert_eq!(awake(&village), 12, "family {family} woke at step {step}");
        assert_eq!(village.tally().wakes, 12 * (turn as u64 + 1));
    }
    let walked = village.tally().walked_last_step;
    assert_eq!(walked, 36, "everyone awake is walked again");
}

#[test]
fn no_two_walkers_stand_on_one_spot_in_the_square() {
    let mut village = Village::new();
    // Those standing still in the square from one step to the next are at their spots.
    run_to(&mut village, 320);
    let before = village.villagers();
    village.step();
    let standing: Vec<(f32, f32)> = village
        .villagers()
        .iter()
        .zip(&before)
        .filter(|(now, then)| now.in_square && now.at == then.at)
        .map(|(now, _)| now.at)
        .collect();
    assert!(standing.len() >= 40, "{} standing", standing.len());
    for (i, a) in standing.iter().enumerate() {
        for b in &standing[i + 1..] {
            let apart = ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt();
            assert!(
                apart >= SPOT_GAP - 0.01,
                "{a:?} and {b:?} are {apart:.1} apart"
            );
        }
    }
}

#[test]
fn every_villager_is_an_instance_of_its_familys_prefab_and_reads_its_crest_through_it() {
    let mut village = Village::new();
    for v in village.villagers() {
        let prefab = village.prefab(v.family);
        assert!(
            village.world().has_pair::<IsA>(v.entity, prefab),
            "{}",
            v.name
        );
        assert_eq!(v.crest, CRESTS[v.family as usize], "{}", v.name);
        assert!(!village.owns_crest(v.entity), "{} only inherits it", v.name);
    }
}

#[test]
fn repainting_a_prefab_recolours_its_whole_family_at_once() {
    let mut village = Village::new();
    // A timeline step's event happens as that step begins, so after it runs.
    run_to(&mut village, REPAINT_STEP);
    let before = village.villagers();
    run_to(&mut village, REPAINT_STEP + 1);
    for (now, then) in village.villagers().iter().zip(&before) {
        if now.family == REPAINT_FAMILY {
            assert_eq!(now.crest, REPAINT_CREST, "{}", now.name);
        } else {
            assert_eq!(now.crest, then.crest, "{} keeps its family's", now.name);
        }
    }
    assert!(
        village
            .log()
            .iter()
            .any(|l| l.starts_with(&format!("step {REPAINT_STEP}:"))),
        "{:?}",
        village.log()
    );
}

#[test]
fn home_hooks_count_the_homes_taken_and_freed() {
    let mut village = Village::new();
    assert_eq!(village.homes(), (48, 0), "on_add ran once a villager");
    run_to(&mut village, DESPAWN_STEP + 1);
    assert_eq!(
        village.homes(),
        (48, 12),
        "on_remove ran for each despawned"
    );
}

#[test]
fn the_log_arrives_as_messages_read_by_the_log_system() {
    let mut village = Village::new();
    assert!(
        village.log().is_empty(),
        "nothing read before the first step"
    );
    village.step();
    assert_eq!(
        village.log(),
        ["step 0: four lineages, 30 friendships, 5 debts to Bram"]
    );
    run_to(&mut village, DESPAWN_STEP + 1);
    assert!(
        village
            .log()
            .iter()
            .any(|l| l.starts_with(&format!("step {DESPAWN_STEP}:")))
    );
}

#[test]
fn departures_are_counted_from_removals_including_the_despawned() {
    let mut village = Village::new();
    run_to(&mut village, DESPAWN_STEP);
    let in_square_of_lineage = village
        .villagers()
        .iter()
        .filter(|v| v.family == 0 && v.in_square)
        .count() as u64;
    let departures = village.tally().departures;
    run_to(&mut village, DESPAWN_STEP + 1);
    let left_this_step = village.tally().departures - departures;
    assert!(
        left_this_step >= in_square_of_lineage,
        "the {in_square_of_lineage} despawned in the square count as removals, {left_this_step} did"
    );
    let inside = village.villagers().iter().filter(|v| v.in_square).count() as u64;
    let tally = village.tally();
    assert_eq!(tally.arrivals - tally.departures, inside);
}

#[test]
fn changed_and_added_count_only_this_steps_moves_and_arrivals() {
    let mut village = Village::new();
    for step in [100, 250, 400, DUSK_STEP + 60] {
        run_to(&mut village, step - 1);
        let before = village.villagers();
        village.step();
        let now = village.villagers();
        let moved = now
            .iter()
            .zip(&before)
            .filter(|(a, b)| a.alive && a.at != b.at)
            .count() as u64;
        let arrived = now
            .iter()
            .zip(&before)
            .filter(|(a, b)| a.in_square && !b.in_square)
            .count() as u64;
        let tally = village.tally();
        assert_eq!(
            tally.moved_last_step, moved,
            "Changed<Position> at step {step}"
        );
        assert_eq!(
            tally.arrived_last_step, arrived,
            "Added<InSquare> at step {step}"
        );
    }
    assert_eq!(village.tally().moved_last_step, 0, "nobody moves at night");
}

#[test]
fn added_counts_every_arrival_the_reactive_query_rang() {
    let mut village = Village::new();
    for (name, step) in STAGES {
        run_to(&mut village, step);
        let tally = village.tally();
        assert_eq!(tally.added_arrivals, tally.arrivals, "{name}");
    }
    assert_eq!(village.tally().added_arrivals, 48);
}

#[test]
fn added_counts_the_arrivals_whose_green_rings_still_show() {
    let mut village = Village::new();
    for (name, step) in STAGES.iter().chain(&[("busy", 150)]) {
        let mut village_at = Village::new();
        run_to(&mut village_at, *step);
        let tally = village_at.tally();
        let rings = tally.rings.iter().filter(|r| r.arrival).count() as u64;
        assert_eq!(tally.arrived_recently(), rings, "{name}");
    }
    run_to(&mut village, 150);
    assert!(
        village.tally().arrived_recently() > 0,
        "a busy moment shows some"
    );
}

#[test]
fn every_living_villager_reads_its_surname_through_up() {
    let mut village = Village::new();
    for step in [1, DESPAWN_STEP + 1] {
        run_to(&mut village, step);
        for v in village.villagers().iter().filter(|v| v.alive) {
            assert_eq!(v.surname, Some(SURNAMES[v.family as usize]), "{}", v.name);
        }
    }
    assert_eq!(
        village.surname_of(0),
        Some("Ashdown"),
        "kept from while they lived"
    );
}

#[test]
fn the_cascade_visits_every_parent_before_its_children() {
    let mut village = Village::new();
    for step in [1, DESPAWN_STEP + 1] {
        run_to(&mut village, step);
        let order = village.cascade_order();
        let alive = village.villagers().iter().filter(|v| v.alive).count();
        assert_eq!(order.len(), alive);
        let at = |i: usize| order.iter().position(|o| *o == i).expect("visited");
        for (child, parent) in village.lineage() {
            assert!(at(parent) < at(child), "{parent} before {child}");
        }
    }
}

#[test]
fn the_text_query_counts_debtors_whose_lender_is_in_the_square() {
    let mut village = Village::new();
    let mut seen_some = false;
    for step in (20..DUSK_STEP).step_by(20) {
        run_to(&mut village, step);
        let lender_in = village.villagers()[village.lender()].in_square;
        let expected = if lender_in {
            village.debts().len() as u64
        } else {
            0
        };
        assert_eq!(village.debtors_query_count(), expected, "step {step}");
        seen_some |= expected > 0;
    }
    assert!(seen_some, "the lender is in the square at some point");
}

/// Each stage's hash, recorded on Nov 9, 2026 after two independent reviews passed the extended village's
/// stills against `docs/demo-checklist.md`, and reached by native and both web builds alike (`DECISIONS.md`,
/// "ECS Family tree, review of the extended village"). A change here means the village's simulation
/// changed: say what and why.
const STAGE_GOLDENS: [u64; 7] = [
    0xe371_3151_c2b0_0ce2,
    0x817b_3ee6_da73_665d,
    0xee07_310e_5bfd_2e32,
    0x125a_5abe_65e6_2f7b,
    0x5721_dce5_d4e1_99d4,
    0xa39d_5070_3572_07ed,
    0x90d1_f498_829a_8ef9,
];

#[test]
fn each_stage_reaches_its_golden_hash() {
    let mut village = Village::new();
    for ((name, step), golden) in STAGES.iter().zip(STAGE_GOLDENS) {
        run_to(&mut village, *step);
        assert_eq!(
            village.hash(),
            golden,
            "{name} at step {step}: {:016x}",
            village.hash()
        );
    }
}
