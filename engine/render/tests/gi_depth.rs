//! GI and layer-group depth (`DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth": the injection
//! gap is derived from group depths; GI under a dolly is deferred to M5, with a test pinning
//! today's behaviour; `docs/design/g-depth-animation.md`, M4-Q13 and M4-Q14).

use engine_render::gi::internal::domain;
use engine_render::gi::{GiDomain, GiPreset};
use engine_render::groups::LayerGroup;
use engine_render::scene::View;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn at(depth: Option<f64>) -> LayerGroup {
    LayerGroup {
        depth,
        ..LayerGroup::new(0..=0)
    }
}

#[test]
fn an_injection_without_a_gap_takes_its_groups_depth_difference() {
    let d = GiDomain::group(0..=1).inject(1, 0, 0.9);
    let injection = d.injections[0];
    assert!(
        injection.gap_from_depths,
        "inject leaves the gap to the depths"
    );
    assert_eq!(injection.gap, 0.0, "the stored gap is unchanged");
    // From a playfield at 0 to a back wall at 60, or the other way: 60 world units.
    assert_eq!(injection.gap_between(&at(Some(0.0)), &at(Some(60.0))), 60.0);
    assert_eq!(injection.gap_between(&at(Some(60.0)), &at(Some(0.0))), 60.0);
    assert_eq!(
        injection.gap_between(&at(Some(-20.0)), &at(Some(30.0))),
        50.0
    );
}

#[test]
fn without_both_depths_an_injection_stays_on_the_plane() {
    let injection = GiDomain::group(0..=1).inject(1, 0, 0.9).injections[0];
    assert_eq!(injection.gap_between(&at(None), &at(Some(60.0))), 0.0);
    assert_eq!(injection.gap_between(&at(Some(60.0)), &at(None)), 0.0);
    assert_eq!(injection.gap_between(&at(None), &at(None)), 0.0);
}

#[test]
fn a_gap_the_game_passes_wins_over_the_depths() {
    let injection = GiDomain::group(0..=1).inject_at(1, 0, 0.9, 40.0).injections[0];
    assert!(!injection.gap_from_depths);
    assert_eq!(injection.gap_between(&at(Some(0.0)), &at(Some(60.0))), 40.0);
    // Even a gap of 0: the game asked for the plane.
    let flat = GiDomain::group(0..=1).inject_at(1, 0, 0.9, 0.0).injections[0];
    assert_eq!(flat.gap_between(&at(Some(0.0)), &at(Some(60.0))), 0.0);
}

/// Today's behaviour under a dolly, pinned for M5 (M4-Q14 C): a depth group's view zooms with the
/// camera's distance, and its GI domain's size follows the zoom continuously, so each dollying
/// frame remakes the domain's targets and drops its bounce history (`docs/spec/gi.md`, "Domains
/// and GI batching"). When M5 holds the size, this test changes on purpose.
#[test]
fn a_dolly_changes_a_depth_groups_gi_domain_size_today() {
    let group = at(Some(100.0));
    let quality = GiPreset::Medium.quality();
    let domain_at = |distance: f64| {
        let view = View {
            distance: Some(distance),
            ..View::new((0.0, 0.0), 1.0)
        };
        domain(group.view(view), (320.0, 180.0), 1.0, quality)
    };
    let (near, far) = (domain_at(280.0), domain_at(300.0));
    // Both zooms (0.737 and 0.75) round to the same power of two, so the texel holds...
    assert_eq!(near.texel, far.texel);
    // ...but the size doesn't.
    assert_ne!(near.size, far.size);
    // A camera that doesn't dolly keeps it.
    assert_eq!(domain_at(300.0).size, far.size);
    // Without a depth, the group's domain ignores the distance.
    let flat = at(None);
    let flat_at = |distance: f64| {
        let view = View {
            distance: Some(distance),
            ..View::new((0.0, 0.0), 1.0)
        };
        domain(flat.view(view), (320.0, 180.0), 1.0, quality).size
    };
    assert_eq!(flat_at(280.0), flat_at(300.0));
}
