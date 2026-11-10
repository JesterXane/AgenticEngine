//! The Rewind showcase's timeline, headless (`DECISIONS.md`, "ECS Phase 3 showcase, Rewind, step 13"):
//! each stage shows its feature working, the panels fit, and the same timeline gives the same hashes.

use ecs_rewind::draw::{PANEL_ROOM, PANEL_SIZE, PANEL_WRAP, caption, fit, panel, text_width, wrap};
use ecs_rewind::sim::{
    GOODS, Market, RESUMED_STEPS, Role, SCRUB_BACK, STAGES, WALKERS, migrate_v1,
};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Each stage's hash, in `STAGES`' order. Recorded at the first run, once the stills pass
/// `docs/demo-checklist.md` and an independent review (CLAUDE.md rule 9); until then they're zero, and
/// the golden check fails, saying so.
const STAGE_GOLDENS: [u64; 7] = [
    0xb9f5e758e83d0dfe,
    0xd3124f2ade7c3040,
    0x75fc8737bbda724c,
    0xd3124f2ade7c3040,
    0xd3124f2ade7c3040,
    0x46882e9836801e44,
    0x46882e9836801e44,
];

fn run_to(market: &mut Market, tick: u64) {
    while market.tick() < tick {
        market.advance();
    }
}

/// Every line of a stage's panel fits the panel.
fn panel_fits(market: &Market) {
    let (_, body) = panel(market);
    for line in fit(&body, 1_000).lines() {
        assert!(line.chars().count() <= PANEL_WRAP, "{line}");
        let width = text_width(line, PANEL_SIZE);
        assert!(width <= PANEL_ROOM, "{width} > {PANEL_ROOM}: {line}");
    }
}

