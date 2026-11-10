//! Agent at the wheel's timeline, headless (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase,
//! steps 10 and 11"): each stage shows its feature working, and the same timeline gives the same hashes.

use ecs_agent::draw::{PANEL_SIZE, budget_rects, panel_text, prompt_text};
use ecs_agent::sim::{AgentScene, STAGES};
use ecs_rewind::draw::text_width;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Each stage's hash, in `STAGES`' order. Recorded at the first run, once the stills pass
/// `docs/demo-checklist.md` and an independent review (CLAUDE.md rule 9); zero until then.
const STAGE_GOLDENS: [u64; 6] = [
    0xda44eaffa4ed4597,
    0x2d7aa1bfba0b0a1b,
    0x293194565ebb9faa,
    0xb9001c46b55fc7e1,
    0xffc96911d88629e2,
    0x4a9d3cabfc57198f,
];

fn run_to(scene: &mut AgentScene, tick: u64) {
    while scene.tick() < tick {
        scene.advance();
    }
}

fn panel_fits(scene: &AgentScene) {
    let prompt = prompt_text(scene).unwrap_or_default();
    for line in panel_text(scene).lines().chain(prompt.lines()) {
        assert!(text_width(line, PANEL_SIZE) <= 656.0, "{line}");
    }
}

#[test]
fn each_stage_shows_its_feature_working() {
    let mut scene = AgentScene::new();
    let mut hashes = Vec::new();
    run_to(&mut scene, STAGES[0].1);
    assert_eq!(scene.market().goods().len(), 10_000);
    assert!(scene.log().iter().all(|l| l.ok), "{:?}", scene.log());
    assert_eq!(
        scene
            .answered("world.query", "total")
            .and_then(|t| t.as_u64()),
        Some(2_000)
    );
    panel_fits(&scene);
    hashes.push(scene.hash());

    run_to(&mut scene, STAGES[1].1);
    let preview = scene.last("tx.preview").unwrap();
    assert!(preview.contains(r#""path":"speed""#), "{}", &preview[..200]);
    assert_eq!(
        scene.market().walkers().len(),
        2_000,
        "a preview changes nothing"
    );
    hashes.push(scene.hash());

    run_to(&mut scene, STAGES[2].1);
    assert!(scene.is_asking());
    let prompt = prompt_text(&scene).unwrap();
    assert!(
        prompt.contains("\n3 component changes, 50 spawned, 0 despawned"),
        "{prompt}"
    );
    assert_eq!(scene.market().walkers().len(), 2_000);
    panel_fits(&scene);
    hashes.push(scene.hash());

    run_to(&mut scene, STAGES[3].1);
    assert!(!scene.is_asking());
    assert_eq!(
        scene.market().walkers().len(),
        2_050,
        "the commit spawned 50 guards"
    );
    // Each new guard has its own id, so none hide behind another.
    let ids: std::collections::BTreeSet<u32> =
        scene.market().walkers().iter().map(|w| w.id).collect();
    assert_eq!(ids.len(), 2_050);
    hashes.push(scene.hash());

    run_to(&mut scene, STAGES[4].1);
    assert_eq!(
        scene.market().walkers().len(),
        2_000,
        "the undo despawned them"
    );
    let undo = scene.last("tx.undo").unwrap();
    assert!(undo.starts_with(r#"{"undone":0,"despawned":["#), "{undo}");
    assert!(undo.contains(r#""reverted":"#), "{undo}");
    let journal = scene.last("tx.journal").unwrap();
    assert!(journal.contains(r#""undone":true"#), "{journal}");
    hashes.push(scene.hash());

    run_to(&mut scene, STAGES[5].1);
    assert!(scene.service().is_paused());
    assert_eq!(
        scene.market().step_number(),
        514,
        "paused at 511, then three steps"
    );
    panel_fits(&scene);
    hashes.push(scene.hash());

    assert_eq!(
        hashes, STAGE_GOLDENS,
        "stage hashes (record once reviewed): {hashes:016x?}"
    );
}

#[test]
fn the_same_timeline_gives_the_same_hashes() {
    let (mut a, mut b) = (AgentScene::new(), AgentScene::new());
    for _ in 0..320 {
        a.advance();
        b.advance();
    }
    assert_eq!(a.hash(), b.hash());
}

#[test]
fn a_frames_bar_is_its_serving_time_against_four_ms() {
    let frames = [
        engine_ecs_agent::ServeReport {
            used_ns: 1_000_000,
            ..Default::default()
        },
        engine_ecs_agent::ServeReport {
            used_ns: 9_000_000,
            over_budget_ns: 7_000_000,
            ..Default::default()
        },
    ];
    let rects = budget_rects(&frames);
    assert!((rects[0].3 / 85.0 - 0.25).abs() < 1e-9, "{rects:?}");
    assert!((rects[1].3 - 85.0).abs() < 1e-9, "capped at the strip");
}
