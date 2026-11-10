//! Change the game while it runs, headless and without the built libraries (`DECISIONS.md`, "ECS Phase 5
//! showcase"): the market's own systems run, the warm restart keeps the scene, and the field added loads
//! from `Default`. The library swap needs `cargo xtask hotreload-libs` and is shown by the stills.

use ecs_hotreload::sim::{FIELD_TICK, HotScene, RESTART_TICK, STAGES};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Each stage's hash without the libraries, in `STAGES`' order; zero until reviewed (CLAUDE.md rule 9).
const STAGE_GOLDENS: [u64; 4] = [
    0xb9f5e758e83d0dfe,
    0x872fa3cc74ff0cbb,
    0x9081821322be256e,
    0xfc0a6f2f66efb486,
];

fn run_to(scene: &mut HotScene, tick: u64) {
    while scene.tick() < tick {
        scene.advance();
    }
}

#[test]
fn the_warm_restart_keeps_the_scene_and_the_field_loads() {
    let mut scene = HotScene::new(None);
    let mut hashes = Vec::new();
    run_to(&mut scene, STAGES[0].1);
    assert_eq!(scene.variant(), "built in");
    hashes.push(scene.hash());
    run_to(&mut scene, STAGES[1].1);
    assert!(scene.reloaded().is_none(), "no library, no reload");
    hashes.push(scene.hash());
    run_to(&mut scene, RESTART_TICK + 1);
    let restarted = scene.restarted().unwrap();
    assert_eq!(
        restarted.hash_before, restarted.hash_after,
        "the scene survives the restart"
    );
    assert!(restarted.save_same, "everything saved survives the restart");
    assert_eq!(scene.market().walkers().len(), 2_000);
    assert_eq!(scene.market().goods().len(), 10_000);
    run_to(&mut scene, STAGES[2].1);
    hashes.push(scene.hash());
    run_to(&mut scene, FIELD_TICK + 1);
    let field = scene.field().unwrap();
    assert!(field.after.contains(r#""boost":1"#), "{}", field.after);
    assert!(
        field.after.contains(r#""speed":2"#),
        "the guard's speed comes from the save: {}",
        field.after
    );
    assert!(!field.before.contains("boost"), "{}", field.before);
    run_to(&mut scene, STAGES[3].1);
    hashes.push(scene.hash());
    assert_eq!(
        hashes, STAGE_GOLDENS,
        "stage hashes (record once reviewed): {hashes:016x?}"
    );
}

#[test]
fn saves_compare_apart_from_the_change_counter() {
    use ecs_hotreload::sim::same_but_change_tick;
    let a: Vec<u8> = (0..40).collect();
    let mut b = a.clone();
    b[16] = 99;
    assert!(same_but_change_tick(&a, &b));
    b[30] = 99;
    assert!(!same_but_change_tick(&a, &b));
    assert!(!same_but_change_tick(&a, &a[..39]));
}

#[test]
fn the_built_in_trade_pays_a_merchant_one_coin_a_trade() {
    let mut scene = HotScene::new(None);
    run_to(&mut scene, STAGES[0].1);
    let (start, swap) = scene.money_marks();
    let now = scene.money();
    assert!(swap.is_none(), "no library, no swap");
    assert!(now.trades > start.trades, "the market trades");
    assert_eq!(
        now.merchant_coins - start.merchant_coins,
        u64::from(now.trades - start.trades)
    );
}
