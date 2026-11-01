//! The hand-drawn pen (`DECISIONS.md`, "Hand-drawn pen"): Meat Grinder's `src/hand.js` ported.
//! Reference values come from running that file under node 22.15.1 (Meat Grinder's gore-engine
//! branch, Oct 31, 2026).

use engine_render::color::Color;
use engine_render::pen::{
    EdgeShade, Pen, boil_frame, hand, hash, noise, pen_seed, ribbon, ribbon_ring, widths, wobble,
};
use engine_render::shapes::{Dash, Paint, Part, Path, Shape, Stroke, Style};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PEN: Pen = Pen::DEFAULT;
const SQUARE: [(f64, f64); 4] = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)];

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

/// The least distance from `p` to the closed polyline `pts`.
fn distance_to(pts: &[(f64, f64)], p: (f64, f64)) -> f64 {
    let mut best = f64::MAX;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let u = if len2 == 0.0 {
            0.0
        } else {
            (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
        };
        let (x, y) = (a.0 + u * dx - p.0, a.1 + u * dy - p.1);
        best = best.min(engine_core::math::sqrt(x * x + y * y));
    }
    best
}

#[test]
fn the_pen_defaults_to_meat_grinders_hand_settings() {
    assert_eq!(
        (
            PEN.wobble,
            PEN.wavelength,
            PEN.step,
            PEN.small,
            PEN.min_path
        ),
        (1.2, 30.0, 10.0, 0.04, 24.0)
    );
    assert_eq!(
        (PEN.max_points, PEN.thickness, PEN.min_ink, PEN.boil),
        (200, 0.35, 1.6, 8.0)
    );
    assert_eq!(
        (PEN.taper_end, PEN.taper_length, PEN.edge),
        (0.35, 10.0, None)
    );
    let edge = EdgeShade::new(Color::BLACK);
    assert_eq!((edge.width, edge.alpha, edge.min_path), (3.0, 0.28, 40.0));
    assert_eq!(PEN.check(), Ok(()));
}

#[test]
fn a_pen_out_of_range_says_what_is_wrong() {
    let bad = [
        (
            Pen {
                wobble: -1.0,
                ..PEN
            },
            "wobble must be at least 0",
        ),
        (Pen { step: 0.0, ..PEN }, "step must be positive"),
        (
            Pen {
                thickness: 1.5,
                ..PEN
            },
            "at most 1",
        ),
        (
            Pen {
                max_points: 1,
                ..PEN
            },
            "at least 2 points",
        ),
        (
            Pen {
                boil: f64::NAN,
                ..PEN
            },
            "boil must be at least 0",
        ),
    ];
    for (pen, wanted) in bad {
        let error = pen.check().unwrap_err();
        assert!(error.contains(wanted), "{error}");
    }
    let mut edge = EdgeShade::new(Color::BLACK);
    edge.alpha = 2.0;
    let pen = Pen {
        edge: Some(edge),
        ..PEN
    };
    assert!(pen.check().unwrap_err().contains("edge shade"));
}

#[test]
fn the_hash_matches_meat_grinders() {
    let cases = [
        ((0, 0, 0), 0.0),
        ((1, 0, 0), 0.5081244609318674),
        ((1, 2, 3), 0.5767206135205925),
        ((12345, 7, 0), 0.17411391553469002),
        ((-5, 9, 3), 0.08485425799153745),
        // Past 2^53 the sum loses low bits in doubles, as it does in JavaScript.
        ((2147483647, 1, 1), 0.8484787198249251),
    ];
    for ((a, b, c), want) in cases {
        assert_eq!(hash(a, b, c), want, "hash({a}, {b}, {c})");
    }
}

#[test]
fn noise_is_smooth_between_its_knots_and_loops_on_its_period() {
    assert_eq!(noise(3, 2.0, 0), 2.0 * hash(3, 2, 0) - 1.0, "a knot");
    let mid = noise(3, 2.5, 0);
    let ends = (noise(3, 2.0, 0), noise(3, 3.0, 0));
    assert!(
        (mid - (ends.0 + ends.1) / 2.0).abs() < 1e-12,
        "halfway, eased"
    );
    assert_eq!(noise(3, 1.25, 4), noise(3, 5.25, 4));
    for i in 0..100 {
        let v = noise(9, i as f64 * 0.37, 0);
        assert!((-1.0..=1.0).contains(&v));
    }
}

