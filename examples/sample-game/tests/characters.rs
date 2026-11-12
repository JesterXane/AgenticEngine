//! 3c-A's gate (`DECISIONS.md`, "3c-A gate"; checklist trait 19): the rigged villager and the
//! flipbook turkey replay to the same state hashes every run, natively and as WebAssembly, and
//! the script does what it says: a walk, a crossfade into idle, a keyed blink, and IK.

use engine_core::state_hash::state_hash;
use engine_testkit::replay::{assert_golden, replay};
use sample_game::characters::{Characters, HEAD_SLOT, IDLE_AT, IK_AT};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const STEPS: usize = 300;

/// Recorded natively on Nov 12, 2026.
const REPLAY: [(u64, u64); 6] = [
    (0, 0x78ad2cd471373787),
    (60, 0xaac958eb3eb10e06),
    (120, 0x2e603b5ffe840dd2),
    (180, 0x5273f8b58430304a),
    (240, 0x3c7cdadd73f950d9),
    (300, 0x1e8c1293a4f107d2),
];

#[test]
fn the_characters_replay_to_their_golden_checkpoints() {
    let mut c = Characters::new();
    let checkpoints = replay(&mut c, &[(); STEPS], 60, |c, _| c.step());
    assert_golden(&checkpoints, &REPLAY);
}

#[test]
fn two_runs_reach_the_same_state_every_step() {
    let run = || {
        let mut c = Characters::new();
        (0..STEPS)
            .map(|_| {
                c.step();
                state_hash(&c)
            })
            .collect::<Vec<_>>()
    };
    let a = run();
    assert_eq!(a, run());
    assert!(
        a.windows(2).all(|w| w[0] != w[1]),
        "something moves every step"
    );
}

#[test]
fn the_villager_walks_then_eases_to_a_stand() {
    let mut c = Characters::new();
    let mut xs = Vec::new();
    let mut weights = Vec::new();
    for _ in 0..STEPS {
        c.step();
        xs.push(c.x());
        weights.push(c.villager().weight());
    }
    let at = |step: u64| (step - 1) as usize;
    // Walking at 40 a second before the switch.
    assert!(
        (xs[at(60)] - xs[at(30)] - 20.0).abs() < 1e-9,
        "{}",
        xs[at(60)] - xs[at(30)]
    );
    // The idle's weight rises over half a second, then it stands still.
    let w = weights[at(IDLE_AT + 15)];
    assert!(w > 0.3 && w < 0.7, "{w}");
    assert_eq!(weights[at(IDLE_AT + 31)], 1.0);
    assert_eq!(xs[at(200)], xs[at(250)], "standing");
    // Speed falls steadily through the crossfade.
    let speed: Vec<f64> = (IDLE_AT as usize..IDLE_AT as usize + 31)
        .map(|s| xs[s] - xs[s - 1])
        .collect();
    assert!(speed.windows(2).all(|w| w[1] <= w[0] + 1e-12), "{speed:?}");
}

#[test]
fn the_head_blinks_on_its_keys() {
    let mut c = Characters::new();
    let mut shown = Vec::new();
    for _ in 0..STEPS {
        c.step();
        shown.push(c.slot_pose().slots[HEAD_SLOT].attachment.clone());
    }
    let blink = Some("head blink".to_string());
    // The walk's blink from 0.8 s (step 48, at index 47) lasts a tenth of a second.
    assert_eq!(shown[46], Some("head".into()), "step 47");
    assert_eq!(shown[47], blink, "step 48");
    assert_eq!(shown[50], blink);
    assert_eq!(shown[56], Some("head".into()));
    // The idle's, 1.5 s into it.
    assert_eq!(shown[(IDLE_AT + 93) as usize], blink);
}

#[test]
fn the_musket_hand_follows_its_target_once_the_ik_is_in() {
    let mut c = Characters::new();
    for step in 1..=STEPS as u64 {
        c.step();
        let (hand, target) = (c.hand(), c.target());
        let (dx, dy) = (hand.0 - target.0, hand.1 - target.1);
        let off = (dx * dx + dy * dy).sqrt();
        if step < IK_AT {
            assert!(off > 1e-3, "step {step}: the clip's own arm");
        }
        if step >= IK_AT + 30 {
            assert!(off < 1e-9, "step {step}: {off}");
        }
    }
}

#[test]
fn the_boots_stay_on_the_ground() {
    // The demo checklist's grounding: through the walk, the crossfade and the idle, the boots are
    // planted, so the lower boot's bottom is on the ground's top. Without the planting, linear
    // blends of hip height and leg angles sank a boot half a texel during the crossfade.
    use sample_game::characters::{BOOT_RADIUS, GROUND_TOP as GROUND};
    let mut c = Characters::new();
    for step in 1..=STEPS {
        c.step();
        let bottoms = c.boots().map(|b| b.1 + BOOT_RADIUS);
        let lowest = bottoms[0].max(bottoms[1]);
        assert!(
            (lowest - GROUND).abs() < 1e-9,
            "step {step}: the lower boot's bottom at {lowest}, the ground at {GROUND}"
        );
    }
}

#[test]
fn the_back_hand_holds_the_musket_every_step() {
    // The second review's finding: the back hand hovered beside the musket. A two-bone IK now
    // puts it on the stock's grip wherever the front arm carries the musket.
    let mut c = Characters::new();
    for step in 1..=STEPS {
        c.step();
        let (hand, grip) = (c.back_hand(), c.grip());
        let (dx, dy) = (hand.0 - grip.0, hand.1 - grip.1);
        let off = (dx * dx + dy * dy).sqrt();
        assert!(
            off < 1e-9,
            "step {step}: the back hand is {off} from the grip"
        );
    }
}
