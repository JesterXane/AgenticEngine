//! Track F step 1, the pop-up primitive (`DECISIONS.md`, 2026-11-30, "Track F, the paper and pop-up
//! kit" and "Track F: the plan"): a hinged piece of paper that stands, swings, slides or opens
//! like a page, along a curve that springs past (lanternfold's `pop`) or eases, trembling when
//! asked; its pose is lanternfold's own arithmetic, so its frames stay identical; and a piece is
//! one TOML entry.

use engine_core::transform::Transform;
use engine_popup::{Curve, Motion, Piece, read_pieces};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// lanternfold's `paper::pop`, as it is today.
fn lanternfold_pop(up: f64) -> f64 {
    let t = up.clamp(0.0, 1.0);
    const S: f64 = 1.4;
    let u = t - 1.0;
    1.0 + u * u * ((S + 1.0) * u + S)
}

/// lanternfold's `ramp`, as it is today.
fn lanternfold_ramp(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[test]
fn the_curves_are_lanternfolds() {
    for k in 0..=100 {
        let up = k as f64 / 100.0;
        assert_eq!(
            Curve::POP.at(up).to_bits(),
            lanternfold_pop(up).to_bits(),
            "pop at {up}"
        );
        assert_eq!(
            Curve::Smooth.at(up).to_bits(),
            lanternfold_ramp(up).to_bits(),
            "smooth at {up}"
        );
    }
    let peak = (0..=1000)
        .map(|k| Curve::POP.at(k as f64 / 1000.0))
        .fold(0.0, f64::max);
    assert!((1.07..1.1).contains(&peak), "about 8 % past: {peak}");
}

const RECT: (f64, f64, f64, f64) = (100.0, 200.0, 160.0, 40.0);

#[test]
fn a_standing_piece_rises_from_its_foot() {
    let piece = Piece::new(RECT, Motion::Stand, Curve::POP);
    let at = piece.pose(0.5, false, 0.0);
    let mut want = Transform::at(100.0, 240.0);
    want.scale = (1.0, lanternfold_pop(0.5).max(0.02));
    want.rotation = 0.0;
    assert_eq!(at, want);
    // Folded flat, a sliver is left.
    assert_eq!(piece.pose(0.0, false, 0.0).scale.1, 0.02);
}

#[test]
fn a_swinging_piece_comes_down_about_its_hinge() {
    for side in [1i8, -1] {
        let piece = Piece::new(RECT, Motion::Swing(side), Curve::POP);
        let at = piece.pose(0.3, false, 0.0);
        let s = f64::from(side);
        let hinge = if s > 0.0 { 100.0 } else { 260.0 };
        let mut want = Transform::at(hinge, 240.0);
        want.scale = (s, 1.0);
        want.rotation = -s * std::f64::consts::FRAC_PI_2 * (1.0 - lanternfold_pop(0.3)) + 0.0;
        assert_eq!(at, want, "side {side}");
    }
}

#[test]
fn a_page_opens_and_a_slide_slides() {
    let page = Piece::new(RECT, Motion::Page, Curve::Smooth);
    let mut want = Transform::at(100.0, 240.0);
    want.scale = (1.0 - 0.9 * lanternfold_ramp(0.4), 1.0);
    assert_eq!(page.pose(0.4, false, 0.0), want);
    let slide = Piece::new(RECT, Motion::Slide(50.0, -20.0), Curve::Smooth);
    let at = slide.pose(1.0, false, 0.0);
    assert_eq!(at.translation, (150.0, 220.0), "the whole way at 1");
    assert_eq!(slide.pose(0.0, false, 0.0).translation, (100.0, 240.0));
}

#[test]
fn a_trembling_piece_shakes_at_lanternfolds_rate() {
    let piece = Piece::new(RECT, Motion::Stand, Curve::POP).trembles();
    let time = 3.7;
    let shake = engine_core::math::sin(time * 52.0) * 0.025;
    assert_eq!(piece.pose(1.0, true, time).rotation, shake);
    assert_eq!(
        piece.pose(1.0, false, time).rotation,
        0.0,
        "only when asked"
    );
    let still = Piece::new(RECT, Motion::Stand, Curve::POP);
    assert_eq!(
        still.pose(1.0, true, time).rotation,
        0.0,
        "nor when it doesn't tremble"
    );
}

#[test]
fn a_piece_is_one_toml_entry() {
    let pieces = read_pieces(
        r#"
[[piece]]
box = [100, 200, 160, 40]
motion = "swing"
hinge = "right"
tremble = true

[[piece]]
box = [0, 0, 10, 10]
motion = "page"
curve = "smooth"

[[piece]]
box = [0, 0, 10, 10]
motion = "slide"
by = [30, -5]
"#,
    )
    .unwrap();
    assert_eq!(
        pieces[0],
        Piece::new(RECT, Motion::Swing(-1), Curve::POP).trembles()
    );
    assert_eq!(
        pieces[1],
        Piece::new((0.0, 0.0, 10.0, 10.0), Motion::Page, Curve::Smooth)
    );
    assert_eq!(pieces[2].motion, Motion::Slide(30.0, -5.0));
    assert_eq!(pieces[2].curve, Curve::POP, "pop by default");
    let e = read_pieces("[[piece]]\nbox = [0, 0, 1, 1]\nmotion = \"fly\"\n").unwrap_err();
    assert!(e.contains("line 3") && e.contains("fly"), "the motion's own line: {e}");
}