#[test]
fn a_wobbled_square_matches_meat_grinders() {
    let w = wobble(&SQUARE, true, 11, &PEN, 1.0);
    assert_eq!(w.len(), 40, "a point every 10 pixels round");
    let want = [
        (0, (0.3508149340141373, 0.3508149340141373)),
        (7, (70.0, -0.505421061757952)),
        (23, (70.0, 100.06952593394597)),
        (39, (0.13669143355544347, 10.0)),
    ];
    for (i, p) in want {
        assert!(near(w[i], p), "point {i}: {:?}, not {p:?}", w[i]);
    }
}

#[test]
fn a_wobbled_line_at_twice_the_scale_matches_meat_grinders() {
    let w = wobble(&[(0.0, 0.0), (200.0, 0.0)], false, 5, &PEN, 2.0);
    assert_eq!(w.len(), 41, "a point every 5 units: 10 pixels at 2 a unit");
    let want = [
        (0, (0.0, -0.27355217160657047)),
        (20, (100.0, 0.5161607266869396)),
        (40, (200.0, 0.3165832722326734)),
    ];
    for (i, p) in want {
        assert!(near(w[i], p), "point {i}: {:?}, not {p:?}", w[i]);
    }
}

#[test]
fn ink_ribbons_and_rings_match_meat_grinders() {
    let line = wobble(&[(0.0, 0.0), (200.0, 0.0)], false, 5, &PEN, 1.0);
    let r = ribbon(&line, 4.0, 5, &PEN, 1.0);
    assert_eq!(r.len(), 42, "down one side and back up the other");
    let want = [
        (0, (-0.0074418524035740645, 0.18384924172191608)),
        (10, (100.12052257414702, 2.438853848994467)),
        (41, (0.0074418524035740645, -1.2780579281481979)),
    ];
    for (i, p) in want {
        assert!(near(r[i], p), "point {i}: {:?}, not {p:?}", r[i]);
    }
    let square = wobble(&SQUARE, true, 11, &PEN, 1.0);
    let [outer, inner] = ribbon_ring(&square, 3.0, 11, &PEN, 1.0);
    assert_eq!((outer.len(), inner.len()), (40, 40));
    assert!(
        near(outer[5], (50.002923347385156, 0.63853116488574)),
        "{:?}",
        outer[5]
    );
    assert!(
        near(inner[5], (-1.7469224871502134, 60.00346500742472)),
        "{:?}",
        inner[5]
    );
}

#[test]
fn a_wobble_stays_within_the_pen_and_bends_every_side() {
    let w = wobble(&SQUARE, true, 11, &PEN, 1.0);
    let mut off = 0.0f64;
    for &p in &w {
        off = off.max(distance_to(&SQUARE, p));
    }
    assert!(off <= PEN.wobble + 1e-9, "at most the wobble off: {off}");
    assert!(off > 0.3, "visibly off: {off}");
    // Zoomed in 4 times, the wobble is still at most 1.2 pixels: 0.3 units.
    let zoomed = wobble(&SQUARE, true, 11, &PEN, 4.0);
    let off = zoomed
        .iter()
        .map(|&p| distance_to(&SQUARE, p))
        .fold(0.0, f64::max);
    assert!(off <= PEN.wobble / 4.0 + 1e-9, "{off}");
    assert_eq!(
        wobble(&SQUARE, true, 11, &PEN, 1.0),
        w,
        "the same seed, the same wobble"
    );
    assert_ne!(wobble(&SQUARE, true, 12, &PEN, 1.0), w);
}

#[test]
fn a_closed_wobble_has_no_seam() {
    let w = wobble(&SQUARE, true, 4, &PEN, 1.0);
    let (first, last) = (w[0], w[w.len() - 1]);
    let gap = engine_core::math::sqrt(
        (first.0 - last.0) * (first.0 - last.0) + (first.1 - last.1) * (first.1 - last.1),
    );
    assert!(
        (gap - 10.0).abs() < 2.0 * PEN.wobble,
        "{gap}: one step round, not a jump"
    );
}

