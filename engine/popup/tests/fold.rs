//! Track F step 3, fold-up cards (`DECISIONS.md`, 2026-11-30, "Track F: the plan"): scenery hinged
//! at its base stands as it comes a band in from either side of the screen and lies down again as
//! it leaves, a sliver when flat, its shadow falling with it; moved out of bar-test's and
//! lanternfold's `vignette.rs` unchanged, so their frames stay identical.

use engine_core::transform::Transform;
use engine_popup::fold::{CARD_SHADOW, FIGURE_SHADOW, FoldUp, card_pose, shadow_of};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEW: f64 = 1920.0;

/// The games' `standing_at`, as it is today.
fn games_standing_at(x: f64, half: f64) -> f64 {
    let ramp = |t: f64| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let shown = ((x + half) / (half + 300.0)).min((VIEW + half - x) / (half + 300.0));
    ramp(shown).max(0.02)
}

#[test]
fn a_card_stands_as_the_games_do() {
    let fold = FoldUp::new(VIEW);
    assert_eq!((fold.band, fold.flat), (300.0, 0.02));
    for k in -50..=250 {
        let x = k as f64 * 10.0;
        for half in [0.0, 80.0, 330.0] {
            assert_eq!(
                fold.standing_at(x, half).to_bits(),
                games_standing_at(x, half).to_bits(),
                "x {x}, half {half}"
            );
        }
    }
    // On the playfield: world x against the view's middle.
    assert_eq!(
        fold.standing(1300.0, 80.0, 1000.0).to_bits(),
        games_standing_at(VIEW * 0.5 + 300.0, 80.0).to_bits()
    );
    // Flat off screen, up in the middle.
    assert_eq!(fold.standing_at(-500.0, 0.0), 0.02);
    assert_eq!(fold.standing_at(VIEW / 2.0, 0.0), 1.0);
}

#[test]
fn a_cards_pose_and_its_shadow_are_the_games() {
    let at = card_pose((40.0, 900.0), 0.62, true, 0.5);
    let mut want = Transform::at(40.0, 900.0);
    want.scale = (-0.62, 0.62);
    want.scale.1 *= 0.5;
    assert_eq!(at, want);
    let fallen = shadow_of(at, CARD_SHADOW, 0.5);
    let mut want_shadow = want;
    want_shadow.translation.0 += 26.0 / 0.5;
    want_shadow.translation.1 += 18.0 / 0.5;
    assert_eq!(fallen, want_shadow);
    assert_eq!((CARD_SHADOW, FIGURE_SHADOW), ((26.0, 18.0), (12.0, 8.0)));
}