#[test]
fn each_stage_shows_its_feature_working() {
    let mut market = Market::new();
    let mut hashes = Vec::new();

    // 1: the market fills from templates.
    run_to(&mut market, STAGES[0].1);
    let walkers = market.walkers();
    assert_eq!(walkers.len(), 2_000);
    for (role, (_, count)) in [Role::Villager, Role::Merchant, Role::Guard]
        .iter()
        .zip(WALKERS)
    {
        assert_eq!(
            walkers.iter().filter(|w| w.role == *role).count(),
            count as usize
        );
    }
    assert_eq!(market.goods().len(), GOODS);
    let merchant = market.world().template_json("Merchant").unwrap();
    assert!(merchant.contains(r#""Role":"Merchant""#), "{merchant}");
    assert!(
        merchant.contains(r#""Purse":{"coins":40,"spent":0}"#),
        "{merchant}"
    );
    panel_fits(&market);
    hashes.push(market.hash());

    // 2: live, a snapshot every step; bases hold every row, deltas only the walkers' chunks.
    run_to(&mut market, STAGES[1].1);
    let bars = market.bars();
    assert_eq!(bars.len(), 300);
    let base = bars.iter().find(|b| b.base).unwrap();
    assert_eq!(base.rows, 2_000 + GOODS);
    let delta = bars.iter().rev().find(|b| !b.base).unwrap();
    assert_eq!(
        delta.rows, 2_000,
        "the goods don't move, so their chunks stay out"
    );
    assert!(market.walker_json().unwrap().contains(r#""WalkerId":7"#));
    panel_fits(&market);
    let live = market.hash();
    let live_step = market.step_number();
    hashes.push(live);

    // 3: scrubbed back 3 seconds, restored into a fresh world, matching what was recorded then.
    run_to(&mut market, STAGES[2].1);
    let head = market.head().unwrap();
    assert_eq!(head, 299 - SCRUB_BACK);
    let step = market.rewind().step_at(head).unwrap();
    assert_eq!(step, live_step - SCRUB_BACK as u64);
    assert_eq!(Some(market.hash()), market.recorded_hash(step));
    assert!(caption(&market).contains(&format!("showing step {step}, restored")));
    panel_fits(&market);
    hashes.push(market.hash());

    // 4: scrubbed forward again, back where live play stopped.
    run_to(&mut market, STAGES[3].1);
    assert_eq!(market.head(), Some(299));
    assert_eq!(market.hash(), live);
    panel_fits(&market);
    hashes.push(market.hash());

    // 5: the diff of the two names each changed field.
    run_to(&mut market, STAGES[4].1);
    let diff = market.diff().unwrap();
    assert!(
        diff.contains(r#""component":"Pos","fields":[{"path":"x""#),
        "{}",
        &diff[..400]
    );
    assert!(diff.contains(r#""resource":"Ledger""#) || diff.contains(r#""resources":[]"#));
    panel_fits(&market);
    hashes.push(market.hash());

    // 6: resumed from 3 seconds back, the later snapshots dropped, into a different future.
    run_to(&mut market, STAGES[5].1);
    let resumed = market.resumed().unwrap();
    assert_eq!(resumed.from_step, live_step - SCRUB_BACK as u64);
    assert_eq!(resumed.dropped, SCRUB_BACK);
    assert_eq!(market.step_number(), resumed.from_step + RESUMED_STEPS);
    assert_ne!(Some(market.hash()), resumed.original_end);
    assert!(resumed.original_end.is_some());
    assert!(market.head().is_none());
    panel_fits(&market);
    hashes.push(market.hash());

    // 7: a save round-trips, a version-1 save migrates, and the lint finds what it should.
    run_to(&mut market, STAGES[6].1);
    let checked = market.checked().unwrap();
    assert_eq!(checked.hash_before, checked.hash_after);
    assert!(checked.bytes > 0);
    assert!(
        checked
            .migrated
            .contains(r#""Purse":{"coins":7,"spent":0}"#),
        "{}",
        checked.migrated
    );
    assert!(
        checked.lint.starts_with("reflection lint: 1 finding\n"),
        "{}",
        checked.lint
    );
    assert!(
        checked.lint.contains("- skipped field `Stride.bumps`: "),
        "{}",
        checked.lint
    );
    assert!(
        checked.lint.ends_with("opaque on purpose: DrawCache\n"),
        "{}",
        checked.lint
    );
    // The timeline holds the world still here, and the caption says so.
    assert!(
        caption(&market).contains(&format!("held at step {}", market.step_number())),
        "{}",
        caption(&market)
    );
    panel_fits(&market);
    hashes.push(market.hash());

    assert_eq!(
        hashes, STAGE_GOLDENS,
        "stage hashes, in order (record them once the stills pass review): {:016x?}",
        hashes
    );
}

#[test]
fn the_same_timeline_gives_the_same_hashes() {
    let (mut a, mut b) = (Market::new(), Market::new());
    for _ in 0..200 {
        a.advance();
        b.advance();
        assert_eq!(a.hash(), b.hash(), "tick {}", a.tick());
    }
}

#[test]
fn a_version_one_purse_loads_with_nothing_spent() {
    let text = migrate_v1();
    assert!(text.contains(r#""Purse":{"coins":7,"spent":0}"#), "{text}");
}

#[test]
fn long_lines_break_at_the_panels_width() {
    let line = "x".repeat(PANEL_WRAP * 2 + 3);
    let lines = wrap(&line, PANEL_WRAP);
    assert_eq!(
        lines.iter().map(|l| l.len()).collect::<Vec<_>>(),
        [PANEL_WRAP, PANEL_WRAP, 3]
    );
    assert_eq!(wrap("one two three", 7), ["one two", "three"]);
    // JSON breaks after a comma, so a number stays whole.
    assert_eq!(
        wrap(r#"{"a":1,"b":-211.639}"#, 14),
        [r#"{"a":1,"#, r#""b":-211.639}"#]
    );
    assert!(wrap("", 7).is_empty());
    assert_eq!(wrap("a\n\nb", 7), ["a", "", "b"]);
    let many = "a\n".repeat(50);
    let kept = fit(&many, 10);
    assert_eq!(kept.lines().count(), 10);
    assert!(kept.ends_with("... and 41 more lines"), "{kept}");
}