#[test]
fn ink_swells_within_its_thickness_and_tapers_at_its_ends() {
    let line: Vec<(f64, f64)> = (0..=20).map(|i| (i as f64 * 10.0, 0.0)).collect();
    let w = widths(&line, false, 4.0, 9, &PEN, 1.0);
    for &v in &w {
        assert!(v <= 4.0 * (1.0 + PEN.thickness) + 1e-9 && v > 0.0, "{v}");
    }
    let middle = &w[2..w.len() - 2];
    assert!(
        middle
            .iter()
            .all(|&v| v >= 4.0 * (1.0 - PEN.thickness) - 1e-9)
    );
    assert!(
        w[0] <= 4.0 * (1.0 + PEN.thickness) * PEN.taper_end + 1e-9,
        "{}",
        w[0]
    );
    assert!(w[w.len() - 1] < w[w.len() / 2].max(4.0 * (1.0 - PEN.thickness)));
    let ring = widths(&line, true, 4.0, 9, &PEN, 1.0);
    assert!(
        ring[0] >= 4.0 * (1.0 - PEN.thickness) - 1e-9,
        "closed strokes don't taper"
    );
}

#[test]
fn boil_frames_follow_the_rate_each_shape_at_its_own_moment() {
    let frame = |id, t| boil_frame(id, t, 8.0);
    let phase = hash(3, 7, 0);
    // Shape 3's frame turns over where time × 8 + its phase crosses a whole number.
    let turn = (1.0 - phase) / 8.0;
    assert_eq!(frame(3, turn - 0.001), 0);
    assert_eq!(frame(3, turn + 0.001), 1);
    assert_eq!(frame(3, turn + 0.126), 2, "8 a second");
    let turns: Vec<f64> = (1..6).map(|id| hash(id, 7, 0)).collect();
    assert!(turns.windows(2).any(|w| w[0] != w[1]), "not all at once");
    assert_eq!(boil_frame(3, 100.0, 0.0), 0, "a rate of 0 never boils");
    assert_ne!(pen_seed(3, 0), pen_seed(3, 1));
    assert_ne!(pen_seed(3, 0), pen_seed(4, 0));
}

fn circle_shape(stroke: Option<f32>) -> Shape {
    let path = Path::circle(50.0, 50.0, 40.0);
    let mut parts = vec![Part::fill(path.clone(), Paint::Solid(Color::WHITE))];
    if let Some(width) = stroke {
        parts.push(Part::stroke(
            path,
            Stroke::new(width),
            Paint::Solid(Color::BLACK),
        ));
    }
    Shape {
        parts,
        pen: Some(PEN),
    }
}

fn points(path: &Path) -> Vec<(f32, f32)> {
    path.flatten(0.01)
        .into_iter()
        .flat_map(|l| l.points)
        .collect()
}

#[test]
fn a_fill_and_its_outline_wobble_alike() {
    // A 1-pixel outline is thinner than ink, so it stays a stroke along the wobbled path.
    let (shape, from) = hand(&circle_shape(Some(1.0)), &PEN, 77, 1.0);
    assert_eq!(from, [0, 1]);
    assert_eq!(points(&shape.parts[0].path), points(&shape.parts[1].path));
    assert!(matches!(shape.parts[1].style, Style::Stroke(_)));
    assert_ne!(
        points(&shape.parts[0].path),
        points(&circle_shape(None).parts[0].path),
        "wobbled"
    );
    assert_eq!(shape.pen, None);
}

#[test]
fn a_stroke_wide_enough_becomes_an_ink_ring() {
    let (shape, from) = hand(&circle_shape(Some(4.0)), &PEN, 77, 1.0);
    assert_eq!(from, [0, 1]);
    let ink = &shape.parts[1];
    assert!(matches!(ink.style, Style::Fill(_)), "filled ink");
    let rings = ink.path.flatten(0.01);
    assert_eq!(rings.len(), 2, "its outer and inner edges");
    let outline: Vec<(f64, f64)> = points(&shape.parts[0].path)
        .iter()
        .map(|&(x, y)| (x as f64, y as f64))
        .collect();
    for ring in rings {
        for &(x, y) in &ring.points {
            let d = distance_to(&outline, (x as f64, y as f64));
            assert!(
                d <= 2.0 * (1.0 + PEN.thickness) + 1e-3,
                "within half the ink: {d}"
            );
        }
    }
}

