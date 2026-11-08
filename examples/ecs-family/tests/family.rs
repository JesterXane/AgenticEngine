//! The Family tree's village, headless (`DECISIONS.md`, "ECS Phase 2 showcase, Family tree"): its
//! lineages and social web, each cleanup policy at its stage, the square's reactive query, and the
//! dawn bell's staggered wakes.

use ecs_family::sim::SPOT_GAP;
use ecs_family::{
    BELL_FAMILIES, DESPAWN_STEP, DUSK_STEP, FAMILIES, REFUSE_STEP, STAGES, Village, bell_step,
};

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

/// Each stage's hash, recorded on Nov 8, 2026 after the independent reviews passed the stills against
/// `docs/demo-checklist.md`, and reached by native and both web builds alike (`DECISIONS.md`, "ECS Family
/// tree fixes"). A change here means the village's simulation changed: say what and why.
const STAGE_GOLDENS: [u64; 6] = [
    0x2ce6_dc08_d2e9_2cf0,
    0xe609_5657_a0c3_a318,
    0x927b_5d37_0099_5555,
    0x9782_bbb4_88d4_0b04,
    0x045d_d64e_0096_710f,
    0xf1f0_3f4b_4ea2_5ac6,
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