#[test]
fn an_open_stroke_becomes_a_tapered_ribbon_and_dashes_cut_after_the_wobble() {
    // 190 long, so the wobble's few extra units stay in the last gap.
    let line = Path::polyline(&[(0.0, 0.0), (190.0, 0.0)]);
    let shape = Shape {
        parts: vec![Part::stroke(
            line.clone(),
            Stroke::new(4.0),
            Paint::Solid(Color::BLACK),
        )],
        pen: Some(PEN),
    };
    let (handed, _) = hand(&shape, &PEN, 5, 1.0);
    let edges = handed.parts[0].path.flatten(0.01);
    assert_eq!(edges.len(), 1);
    assert!(edges[0].closed);
    let mut dashed = Stroke::new(4.0);
    dashed.dash = Some(Dash {
        pattern: vec![20.0, 20.0],
        offset: 0.0,
    });
    let shape = Shape {
        parts: vec![Part::stroke(line, dashed, Paint::Solid(Color::BLACK))],
        pen: Some(PEN),
    };
    let (handed, _) = hand(&shape, &PEN, 5, 1.0);
    let pieces = handed.parts[0].path.flatten(0.01);
    assert_eq!(pieces.len(), 5, "five dashes, each its own ribbon");
}

#[test]
fn parts_too_small_to_show_a_wobble_stay_exact() {
    let small = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 4.0, 4.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: Some(PEN),
    };
    let (handed, from) = hand(&small, &PEN, 5, 1.0);
    assert_eq!(handed.parts, small.parts, "16 pixels round, under 24");
    assert_eq!(from, [0]);
    // Zoomed in 4 times it's 64 pixels round, and wobbles.
    let (zoomed, _) = hand(&small, &PEN, 5, 4.0);
    assert_ne!(zoomed.parts, small.parts);
}

#[test]
fn the_edge_shade_lies_just_inside_the_outline() {
    let edge = EdgeShade::new(Color::BLACK);
    let pen = Pen {
        edge: Some(edge),
        ..PEN
    };
    let square = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 100.0, 100.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: Some(pen),
    };
    let (handed, from) = hand(&square, &pen, 5, 1.0);
    assert_eq!(from, [0, 0, 0], "the fill, then its two bands");
    let outline: Vec<(f64, f64)> = points(&handed.parts[0].path)
        .iter()
        .map(|&(x, y)| (x as f64, y as f64))
        .collect();
    for (part, (width, share)) in handed.parts[1..].iter().zip([(6.0, 0.45), (3.0, 0.55)]) {
        assert_eq!(
            part.paint,
            Paint::Solid(Color::linear(0.0, 0.0, 0.0, 0.28 * share))
        );
        let rings = part.path.flatten(0.01);
        assert_eq!(rings.len(), 2, "the outline and the inner edge");
        for &(x, y) in &rings[1].points {
            let (x, y) = (x as f64, y as f64);
            let inside = (0.0..=100.0).contains(&x) && (0.0..=100.0).contains(&y);
            assert!(inside, "({x}, {y}) is inside");
            // Along a side the band is `width` deep; at a corner the averaged normal points
            // across it, so it's width / sqrt(2) from each side there.
            let d = distance_to(&outline, (x, y));
            let corner = width / std::f64::consts::SQRT_2;
            let slack = 2.0 * PEN.wobble;
            assert!(d > corner - slack && d < width + slack, "{width} in: {d}");
        }
    }
    // A fill under the edge shade's 40 pixels round has none.
    let small = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 8.0, 8.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: Some(pen),
    };
    assert_eq!(hand(&small, &pen, 5, 1.0).1, [0]);
}

#[test]
fn a_shape_with_a_bad_pen_doesnt_validate() {
    let mut shape = circle_shape(None);
    assert_eq!(shape.validate(), Ok(()));
    shape.pen = Some(Pen { step: -1.0, ..PEN });
    assert!(shape.validate().unwrap_err().contains("step"));
}
